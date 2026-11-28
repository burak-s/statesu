use sqlx::sqlite::SqlitePool;

use crate::auth::{
    ACCOUNT_DELETE_DRAIN_SECS, DELETION_RECEIPT_TTL_SECS, DeletionStage, DeletionStatus, UserRecord,
};
use crate::error::Error;

/// SQL-only access to the `users` table.
#[derive(Clone)]
pub struct UserRepository {
    pool: SqlitePool,
}

impl UserRepository {
    pub fn new(pool: SqlitePool) -> UserRepository {
        UserRepository { pool }
    }

    pub async fn create(
        &self,
        user_id: &uuid::Uuid,
        email_ciphertext: &[u8],
        email_hash: &[u8],
        password_hash: &str,
    ) -> Result<(), Error> {
        let query = "INSERT INTO users (id, email_ciphertext, email_hash, password_hash, email_verified_at) VALUES (?, ?, ?, ?, NULL)";
        let result = sqlx::query(query)
            .bind(user_id.to_string())
            .bind(email_ciphertext)
            .bind(email_hash)
            .bind(password_hash)
            // Suppress the generic sqlx error: a duplicate email_hash is the
            // domain-level "already exists" case, matching the pre-insert check.
            .execute(&self.pool)
            .await
            .map_err(|e| {
                if e.as_database_error()
                    .is_some_and(|db| db.is_unique_violation())
                {
                    Error::UserAlreadyExists
                } else {
                    Error::Internal(crate::error::InternalError::new(e))
                }
            })?;
        if result.rows_affected() != 1 {
            return Err(Error::Internal(crate::error::InternalError::new(
                std::io::Error::other("user insert affected no row"),
            )));
        }
        Ok(())
    }

    pub async fn find_by_id(&self, user_id: &uuid::Uuid) -> Result<Option<UserRecord>, Error> {
        let row =
            sqlx::query_as::<_, UserRow>("SELECT id, email_ciphertext, email_hash, password_hash, email_verified_at FROM users WHERE id = ? AND NOT EXISTS (SELECT 1 FROM account_deletions d WHERE d.owner_id = users.id)")
                .bind(user_id.to_string())
                .fetch_optional(&self.pool)
                .await
                .map_err(internal)?;
        row.map(UserRecord::try_from_row).transpose()
    }

    pub async fn find_by_email_hash(&self, email_hash: &[u8]) -> Result<Option<UserRecord>, Error> {
        let row = sqlx::query_as::<_, UserRow>("SELECT id, email_ciphertext, email_hash, password_hash, email_verified_at FROM users WHERE email_hash = ? AND NOT EXISTS (SELECT 1 FROM account_deletions d WHERE d.owner_id = users.id)")
        .bind(email_hash)
        .fetch_optional(&self.pool)
        .await
        .map_err(internal)?;
        row.map(UserRecord::try_from_row).transpose()
    }

    /// Marks the address verified if it is not already; the SQL `COALESCE`
    /// keeps the first confirmation timestamp so replay cannot reset it.
    pub async fn mark_verified(&self, user_id: &uuid::Uuid, at_unix: i64) -> Result<(), Error> {
        sqlx::query(
            "UPDATE users SET email_verified_at = COALESCE(email_verified_at, ?) WHERE id = ?",
        )
        .bind(at_unix)
        .bind(user_id.to_string())
        .execute(&self.pool)
        .await
        .map_err(internal)?;
        Ok(())
    }

    /// Locks the account and revokes all outstanding credentials in one commit.
    pub(super) async fn request_deletion(
        &self,
        owner_id: uuid::Uuid,
        receipt_hash: &[u8; 32],
        delete_custom_bucket_media: bool,
        now: i64,
    ) -> Result<(), Error> {
        let mut tx = self.pool.begin().await.map_err(internal)?;
        let owner = owner_id.to_string();
        let inserted = sqlx::query(
            "INSERT INTO account_deletions (receipt_hash, owner_id, requested_at, delete_custom_bucket_media) \
             SELECT ?, id, ?, ? FROM users WHERE id = ? ON CONFLICT(owner_id) DO NOTHING",
        )
        .bind(receipt_hash.as_slice())
        .bind(now)
        .bind(delete_custom_bucket_media)
        .bind(&owner)
        .execute(&mut *tx)
        .await
        .map_err(internal)?;
        if inserted.rows_affected() == 0 {
            return Err(Error::InvalidToken);
        }
        for revoke in [
            "DELETE FROM sessions WHERE user_id = ?",
            "DELETE FROM pats WHERE user_id = ?",
            "DELETE FROM cli_authorizations WHERE user_id = ?",
            "DELETE FROM email_verification_tokens WHERE user_id = ?",
        ] {
            sqlx::query(revoke)
                .bind(&owner)
                .execute(&mut *tx)
                .await
                .map_err(internal)?;
        }
        tx.commit().await.map_err(internal)
    }

    pub(super) async fn deletion_status(
        &self,
        receipt_hash: &[u8; 32],
        now: i64,
    ) -> Result<Option<DeletionStatus>, Error> {
        let row: Option<(i64, Option<i64>, bool, bool)> = sqlx::query_as(
            "SELECT d.requested_at, d.completed_at, d.external_cleanup_incomplete, EXISTS (\
                SELECT 1 FROM media_jobs j WHERE j.owner_id = d.owner_id AND j.last_error IS NOT NULL \
                AND (j.attempts > 0 OR (json_valid(j.payload) AND COALESCE(json_extract(j.payload, '$.wait_count'), 0) > 0))\
             ) FROM account_deletions d WHERE d.receipt_hash = ? \
             AND (d.completed_at IS NULL OR d.completed_at > ?)",
        )
        .bind(receipt_hash.as_slice())
        .bind(now.saturating_sub(DELETION_RECEIPT_TTL_SECS))
        .fetch_optional(&self.pool)
        .await
        .map_err(internal)?;
        Ok(row.map(
            |(requested_at, completed_at, external_cleanup_incomplete, attention)| DeletionStatus {
                status: if completed_at.is_some() {
                    DeletionStage::Complete
                } else if attention {
                    DeletionStage::NeedsAttention
                } else {
                    DeletionStage::Pending
                },
                requested_at,
                completed_at,
                external_cleanup_incomplete,
            },
        ))
    }

    pub(super) async fn finish_deletions(&self, now: i64) -> Result<(), Error> {
        let mut tx = self.pool.begin().await.map_err(internal)?;
        // Never cascade an outstanding job, including jobs from earlier blog
        // deletes or interrupted uploads that no longer have a live media row.
        sqlx::query(
            "DELETE FROM users WHERE id IN (\
                SELECT owner_id FROM account_deletions WHERE requested_at <= ?\
             ) AND NOT EXISTS (SELECT 1 FROM media WHERE owner_id = users.id) \
               AND NOT EXISTS (SELECT 1 FROM media_jobs WHERE owner_id = users.id)",
        )
        .bind(now.saturating_sub(ACCOUNT_DELETE_DRAIN_SECS))
        .execute(&mut *tx)
        .await
        .map_err(internal)?;
        sqlx::query("UPDATE account_deletions SET completed_at = ? WHERE owner_id IS NULL AND completed_at IS NULL")
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(internal)?;
        sqlx::query("DELETE FROM account_deletions WHERE completed_at <= ?")
            .bind(now.saturating_sub(DELETION_RECEIPT_TTL_SECS))
            .execute(&mut *tx)
            .await
            .map_err(internal)?;
        tx.commit().await.map_err(internal)
    }
}

fn internal(err: sqlx::Error) -> Error {
    Error::Internal(crate::error::InternalError::new(err))
}

#[derive(sqlx::FromRow)]
struct UserRow {
    id: String,
    email_ciphertext: Vec<u8>,
    email_hash: Vec<u8>,
    password_hash: String,
    email_verified_at: Option<i64>,
}

impl UserRecord {
    fn try_from_row(row: UserRow) -> Result<UserRecord, Error> {
        let id = row
            .id
            .parse::<uuid::Uuid>()
            .map_err(|e| Error::Internal(crate::error::InternalError::new(e)))?;
        Ok(UserRecord {
            id,
            email_ciphertext: row.email_ciphertext,
            email_hash: row.email_hash,
            password_hash: row.password_hash,
            email_verified_at: row.email_verified_at,
        })
    }
}

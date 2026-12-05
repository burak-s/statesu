use futures_util::Stream;
use sqlx::{Sqlite, SqlitePool, Transaction};
use uuid::Uuid;

use crate::error::Error;

use super::internal;

/// Exports are allowlisted projections, not dumps of operational rows.
/// Use one read snapshot so related records agree while edits are ongoing.
pub(super) struct Snapshot {
    tx: Transaction<'static, Sqlite>,
    owner: String,
}

#[derive(sqlx::FromRow)]
pub(super) struct ExportPost {
    pub id: String,
    pub blog_slug: String,
    pub slug: String,
    pub title: String,
    pub status: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub published_at: Option<i64>,
    pub scheduled_at: Option<i64>,
    pub deleted_at: Option<i64>,
    pub content_markdown: String,
}

#[derive(Clone, Copy)]
pub(super) enum Records {
    Access,
    Blogs,
    Media,
}

impl Snapshot {
    pub(super) async fn open(pool: &SqlitePool, owner: Uuid) -> Result<Self, Error> {
        let mut tx = pool.begin().await.map_err(internal)?;
        let owner = owner.to_string();
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND NOT EXISTS (
                 SELECT 1 FROM account_deletions WHERE owner_id = ?1
             ))",
        )
        .bind(&owner)
        .fetch_one(&mut *tx)
        .await
        .map_err(internal)?;
        if !active {
            return Err(Error::InvalidToken);
        }
        Ok(Self { tx, owner })
    }

    pub(super) fn posts(
        &mut self,
        include_deleted: bool,
    ) -> impl Stream<Item = Result<ExportPost, sqlx::Error>> + '_ {
        // Order by indexed IDs instead of sorting the Markdown bodies in SQLite.
        sqlx::query_as(
            "SELECT p.id, b.slug AS blog_slug, p.slug, p.title, p.status, p.created_at,
                    p.updated_at, p.published_at, p.scheduled_at, p.deleted_at, p.content_markdown
             FROM blogs b JOIN posts p ON p.blog_id = b.id
             WHERE b.owner_id = ? AND (? OR p.deleted_at IS NULL)
             ORDER BY b.id, p.slug",
        )
        .bind(&self.owner)
        .bind(include_deleted)
        .fetch(&mut *self.tx)
    }

    pub(super) fn records(
        &mut self,
        records: Records,
    ) -> impl Stream<Item = Result<String, sqlx::Error>> + '_ {
        sqlx::query_scalar(match records {
            Records::Access => ACCESS_RECORDS,
            Records::Blogs => BLOG_RECORDS,
            Records::Media => MEDIA_RECORDS,
        })
        .bind(&self.owner)
        .fetch(&mut *self.tx)
    }
}

const ACCESS_RECORDS: &str = "
    SELECT rec FROM (
        SELECT 1 AS ord, created_at AS ts,
               json_object('kind', 'session', 'created_at', created_at,
                           'last_seen_at', last_seen_at, 'expires_at', expires_at) AS rec
        FROM sessions WHERE user_id = ?1
        UNION ALL
        SELECT 2 AS ord, created_at AS ts,
               json_object('kind', 'api_token', 'id', id, 'name', name, 'scopes', scopes,
                           'created_at', created_at, 'expires_at', expires_at, 'last_used_at', last_used_at) AS rec
        FROM pats WHERE user_id = ?1
        UNION ALL
        SELECT 3 AS ord, created_at AS ts,
               json_object('kind', 'email_verification', 'created_at', created_at,
                           'expires_at', expires_at, 'consumed_at', consumed_at) AS rec
        FROM email_verification_tokens WHERE user_id = ?1
        UNION ALL
        SELECT 4 AS ord, expires_at AS ts,
               json_object('kind', 'cli_authorization', 'expires_at', expires_at) AS rec
        FROM cli_authorizations WHERE user_id = ?1
    ) ORDER BY ord, ts, rec";

const BLOG_RECORDS: &str = "
    SELECT json_object(
        'id', b.id, 'name', b.name, 'slug', b.slug, 'domain', b.domain,
        'created_at', b.created_at, 'updated_at', b.updated_at,
        'origins', json((SELECT json_group_array(origin ORDER BY origin) FROM blog_origins WHERE blog_id = b.id)),
        'embed_appearance', CASE WHEN json_valid(b.embed_appearance) THEN json(b.embed_appearance) END,
        'page_settings', CASE WHEN json_valid(b.page_settings) THEN json(b.page_settings) END,
        'appearance_variants', json((SELECT json_group_array(json_object(
            'id', v.id, 'name', v.name, 'appearance', CASE WHEN json_valid(v.appearance) THEN json(v.appearance) END,
            'created_at', v.created_at
        ) ORDER BY v.id) FROM blog_appearance_variants v WHERE v.blog_id = b.id)),
        'preferred_storage_connection_id', (SELECT connection_id FROM blog_media_storage WHERE blog_id = b.id),
        'storage_connections', json((SELECT json_group_array(json_object(
            'id', c.id, 'name', c.name, 'account_id', c.account_id, 'bucket', c.bucket, 'prefix', c.prefix,
            'public_base_url', c.public_base_url, 'verified_at', c.verified_at,
            'created_at', c.created_at, 'updated_at', c.updated_at
        ) ORDER BY c.id) FROM storage_connections c WHERE c.blog_id = b.id AND c.owner_id = ?1))
    ) FROM blogs b WHERE b.owner_id = ?1 ORDER BY b.id";

const MEDIA_RECORDS: &str = "
    SELECT json_object(
        'id', m.id, 'blog_id', m.blog_id, 'storage', CASE WHEN m.connection_id IS NULL THEN 'statesu' ELSE 'custom' END,
        'connection_id', m.connection_id, 'public_base_url', m.public_base_url,
        'mime', m.mime, 'status', m.status, 'width', m.width, 'height', m.height, 'stored_bytes', m.stored_bytes,
        'created_at', m.created_at, 'updated_at', m.updated_at,
        'variants', json((SELECT json_group_array(json_object(
            'label', v.label, 'object_key', v.object_key, 'mime', v.mime,
            'width', v.width, 'height', v.height, 'bytes', v.bytes
        ) ORDER BY v.label) FROM media_variants v WHERE v.media_id = m.id))
    ) FROM media m JOIN blogs b ON b.id = m.blog_id WHERE m.owner_id = ?1 AND b.owner_id = ?1 ORDER BY m.id";

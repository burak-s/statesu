use sqlx::sqlite::SqlitePool;

use crate::error::{Error, InternalError};
use crate::post::{PostRow, RawPostRow, STATUS_PUBLISHED};

/// SQL-only access to the `posts` table. Orderings always include an `id`
/// tiebreak, so results stay deterministic for second-granularity timestamps.
#[derive(Clone)]
pub struct PostRepository {
    pool: SqlitePool,
}

/// Everything a new post row needs; keeps SQL call sites readable.
pub struct NewPost<'a> {
    pub id: &'a uuid::Uuid,
    pub blog_id: &'a uuid::Uuid,
    pub author_id: &'a uuid::Uuid,
    pub slug: &'a str,
    pub title: &'a str,
    pub content_markdown: &'a str,
    pub status: &'a str,
    pub scheduled_at: Option<i64>,
    pub now: i64,
}

impl PostRepository {
    pub fn new(pool: SqlitePool) -> PostRepository {
        PostRepository { pool }
    }

    /// Inserts a post when the owner's post-count and byte quotas both allow
    /// it. The guard selects the owner's usage inside the same write
    /// statement, so the check and the write commit atomically;
    /// unique-violation handling is shared with the plain insert error path.
    pub async fn insert_with_quota(
        &self,
        post: &NewPost<'_>,
        owner_id: &uuid::Uuid,
        max_posts: i64,
        max_bytes: i64,
    ) -> Result<(), Error> {
        let published_at = (post.status == STATUS_PUBLISHED).then_some(post.now);
        let result = sqlx::query(
            "INSERT INTO posts (id, blog_id, author_id, slug, title, content_markdown, \
             status, created_at, updated_at, published_at, scheduled_at) \
             SELECT ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ? \
             WHERE (SELECT COUNT(*) FROM posts p JOIN blogs b ON p.blog_id = b.id \
                    WHERE b.owner_id = ?) < ? \
             AND (SELECT COALESCE(SUM(LENGTH(CAST(p.content_markdown AS BLOB))), 0) \
                  FROM posts p JOIN blogs b ON p.blog_id = b.id \
                  WHERE b.owner_id = ?) + LENGTH(CAST(? AS BLOB)) <= ?",
        )
        .bind(post.id.to_string())
        .bind(post.blog_id.to_string())
        .bind(post.author_id.to_string())
        .bind(post.slug)
        .bind(post.title)
        .bind(post.content_markdown)
        .bind(post.status)
        .bind(post.now)
        .bind(post.now)
        .bind(published_at)
        .bind(post.scheduled_at)
        .bind(owner_id.to_string())
        .bind(max_posts)
        .bind(owner_id.to_string())
        .bind(post.content_markdown)
        .bind(max_bytes)
        .execute(&self.pool)
        .await
        .map_err(|err| insert_error(err, "post insert"))?;
        if result.rows_affected() != 1 {
            return Err(Error::Forbidden);
        }
        Ok(())
    }

    /// One management page for one blog, newest first.
    pub async fn page_for_blog(
        &self,
        blog_id: &uuid::Uuid,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PostRow>, Error> {
        let rows = sqlx::query_as::<_, RawPostRow>(
            "SELECT id, blog_id, author_id, slug, title, content_markdown, status, \
             created_at, updated_at, published_at, scheduled_at, deleted_at \
             FROM posts WHERE blog_id = ? AND deleted_at IS NULL \
             ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?",
        )
        .bind(blog_id.to_string())
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(|_| failed("post page query"))?;
        rows.into_iter().map(RawPostRow::into_post_row).collect()
    }

    pub async fn count_for_blog(&self, blog_id: &uuid::Uuid) -> Result<i64, Error> {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM posts WHERE blog_id = ? AND deleted_at IS NULL",
        )
        .bind(blog_id.to_string())
        .fetch_one(&self.pool)
        .await
        .map_err(|_| failed("post count"))
    }

    pub async fn find(
        &self,
        blog_id: &uuid::Uuid,
        post_id: &uuid::Uuid,
    ) -> Result<Option<PostRow>, Error> {
        Self::find_on(&self.pool, blog_id, post_id).await
    }

    async fn find_on<'e>(
        executor: impl sqlx::SqliteExecutor<'e>,
        blog_id: &uuid::Uuid,
        post_id: &uuid::Uuid,
    ) -> Result<Option<PostRow>, Error> {
        sqlx::query_as::<_, RawPostRow>(
            "SELECT id, blog_id, author_id, slug, title, content_markdown, status, \
             created_at, updated_at, published_at, scheduled_at, deleted_at \
             FROM posts WHERE blog_id = ? AND id = ? AND deleted_at IS NULL",
        )
        .bind(blog_id.to_string())
        .bind(post_id.to_string())
        .fetch_optional(executor)
        .await
        .map_err(|_| failed("post find"))?
        .map(RawPostRow::into_post_row)
        .transpose()
    }

    pub async fn find_by_slug(
        &self,
        blog_id: &uuid::Uuid,
        slug: &str,
    ) -> Result<Option<PostRow>, Error> {
        sqlx::query_as::<_, RawPostRow>(
            "SELECT id, blog_id, author_id, slug, title, content_markdown, status, \
             created_at, updated_at, published_at, scheduled_at, deleted_at \
             FROM posts WHERE blog_id = ? AND slug = ? AND deleted_at IS NULL",
        )
        .bind(blog_id.to_string())
        .bind(slug)
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| failed("post find by slug"))?
        .map(RawPostRow::into_post_row)
        .transpose()
    }

    /// Lock before reading the row so a concurrent publisher cannot change
    /// its status between applying the patch and committing it. The quota
    /// guard still allows edits that do not grow the stored bytes.
    pub async fn update_with_quota(
        &self,
        blog_id: &uuid::Uuid,
        post_id: &uuid::Uuid,
        owner_id: &uuid::Uuid,
        max_bytes: i64,
        apply: impl FnOnce(&mut PostRow) -> Result<(), Error>,
    ) -> Result<PostRow, Error> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|_| failed("post update begin"))?;
        let mut post = Self::find_on(&mut *tx, blog_id, post_id)
            .await?
            .ok_or(Error::PostNotFound)?;
        apply(&mut post)?;
        let result = sqlx::query(
            "UPDATE posts SET slug = ?, title = ?, content_markdown = ?, status = ?, \
             updated_at = ?, published_at = ?, scheduled_at = ? \
             WHERE id = ? AND blog_id = ? AND deleted_at IS NULL \
             AND (LENGTH(CAST(? AS BLOB)) <= LENGTH(CAST(content_markdown AS BLOB)) \
                  OR (SELECT COALESCE(SUM(LENGTH(CAST(p.content_markdown AS BLOB))), 0) \
                      FROM posts p JOIN blogs b ON p.blog_id = b.id \
                      WHERE b.owner_id = ?) \
                     - LENGTH(CAST(content_markdown AS BLOB)) + LENGTH(CAST(? AS BLOB)) <= ?)",
        )
        .bind(post.slug.as_str())
        .bind(post.title.as_str())
        .bind(post.content_markdown.as_str())
        .bind(post.status.as_str())
        .bind(post.updated_at)
        .bind(post.published_at)
        .bind(post.scheduled_at)
        .bind(post.id.to_string())
        .bind(post.blog_id.to_string())
        .bind(post.content_markdown.as_str())
        .bind(owner_id.to_string())
        .bind(post.content_markdown.as_str())
        .bind(max_bytes)
        .execute(&mut *tx)
        .await
        .map_err(|err| insert_error(err, "post update"))?;
        if result.rows_affected() != 1 {
            return Err(Error::Forbidden);
        }
        tx.commit()
            .await
            .map_err(|_| failed("post update commit"))?;
        Ok(post)
    }

    /// Idempotent even when several publisher ticks overlap: the first
    /// update clears the schedule. Locked accounts are not published.
    pub async fn publish_due(&self, now: i64) -> Result<u64, Error> {
        let result = sqlx::query(
            "UPDATE posts SET status = 'published', published_at = ?1, updated_at = ?1, \
             scheduled_at = NULL \
             WHERE status = 'draft' AND deleted_at IS NULL AND scheduled_at <= ?1 \
             AND NOT EXISTS (SELECT 1 FROM blogs b JOIN account_deletions d ON d.owner_id = b.owner_id \
                             WHERE b.id = posts.blog_id)",
        )
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(|_| failed("scheduled post publication"))?;
        Ok(result.rows_affected())
    }

    /// Soft delete: the slug stays reserved but every read excludes the row.
    pub async fn soft_delete(
        &self,
        blog_id: &uuid::Uuid,
        post_id: &uuid::Uuid,
        deleted_at: i64,
    ) -> Result<bool, Error> {
        let result = sqlx::query(
            "UPDATE posts SET deleted_at = ?, updated_at = ?, scheduled_at = NULL \
             WHERE blog_id = ? AND id = ? AND deleted_at IS NULL",
        )
        .bind(deleted_at)
        .bind(deleted_at)
        .bind(blog_id.to_string())
        .bind(post_id.to_string())
        .execute(&self.pool)
        .await
        .map_err(|_| failed("post delete"))?;
        Ok(result.rows_affected() == 1)
    }

    /// Public page: drafts and deleted posts never appear.
    pub async fn page_published(
        &self,
        blog_id: &uuid::Uuid,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PostRow>, Error> {
        let rows = sqlx::query_as::<_, RawPostRow>(
            "SELECT id, blog_id, author_id, slug, title, content_markdown, status, \
             created_at, updated_at, published_at, scheduled_at, deleted_at \
             FROM posts WHERE blog_id = ? AND deleted_at IS NULL AND status = ? \
             ORDER BY published_at DESC, id DESC LIMIT ? OFFSET ?",
        )
        .bind(blog_id.to_string())
        .bind(STATUS_PUBLISHED)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(|_| failed("public post page query"))?;
        rows.into_iter().map(RawPostRow::into_post_row).collect()
    }

    pub async fn count_published(&self, blog_id: &uuid::Uuid) -> Result<i64, Error> {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM posts \
             WHERE blog_id = ? AND deleted_at IS NULL AND status = ?",
        )
        .bind(blog_id.to_string())
        .bind(STATUS_PUBLISHED)
        .fetch_one(&self.pool)
        .await
        .map_err(|_| failed("public post count"))
    }

    /// Lean sitemap projection: fetches only `(slug, published_at, updated_at)`
    /// for published posts without loading Markdown bodies.
    pub async fn list_published_sitemap(
        &self,
        blog_id: &uuid::Uuid,
        limit: i64,
    ) -> Result<Vec<(String, i64, i64)>, Error> {
        sqlx::query_as::<_, (String, i64, i64)>(
            "SELECT slug, COALESCE(published_at, 0), updated_at FROM posts \
             WHERE blog_id = ? AND deleted_at IS NULL AND status = ? \
             ORDER BY published_at DESC, id DESC LIMIT ?",
        )
        .bind(blog_id.to_string())
        .bind(STATUS_PUBLISHED)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|_| failed("public sitemap query"))
    }
}

/// Unique violations map to a stable slug conflict; anything else stays
/// internal.
fn insert_error(err: sqlx::Error, context: &'static str) -> Error {
    // SQLite reports the (blog_id, slug) unique index as a column list, so the
    // check runs on the message text instead of a constraint name.
    if err
        .as_database_error()
        .is_some_and(|database| database.message().contains("posts.slug"))
    {
        return Error::SlugTaken;
    }
    Error::Internal(InternalError::new(std::io::Error::other(format!(
        "{context}: {err}"
    ))))
}

fn failed(message: &'static str) -> Error {
    Error::Internal(InternalError::new(std::io::Error::other(message)))
}

-- Scheduled posts remain drafts until the publisher claims them.
ALTER TABLE posts ADD COLUMN scheduled_at INTEGER
    CHECK (scheduled_at IS NULL OR (status = 'draft' AND published_at IS NULL AND deleted_at IS NULL));

CREATE INDEX idx_posts_scheduled
    ON posts (scheduled_at)
    WHERE status = 'draft' AND deleted_at IS NULL AND scheduled_at IS NOT NULL;

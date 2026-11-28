-- Per-deletion choice for user-owned custom R2 buckets and outcome flag when
-- external custom-bucket cleanup could not finish.
ALTER TABLE account_deletions ADD COLUMN delete_custom_bucket_media INTEGER NOT NULL DEFAULT 1;
ALTER TABLE account_deletions ADD COLUMN external_cleanup_incomplete INTEGER NOT NULL DEFAULT 0;

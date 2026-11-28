-- The owner reference keeps storage cleanup reachable while the account is
-- locked. On completion only the hashed receipt and timestamps remain.
CREATE TABLE account_deletions (
    receipt_hash BLOB NOT NULL PRIMARY KEY,
    owner_id     TEXT UNIQUE REFERENCES users(id) ON DELETE SET NULL,
    requested_at INTEGER NOT NULL,
    completed_at INTEGER
);

CREATE INDEX idx_account_deletions_completed ON account_deletions (completed_at);
CREATE INDEX idx_media_jobs_owner_media ON media_jobs (owner_id, media_id);

-- Older unresolved single-media jobs recorded the media ID only in payload.
-- Associate them with their rows so account deletion does not enqueue duplicates.
UPDATE media_jobs
SET media_id = CASE WHEN json_valid(payload) THEN json_extract(payload, '$.media_id') END
WHERE kind = 'cleanup' AND media_id IS NULL;

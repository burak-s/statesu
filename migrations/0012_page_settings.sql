-- Structured SSR page settings: one nullable, schema-versioned JSON document
-- per blog (see src/blog/pages.rs). NULL disables the SSR pages endpoint (404)
-- so blogs never expose unintended canonical URLs before the owner opts in.
ALTER TABLE blogs ADD COLUMN page_settings TEXT;

-- Keep the recent cursor and queue. Re-scan from page one to recover gaps
-- left by the former stop-on-known-page rule, including for existing opt-ins.
ALTER TABLE history_sources
    DROP CONSTRAINT history_sources_page_check,
    ALTER COLUMN page TYPE integer,
    ADD CHECK (page >= 1),
    ADD COLUMN archive_page integer DEFAULT 1 CHECK (archive_page >= 1),
    ADD COLUMN archive_head uuid,
    ADD COLUMN archive_at timestamptz DEFAULT now(),
    ADD CHECK ((archive_page IS NULL) = (archive_at IS NULL));

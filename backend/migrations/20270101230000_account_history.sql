-- Account match history is an independent index, including for existing opt-ins.
ALTER TABLE history_sources
    ADD COLUMN bulk_offset integer NOT NULL DEFAULT 0 CHECK (bulk_offset >= 0),
    ADD COLUMN bulk_head uuid,
    ADD COLUMN bulk_complete boolean NOT NULL DEFAULT false,
    ADD COLUMN bulk_at timestamptz NOT NULL DEFAULT now(),
    ADD COLUMN bulk_problem text,
    ADD CHECK ((bulk_offset = 0) = (bulk_head IS NULL));

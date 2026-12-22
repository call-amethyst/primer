-- Preserve the existing rows and their indexes without guessing match IDs.
ALTER TABLE notes RENAME TO legacy_notes;
CREATE TABLE match_notes (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id uuid NOT NULL REFERENCES users(id),
    match_id uuid NOT NULL REFERENCES matches(id),
    content text NOT NULL CHECK (length(content) <= 5000 AND content ~ '[^[:space:]]'),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ON match_notes (match_id, user_id, created_at, id);
CREATE TABLE comments (LIKE match_notes INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
    PRIMARY KEY (id), FOREIGN KEY (user_id) REFERENCES users(id),
    FOREIGN KEY (match_id) REFERENCES matches(id));
CREATE INDEX ON comments (match_id, created_at, id);

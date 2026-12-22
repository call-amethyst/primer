CREATE TABLE notes (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    game TEXT NOT NULL CHECK (char_length(game) BETWEEN 1 AND 100 AND btrim(game) <> ''),
    content TEXT NOT NULL CHECK (char_length(content) BETWEEN 1 AND 5000 AND btrim(content) <> ''),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX notes_user_id_id_idx ON notes (user_id, id);

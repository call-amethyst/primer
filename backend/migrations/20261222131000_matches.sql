CREATE TABLE matches (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    map game_map NOT NULL,
    kind text NOT NULL CHECK (kind IN ('scrim','normal','playoff','other')),
    custom_type text,
    CHECK ((kind = 'other') = (custom_type IS NOT NULL)),
    CHECK (custom_type ~ '[^[:space:]]' AND length(custom_type) <= 100),
    opponent text NOT NULL CHECK (opponent ~ '[^[:space:]]' AND length(opponent) <= 100),
    played_at timestamptz NOT NULL,
    riot_match_id text UNIQUE CHECK (riot_match_id ~ '[^[:space:]]'),
    archived boolean NOT NULL DEFAULT false
);

CREATE TABLE match_participants (
    match_id uuid NOT NULL REFERENCES matches(id),
    user_id uuid NOT NULL REFERENCES users(id),
    PRIMARY KEY (match_id, user_id)
);

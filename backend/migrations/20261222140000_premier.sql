-- Existing manual matches and their discussions remain untouched.
ALTER TABLE matches
    ADD COLUMN premier_team_id uuid,
    ADD COLUMN rounds_for integer,
    ADD COLUMN rounds_against integer,
    ADD COLUMN duration_ms bigint,
    ADD CONSTRAINT complete_premier_result CHECK (
      (premier_team_id IS NULL AND rounds_for IS NULL AND rounds_against IS NULL AND duration_ms IS NULL)
      OR (premier_team_id IS NOT NULL AND riot_match_id IS NOT NULL AND kind IN ('normal','playoff')
          AND rounds_for IS NOT NULL AND rounds_for >= 0
          AND rounds_against IS NOT NULL AND rounds_against >= 0
          AND rounds_for + rounds_against > 0 AND duration_ms IS NOT NULL AND duration_ms > 0)
    );

-- Optional, operator-verified opt-in. Never infer ownership from a typed Riot ID.
CREATE TABLE premier_links (
    user_id uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    puuid uuid NOT NULL UNIQUE
);

CREATE TABLE premier_scores (
    match_id uuid NOT NULL REFERENCES matches(id) ON DELETE CASCADE,
    slot smallint NOT NULL CHECK (slot BETWEEN 1 AND 10),
    ours boolean NOT NULL,
    user_id uuid REFERENCES users(id) ON DELETE SET NULL,
    agent text NOT NULL CHECK (btrim(agent) <> ''),
    kills integer NOT NULL CHECK (kills >= 0),
    deaths integer NOT NULL CHECK (deaths >= 0),
    assists integer NOT NULL CHECK (assists >= 0),
    score integer NOT NULL CHECK (score >= 0),
    damage integer NOT NULL CHECK (damage >= 0),
    PRIMARY KEY (match_id, slot),
    UNIQUE (match_id, user_id),
    CHECK (ours OR user_id IS NULL)
);

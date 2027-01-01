-- A Premier link alone never opts a player into competitive history.
CREATE TABLE history_sources (
    user_id uuid PRIMARY KEY REFERENCES premier_links(user_id) ON DELETE CASCADE,
    page smallint NOT NULL DEFAULT 1 CHECK (page BETWEEN 1 AND 10),
    next_poll timestamptz NOT NULL DEFAULT now(),
    last_poll timestamptz,
    problem text
);
CREATE TABLE history_queue (
    riot_id uuid NOT NULL,
    user_id uuid NOT NULL REFERENCES history_sources(user_id) ON DELETE CASCADE,
    PRIMARY KEY (riot_id,user_id)
);
CREATE TABLE history_retries (
    riot_id uuid PRIMARY KEY,
    retry_at timestamptz NOT NULL,
    problem text NOT NULL
);
CREATE TABLE observed_games (
    riot_id uuid PRIMARY KEY,
    match_id uuid UNIQUE REFERENCES matches(id) ON DELETE CASCADE,
    map game_map NOT NULL,
    played_at timestamptz NOT NULL,
    red_ours boolean,
    CHECK ((match_id IS NULL) = (red_ours IS NULL))
);
CREATE TABLE observed_picks (
    game_id uuid NOT NULL REFERENCES observed_games(riot_id) ON DELETE CASCADE,
    red boolean NOT NULL,
    agent text NOT NULL CHECK (agent <> ''),
    user_id uuid REFERENCES history_sources(user_id) ON DELETE SET NULL,
    PRIMARY KEY(game_id,red,agent),
    UNIQUE(game_id,user_id)
);
CREATE INDEX observed_players ON observed_picks(user_id,agent) WHERE user_id IS NOT NULL;
CREATE TABLE game_rounds (
    game_id uuid NOT NULL REFERENCES observed_games(riot_id) ON DELETE CASCADE,
    number smallint NOT NULL CHECK (number > 0),
    red_won boolean NOT NULL,
    outcome text NOT NULL,
    site text,
    events jsonb NOT NULL CHECK (jsonb_typeof(events) = 'array'),
    PRIMARY KEY(game_id, number)
);
-- Round targets must belong to the same team match. Competitive games have no match_id.
ALTER TABLE comments ADD COLUMN round_number smallint, ADD COLUMN observed_id uuid;
ALTER TABLE observed_games ADD UNIQUE (match_id,riot_id);
ALTER TABLE comments ADD CHECK ((round_number IS NULL) = (observed_id IS NULL)),
    ADD FOREIGN KEY(match_id,observed_id) REFERENCES observed_games(match_id,riot_id),
    ADD FOREIGN KEY(observed_id,round_number) REFERENCES game_rounds(game_id,number);

CREATE VIEW history_jobs AS
SELECT m.riot_match_id::uuid AS riot_id, m.id AS match_id, m.premier_team_id AS team, m.played_at AS priority
FROM matches m WHERE m.premier_team_id IS NOT NULL AND NOT m.archived
UNION ALL
SELECT DISTINCT q.riot_id,NULL::uuid,NULL::uuid,NULL::timestamptz
FROM history_queue q JOIN users u ON u.id=q.user_id AND u.enabled;

CREATE VIEW history_evidence AS
WITH results AS (
    SELECT game_id, count(*) FILTER(WHERE red_won) AS red_rounds, count(*) AS total
    FROM game_rounds GROUP BY game_id
)
SELECT g.riot_id, g.map, g.played_at, p.agent, p.red, p.user_id,
       CASE WHEN p.red THEN r.red_rounds ELSE r.total-r.red_rounds END AS won, r.total
FROM observed_games g JOIN results r ON r.game_id=g.riot_id
JOIN observed_picks p ON p.game_id=g.riot_id
WHERE g.match_id IS NULL AND EXISTS (
 SELECT FROM observed_picks other JOIN users u ON u.id=other.user_id AND u.enabled WHERE other.game_id=g.riot_id
);

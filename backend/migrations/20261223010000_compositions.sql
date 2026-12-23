CREATE TABLE global_rankings (
    user_id uuid REFERENCES users ON DELETE CASCADE,
    agent agent NOT NULL,
    rank agent_rank NOT NULL,
    PRIMARY KEY (user_id, agent)
);

-- A review is an observation of our agent in a real match, independent of KDA.
CREATE TABLE ability_baselines (
    agent agent NOT NULL,
    skill text NOT NULL,
    value smallint NOT NULL CHECK (value BETWEEN 0 AND 100),
    PRIMARY KEY (agent, skill)
);
CREATE TABLE ability_reviews (
    match_id uuid REFERENCES matches ON DELETE CASCADE,
    agent agent NOT NULL,
    skill text NOT NULL,
    value smallint NOT NULL CHECK (value BETWEEN 0 AND 100),
    reviewer uuid NOT NULL REFERENCES users,
    PRIMARY KEY (match_id, agent, skill),
    FOREIGN KEY (agent, skill) REFERENCES ability_baselines
);
CREATE TABLE comp_strategies (
    map game_map NOT NULL,
    name text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 60),
    settings jsonb NOT NULL,
    PRIMARY KEY (map, name)
);
CREATE TABLE saved_comps (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    map game_map NOT NULL,
    name text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 60),
    match_id uuid REFERENCES matches ON DELETE CASCADE,
    window_id uuid REFERENCES premier_windows ON DELETE CASCADE,
    CHECK (num_nonnulls(match_id, window_id) <= 1),
    created_at timestamptz NOT NULL DEFAULT now(),
    author uuid NOT NULL REFERENCES users
);
CREATE TABLE comp_picks (
    comp_id uuid REFERENCES saved_comps ON DELETE CASCADE,
    user_id uuid REFERENCES users ON DELETE CASCADE,
    agent agent NOT NULL,
    PRIMARY KEY (comp_id, user_id),
    UNIQUE (comp_id, agent)
);

-- Team starting values. Additional skill columns are editable estimates.
INSERT INTO ability_baselines (agent, skill, value)
SELECT a, skill, CASE WHEN a::text = ANY(agents) THEN 100 ELSE 0 END
FROM unnest(enum_range(NULL::agent)) AS a
CROSS JOIN (VALUES
    ('info', ARRAY['RAZE', 'YORU', 'FADE', 'GEKKO', 'KAYO', 'SKYE', 'SOVA', 'TEJO', 'CHAMBER', 'CYPHER', 'DEADLOCK', 'KILLJOY', 'VETO', 'VYSE']),
    ('control', ARRAY['ISO', 'NEON', 'PHOENIX', 'YORU', 'CHAMBER', 'CYPHER', 'DEADLOCK', 'KILLJOY', 'SAGE', 'VETO', 'VYSE', 'ASTRA', 'BRIMSTONE', 'CLOVE', 'HARBOR', 'MIKS', 'OMEN', 'VIPER']),
    ('stall', ARRAY['SAGE', 'DEADLOCK', 'VYSE', 'KILLJOY', 'VIPER', 'BRIMSTONE', 'ASTRA', 'CYPHER']),
    ('damage', ARRAY['JETT', 'NEON', 'PHOENIX', 'RAZE', 'BREACH', 'GEKKO', 'KAYO', 'SOVA', 'TEJO', 'CHAMBER', 'KILLJOY', 'VYSE', 'BRIMSTONE', 'VIPER']),
    ('entry', ARRAY['HUSH', 'JETT', 'NEON', 'WAYLAY', 'YORU', 'OMEN']),
    ('flash', ARRAY['HUSH', 'PHOENIX', 'REYNA', 'YORU', 'BREACH', 'GEKKO', 'KAYO', 'SKYE', 'VYSE', 'HARBOR', 'OMEN']),
    ('debuff', ARRAY['HUSH', 'ISO', 'NEON', 'WAYLAY', 'BREACH', 'FADE', 'GEKKO', 'KAYO', 'SKYE', 'TEJO', 'CHAMBER', 'DEADLOCK', 'KILLJOY', 'SAGE', 'VETO', 'VYSE', 'ASTRA', 'CLOVE', 'HARBOR', 'MIKS', 'VIPER']),
    ('buff', ARRAY['ISO', 'PHOENIX', 'REYNA', 'SKYE', 'SAGE', 'VETO', 'BRIMSTONE', 'CLOVE', 'MIKS']),
    ('pull', ARRAY['HUSH', 'FADE', 'ASTRA']),
    ('smoke', ARRAY['ASTRA', 'BRIMSTONE', 'CLOVE', 'HARBOR', 'OMEN', 'VIPER', 'MIKS']),
    ('flank', ARRAY['KILLJOY', 'CYPHER', 'CHAMBER', 'VETO']),
    ('molly', ARRAY['VIPER', 'BRIMSTONE', 'KILLJOY', 'KAYO', 'GEKKO', 'PHOENIX']),
    ('reveal', ARRAY['SOVA', 'FADE', 'CYPHER']),
    ('heal', ARRAY['SAGE', 'SKYE', 'MIKS']),
    ('stun', ARRAY['BREACH', 'NEON', 'ASTRA', 'TEJO', 'MIKS']),
    ('suppression', ARRAY['KAYO'])
) AS seed(skill, agents);

CREATE VIEW team_agent_history AS
SELECT m.id AS match_id, m.map, m.played_at, s.user_id, a AS agent
FROM matches m JOIN premier_scores s ON s.match_id=m.id
JOIN unnest(enum_range(NULL::agent)) AS a
  ON a::text=regexp_replace(upper(s.agent),'[^A-Z0-9]','','g')
WHERE s.ours AND NOT m.archived AND m.played_at <= now();

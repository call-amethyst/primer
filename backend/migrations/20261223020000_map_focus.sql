ALTER TABLE matches ALTER COLUMN opponent DROP NOT NULL;
ALTER TABLE matches ADD CONSTRAINT imported_opponent
    CHECK (premier_team_id IS NULL OR opponent IS NOT NULL);

-- No team scores have been supplied for these columns yet.
INSERT INTO ability_baselines(agent,skill,value)
SELECT a, skill, 0
FROM unnest(enum_range(NULL::agent)) AS a
CROSS JOIN (VALUES ('lineup'), ('deafen')) AS capabilities(skill);

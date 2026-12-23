-- A Premier queue window may produce zero or more completed matches.
CREATE TABLE premier_windows (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    team_id uuid NOT NULL,
    event_id uuid NOT NULL,
    starts_at timestamptz NOT NULL,
    ends_at timestamptz NOT NULL CHECK (ends_at > starts_at),
    kind text NOT NULL CHECK (kind IN ('practice', 'normal', 'playoff')),
    map game_map,
    active boolean NOT NULL DEFAULT true,
    UNIQUE (team_id, event_id, starts_at)
);
CREATE INDEX premier_windows_upcoming ON premier_windows(starts_at) WHERE active;

CREATE TABLE attendance (
    match_id uuid REFERENCES matches(id) ON DELETE CASCADE,
    window_id uuid REFERENCES premier_windows(id) ON DELETE CASCADE,
    CHECK (num_nonnulls(match_id, window_id) = 1),
    event_id uuid GENERATED ALWAYS AS (coalesce(match_id, window_id)) STORED,
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    status text NOT NULL CHECK (status IN ('available', 'unknown', 'unavailable')),
    PRIMARY KEY (event_id, user_id)
);

CREATE VIEW upcoming_events AS
    SELECT id, played_at AS starts_at, NULL::timestamptz AS ends_at,
           kind, custom_type, map, opponent, false AS premier
    FROM matches
    WHERE NOT archived AND premier_team_id IS NULL AND played_at > now()
    UNION ALL
    SELECT id, starts_at, ends_at, kind, NULL, map, NULL, true
    FROM premier_windows
    WHERE active AND starts_at > now();

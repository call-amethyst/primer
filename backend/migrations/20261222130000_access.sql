CREATE FUNCTION distinct_role_count(text[]) RETURNS integer
LANGUAGE sql IMMUTABLE STRICT AS $$
    SELECT count(DISTINCT role_name)::integer FROM unnest($1) AS r(role_name)
$$;

CREATE DOMAIN team_roles AS text[] CHECK (
    cardinality(VALUE) BETWEEN 1 AND 7 AND array_ndims(VALUE) = 1
    AND cardinality(VALUE) = distinct_role_count(VALUE)
    AND array_position(VALUE, NULL) IS NULL
    AND VALUE <@ ARRAY['admin','manager','coach','captain','player','substitute','analyst']
);

-- Existing registrations predate invitations. Require explicit approval.
ALTER TABLE users ADD COLUMN enabled boolean NOT NULL DEFAULT false,
    ADD COLUMN roles team_roles NOT NULL DEFAULT ARRAY['player']::text[];
UPDATE sessions SET revoked_at = now() WHERE revoked_at IS NULL;

CREATE TABLE invitations (
    token_hash bytea PRIMARY KEY CHECK (octet_length(token_hash) = 32),
    roles team_roles NOT NULL,
    issued_by uuid REFERENCES users(id),
    expires_at timestamptz NOT NULL DEFAULT now() + interval '48 hours'
);

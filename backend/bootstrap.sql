-- Run with psql -v ON_ERROR_STOP=1 -f bootstrap.sql on the application database.
-- Deliver the returned one-time token privately to the initial administrator.
BEGIN;
SELECT pg_advisory_xact_lock(81823001);
WITH secret AS MATERIALIZED (
  SELECT uuid_send(gen_random_uuid()) || uuid_send(gen_random_uuid()) AS bytes
), issued AS (
  INSERT INTO invitations (token_hash, roles)
  SELECT sha256(bytes), ARRAY['admin']::text[] FROM secret
  WHERE NOT EXISTS (SELECT FROM users WHERE enabled AND 'admin'=ANY(roles::text[]))
    AND NOT EXISTS (SELECT FROM invitations WHERE issued_by IS NULL AND expires_at>now())
  RETURNING token_hash
)
SELECT translate(rtrim(encode(bytes,'base64'),'='),'+/','-_') AS invitation
FROM secret JOIN issued ON token_hash=sha256(bytes);
COMMIT;

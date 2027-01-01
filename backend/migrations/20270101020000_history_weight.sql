-- One half-life every 180 days. Use elapsed seconds, independent of DST.
CREATE FUNCTION history_weight(played_at timestamptz) RETURNS double precision
LANGUAGE sql STABLE STRICT PARALLEL SAFE AS $$
    SELECT power(0.5::float8, greatest(0, extract(epoch FROM now() - played_at))::float8 / (180 * 86400))
$$;

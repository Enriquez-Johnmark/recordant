-- What every table holds: how many rows, and a sum over all that is in them,
-- so a changed value shows as well as a lost row (Q5, D-174).
SELECT format('SELECT %L, count(*), sum(hashtextextended(t::text, 0)::numeric) FROM %I t;', relname, relname)
FROM pg_class WHERE relkind = 'r' AND relnamespace = 'public'::regnamespace ORDER BY relname \gexec

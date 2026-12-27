-- What will do for one word someone typed (W9.4, D-211): the word itself, or
-- what it says in the other language, each as `search_for` reads it. The list
-- is the app's (`src/search/meanings.rs`).
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

CREATE FUNCTION search_for_any(p_words jsonb) RETURNS tsquery
    LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN (SELECT string_agg('(' || word::text || ')', ' | ')::tsquery
        FROM (SELECT search_for(w.value ->> 'text', (w.value ->> 'exact')::boolean) AS word
              FROM jsonb_array_elements(p_words) AS w (value)) AS each
        WHERE word IS NOT NULL);

REVOKE ALL ON FUNCTION search_for_any(jsonb) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION search_for_any(jsonb) TO recordant_app;

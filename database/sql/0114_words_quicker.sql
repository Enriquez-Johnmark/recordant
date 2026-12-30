-- The words of a text, worked out in a quarter of the time (Q5, D-174).
--
-- What they are does not change, so neither does what is kept of them: this
-- is `words_of` of 0060, word for word. As a function in SQL, PostgreSQL
-- prepared the three functions in it again at every call, which took longer
-- than the words themselves. The Personal data page asks for them for
-- everyone in the company, and every record that is written asks for its own.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- The names are said in full, since a backup is put back without a search
-- path and works these words out again.
CREATE OR REPLACE FUNCTION words_of(p_text text) RETURNS tsvector
    LANGUAGE plpgsql IMMUTABLE PARALLEL SAFE STRICT AS $$
DECLARE
    v_plain text := public.plain_words(p_text);
BEGIN
    RETURN to_tsvector('simple', CASE WHEN octet_length(v_plain) = length(v_plain) THEN v_plain ELSE left(v_plain, 150000) END)
           || to_tsvector('simple', coalesce(public.joined_numbers(p_text), '') || ' ' || coalesce(public.bare_numbers(v_plain), ''));
END
$$;

-- Finding Documents by the words in them (W4.4, W4.5, D-204).
--
-- - What a Document says about itself, and each page of its Versions, keeps
--   the words of its text beside it, worked out by the database, so that no
--   way of writing one can forget them.
-- - Row-level security lets PostgreSQL use an index of words only after it
--   has read every row of the company (its search operator may, by the rules,
--   tell of a row before the row is checked). So functions of a role of
--   its own look words up. Each asks for the company of the open
--   transaction, and gives keys and numbers back, never text: who asks still
--   reads the Documents and Versions through its own row-level security.
-- - A page's text itself is given only by one of them, for the Versions
--   named, to show where the words are.
--
-- squawk-ignore-file require-concurrent-index-creation, adding-field-with-default
-- An index built the usual way holds up writes while it is built, and a
-- column the database works out writes every row again. There is no live
-- service yet (CT-08).
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- For an index that starts with the company. Any owner of a database may add
-- this extension; it comes with PostgreSQL.
CREATE EXTENSION IF NOT EXISTS btree_gin;

-- 1. The role that owns the functions, made like the chain's (0035).
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'recordant_search') THEN
        BEGIN
            CREATE ROLE recordant_search NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE;
        EXCEPTION
            WHEN unique_violation OR duplicate_object THEN
                NULL; -- another database on this server created it at the same moment
            WHEN insufficient_privilege THEN
                RAISE EXCEPTION 'role recordant_search does not exist, and % cannot create it', current_user
                    USING HINT = 'A database administrator must run database/provision.sql first.';
        END;
    END IF;
    IF EXISTS (
        SELECT 1 FROM pg_roles
        WHERE rolname = 'recordant_search' AND (rolsuper OR rolbypassrls OR rolcanlogin)
    ) THEN
        RAISE EXCEPTION 'role recordant_search exists with SUPERUSER, BYPASSRLS or LOGIN; refusing to continue';
    END IF;
    IF NOT (SELECT rolsuper FROM pg_roles WHERE rolname = current_user)
       AND NOT pg_has_role(current_user, 'recordant_search', 'SET') THEN
        BEGIN
            EXECUTE format('GRANT recordant_search TO %I WITH INHERIT FALSE, SET TRUE', current_user);
        EXCEPTION WHEN insufficient_privilege THEN
            RAISE EXCEPTION 'role recordant_search was created by another user, so % cannot take it on', current_user
                USING HINT = format('A database administrator must run once: GRANT recordant_search TO %I WITH INHERIT FALSE, SET TRUE', current_user);
        END;
    END IF;
END
$$;

-- 2. Text as search compares it: small letters, no accents (Parañaque is
--    paranaque), an amount without its commas, and one space for everything
--    that is no letter or digit.
CREATE FUNCTION plain_words(p_text text) RETURNS text
    LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN btrim(regexp_replace(
           regexp_replace(
               regexp_replace(lower(normalize(p_text, NFKD)), '[\u0300-\u036f]', '', 'g'),
               '(?<=[0-9]),(?=[0-9]{3}(?![0-9]))', '', 'g'),
           '[^[:alnum:]]+', ' ', 'g'));

-- 3. Numbers written in groups, each as one word (D-066): SI-2026-00123,
--    123-456-789-000, a TIN with spaces, and the digits of a form that has a
--    box for each.
CREATE FUNCTION joined_numbers(p_text text) RETURNS text
    LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN (SELECT left(string_agg(DISTINCT joined, ' '), 50000)
        FROM regexp_matches(
                 regexp_replace(lower(normalize(p_text, NFKD)), '(?<=[0-9]),(?=[0-9]{3}(?![0-9]))', '', 'g'),
                 '(?<![[:alnum:]])(?:[[:alnum:]]+(?:(?: ?[-/–—‐‑] ?|[.])[[:alnum:]]+)+|[0-9]{3}(?: [0-9]{3}){2,3}(?: ?[0-9]{2})?|[0-9](?: [0-9]){8,16})(?![[:alnum:]])',
                 'g') AS found,
             LATERAL regexp_replace(found[1], '[^[:alnum:]]', '', 'g') AS joined
        WHERE joined ~ '[0-9].*[0-9].*[0-9].*[0-9]' AND length(joined) <= 40);

-- A number printed with zeros before it, without them: receipt 0012345 is
-- also looked for as 12345.
CREATE FUNCTION bare_numbers(p_text text) RETURNS text
    LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN (SELECT left(string_agg(DISTINCT ltrim(found[1], '0'), ' '), 50000)
        FROM regexp_matches(p_text, '(?<![[:alnum:]])0+[1-9][0-9]{2,}(?![[:alnum:]])', 'g') AS found);

-- 4. The words of a text. PostgreSQL keeps at most 1 MB of them for one
--    text: a page of 200,000 letters fits, unless hardly any is from A to Z.
CREATE FUNCTION words_of(p_text text) RETURNS tsvector
    LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN (SELECT to_tsvector('simple', CASE WHEN octet_length(plain) = length(plain) THEN plain ELSE left(plain, 150000) END)
               || to_tsvector('simple', coalesce(joined_numbers(p_text), '') || ' ' || coalesce(bare_numbers(plain), ''))
        FROM plain_words(p_text) AS plain);

-- 5. What someone types, as the words it looks for: a word of 3 letters or
--    more finds what begins with it, and "receipts" finds "receipt". With
--    `p_exact`, as for words between quotes, only those words in that order.
--    A number in groups is also looked for as one word. Text without a
--    letter or digit looks for nothing, and gives none.
CREATE FUNCTION search_for(p_text text, p_exact boolean) RETURNS tsquery
    LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN (SELECT CASE
                   WHEN joined IS NULL OR p_exact THEN words
                   ELSE words || (quote_literal(joined) || ':*')::tsquery
               END
        FROM (SELECT string_agg(
                         CASE
                             WHEN p_exact THEN quote_literal(word)
                             -- Kept in both forms, so either finds the other.
                             WHEN together = 1 AND word ~ '^0+[1-9][0-9]{2,}$' THEN quote_literal(ltrim(word, '0'))
                                  -- A TIN begins with zeros too, and may be written in groups.
                                  || CASE WHEN length(word) >= 6 THEN ' | ' || quote_literal(word) || ':*' ELSE '' END
                             WHEN word ~ '^[[:alpha:]]{5,}$' AND word ~ '[^sui]s$' THEN quote_literal(left(word, -1)) || ':*'
                             WHEN word ~ '^[[:alpha:]]{3,}$' OR length(word) >= 6 THEN quote_literal(word) || ':*'
                             ELSE quote_literal(word)
                         END, ' <-> ' ORDER BY place)::tsquery AS words
              FROM (SELECT w.lexeme AS word, place, count(*) OVER () AS together
                    FROM unnest(to_tsvector('simple', plain_words(left(p_text, 500)))) AS w,
                         LATERAL unnest(w.positions) AS place) AS each) AS typed,
             LATERAL (SELECT CASE WHEN strpos(numbers, ' ') = 0 THEN numbers END AS joined
                      FROM (SELECT joined_numbers(left(p_text, 500)) AS numbers) AS n) AS number);

-- 6. The values of a Document's own fields, in one text.
CREATE FUNCTION values_in(p_fields jsonb) RETURNS text
    LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN (SELECT string_agg(value #>> '{}', ' ' ORDER BY place)
        FROM jsonb_path_query(p_fields, 'strict $.** ? (@.type() == "string" || @.type() == "number")')
             WITH ORDINALITY AS each (value, place));

REVOKE ALL ON FUNCTION plain_words(text), joined_numbers(text), bare_numbers(text), words_of(text), search_for(text, boolean), values_in(jsonb)
    FROM PUBLIC;
GRANT EXECUTE ON FUNCTION plain_words(text), joined_numbers(text), bare_numbers(text), words_of(text), values_in(jsonb)
    TO recordant_app, recordant_worker;
GRANT EXECUTE ON FUNCTION search_for(text, boolean) TO recordant_app;

-- 7. The words of a Document's details, its title marked A, and of a page.
ALTER TABLE documents ADD COLUMN words tsvector NOT NULL GENERATED ALWAYS AS (
    setweight(words_of(title), 'A')
    || words_of(coalesce(reference, '') || ' ' || coalesce(amount::text, '') || ' ' || coalesce(values_in(type_details), '')
                || ' ' || coalesce(paper_location, '') || ' ' || coalesce(paper_keeper, ''))
) STORED;
ALTER TABLE page_texts ADD COLUMN words tsvector NOT NULL GENERATED ALWAYS AS (words_of(body)) STORED;
CREATE INDEX documents_words ON documents USING gin (company_id, words);
CREATE INDEX page_texts_words ON page_texts USING gin (company_id, words);

-- A Document in Trash stays as it was (0030). The database works its words
-- out after that is checked, from what was checked, so they are left out.
CREATE OR REPLACE FUNCTION keep_a_trashed_document() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    marks CONSTANT text[] := ARRAY['trashed_at', 'trashed_by', 'updated_at', 'words'];
BEGIN
    IF (OLD.trashed_at IS NULL) = (NEW.trashed_at IS NULL)
       OR to_jsonb(NEW) - marks <> to_jsonb(OLD) - marks THEN
        RAISE EXCEPTION 'a Document in Trash stays as it was'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;

-- The number of a Document's Official Version, and of its newest Draft when
-- that is newer. For the app, under its own row-level security.
CREATE FUNCTION where_it_stands(p_document varchar(26)) RETURNS TABLE (official integer, waiting_draft integer)
    LANGUAGE sql STABLE
    AS $$
    SELECT v.official, CASE WHEN v.draft > coalesce(v.official, 0) THEN v.draft END
    FROM (SELECT max(n.number) FILTER (WHERE s.state = 'official') AS official,
                 max(n.number) FILTER (WHERE s.state = 'draft') AS draft
          FROM version_states s
          JOIN versions n ON n.company_id = s.company_id AND n.id = s.version_id
          WHERE s.company_id = app_company_id() AND s.document_id = p_document AND s.trashed_at IS NULL) v
$$;
REVOKE ALL ON FUNCTION where_it_stands(varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION where_it_stands(varchar) TO recordant_app;

-- 8. Looking words up. Each word has its bit in `mask`: 1, 2, 4 and so on.
--    The first two may give a row for every Document or page, and say so to
--    the planner; who calls them for a rare word adds a LIMIT.
CREATE POLICY searched ON documents FOR SELECT TO recordant_search USING (true);
CREATE POLICY searched ON page_texts FOR SELECT TO recordant_search USING (true);
GRANT SELECT (company_id, id, words) ON documents TO recordant_search;
GRANT SELECT (company_id, version_id, page, body, words) ON page_texts TO recordant_search;
GRANT EXECUTE ON FUNCTION app_company_id() TO recordant_search;

GRANT CREATE ON SCHEMA public TO recordant_search;
SET LOCAL ROLE recordant_search;

CREATE FUNCTION documents_with(p_words tsquery[]) RETURNS TABLE (document_id varchar(26), mask integer, in_title integer)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public ROWS 100000
    AS $$
    SELECT d.id, bit_or(1 << (w.place::integer - 1)),
           bit_or(CASE WHEN ts_filter(d.words, '{a}') @@ w.word THEN 1 << (w.place::integer - 1) ELSE 0 END)
    FROM unnest(p_words) WITH ORDINALITY AS w (word, place)
    JOIN documents d ON d.company_id = app_company_id() AND d.words @@ w.word
    GROUP BY d.id
$$;

CREATE FUNCTION versions_with(p_words tsquery[]) RETURNS TABLE (version_id varchar(26), mask integer)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public ROWS 100000
    AS $$
    SELECT p.version_id, bit_or(1 << (w.place::integer - 1))
    FROM unnest(p_words) WITH ORDINALITY AS w (word, place)
    JOIN page_texts p ON p.company_id = app_company_id() AND p.words @@ w.word
    GROUP BY p.version_id
$$;

-- About how many rows the two above go through for these words, counted up
-- to `p_most` and no further: one common word is enough to know.
CREATE FUNCTION words_are_in(p_words tsquery[], p_most integer) RETURNS integer
    LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public
    AS $$
DECLARE
    word tsquery;
    about integer := 0;
BEGIN
    FOREACH word IN ARRAY p_words LOOP
        about := about + (SELECT count(*) FROM (
            SELECT 1 FROM documents d WHERE d.company_id = app_company_id() AND d.words @@ word LIMIT p_most) f);
        EXIT WHEN about >= p_most;
        about := about + (SELECT count(*) FROM (
            SELECT 1 FROM page_texts p WHERE p.company_id = app_company_id() AND p.words @@ word LIMIT p_most) f);
        EXIT WHEN about >= p_most;
    END LOOP;
    RETURN about;
END
$$;

-- The page of each of these Versions that has the most of the words, the
-- first of equal ones.
CREATE FUNCTION page_with_most(p_versions varchar(26)[], p_words tsquery[])
    RETURNS TABLE (version_id varchar(26), page integer, body text)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT best.version_id, best.page, best.body
    FROM unnest(p_versions) AS v (id)
    CROSS JOIN LATERAL (
        SELECT p.version_id, p.page, p.body
        FROM page_texts p
        CROSS JOIN LATERAL (SELECT count(*) AS words FROM unnest(p_words) AS w (word) WHERE p.words @@ w.word) AS found
        WHERE p.company_id = app_company_id() AND p.version_id = v.id AND found.words > 0
        ORDER BY found.words DESC, p.page
        LIMIT 1
    ) AS best
$$;

REVOKE ALL ON FUNCTION documents_with(tsquery[]), versions_with(tsquery[]), words_are_in(tsquery[], integer), page_with_most(varchar[], tsquery[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION documents_with(tsquery[]), versions_with(tsquery[]), words_are_in(tsquery[], integer), page_with_most(varchar[], tsquery[]) TO recordant_app;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_search;

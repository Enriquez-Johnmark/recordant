-- What a file looks like, made by the processing server (W3.6, D-192): a
-- picture for each page, or the text of a file that is one, as Derived files.
--
-- squawk-ignore-file adding-field-with-default, disallowed-unique-constraint, constraint-missing-not-valid, ban-drop-constraint, prefer-bigint-over-int
-- A Version has at most a searchable and an unlocked copy so far, so the table
-- is small, and each of them is page 1 of its own kind. A page is counted as
-- in page_texts.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. A Derived file for each page.
ALTER TABLE derived_files
    ADD COLUMN page integer NOT NULL DEFAULT 1,
    ADD CONSTRAINT derived_files_page_is_shown CHECK (page BETWEEN 1 AND 200),
    DROP CONSTRAINT derived_files_one_of_each_kind,
    ADD CONSTRAINT derived_files_one_of_each_page UNIQUE (company_id, version_id, kind, page);

-- 2. How far that is. A Version without a row has not had its turn.
CREATE TABLE previews (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    version_id varchar(26) NOT NULL,
    -- How many the file has, and how many of them there are to see, from the
    -- first. None of either where it cannot be shown.
    pages integer NOT NULL,
    ready integer NOT NULL DEFAULT 0,
    -- The file has more than is ever shown: past 200 pages or 1,000 lines.
    cut boolean NOT NULL DEFAULT false,
    -- Why it, or the rest of it, is not shown.
    problem text CHECK (problem IN ('kind', 'macros', 'password', 'unreadable', 'too_large', 'took_too_long')),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, version_id),
    CONSTRAINT previews_version
        FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id) ON DELETE CASCADE,
    CONSTRAINT previews_ready_is_part_of_it CHECK (pages >= 0 AND ready BETWEEN 0 AND least(pages, 200)),
    CONSTRAINT previews_show_something_or_say_why CHECK (pages > 0 OR problem IS NOT NULL)
);
ALTER TABLE previews ENABLE ROW LEVEL SECURITY;
ALTER TABLE previews FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON previews TO recordant_app, recordant_purge, recordant_worker
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
CREATE TRIGGER previews_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON previews
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 3. The processing server alone makes and removes them; the app shows them.
--    With an unlocked copy goes what was made of it (W14.7).
REVOKE INSERT, DELETE ON derived_files FROM recordant_app;
GRANT SELECT ON previews TO recordant_app;
GRANT SELECT ON previews TO recordant_purge;
GRANT SELECT, INSERT, DELETE, UPDATE (pages, ready, cut, problem, updated_at) ON previews TO recordant_worker;

-- 4. They wait in a queue of their own, so that a large file being drawn
--    never holds up the check of the next one that arrives; those of an
--    import, and what the night finds, in one behind it (as 0075).
ALTER POLICY own_queue ON jobs
    USING (queue::text IN ('scan', 'scan-later', 'read', 'read-later', 'pictures', 'pictures-later'))
    WITH CHECK (queue::text IN ('scan', 'scan-later', 'read', 'read-later', 'pictures', 'pictures-later'));
ALTER POLICY own_queue ON failed_jobs
    USING (queue::text IN ('scan', 'scan-later', 'read', 'read-later', 'pictures', 'pictures-later'))
    WITH CHECK (queue::text IN ('scan', 'scan-later', 'read', 'read-later', 'pictures', 'pictures-later'));

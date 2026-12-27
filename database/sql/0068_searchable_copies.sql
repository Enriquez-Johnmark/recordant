-- A searchable copy of a scan, as PDF/A (W9.5, D-213), made when someone who
-- may download asks for it.
--
-- squawk-ignore-file constraint-missing-not-valid, ban-drop-constraint, prefer-bigint-over-int
-- The check on derived_files gets one more kind and is otherwise the same;
-- a page is counted as in page_texts.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. Where the words stand on a page that was read from a picture: for each
--    piece of a line [words, x, y, angle, length, height], as
--    containers/reader/read.py says. A table of its own, so that the one
--    search reads stays small. None for pages read before this.
CREATE TABLE page_places (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    version_id varchar(26) NOT NULL,
    page integer NOT NULL,
    places jsonb NOT NULL CHECK (jsonb_typeof(places) = 'array'),
    PRIMARY KEY (company_id, version_id, page),
    FOREIGN KEY (company_id, version_id, page) REFERENCES page_texts (company_id, version_id, page)
        ON DELETE CASCADE
);
ALTER TABLE page_places ENABLE ROW LEVEL SECURITY;
ALTER TABLE page_places FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON page_places TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, INSERT, DELETE ON page_places TO recordant_worker;
GRANT SELECT (read_from) ON page_texts TO recordant_worker;
-- The web app may know that they are there and never what they say.
GRANT SELECT (company_id, version_id, page) ON page_places TO recordant_app;
GRANT SELECT ON page_places TO recordant_purge;

-- 2. What was asked for. The file is a Derived file like any other: it goes
--    with its Version and can be made again.
CREATE TABLE searchable_copies (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    version_id varchar(26) NOT NULL,
    state text NOT NULL DEFAULT 'waiting' CHECK (state IN ('waiting', 'ready', 'failed')),
    -- When the text on it was read: once it is read again, the copy is made
    -- anew when someone asks.
    text_of timestamptz,
    PRIMARY KEY (company_id, version_id),
    FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id) ON DELETE CASCADE,
    CHECK (state <> 'ready' OR text_of IS NOT NULL)
);
ALTER TABLE searchable_copies ENABLE ROW LEVEL SECURITY;
ALTER TABLE searchable_copies FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON searchable_copies TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, INSERT, UPDATE (state) ON searchable_copies TO recordant_app;
GRANT SELECT, UPDATE (state, text_of) ON searchable_copies TO recordant_worker;
GRANT SELECT ON searchable_copies TO recordant_purge;
GRANT SELECT (updated_at) ON version_texts TO recordant_app;
CREATE TRIGGER searchable_copies_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON searchable_copies
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 3. The worker writes the row of the file it made, in place of an older one.
ALTER TABLE derived_files
    DROP CONSTRAINT derived_files_kind_check,
    ADD CONSTRAINT derived_files_kind_check CHECK (kind IN ('text', 'preview', 'thumbnail', 'searchable'));
GRANT INSERT, DELETE ON derived_files TO recordant_worker;

-- The text of every file, page by page, so that search can find it (W4.1,
-- D-201). It is made from the Original file, which it never touches, and can
-- be made again; it goes with its Version.
--
-- squawk-ignore-file prefer-text-field, prefer-bigint-over-int, prefer-bigint-over-smallint
-- Ids are the framework's ULIDs, 26 characters like everywhere else. No file
-- has two thousand million pages, and hundredths end at 100.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- 1. How far the reading of a Version is.
CREATE TABLE version_texts (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    version_id varchar(26) NOT NULL,
    state text NOT NULL DEFAULT 'reading' CHECK (state IN ('reading', 'read', 'failed')),
    -- Known once the file was opened.
    pages integer CHECK (pages >= 0),
    pages_done integer NOT NULL DEFAULT 0 CHECK (pages_done >= 0 AND pages_done <= coalesce(pages, 0)),
    -- Why nothing could be read, for our own eyes.
    reason text CHECK (reason IN ('unreadable', 'took_too_long', 'too_large', 'needs_password')),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, version_id),
    FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id) ON DELETE CASCADE,
    CHECK ((state = 'failed') = (reason IS NOT NULL)),
    CHECK (state <> 'read' OR pages_done = pages)
);

-- 2. The words of each page.
CREATE TABLE page_texts (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    version_id varchar(26) NOT NULL,
    page integer NOT NULL CHECK (page > 0),
    body text NOT NULL CHECK (length(body) <= 200000),
    -- The page's own words, a picture of it, or neither: a page nothing
    -- could be read from.
    read_from text NOT NULL CHECK (read_from IN ('file', 'picture', 'nothing')),
    -- How sure the reader was of a picture, in hundredths.
    sure smallint CHECK (sure BETWEEN 0 AND 100),
    PRIMARY KEY (company_id, version_id, page),
    FOREIGN KEY (company_id, version_id) REFERENCES version_texts (company_id, version_id) ON DELETE CASCADE,
    CHECK ((read_from = 'picture') = (sure IS NOT NULL))
);

-- 3. Each company's own, for the worker that writes them alone. Search
--    (W4.4) is given its part when it comes. The delete of a company looks
--    whether something is left (W7.3).
ALTER TABLE version_texts ENABLE ROW LEVEL SECURITY;
ALTER TABLE version_texts FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON version_texts TO recordant_purge, recordant_worker
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
ALTER TABLE page_texts ENABLE ROW LEVEL SECURITY;
ALTER TABLE page_texts FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON page_texts TO recordant_purge, recordant_worker
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

GRANT SELECT, INSERT, UPDATE (state, pages, pages_done, reason, updated_at) ON version_texts TO recordant_worker;
GRANT INSERT ON page_texts TO recordant_worker;
GRANT SELECT ON version_texts, page_texts TO recordant_purge;

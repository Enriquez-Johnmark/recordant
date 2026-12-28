-- Merging duplicates (W14.13, F14.27, D-225): two Contacts, or two Projects,
-- that are one and the same. The duplicate leaves the lists and points to the
-- one that was kept. Nothing of it moves: its Links, its Facts and the
-- Projects it is the main Contact of still name it, and whoever reads them
-- goes by the pointer. Taking the pointer away undoes the merge whole.

-- squawk-ignore-file constraint-missing-not-valid, adding-foreign-key-constraint, disallowed-unique-constraint, adding-field-with-default, require-concurrent-index-creation
-- A column worked out from others writes the table anew. No company is on it
-- yet, and it holds thousands of rows, not millions.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- One that others were merged into is never merged itself, so nobody follows
-- more than one pointer. A reference says so, for it holds when two people
-- merge at once too: it asks for the pair (id, stands), and whoever is merged
-- stands no more.
ALTER TABLE contacts
    ADD COLUMN merged_into varchar(26),
    ADD COLUMN stands boolean NOT NULL GENERATED ALWAYS AS (merged_into IS NULL) STORED,
    ADD COLUMN merged_into_stands boolean GENERATED ALWAYS AS (CASE WHEN merged_into IS NOT NULL THEN true END) STORED,
    -- It is out of every list as a deleted one is, and since when and by whom
    -- is said there.
    ADD CONSTRAINT contacts_merged_is_off_the_list CHECK (merged_into IS NULL OR deleted_at IS NOT NULL),
    ADD CONSTRAINT contacts_that_stand UNIQUE (company_id, id, stands);
ALTER TABLE contacts
    ADD CONSTRAINT contacts_merged_into_one_that_stands
        FOREIGN KEY (company_id, merged_into, merged_into_stands) REFERENCES contacts (company_id, id, stands);
CREATE INDEX contacts_merged ON contacts (company_id, merged_into) WHERE merged_into IS NOT NULL;
GRANT UPDATE (merged_into) ON contacts TO recordant_app;

ALTER TABLE projects
    ADD COLUMN merged_into varchar(26),
    ADD COLUMN stands boolean NOT NULL GENERATED ALWAYS AS (merged_into IS NULL) STORED,
    ADD COLUMN merged_into_stands boolean GENERATED ALWAYS AS (CASE WHEN merged_into IS NOT NULL THEN true END) STORED,
    ADD CONSTRAINT projects_merged_is_off_the_list CHECK (merged_into IS NULL OR deleted_at IS NOT NULL),
    ADD CONSTRAINT projects_that_stand UNIQUE (company_id, id, stands);
ALTER TABLE projects
    ADD CONSTRAINT projects_merged_into_one_that_stands
        FOREIGN KEY (company_id, merged_into, merged_into_stands) REFERENCES projects (company_id, id, stands);
CREATE INDEX projects_merged ON projects (company_id, merged_into) WHERE merged_into IS NOT NULL;
GRANT UPDATE (merged_into) ON projects TO recordant_app;

-- A file attached on the page of one that was merged meanwhile is linked to
-- the one that was kept, by the scan worker.
GRANT SELECT (merged_into) ON contacts, projects TO recordant_worker;

-- What a company's files are called in storage (W3.1, D-188).
--
-- Every name starts with the company's own folder: random, so that a name
-- says nothing about the company, and kept only here. It is made with the
-- company and nobody may change it: the app and the console role hold no
-- right to update this column.
--
-- squawk-ignore-file adding-field-with-default, disallowed-unique-constraint, constraint-missing-not-valid
-- These hold up a table while they read or rewrite it. `companies` has one
-- row for each client, so that is over in milliseconds, and each company
-- must have a name of its own from the first moment.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

ALTER TABLE companies
    ADD COLUMN storage_folder text NOT NULL DEFAULT replace(gen_random_uuid()::text, '-', ''),
    ADD CONSTRAINT companies_have_a_folder_of_their_own UNIQUE (storage_folder),
    ADD CONSTRAINT companies_storage_folder_is_random CHECK (storage_folder ~ '^[0-9a-f]{32}$');

-- A row names a file in its own company's folder or it is refused. Without
-- this, one that named another company's file would open it to this one.
-- Files stored before this had other names, and none outside a developer's
-- machine: their rows stay as they are.
CREATE FUNCTION refuse_a_file_of_another_company() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public
    AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM companies c
                   WHERE c.id = NEW.company_id AND starts_with(NEW.storage_key, c.storage_folder || '/')) THEN
        RAISE EXCEPTION 'a file is named inside its company''s own folder in storage'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER original_files_in_the_companys_folder
    BEFORE INSERT OR UPDATE OF company_id, storage_key ON original_files
    FOR EACH ROW EXECUTE FUNCTION refuse_a_file_of_another_company();
CREATE TRIGGER derived_files_in_the_companys_folder
    BEFORE INSERT OR UPDATE OF company_id, storage_key ON derived_files
    FOR EACH ROW EXECUTE FUNCTION refuse_a_file_of_another_company();
CREATE TRIGGER uploads_in_the_companys_folder
    BEFORE INSERT OR UPDATE OF company_id, storage_key ON uploads
    FOR EACH ROW EXECUTE FUNCTION refuse_a_file_of_another_company();
REVOKE ALL ON FUNCTION refuse_a_file_of_another_company() FROM PUBLIC;

-- The scan worker (0048) names, removes and looks for files there: it reads
-- the folder of the company it works for, and no more of the company.
ALTER POLICY company_isolation ON companies TO recordant_app, recordant_purge, recordant_worker;
GRANT SELECT (id, storage_folder) ON companies TO recordant_worker;

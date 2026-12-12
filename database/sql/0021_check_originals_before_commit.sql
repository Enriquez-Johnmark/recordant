-- W2.1 (D-149): check a Version's Original file while its company is set.
--
-- 0020 checked at commit that every Version had its Original file. But
-- tenancy::within clears the company before it commits, so as the app's own
-- login the check's query met row-level security with no company set and
-- refused every new Version ("no company is set for this transaction").
-- Tests run as a superuser and never commit, so they could not see it.
--
-- Now the Original file is written first, and its reference to its Version
-- waits for the commit: PostgreSQL checks references as the table's owner
-- without row-level security, so no company is needed then. The Version
-- checks its Original file at once, while the company is still set.

ALTER TABLE original_files
    DROP CONSTRAINT original_files_company_id_version_id_fkey,
    ADD CONSTRAINT original_files_company_id_version_id_fkey
        FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id)
        DEFERRABLE INITIALLY DEFERRED;

DROP TRIGGER versions_have_their_original ON versions;
CREATE TRIGGER versions_have_their_original
    AFTER INSERT ON versions
    FOR EACH ROW EXECUTE FUNCTION version_has_its_original();

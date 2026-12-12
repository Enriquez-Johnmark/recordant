-- The core Document model (W2.1, D-149). A Document holds Versions; each
-- Version has exactly one Original file, the file as received, and any number
-- of Derived files made from it (text, a preview, a thumbnail), at most one
-- of each kind. The spike's document_versions held a Version and its file in
-- one row; its rows are copied across and the table goes.

-- 1. A Version's number comes from a counter on its Document, so a number is
--    never used twice, even after a permanent delete: the Activity log names
--    a Version by its Document and number (0017), and an old entry must never
--    come to mean a new file.
ALTER TABLE documents
    ADD COLUMN versions_made integer NOT NULL DEFAULT 0 CHECK (versions_made >= 0);

CREATE TABLE versions (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    document_id varchar(26) NOT NULL,
    number integer NOT NULL CHECK (number > 0),
    created_by bigint REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    CONSTRAINT versions_one_number_per_document UNIQUE (company_id, document_id, number),
    FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id)
);

-- The file as received for a Version, kept unchanged. The media type is the
-- one our worker found in the file, never the browser's.
CREATE TABLE original_files (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    version_id varchar(26) NOT NULL,
    storage_key text NOT NULL CHECK (storage_key <> ''),
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    size_bytes bigint NOT NULL CHECK (size_bytes >= 0),
    media_type text NOT NULL CHECK (media_type <> ''),
    filename text NOT NULL CHECK (filename <> ''),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, version_id),
    FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id)
);

-- Made from a Version's Original file and never the record itself. Made
-- again when a better one can be made (a new OCR engine), so it may be
-- removed and added, never changed.
CREATE TABLE derived_files (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    version_id varchar(26) NOT NULL,
    kind text NOT NULL CHECK (kind IN ('text', 'preview', 'thumbnail')),
    storage_key text NOT NULL CHECK (storage_key <> ''),
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    size_bytes bigint NOT NULL CHECK (size_bytes >= 0),
    media_type text NOT NULL CHECK (media_type <> ''),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    CONSTRAINT derived_files_one_of_each_kind UNIQUE (company_id, version_id, kind),
    FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id)
);

-- 2. The spike's rows, with the filename of the upload each came from (the
--    Document's title when none is found).
INSERT INTO versions (company_id, id, document_id, number, created_by, created_at)
SELECT v.company_id, new_ulid(), v.document_id, v.version, v.created_by, v.created_at
FROM document_versions v;

INSERT INTO original_files
    (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename, created_at)
SELECT v.company_id, n.id, v.storage_key, v.sha256, v.size_bytes, v.mime_type,
       coalesce((SELECT u.filename FROM uploads u
                 WHERE u.company_id = v.company_id AND u.document_id = v.document_id
                 ORDER BY u.created_at, u.id LIMIT 1),
                d.title),
       v.created_at
FROM document_versions v
JOIN versions n ON n.company_id = v.company_id AND n.document_id = v.document_id AND n.number = v.version
JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id;

UPDATE documents d
SET versions_made = (SELECT max(v.number) FROM versions v
                     WHERE v.company_id = d.company_id AND v.document_id = d.id)
WHERE EXISTS (SELECT 1 FROM versions v WHERE v.company_id = d.company_id AND v.document_id = d.id);

-- 3. The number is the Document's to give. Taking it locks the Document's
--    row, so two Versions added at once get two numbers. A Document of
--    another company, or none, gives no number and the Version is refused.
CREATE FUNCTION number_the_version() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.number IS NOT NULL THEN
        RAISE EXCEPTION 'a Version''s number comes from its Document'
            USING ERRCODE = 'insufficient_privilege';
    END IF;
    UPDATE documents d SET versions_made = d.versions_made + 1
    WHERE d.company_id = NEW.company_id AND d.id = NEW.document_id
    RETURNING d.versions_made INTO NEW.number;
    IF NEW.number IS NULL THEN
        RAISE EXCEPTION 'no Document % in this company', NEW.document_id
            USING ERRCODE = 'foreign_key_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER versions_are_numbered
    BEFORE INSERT ON versions
    FOR EACH ROW EXECUTE FUNCTION number_the_version();

-- The counter only grows: counting back down would give a number again.
CREATE FUNCTION keep_version_numbers() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.versions_made < OLD.versions_made THEN
        RAISE EXCEPTION 'a Document''s Version count never goes down'
            USING ERRCODE = 'insufficient_privilege';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER documents_keep_version_numbers
    BEFORE UPDATE OF versions_made ON documents
    FOR EACH ROW EXECUTE FUNCTION keep_version_numbers();

-- 4. Every Version has its Original file, checked when the transaction
--    commits: the two rows are written one after the other.
CREATE FUNCTION version_has_its_original() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM original_files o
                   WHERE o.company_id = NEW.company_id AND o.version_id = NEW.id) THEN
        RAISE EXCEPTION 'Version % has no Original file', NEW.id
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NULL;
END
$$;

CREATE CONSTRAINT TRIGGER versions_have_their_original
    AFTER INSERT ON versions
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION version_has_its_original();

-- Trigger functions run as triggers only; nobody needs to call them.
REVOKE ALL ON FUNCTION number_the_version(), keep_version_numbers(), version_has_its_original()
    FROM PUBLIC;

-- 5. Versions and Original files never change; only the purge role may
--    remove them (D-101). Derived files may be removed, never changed.
CREATE TRIGGER versions_write_once
    BEFORE UPDATE OR DELETE ON versions
    FOR EACH ROW EXECUTE FUNCTION block_changes();
CREATE TRIGGER versions_no_truncate
    BEFORE TRUNCATE ON versions
    FOR EACH STATEMENT EXECUTE FUNCTION block_changes();
CREATE TRIGGER original_files_write_once
    BEFORE UPDATE OR DELETE ON original_files
    FOR EACH ROW EXECUTE FUNCTION block_changes();
CREATE TRIGGER original_files_no_truncate
    BEFORE TRUNCATE ON original_files
    FOR EACH STATEMENT EXECUTE FUNCTION block_changes();
CREATE TRIGGER derived_files_never_change
    BEFORE UPDATE ON derived_files
    FOR EACH ROW EXECUTE FUNCTION block_changes();
CREATE TRIGGER derived_files_no_truncate
    BEFORE TRUNCATE ON derived_files
    FOR EACH STATEMENT EXECUTE FUNCTION block_changes();

-- 6. Each company sees only its own rows.
ALTER TABLE versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE versions FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON versions TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
ALTER TABLE original_files ENABLE ROW LEVEL SECURITY;
ALTER TABLE original_files FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON original_files TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
ALTER TABLE derived_files ENABLE ROW LEVEL SECURITY;
ALTER TABLE derived_files FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON derived_files TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

GRANT SELECT, INSERT ON versions, original_files TO recordant_app;
GRANT SELECT, INSERT, DELETE ON derived_files TO recordant_app;
GRANT SELECT, DELETE ON versions, original_files, derived_files TO recordant_purge;

-- 7. The console's stored size is the company's Original files, read through
--    the same two columns it read before. Its function belongs to its role
--    (0009), which alone may replace it.
GRANT SELECT (company_id, size_bytes) ON original_files TO recordant_console;
CREATE POLICY console_counts ON original_files
    FOR SELECT TO recordant_console
    USING (true);

GRANT CREATE ON SCHEMA public TO recordant_console;
SET LOCAL ROLE recordant_console;

CREATE OR REPLACE FUNCTION console_companies()
    RETURNS TABLE (id varchar(26), name text, legal_name text, tin text, status text,
                   suspended_at timestamptz, created_at timestamptz,
                   members bigint, stored_bytes bigint)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT c.id, c.name, c.legal_name, c.tin, c.status, c.suspended_at, c.created_at,
           (SELECT count(*) FROM memberships m WHERE m.company_id = c.id),
           (SELECT coalesce(sum(o.size_bytes), 0)::bigint FROM original_files o WHERE o.company_id = c.id)
    FROM companies c
    ORDER BY lower(c.name), c.id
$$;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_console;

DROP TABLE document_versions;

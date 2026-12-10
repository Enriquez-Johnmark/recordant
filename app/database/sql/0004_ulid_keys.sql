-- Company keys become ULIDs (W1.2, D-075, F1.9).
--
-- Until now companies, documents and log entries had counting numbers as
-- keys, and uploads had random UUIDs. Counting numbers in URLs tell anyone how
-- many records exist and invite guessing (R15 §1.3). ULIDs are random and
-- sort by creation time, so inserts still append to the index.
--
-- Nothing is deployed yet, so the company tables are rebuilt rather than
-- converted. The migration refuses to run if any of them holds a row: by then
-- a conversion that keeps the data is needed instead.
--
-- A ULID is stored as varchar(26), the framework's type for it on PostgreSQL,
-- in the upper-case form the framework writes. The CHECK keeps out anything
-- else, including lower-case copies that would not match in comparisons.

-- 1. Refuse if there is anything to lose. Forced row-level security hides rows
--    from the owner, so switch the forcing off first (the tables are dropped
--    below in the same transaction either way).
DO $$
DECLARE
    table_name text;
    has_rows boolean;
BEGIN
    FOREACH table_name IN ARRAY ARRAY['companies', 'memberships', 'documents', 'document_versions', 'audit_log', 'uploads'] LOOP
        EXECUTE format('ALTER TABLE %I NO FORCE ROW LEVEL SECURITY', table_name);
        EXECUTE format('ALTER TABLE %I DISABLE ROW LEVEL SECURITY', table_name);
        EXECUTE format('SELECT EXISTS (SELECT 1 FROM %I)', table_name) INTO has_rows;
        IF has_rows THEN
            RAISE EXCEPTION 'table % has rows; rebuilding it with ULID keys would lose them', table_name
                USING HINT = 'This migration is only for databases with no company data yet.';
        END IF;
    END LOOP;
END
$$;

-- 2. Drop the old tables, children first. The lookup function returns the
--    old key type, so it goes too.
--    Only its owner may drop it, and an ordinary migrating user holds the
--    lookup role without inheriting it (0003), so switch to that role briefly.
SET LOCAL ROLE recordant_lookup;
DROP FUNCTION user_company_ids(bigint);
RESET ROLE;
DROP TABLE uploads, audit_log, document_versions, documents, memberships, companies;

-- 3. The same tables with ULID keys, folding in the columns later migrations
--    added (part_size, reject_reason, the filing fields).
CREATE TABLE companies (
    id         varchar(26) PRIMARY KEY CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    name       text NOT NULL,
    slug       text NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE memberships (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    user_id    bigint NOT NULL REFERENCES users (id),
    role       text NOT NULL CHECK (role IN ('owner', 'admin', 'member', 'viewer')),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, user_id)
);
CREATE INDEX memberships_user_id_index ON memberships (user_id);

CREATE TABLE documents (
    company_id     varchar(26) NOT NULL REFERENCES companies (id),
    id             varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    title          text NOT NULL,
    status         text NOT NULL DEFAULT 'inbox' CHECK (status IN ('inbox', 'filed', 'archived')),
    doc_type       text,
    file_as        text NOT NULL DEFAULT 'official' CHECK (file_as IN ('official', 'draft')),
    document_date  date,
    reference      text,
    filed_to       text,
    paper_location text,
    created_by     bigint REFERENCES users (id),
    filed_by       bigint REFERENCES users (id),
    filed_at       timestamptz,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id)
);

-- File versions are write-once. The composite key means a version can only
-- point at a document of the same company.
CREATE TABLE document_versions (
    company_id  varchar(26) NOT NULL,
    document_id varchar(26) NOT NULL,
    version     integer NOT NULL CHECK (version > 0),
    storage_key text NOT NULL,
    sha256      text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    size_bytes  bigint NOT NULL CHECK (size_bytes >= 0),
    mime_type   text NOT NULL,
    created_by  bigint REFERENCES users (id),
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, document_id, version),
    FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id)
);

-- subject_id names any kind of record and must outlive it (D-061, D-101), so
-- it has no foreign key; it is still a ULID.
CREATE TABLE audit_log (
    company_id   varchar(26) NOT NULL REFERENCES companies (id),
    id           varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    actor_id     bigint REFERENCES users (id),
    action       text NOT NULL,
    subject_type text,
    subject_id   varchar(26) CHECK (subject_id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    detail       jsonb NOT NULL DEFAULT '{}'::jsonb,
    occurred_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id)
);

CREATE TABLE uploads (
    company_id    varchar(26) NOT NULL REFERENCES companies (id),
    id            varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    user_id       bigint NOT NULL REFERENCES users (id),
    filename      text NOT NULL,
    mime_type     text NOT NULL,
    size_bytes    bigint NOT NULL CHECK (size_bytes >= 0),
    part_size     bigint NOT NULL DEFAULT 8388608 CHECK (part_size >= 5242880),
    storage_key   text NOT NULL,
    s3_upload_id  text NOT NULL,
    status        text NOT NULL DEFAULT 'uploading' CHECK (status IN ('uploading', 'quarantined', 'clean', 'rejected')),
    sha256        text,
    reject_reason text,
    document_id   varchar(26),
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    CONSTRAINT uploads_document_fkey FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id)
);

-- 4. Write-once and insert-only, as before (block_changes() is unchanged).
CREATE TRIGGER document_versions_write_once
    BEFORE UPDATE OR DELETE ON document_versions
    FOR EACH ROW EXECUTE FUNCTION block_changes();
CREATE TRIGGER document_versions_no_truncate
    BEFORE TRUNCATE ON document_versions
    FOR EACH STATEMENT EXECUTE FUNCTION block_changes();
CREATE TRIGGER audit_log_insert_only
    BEFORE UPDATE OR DELETE ON audit_log
    FOR EACH ROW EXECUTE FUNCTION block_changes();
CREATE TRIGGER audit_log_no_truncate
    BEFORE TRUNCATE ON audit_log
    FOR EACH STATEMENT EXECUTE FUNCTION block_changes();

-- 5. The company for the current transaction, now a ULID. NULL matches no
--    row, so a query that forgets the company sees nothing.
DROP FUNCTION app_company_id();
CREATE FUNCTION app_company_id() RETURNS text
    LANGUAGE sql STABLE
    AS $$ SELECT nullif(current_setting('app.company_id', true), '') $$;

-- 6. Row-level security, forced so the table owner is bound by it too.
DO $$
DECLARE
    table_name text;
BEGIN
    FOREACH table_name IN ARRAY ARRAY['memberships', 'documents', 'document_versions', 'audit_log', 'uploads'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', table_name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', table_name);
        EXECUTE format(
            'CREATE POLICY company_isolation ON %I USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id())',
            table_name
        );
    END LOOP;
END
$$;
ALTER TABLE companies ENABLE ROW LEVEL SECURITY;
ALTER TABLE companies FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON companies
    USING (id = app_company_id()) WITH CHECK (id = app_company_id());

-- 7. Grants, as before. Logs and file versions: read and insert only.
GRANT SELECT ON companies TO recordant_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON memberships, uploads TO recordant_app;
GRANT SELECT, INSERT, UPDATE ON documents TO recordant_app;
GRANT SELECT, INSERT ON document_versions, audit_log TO recordant_app;
GRANT SELECT, DELETE ON document_versions, audit_log TO recordant_purge;

-- 8. The sign-in lookup, returning ULIDs, owned by its own role as in 0003.
GRANT SELECT (company_id, user_id) ON memberships TO recordant_lookup;
CREATE POLICY user_company_lookup ON memberships
    FOR SELECT TO recordant_lookup
    USING (true);

CREATE FUNCTION user_company_ids(p_user_id bigint) RETURNS TABLE (company_id varchar(26))
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$ SELECT m.company_id FROM memberships m WHERE m.user_id = p_user_id ORDER BY m.company_id $$;
REVOKE ALL ON FUNCTION user_company_ids(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION user_company_ids(bigint) TO recordant_app;

GRANT CREATE ON SCHEMA public TO recordant_lookup;
ALTER FUNCTION user_company_ids(bigint) OWNER TO recordant_lookup;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;

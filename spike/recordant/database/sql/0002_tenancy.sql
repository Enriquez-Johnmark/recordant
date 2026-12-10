-- Recordant spike: company isolation, write-once storage and insert-only logs.
-- Decisions: D-122 criterion 5, D-061 (insert-only logs), D-101 (purge user).

-- Roles are cluster-wide, so create them only when missing. They have no
-- login here: production grants LOGIN to recordant_app during provisioning, and
-- the purge role is used only through ops commands (D-101).
--
-- Several databases can run this migration at the same moment (parallel tests
-- each get their own database on one server), so two sessions can both see a
-- role as missing. The loser of that race gets a unique_violation or
-- duplicate_object error, which is safe to ignore: the role now exists.
DO $$
DECLARE
    role_name text;
BEGIN
    FOREACH role_name IN ARRAY ARRAY['recordant_app', 'recordant_purge'] LOOP
        IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            BEGIN
                EXECUTE format(
                    'CREATE ROLE %I NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE',
                    role_name
                );
            EXCEPTION WHEN unique_violation OR duplicate_object THEN
                NULL;
            END;
        END IF;
        -- A role that already existed must not be able to defeat isolation.
        IF EXISTS (
            SELECT 1 FROM pg_roles
            WHERE rolname = role_name AND (rolsuper OR rolbypassrls)
        ) THEN
            RAISE EXCEPTION 'role % exists with SUPERUSER or BYPASSRLS; refusing to continue', role_name;
        END IF;
    END LOOP;
END
$$;

-- The company for the current transaction, or NULL when none is set.
-- NULL matches no row, so a query that forgets the company sees nothing.
CREATE FUNCTION app_company_id() RETURNS bigint
    LANGUAGE sql STABLE
    AS $$ SELECT nullif(current_setting('app.company_id', true), '')::bigint $$;

CREATE TABLE companies (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name       text NOT NULL,
    slug       text NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE memberships (
    company_id bigint NOT NULL REFERENCES companies (id),
    user_id    bigint NOT NULL REFERENCES users (id),
    role       text NOT NULL CHECK (role IN ('owner', 'admin', 'member', 'viewer')),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, user_id)
);
CREATE INDEX memberships_user_id_index ON memberships (user_id);

CREATE TABLE documents (
    company_id bigint NOT NULL REFERENCES companies (id),
    id         bigint GENERATED ALWAYS AS IDENTITY,
    title      text NOT NULL,
    status     text NOT NULL DEFAULT 'inbox' CHECK (status IN ('inbox', 'filed', 'archived')),
    doc_type   text,
    filed_to   text,
    created_by bigint REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id)
);

-- File versions are write-once. The composite key means a version can only
-- point at a document of the same company.
CREATE TABLE document_versions (
    company_id  bigint NOT NULL,
    document_id bigint NOT NULL,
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

CREATE TABLE audit_log (
    company_id   bigint NOT NULL REFERENCES companies (id),
    id           bigint GENERATED ALWAYS AS IDENTITY,
    actor_id     bigint REFERENCES users (id),
    action       text NOT NULL,
    subject_type text,
    subject_id   bigint,
    detail       jsonb NOT NULL DEFAULT '{}'::jsonb,
    occurred_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id)
);

-- Uploads in progress (criterion 1). Rows are company-scoped like the rest.
CREATE TABLE uploads (
    company_id   bigint NOT NULL REFERENCES companies (id),
    id           uuid NOT NULL DEFAULT gen_random_uuid(),
    user_id      bigint NOT NULL REFERENCES users (id),
    filename     text NOT NULL,
    mime_type    text NOT NULL,
    size_bytes   bigint NOT NULL CHECK (size_bytes >= 0),
    storage_key  text NOT NULL,
    s3_upload_id text NOT NULL,
    status       text NOT NULL DEFAULT 'uploading' CHECK (status IN ('uploading', 'quarantined', 'clean', 'rejected')),
    sha256       text,
    document_id  bigint,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id)
);

-- Blocks UPDATE, DELETE and TRUNCATE for everyone except the purge role.
CREATE FUNCTION block_changes() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF current_user = 'recordant_purge' THEN
        RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
    END IF;
    RAISE EXCEPTION '% is write-once: % is not allowed', TG_TABLE_NAME, TG_OP
        USING ERRCODE = 'insufficient_privilege';
END
$$;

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

-- Row-level security, forced so the table owner is bound by it too.
ALTER TABLE companies ENABLE ROW LEVEL SECURITY;
ALTER TABLE companies FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON companies
    USING (id = app_company_id()) WITH CHECK (id = app_company_id());

ALTER TABLE memberships ENABLE ROW LEVEL SECURITY;
ALTER TABLE memberships FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON memberships
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

ALTER TABLE documents ENABLE ROW LEVEL SECURITY;
ALTER TABLE documents FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON documents
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

ALTER TABLE document_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE document_versions FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON document_versions
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

ALTER TABLE audit_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit_log FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON audit_log
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

ALTER TABLE uploads ENABLE ROW LEVEL SECURITY;
ALTER TABLE uploads FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON uploads
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

-- Grants for the web app role. Logs and file versions: read and insert only.
GRANT USAGE ON SCHEMA public TO recordant_app, recordant_purge;
GRANT SELECT, INSERT, UPDATE, DELETE ON
    users, sessions, cache, cache_locks, jobs, failed_jobs, job_batches, job_batch_jobs
    TO recordant_app;
GRANT SELECT ON companies TO recordant_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON memberships, uploads TO recordant_app;
GRANT SELECT, INSERT, UPDATE ON documents TO recordant_app;
GRANT SELECT, INSERT ON document_versions, audit_log TO recordant_app;
GRANT USAGE ON ALL SEQUENCES IN SCHEMA public TO recordant_app;

-- The purge role may delete from logs and versions (D-101), nothing else.
GRANT SELECT, DELETE ON document_versions, audit_log TO recordant_purge;

-- Which companies a user belongs to, for login and the company switcher.
-- Runs as the table owner so it can read memberships before a company is set;
-- it returns only the ids for the one user it is given.
CREATE FUNCTION user_company_ids(p_user_id bigint) RETURNS TABLE (company_id bigint)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$ SELECT m.company_id FROM memberships m WHERE m.user_id = p_user_id ORDER BY m.company_id $$;
REVOKE ALL ON FUNCTION user_company_ids(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION user_company_ids(bigint) TO recordant_app;

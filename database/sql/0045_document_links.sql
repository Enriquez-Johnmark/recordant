-- Links (W6.3, D-019, D-069, D-120, D-179): one Document joined to as many
-- Contacts and Projects as it concerns, without a copy. A Link carries a type
-- from the company's own list, such as "Contract of". It gives nobody access:
-- the Document's Folder alone decides who can open it (D-093).
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- 1. The company's Link types. One is retired, never deleted, because Links
--    made with it keep reading it.
CREATE TABLE link_types (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    name text NOT NULL,
    for_contacts boolean NOT NULL DEFAULT true,
    for_projects boolean NOT NULL DEFAULT true,
    retired_at timestamptz,
    -- Empty for the ones a company starts with.
    created_by bigint REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    CONSTRAINT link_types_name_is_tidy CHECK (text_is_tidy(name, 60)),
    CONSTRAINT link_types_are_for_something CHECK (for_contacts OR for_projects)
);
CREATE UNIQUE INDEX link_types_one_name ON link_types (company_id, lower(name));

-- 2. The Links: each to one Contact or one Project.
CREATE TABLE document_links (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    document_id varchar(26) NOT NULL,
    type_id varchar(26) NOT NULL,
    contact_id varchar(26),
    project_id varchar(26),
    created_by bigint NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    CONSTRAINT document_links_join_one CHECK (num_nonnulls(contact_id, project_id) = 1),
    -- A permanent delete takes a Document's Links with it (D-155).
    CONSTRAINT document_links_document
        FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id) ON DELETE CASCADE,
    CONSTRAINT document_links_type
        FOREIGN KEY (company_id, type_id) REFERENCES link_types (company_id, id),
    -- A deleted Contact or Project keeps its row (0038, 0039), and its Links.
    CONSTRAINT document_links_contact
        FOREIGN KEY (company_id, contact_id) REFERENCES contacts (company_id, id),
    CONSTRAINT document_links_project
        FOREIGN KEY (company_id, project_id) REFERENCES projects (company_id, id)
);
-- The same thing said once. They serve a Document's page too, and the other
-- two the pages of a Contact and a Project (W6.4).
CREATE UNIQUE INDEX document_links_one_to_a_contact
    ON document_links (company_id, document_id, contact_id, type_id) WHERE contact_id IS NOT NULL;
CREATE UNIQUE INDEX document_links_one_to_a_project
    ON document_links (company_id, document_id, project_id, type_id) WHERE project_id IS NOT NULL;
CREATE INDEX document_links_by_contact ON document_links (company_id, contact_id) WHERE contact_id IS NOT NULL;
CREATE INDEX document_links_by_project ON document_links (company_id, project_id) WHERE project_id IS NOT NULL;

ALTER TABLE link_types ENABLE ROW LEVEL SECURITY;
ALTER TABLE link_types FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON link_types TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
ALTER TABLE document_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE document_links FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON document_links TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

-- What a type is for never changes: its Links would no longer fit.
GRANT SELECT ON link_types TO recordant_app;
GRANT INSERT (company_id, id, name, for_contacts, for_projects, created_by) ON link_types TO recordant_app;
GRANT UPDATE (name, retired_at, updated_at) ON link_types TO recordant_app;
GRANT SELECT, DELETE ON link_types TO recordant_purge;
-- A Link is added and removed, never changed.
GRANT SELECT, INSERT, DELETE ON document_links TO recordant_app;
GRANT SELECT, DELETE ON document_links TO recordant_purge;

-- 3. The types every company starts with. The staff console adds them to a
--    new company and never reads them back.
CREATE FUNCTION add_link_type_presets(p_company varchar(26)) RETURNS void
    LANGUAGE sql VOLATILE
    AS $$
        INSERT INTO link_types (company_id, id, name)
        SELECT p_company, new_ulid(), name
        FROM unnest(ARRAY['Contract of', 'Bill or invoice for', 'Receipt for', 'Permit or licence of',
                          'Report on', 'Letter to or from', 'About']) name
    $$;
REVOKE ALL ON FUNCTION add_link_type_presets(varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION add_link_type_presets(varchar) TO recordant_console;
GRANT INSERT (company_id, id, name) ON link_types TO recordant_console;
CREATE POLICY console_presets ON link_types
    FOR INSERT TO recordant_console
    WITH CHECK (true);

-- As in 0040, with the Link types.
CREATE OR REPLACE FUNCTION add_presets(p_company varchar(26)) RETURNS void
    LANGUAGE plpgsql VOLATILE
    AS $$
DECLARE
    staff varchar(26) := new_ulid();
    viewer varchar(26) := new_ulid();
    general varchar(26) := new_ulid();
BEGIN
    INSERT INTO roles (company_id, id, name, abilities, preset) VALUES
        (p_company, new_ulid(), 'Admin', ARRAY['use', 'download', 'export', 'admin', 'inbox_review'], 'admin'),
        (p_company, staff, 'Staff', ARRAY['use', 'download'], 'staff'),
        (p_company, viewer, 'Viewer', ARRAY['use'], 'viewer');
    INSERT INTO folders (company_id, id, name) VALUES (p_company, general, 'General');
    INSERT INTO folder_grants (company_id, id, folder_id, role_id, level) VALUES
        (p_company, new_ulid(), general, staff, 'contribute'),
        (p_company, new_ulid(), general, viewer, 'view');
    PERFORM add_document_type_presets(p_company);
    PERFORM add_link_type_presets(p_company);
END
$$;

-- 4. Companies there already. Forced row-level security hides company rows
--    from the schema owner who runs migrations, so it is lifted for this
--    transaction alone (as in 0025).
ALTER TABLE companies NO FORCE ROW LEVEL SECURITY;
ALTER TABLE link_types NO FORCE ROW LEVEL SECURITY;
SELECT add_link_type_presets(id) FROM companies;
ALTER TABLE companies FORCE ROW LEVEL SECURITY;
ALTER TABLE link_types FORCE ROW LEVEL SECURITY;

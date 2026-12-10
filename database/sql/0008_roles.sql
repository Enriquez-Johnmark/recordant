-- Roles and abilities (W1.8, F1.7, D-054, D-092).
--
-- An ability is one thing a person may do in a company:
--   use           work in the company at all (pages, uploads, filing);
--   download      take original files away (D-054; without it, previews only);
--   export        start a bulk or folder export (D-033, D-090);
--   admin         run the company: people, roles and settings;
--   inbox_review  see and file everyone's Inbox items, not only one's own
--                 (D-092).
--
-- Abilities are grouped into roles, and each company has its own roles. A
-- new company gets three presets (Admin, Staff, Viewer) that it can change,
-- and it can add more. A person's role belongs to their membership, so the
-- same person can be an Admin in one company and a Viewer in another.
--
-- Until now memberships carried a fixed role name (owner, admin, member,
-- viewer). This migration gives every existing company the presets, moves
-- each membership to the matching one, and drops the old column.

-- 1. ULIDs made in the database, for rows that SQL creates (the presets). The
--    first 10 characters are the time in milliseconds, as in the framework's
--    ULIDs; the other 16 are 80 random bits taken from gen_random_uuid(),
--    skipping its fixed version and variant bits.
CREATE FUNCTION new_ulid() RETURNS varchar(26)
    LANGUAGE plpgsql VOLATILE
    AS $$
DECLARE
    alphabet constant text := '0123456789ABCDEFGHJKMNPQRSTVWXYZ';
    ms bigint := floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint;
    hex text := replace(gen_random_uuid()::text, '-', '');
    noise bytea := decode(substr(hex, 1, 12) || substr(hex, 21, 8), 'hex');
    result text := '';
    digit int;
BEGIN
    FOR i IN REVERSE 9..0 LOOP
        result := result || substr(alphabet, ((ms >> (5 * i)) & 31)::int + 1, 1);
    END LOOP;
    FOR i IN 0..15 LOOP
        digit := 0;
        FOR b IN 0..4 LOOP
            digit := digit * 2 + get_bit(noise, i * 5 + b);
        END LOOP;
        result := result || substr(alphabet, digit + 1, 1);
    END LOOP;
    RETURN result;
END
$$;
REVOKE ALL ON FUNCTION new_ulid() FROM PUBLIC;

-- 2. Roles: a company table like the others (ULID key, company in the key).
CREATE TABLE roles (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id         varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    name       text NOT NULL CHECK (name = btrim(name) AND length(name) BETWEEN 1 AND 60),
    abilities  text[] NOT NULL
               CHECK (abilities <@ ARRAY['use', 'download', 'export', 'admin', 'inbox_review']::text[]),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id)
);
CREATE UNIQUE INDEX roles_name_unique ON roles (company_id, lower(name));

-- 3. The presets, in one place. Called for each existing company below, and
--    by whatever creates companies (the staff console, W1.1; test fixtures).
CREATE FUNCTION add_preset_roles(p_company varchar(26)) RETURNS void
    LANGUAGE sql VOLATILE
    AS $$
    INSERT INTO roles (company_id, id, name, abilities) VALUES
        (p_company, new_ulid(), 'Admin', ARRAY['use', 'download', 'export', 'admin', 'inbox_review']),
        (p_company, new_ulid(), 'Staff', ARRAY['use', 'download']),
        (p_company, new_ulid(), 'Viewer', ARRAY['use']);
$$;
REVOKE ALL ON FUNCTION add_preset_roles(varchar) FROM PUBLIC;

-- 4. Each membership points at a role of its own company: the composite key
--    means it cannot point at another company's role, whatever the code does.
ALTER TABLE memberships ADD COLUMN role_id varchar(26);
ALTER TABLE memberships
    ADD CONSTRAINT memberships_role_fkey FOREIGN KEY (company_id, role_id) REFERENCES roles (company_id, id);
CREATE INDEX memberships_role_index ON memberships (company_id, role_id);

-- 5. Move existing memberships to the presets. Forced row-level security
--    hides company rows from the schema owner who runs migrations, so lift
--    the forcing for this transaction only and put it back below; nothing
--    else can see the tables in between.
ALTER TABLE companies NO FORCE ROW LEVEL SECURITY;
ALTER TABLE memberships NO FORCE ROW LEVEL SECURITY;

SELECT add_preset_roles(id) FROM companies;

UPDATE memberships m
SET role_id = r.id
FROM roles r
WHERE r.company_id = m.company_id
  AND r.name = CASE m.role WHEN 'owner' THEN 'Admin' WHEN 'admin' THEN 'Admin' WHEN 'member' THEN 'Staff' ELSE 'Viewer' END;

ALTER TABLE memberships ALTER COLUMN role_id SET NOT NULL;
ALTER TABLE memberships DROP COLUMN role;

ALTER TABLE companies FORCE ROW LEVEL SECURITY;
ALTER TABLE memberships FORCE ROW LEVEL SECURITY;

-- 6. Row-level security and grants, as for every company table. The web app
--    reads roles and, for company admins (W7.1), creates, renames, changes
--    and removes them; a role still in use cannot be removed (the key above).
ALTER TABLE roles ENABLE ROW LEVEL SECURITY;
ALTER TABLE roles FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON roles TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, INSERT, UPDATE, DELETE ON roles TO recordant_app;

-- Projects (W6.2, D-120, D-164): the work a company's Documents belong to.
-- As with Contacts (0038), deleting marks a Project (D-069), so the Links of
-- W6.3 can say what they pointed to, and an admin can bring it back.

CREATE TABLE projects (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    name text NOT NULL,
    -- The company's own number for it, such as 2026-014 or a case number.
    code text,
    -- The main Contact, at most one. It stays when that Contact is deleted.
    contact_id varchar(26),
    status text NOT NULL DEFAULT 'active',
    starts_on date,
    ends_on date,
    -- Counts the changes, so a save from an older page is refused.
    revision integer NOT NULL DEFAULT 1,
    created_by bigint NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    deleted_by bigint REFERENCES users (id),
    deleted_at timestamptz,
    PRIMARY KEY (company_id, id),
    CONSTRAINT projects_main_contact FOREIGN KEY (company_id, contact_id) REFERENCES contacts (company_id, id),
    CONSTRAINT projects_name_is_tidy CHECK (text_is_tidy(name, 200)),
    CONSTRAINT projects_code_is_tidy CHECK (text_is_tidy(code, 40)),
    CONSTRAINT projects_status_is_known CHECK (status IN ('active', 'on_hold', 'closed')),
    CONSTRAINT projects_days_are_real CHECK (
        starts_on BETWEEN DATE '1900-01-01' AND DATE '2100-12-31'
        AND ends_on BETWEEN DATE '1900-01-01' AND DATE '2100-12-31'),
    CONSTRAINT projects_end_after_they_start CHECK (ends_on >= starts_on),
    CONSTRAINT projects_deleted_by_someone CHECK ((deleted_at IS NULL) = (deleted_by IS NULL))
);

-- A deleted Project gives its code back.
CREATE UNIQUE INDEX projects_one_code ON projects (company_id, lower(code)) WHERE deleted_at IS NULL;
CREATE INDEX projects_by_contact ON projects (company_id, contact_id);

ALTER TABLE projects ENABLE ROW LEVEL SECURITY;
ALTER TABLE projects FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON projects TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

-- Who added it and when never change.
GRANT SELECT, INSERT ON projects TO recordant_app;
GRANT UPDATE (name, code, contact_id, status, starts_on, ends_on, revision, updated_at,
              deleted_by, deleted_at) ON projects TO recordant_app;
GRANT SELECT, DELETE ON projects TO recordant_purge;

-- What the company calls its Projects: Matter and Matters, for example. Both
-- are empty until an admin chooses, and an industry pack may set them (W13.1).
ALTER TABLE companies
    ADD COLUMN project_word text,
    ADD COLUMN project_words text,
    ADD CONSTRAINT companies_project_word_is_tidy CHECK (text_is_tidy(project_word, 30)),
    ADD CONSTRAINT companies_project_words_are_tidy CHECK (text_is_tidy(project_words, 30)),
    ADD CONSTRAINT companies_project_word_has_both CHECK ((project_word IS NULL) = (project_words IS NULL));
GRANT UPDATE (project_word, project_words) ON companies TO recordant_app;

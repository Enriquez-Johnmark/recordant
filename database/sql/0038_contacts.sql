-- Contacts (W6.1, D-120, D-163): the organisations, people and agencies a
-- company deals with, and who to ask for there. A Contact is never removed
-- from here by the app: deleting marks it (D-069), so the Links of W6.3 can
-- say what they pointed to, and an admin can bring it back.

CREATE TABLE contacts (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    name text NOT NULL,
    kind text NOT NULL,
    -- What it is to the company: either, both or neither.
    client boolean NOT NULL DEFAULT false,
    supplier boolean NOT NULL DEFAULT false,
    -- Digits only: 9, or 9 and the branch as 5, so that 000 and 00000, the
    -- head office either way, are one TIN. A person's is sensitive personal
    -- information: only those who may change Contacts are given it.
    tin text,
    address text,
    email text,
    phone text,
    -- Counts the changes, so a save from an older page is refused.
    revision integer NOT NULL DEFAULT 1,
    -- The import it came in, as that import's Activity log entry names it.
    import_batch varchar(26) CHECK (import_batch ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    created_by bigint NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    deleted_by bigint REFERENCES users (id),
    deleted_at timestamptz,
    PRIMARY KEY (company_id, id),
    CONSTRAINT contacts_name_is_tidy CHECK (text_is_tidy(name, 200)),
    CONSTRAINT contacts_kind_is_known CHECK (kind IN ('organisation', 'person', 'agency')),
    CONSTRAINT contacts_tin_is_digits CHECK (tin ~ '^[0-9]{9}([0-9]{5})?$'),
    CONSTRAINT contacts_address_is_tidy CHECK (text_is_tidy(address, 500)),
    CONSTRAINT contacts_email_is_tidy CHECK (text_is_tidy(email, 255)),
    CONSTRAINT contacts_phone_is_tidy CHECK (text_is_tidy(phone, 50)),
    CONSTRAINT contacts_deleted_by_someone CHECK ((deleted_at IS NULL) = (deleted_by IS NULL))
);

CREATE TABLE contact_people (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    contact_id varchar(26) NOT NULL,
    -- Their order on the Contact, from 1. The limit is 20 of them.
    place smallint NOT NULL,
    name text NOT NULL,
    job text,
    email text,
    phone text,
    PRIMARY KEY (company_id, id),
    CONSTRAINT contact_people_of_a_contact
        FOREIGN KEY (company_id, contact_id) REFERENCES contacts (company_id, id) ON DELETE CASCADE,
    CONSTRAINT contact_people_one_a_place UNIQUE (company_id, contact_id, place),
    CONSTRAINT contact_people_at_most_twenty CHECK (place BETWEEN 1 AND 20),
    CONSTRAINT contact_people_name_is_tidy CHECK (text_is_tidy(name, 200)),
    CONSTRAINT contact_people_job_is_tidy CHECK (text_is_tidy(job, 100)),
    CONSTRAINT contact_people_email_is_tidy CHECK (text_is_tidy(email, 255)),
    CONSTRAINT contact_people_phone_is_tidy CHECK (text_is_tidy(phone, 50))
);

ALTER TABLE contacts ENABLE ROW LEVEL SECURITY;
ALTER TABLE contacts FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON contacts TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
ALTER TABLE contact_people ENABLE ROW LEVEL SECURITY;
ALTER TABLE contact_people FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON contact_people TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

-- Who added it, when and in which import never change.
GRANT SELECT, INSERT ON contacts TO recordant_app;
GRANT UPDATE (name, kind, client, supplier, tin, address, email, phone, revision, updated_at,
              deleted_by, deleted_at) ON contacts TO recordant_app;
GRANT SELECT, INSERT, DELETE ON contact_people TO recordant_app;
GRANT SELECT, DELETE ON contacts, contact_people TO recordant_purge;

-- Saved filters (W2.12, D-160). A person keeps the Folder list's filters and
-- order under a name, for themselves until they share it with everyone in
-- the company. It names no Folder: it works in whichever one is open. The
-- built-in filters are in the code, so every company has them.

CREATE TABLE saved_filters (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    name text NOT NULL,
    -- What it looks for and the order, under the names the page's address
    -- uses; only what is set.
    asked jsonb NOT NULL,
    -- Who saved it. A shared one outlives their membership.
    owner_id bigint,
    -- The one person it is for; nobody once it is shared. A private one goes
    -- when its owner leaves the company.
    private_to bigint,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    CONSTRAINT saved_filters_name_is_tidy CHECK (text_is_tidy(name, 100)),
    CONSTRAINT saved_filters_ask_for_something
        CHECK (jsonb_typeof(asked) = 'object' AND asked <> '{}' AND octet_length(asked::text) <= 16384),
    -- Holds for a missing owner too: when a person leaves, owner_id may be
    -- emptied a moment before their private rows go.
    CONSTRAINT saved_filters_private_to_the_owner CHECK (private_to = owner_id),
    CONSTRAINT saved_filters_owner_works_here
        FOREIGN KEY (company_id, owner_id) REFERENCES memberships (company_id, user_id)
        ON DELETE SET NULL (owner_id),
    CONSTRAINT saved_filters_private_goes_with_the_person
        FOREIGN KEY (company_id, private_to) REFERENCES memberships (company_id, user_id)
        ON DELETE CASCADE
);
CREATE INDEX saved_filters_owner_index ON saved_filters (company_id, owner_id);
CREATE INDEX saved_filters_private_index ON saved_filters (company_id, private_to);
-- Everyone sees the shared ones, so two of them never read the same. Two
-- private ones may, even of one person: a refusal would tell an admin who
-- unshares a filter of one its owner keeps to themselves.
CREATE UNIQUE INDEX saved_filters_one_shared_name ON saved_filters (company_id, lower(name))
    WHERE private_to IS NULL;

ALTER TABLE saved_filters ENABLE ROW LEVEL SECURITY;
ALTER TABLE saved_filters FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON saved_filters TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

-- Whose it is never changes.
GRANT SELECT, INSERT, DELETE ON saved_filters TO recordant_app;
GRANT UPDATE (name, asked, private_to, updated_at) ON saved_filters TO recordant_app;
GRANT SELECT, DELETE ON saved_filters TO recordant_purge;

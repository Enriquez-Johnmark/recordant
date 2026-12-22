-- Related documents (W9.2, D-040, D-166): two Documents joined by what one is
-- to the other, such as an amendment that amends a contract. It says nothing
-- about either: both keep their Versions, state and Folder. The row reads
-- from the Document that amends, replaces or is attached to the other; a page
-- shows it from its own side. Who sees one is decided by both Folders, so
-- it is read only with folder_access() joined for the other Document
-- (src/access.rs).

CREATE TABLE document_relations (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    kind text NOT NULL,
    from_id varchar(26) NOT NULL,
    to_id varchar(26) NOT NULL,
    created_by bigint NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    CONSTRAINT document_relations_kind_is_known CHECK (kind IN ('amends', 'replaces', 'attachment_of')),
    CONSTRAINT document_relations_join_two CHECK (from_id <> to_id),
    -- A permanent delete takes a Document's relations with it (D-155).
    CONSTRAINT document_relations_from
        FOREIGN KEY (company_id, from_id) REFERENCES documents (company_id, id) ON DELETE CASCADE,
    CONSTRAINT document_relations_to
        FOREIGN KEY (company_id, to_id) REFERENCES documents (company_id, id) ON DELETE CASCADE
);

-- One of a kind between two Documents, whichever way it reads: they never
-- both amend each other.
CREATE UNIQUE INDEX document_relations_one_of_a_kind
    ON document_relations (company_id, kind, least(from_id, to_id), greatest(from_id, to_id));
CREATE INDEX document_relations_by_from ON document_relations (company_id, from_id);
CREATE INDEX document_relations_by_to ON document_relations (company_id, to_id);

ALTER TABLE document_relations ENABLE ROW LEVEL SECURITY;
ALTER TABLE document_relations FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON document_relations TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

-- Added and removed, never changed.
GRANT SELECT, INSERT, DELETE ON document_relations TO recordant_app;
GRANT SELECT, DELETE ON document_relations TO recordant_purge;

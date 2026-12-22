-- Attaching a file on a Contact's or a Project's page (W6.4, D-113, D-120,
-- D-180), and the Folder each Document type starts with there.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- 1. The Folder a file of a type is filed in unless another is chosen; none
--    for most. It gives nobody access.
CREATE TABLE document_type_folders (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    type_id varchar(26) NOT NULL,
    folder_id varchar(26) NOT NULL,
    PRIMARY KEY (company_id, type_id),
    CONSTRAINT document_type_folders_type
        FOREIGN KEY (company_id, type_id) REFERENCES document_types (company_id, id) ON DELETE CASCADE,
    CONSTRAINT document_type_folders_folder
        FOREIGN KEY (company_id, folder_id) REFERENCES folders (company_id, id) ON DELETE CASCADE
);
CREATE INDEX document_type_folders_by_folder ON document_type_folders (company_id, folder_id);

-- 2. Where an upload goes once it is checked: filed with this type, in this
--    Folder, with this Link. An upload without one is for the Inbox or a new
--    Version. A type or Folder deleted meanwhile leaves the file for the
--    Inbox.
CREATE TABLE upload_attachments (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    upload_id varchar(26) NOT NULL,
    document_type_id varchar(26),
    folder_id varchar(26),
    link_type_id varchar(26) NOT NULL,
    contact_id varchar(26),
    project_id varchar(26),
    PRIMARY KEY (company_id, upload_id),
    CONSTRAINT upload_attachments_join_one CHECK (num_nonnulls(contact_id, project_id) = 1),
    -- A permanent delete takes the upload, and this with it (D-155).
    CONSTRAINT upload_attachments_upload
        FOREIGN KEY (company_id, upload_id) REFERENCES uploads (company_id, id) ON DELETE CASCADE,
    CONSTRAINT upload_attachments_document_type
        FOREIGN KEY (company_id, document_type_id) REFERENCES document_types (company_id, id)
        ON DELETE SET NULL (document_type_id),
    CONSTRAINT upload_attachments_folder
        FOREIGN KEY (company_id, folder_id) REFERENCES folders (company_id, id)
        ON DELETE SET NULL (folder_id),
    CONSTRAINT upload_attachments_link_type
        FOREIGN KEY (company_id, link_type_id) REFERENCES link_types (company_id, id),
    CONSTRAINT upload_attachments_contact
        FOREIGN KEY (company_id, contact_id) REFERENCES contacts (company_id, id),
    CONSTRAINT upload_attachments_project
        FOREIGN KEY (company_id, project_id) REFERENCES projects (company_id, id)
);
CREATE INDEX upload_attachments_by_contact
    ON upload_attachments (company_id, contact_id) WHERE contact_id IS NOT NULL;
CREATE INDEX upload_attachments_by_project
    ON upload_attachments (company_id, project_id) WHERE project_id IS NOT NULL;

ALTER TABLE document_type_folders ENABLE ROW LEVEL SECURITY;
ALTER TABLE document_type_folders FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON document_type_folders TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
ALTER TABLE upload_attachments ENABLE ROW LEVEL SECURITY;
ALTER TABLE upload_attachments FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON upload_attachments TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

GRANT SELECT, INSERT, DELETE ON document_type_folders TO recordant_app;
GRANT UPDATE (folder_id) ON document_type_folders TO recordant_app;
GRANT SELECT, DELETE ON document_type_folders TO recordant_purge;
-- Where a file was sent never changes.
GRANT SELECT, INSERT ON upload_attachments TO recordant_app;
GRANT SELECT, DELETE ON upload_attachments TO recordant_purge;

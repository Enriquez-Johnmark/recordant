-- What the main pages look for in a company with 100,000 Documents, found
-- through an index instead of read from the whole table (Q5, D-174;
-- scripts/large-database.sh checks it).
--
-- squawk-ignore-file require-concurrent-index-creation
-- An index built the usual way holds up writes while it is built. There is
-- no live service yet (CT-08); from then on, build one `online`.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- How many Documents each Folder holds, beside its name in the tree: counted
-- from the index alone.
CREATE INDEX documents_in_folder_index ON documents (company_id, folder_id) WHERE trashed_at IS NULL;

-- The Inbox: Documents not filed yet, uploads that are no Document yet, and
-- the upload each Document came from.
CREATE INDEX documents_inbox_index ON documents (company_id, id) WHERE status = 'inbox';
CREATE INDEX uploads_waiting_index ON uploads (company_id, id) WHERE document_id IS NULL;
CREATE INDEX uploads_by_document ON uploads (company_id, document_id) WHERE document_id IS NOT NULL;

-- The Activity page asked for a rare kind of entry, such as changes to
-- people's roles, without going through the whole log.
CREATE INDEX activity_log_by_action ON activity_log (company_id, action);

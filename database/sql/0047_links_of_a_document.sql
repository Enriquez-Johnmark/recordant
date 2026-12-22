-- The Links of one Document (W6.3, W6.4, Q5). The two unique indexes that
-- start with the Document each leave out half of the Links, so neither
-- serves a query for all of them: with 100,000 Documents, opening one read
-- every Link of the company.
--
-- squawk-ignore-file require-concurrent-index-creation
-- An index built the usual way holds up writes while it is built. There is
-- no live service yet (CT-08); from then on, build one `online`.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

CREATE INDEX document_links_by_document ON document_links (company_id, document_id);

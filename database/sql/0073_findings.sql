-- What was found on the pages of a file (W14.5, D-218): the reference number
-- in a QR code or barcode, and line items. They are proposals. What is used
-- of them, someone who can change the Document has confirmed.
--
-- squawk-ignore-file prefer-bigint-over-int
-- A page is counted as in page_texts.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

CREATE TABLE version_findings (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    version_id varchar(26) NOT NULL,
    -- When the text of the file was read: once it is read again, it is
    -- looked at again.
    text_of timestamptz NOT NULL,
    -- The number, the page its code is on, and whether that is a QR code or
    -- one like it, and not a barcode.
    reference text CHECK (length(reference) BETWEEN 1 AND 100),
    reference_page integer CHECK (reference_page > 0),
    reference_square boolean,
    -- As `Lines` in src/findings/lines.rs says.
    lines jsonb CHECK (jsonb_typeof(lines) = 'object' AND length(lines::text) <= 3000000),
    lines_state text CHECK (lines_state IN ('proposed', 'confirmed', 'refused')),
    decided_by bigint REFERENCES users (id),
    decided_at timestamptz,
    PRIMARY KEY (company_id, version_id),
    FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id) ON DELETE CASCADE,
    CONSTRAINT version_findings_reference_whole CHECK (
        (reference IS NULL) = (reference_page IS NULL) AND (reference IS NULL) = (reference_square IS NULL)),
    CONSTRAINT version_findings_lines_have_a_state CHECK ((lines IS NULL) = (lines_state IS NULL)),
    CONSTRAINT version_findings_someone_decided CHECK (
        (coalesce(lines_state, 'proposed') = 'proposed') = (decided_at IS NULL)
        AND (decided_by IS NULL) = (decided_at IS NULL))
);
ALTER TABLE version_findings ENABLE ROW LEVEL SECURITY;
ALTER TABLE version_findings FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON version_findings TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

-- The web app answers for someone, and changes nothing that was found.
GRANT SELECT, UPDATE (lines_state, decided_by, decided_at) ON version_findings TO recordant_app;
GRANT SELECT, INSERT, UPDATE (text_of, reference, reference_page, reference_square, lines, lines_state, decided_by, decided_at)
    ON version_findings TO recordant_worker;
GRANT SELECT ON version_findings TO recordant_purge;
CREATE TRIGGER version_findings_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON version_findings
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

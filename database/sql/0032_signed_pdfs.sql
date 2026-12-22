-- Signed PDFs left untouched (W2.11, D-159). A digitally signed PDF is never
-- rewritten: any change breaks its signature (D-031). The worker looks for a
-- signature when the file arrives and says so with the Original file, which
-- never changes (0020), so neither does the mark.
--
-- True: a signature is in the file. False: none is. Empty: a PDF nobody
-- checked, such as every one from before this, which is treated as signed;
-- and every other kind of file, where the question is not asked.
ALTER TABLE original_files
    ADD COLUMN digitally_signed boolean,
    ADD CONSTRAINT original_files_only_pdfs_are_checked_for_signatures
        CHECK (digitally_signed IS NULL OR media_type = 'application/pdf');

-- No PDF is made from a signed or unchecked one, so its text can only go in
-- a sidecar and never in an OCR layer inside a copy of the file (D-049).
CREATE FUNCTION no_pdf_from_a_signed_pdf() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.media_type ILIKE '%pdf%' AND EXISTS (
        SELECT 1 FROM original_files o
        WHERE o.company_id = NEW.company_id AND o.version_id = NEW.version_id
          AND o.media_type = 'application/pdf' AND o.digitally_signed IS DISTINCT FROM false
    ) THEN
        RAISE EXCEPTION 'no PDF is made from a signed or unchecked PDF'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION no_pdf_from_a_signed_pdf() FROM PUBLIC;
CREATE TRIGGER derived_files_leave_signed_pdfs_alone
    BEFORE INSERT ON derived_files
    FOR EACH ROW EXECUTE FUNCTION no_pdf_from_a_signed_pdf();

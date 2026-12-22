-- Details and details history (W2.5, D-156, D-071, D-043). The standard
-- details every Document can have are typed columns: the document date and
-- reference it already had, and now an amount with its currency, an expiry
-- date and an event date. The history is the Activity log, so there is no
-- table for it; each Document counts the changes to its details, so two
-- people editing at once cannot overwrite each other unseen.

-- 1. The new columns. An amount is an exact decimal, never floating point,
--    and is refused rather than rounded: `numeric` with a check, because
--    `numeric(17,2)` would round 1.234 without a word. NaN and infinity are
--    greater than any limit, so the check refuses them too. The currencies
--    are those of src/document_types.rs.
ALTER TABLE documents
    ADD COLUMN amount numeric,
    ADD COLUMN currency text,
    ADD COLUMN expiry_date date,
    ADD COLUMN event_date date,
    ADD COLUMN details_revision integer NOT NULL DEFAULT 0,
    ADD CONSTRAINT documents_amount_is_exact
        CHECK (amount = round(amount, 2) AND abs(amount) < 1000000000000000),
    ADD CONSTRAINT documents_amount_has_a_currency
        CHECK ((amount IS NULL) = (currency IS NULL)),
    ADD CONSTRAINT documents_currency_is_known
        CHECK (currency IN ('PHP', 'USD', 'EUR', 'JPY', 'SGD', 'HKD', 'CNY', 'AUD', 'GBP')),
    ADD CONSTRAINT documents_expiry_date_in_range
        CHECK (expiry_date BETWEEN DATE '1900-01-01' AND DATE '2100-12-31'),
    ADD CONSTRAINT documents_event_date_in_range
        CHECK (event_date BETWEEN DATE '1900-01-01' AND DATE '2100-12-31');

-- 2. The details that existed before are checked when they are written, not
--    in a constraint: one stored before this rule must not stop its Document
--    from being moved. The revision is the database's own count, whatever a
--    statement sets it to: one more whenever a detail changes.
CREATE FUNCTION check_the_details() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.reference IS NOT NULL
       AND (TG_OP = 'INSERT' OR NEW.reference IS DISTINCT FROM OLD.reference)
       AND (NEW.reference <> btrim(NEW.reference) OR char_length(NEW.reference) NOT BETWEEN 1 AND 255) THEN
        RAISE EXCEPTION 'a reference has 1 to 255 characters and no space at either end'
            USING ERRCODE = 'check_violation';
    END IF;
    IF NEW.document_date IS NOT NULL
       AND (TG_OP = 'INSERT' OR NEW.document_date IS DISTINCT FROM OLD.document_date)
       AND NEW.document_date NOT BETWEEN DATE '1900-01-01' AND DATE '2100-12-31' THEN
        RAISE EXCEPTION 'a document date is from 1900 to 2100'
            USING ERRCODE = 'check_violation';
    END IF;
    IF NEW.status = 'filed'
       AND (TG_OP = 'INSERT' OR NEW.title IS DISTINCT FROM OLD.title)
       AND (NEW.title <> btrim(NEW.title) OR char_length(NEW.title) NOT BETWEEN 1 AND 255) THEN
        RAISE EXCEPTION 'a title has 1 to 255 characters and no space at either end'
            USING ERRCODE = 'check_violation';
    END IF;

    IF TG_OP = 'INSERT' THEN
        NEW.details_revision := 0;
    ELSIF (NEW.title, NEW.document_type_id, NEW.reference, NEW.document_date, NEW.amount,
           NEW.currency, NEW.expiry_date, NEW.event_date, NEW.type_details)
          IS DISTINCT FROM
          (OLD.title, OLD.document_type_id, OLD.reference, OLD.document_date, OLD.amount,
           OLD.currency, OLD.expiry_date, OLD.event_date, OLD.type_details) THEN
        NEW.details_revision := OLD.details_revision + 1;
    ELSE
        NEW.details_revision := OLD.details_revision;
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER documents_check_details
    BEFORE INSERT OR UPDATE ON documents
    FOR EACH ROW EXECUTE FUNCTION check_the_details();

-- Trigger functions run as triggers only.
REVOKE ALL ON FUNCTION check_the_details() FROM PUBLIC;

-- 3. A Folder's list is filtered by range on each of these (D-071), always
--    within one company and Folder.
CREATE INDEX documents_document_date_index ON documents (company_id, folder_id, document_date);
CREATE INDEX documents_expiry_date_index ON documents (company_id, folder_id, expiry_date);
CREATE INDEX documents_event_date_index ON documents (company_id, folder_id, event_date);
CREATE INDEX documents_amount_index ON documents (company_id, folder_id, currency, amount);

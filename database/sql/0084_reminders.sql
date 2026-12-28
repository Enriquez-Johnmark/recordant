-- Reminders (W10.2, D-229): of the day a Document expires, some days before,
-- and of the day it is to be looked at again.
-- Validated in 0085, so that this one holds nobody up.
-- Days are at most 365, and two checks of notifications make room for wider ones.
-- squawk-ignore-file prefer-bigint-over-int, ban-drop-constraint
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. The day someone should look at a Document again. It is one of its
--    details, so changing it counts as one (D-156).
ALTER TABLE documents ADD COLUMN review_date date
    CONSTRAINT documents_review_date_in_range CHECK (review_date BETWEEN DATE '1900-01-01' AND DATE '2100-12-31');

CREATE OR REPLACE FUNCTION check_the_details() RETURNS trigger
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
           NEW.currency, NEW.expiry_date, NEW.event_date, NEW.review_date, NEW.type_details,
           NEW.paper_original, NEW.paper_location, NEW.paper_keeper, NEW.sensitivity)
          IS DISTINCT FROM
          (OLD.title, OLD.document_type_id, OLD.reference, OLD.document_date, OLD.amount,
           OLD.currency, OLD.expiry_date, OLD.event_date, OLD.review_date, OLD.type_details,
           OLD.paper_original, OLD.paper_location, OLD.paper_keeper, OLD.sensitivity) THEN
        NEW.details_revision := OLD.details_revision + 1;
    ELSE
        NEW.details_revision := OLD.details_revision;
    END IF;
    RETURN NEW;
END
$$;

-- 2. How many days before the expiry date the Documents of a type are
--    reminded of, the longest first; none for never.
ALTER TABLE document_types ADD COLUMN remind_days integer[] NOT NULL DEFAULT '{30}'
    CONSTRAINT document_types_remind_days_make_sense CHECK (
        cardinality(remind_days) <= 3 AND array_position(remind_days, NULL) IS NULL
        AND 0 <= ALL (remind_days) AND 365 >= ALL (remind_days));
GRANT INSERT (remind_days), UPDATE (remind_days) ON document_types TO recordant_app;

-- 3. What was reminded of, so that nobody is reminded twice: of this day,
--    this many days before.
CREATE TABLE reminders (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    document_id varchar(26) NOT NULL,
    kind text NOT NULL CONSTRAINT reminders_kind_is_known CHECK (kind IN ('expiry', 'review')),
    day date NOT NULL,
    days_before integer NOT NULL,
    PRIMARY KEY (company_id, document_id, kind),
    CONSTRAINT reminders_document
        FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id) ON DELETE CASCADE
);
ALTER TABLE reminders ENABLE ROW LEVEL SECURITY;
ALTER TABLE reminders FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON reminders TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, INSERT, UPDATE (day, days_before) ON reminders TO recordant_app;
GRANT SELECT, DELETE ON reminders TO recordant_purge;
CREATE TRIGGER reminders_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON reminders
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 4. The notification of one says which day it is of, so that it goes when
--    the Document gets another.
ALTER TABLE notifications ADD COLUMN day date;
ALTER TABLE notifications DROP CONSTRAINT notifications_kind_is_known, DROP CONSTRAINT notifications_name_the_version;
ALTER TABLE notifications
    ADD CONSTRAINT notifications_kind_is_known CHECK (
        kind IN ('filed', 'version_added', 'version_official', 'version_withdrawn', 'expiry', 'review')) NOT VALID,
    ADD CONSTRAINT notifications_name_the_version CHECK ((version_id IS NOT NULL) = (kind LIKE 'version%')) NOT VALID,
    ADD CONSTRAINT notifications_name_the_day CHECK ((day IS NOT NULL) = (kind IN ('expiry', 'review'))) NOT VALID;
GRANT INSERT (day) ON notifications TO recordant_app;

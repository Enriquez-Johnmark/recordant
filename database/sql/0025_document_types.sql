-- Document types: presets and custom types (W2.3, D-153, D-023, D-024,
-- D-071). Every company has its own Document types: its copies of the 22
-- general presets, each with a preset key that never changes, and any it
-- adds. A type has its own fields, and a Document keeps the values of its
-- type's fields as JSON keyed by each field's id. The database refuses a
-- key that is not a field of the Document's type and a value of the wrong
-- shape, whatever the code does.
--
-- Checks that read a company's other rows (the limits, a clash of names)
-- run for custom types and fields only. The staff console adds the presets
-- of a new company and may not read these tables; the presets are fixed
-- (their keys are listed below, one each per company) and known apart.

-- 1. A tidy list of names: no blanks, no spaces at either end, at most 100
--    characters each, none twice whatever the capitals, at most `most`.
CREATE FUNCTION names_are_tidy(items text[], most integer) RETURNS boolean
    LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    AS $$
        SELECT cardinality(items) <= most
           AND array_position(items, NULL) IS NULL
           AND NOT EXISTS (SELECT 1 FROM unnest(items) i
                           WHERE i <> btrim(i) OR char_length(i) NOT BETWEEN 1 AND 100)
           AND (SELECT count(DISTINCT lower(i)) FROM unnest(items) i) = cardinality(items)
    $$;

-- 2. Document types. Names are unique within a company whatever the
--    capitals; aliases (D-023: "OR" for Payment Receipt) are checked
--    against every other type's name and aliases below.
CREATE TABLE document_types (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    preset_key text CHECK (preset_key IN (
        'sales_invoice', 'purchase_invoice', 'payment_receipt', 'bir_2307', 'tax_return',
        'tax_payment', 'financial_statements', 'books_of_accounts', 'bir_notice',
        'bank_statement', 'bir_registration', 'dti_business_name', 'sec_registration',
        'sec_gis', 'permit_licence', 'government_employer', 'employee_document', 'contract',
        'notarized_document', 'correspondence', 'bond_insurance', 'supporting_document')),
    name text NOT NULL CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 100),
    aliases text[] NOT NULL DEFAULT '{}' CHECK (names_are_tidy(aliases, 10)),
    default_file_as text NOT NULL DEFAULT 'official' CHECK (default_file_as IN ('official', 'draft')),
    retired_at timestamptz,
    created_by bigint REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id)
);
CREATE UNIQUE INDEX document_types_one_name ON document_types (company_id, lower(name));
CREATE UNIQUE INDEX document_types_one_copy_of_each_preset
    ON document_types (company_id, preset_key) WHERE preset_key IS NOT NULL;

-- 3. A type's fields, in six kinds. A choice offers its options in order;
--    no other kind has options. A preset's fields carry a key too, so
--    later work (W4.5's TINs, reports) can find them whatever the label.
CREATE TABLE document_type_fields (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    type_id varchar(26) NOT NULL,
    preset_key text CHECK (preset_key ~ '^[a-z][a-z0-9_]{0,39}$'),
    label text NOT NULL CHECK (label = btrim(label) AND char_length(label) BETWEEN 1 AND 100),
    kind text NOT NULL CHECK (kind IN ('text', 'number', 'amount', 'date', 'choice', 'yes_no')),
    options text[] NOT NULL DEFAULT '{}' CHECK (names_are_tidy(options, 50)),
    position integer NOT NULL DEFAULT 0 CHECK (position >= 0),
    retired_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    CONSTRAINT document_type_fields_options_only_for_choices
        CHECK ((kind = 'choice') = (cardinality(options) > 0)),
    FOREIGN KEY (company_id, type_id) REFERENCES document_types (company_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX document_type_fields_one_label
    ON document_type_fields (company_id, type_id, lower(label));
CREATE UNIQUE INDEX document_type_fields_one_copy_of_each_preset
    ON document_type_fields (company_id, type_id, preset_key) WHERE preset_key IS NOT NULL;

-- 4. Writing a type. It keeps its id and preset key. A custom one counts
--    toward the company's 200, and no name or alias may name another type.
--    Changes to a company's types take turns, so two at once cannot both
--    take the same alias.
CREATE FUNCTION check_the_document_type() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    names text[];
    clash text;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF NEW.id <> OLD.id OR NEW.company_id <> OLD.company_id
           OR NEW.preset_key IS DISTINCT FROM OLD.preset_key THEN
            RAISE EXCEPTION 'a Document type keeps its id and preset'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
        IF NEW.name = OLD.name AND NEW.aliases = OLD.aliases THEN
            RETURN NEW;
        END IF;
    ELSIF NEW.preset_key IS NOT NULL THEN
        RETURN NEW;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtextextended('recordant.document_types:' || NEW.company_id, 0));
    IF TG_OP = 'INSERT'
       AND (SELECT count(*) FROM document_types t WHERE t.company_id = NEW.company_id) >= 200 THEN
        RAISE EXCEPTION 'a company has at most 200 Document types'
            USING ERRCODE = 'check_violation';
    END IF;

    IF lower(NEW.name) IN (SELECT lower(a) FROM unnest(NEW.aliases) a) THEN
        RAISE EXCEPTION 'an alias repeats the Document type''s name'
            USING ERRCODE = 'check_violation';
    END IF;
    names := ARRAY(SELECT lower(n) FROM unnest(NEW.name || NEW.aliases) n);
    SELECT n INTO clash
    FROM document_types t, unnest(t.name || t.aliases) n
    WHERE t.company_id = NEW.company_id AND t.id <> NEW.id AND lower(n) = ANY (names)
    LIMIT 1;
    IF FOUND THEN
        RAISE EXCEPTION 'another Document type is already called %', clash
            USING ERRCODE = 'unique_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER document_types_check
    BEFORE INSERT OR UPDATE ON document_types
    FOR EACH ROW EXECUTE FUNCTION check_the_document_type();

-- A preset is never deleted, and neither is a type in use: both are
-- retired instead. The purge role removes a company's data (D-101).
CREATE FUNCTION keep_document_types_in_use() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF current_user = 'recordant_purge' THEN
        RETURN OLD;
    END IF;
    IF OLD.preset_key IS NOT NULL THEN
        RAISE EXCEPTION 'a preset is never deleted; retire it instead'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF EXISTS (SELECT 1 FROM documents d
               WHERE d.company_id = OLD.company_id AND d.document_type_id = OLD.id) THEN
        RAISE EXCEPTION 'a Document type in use is never deleted; retire it instead'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN OLD;
END
$$;

CREATE TRIGGER document_types_keep_those_in_use
    BEFORE DELETE ON document_types
    FOR EACH ROW EXECUTE FUNCTION keep_document_types_in_use();

-- 5. Writing a field. It keeps its type and kind (a value written for one
--    kind never meets another), and a custom one counts toward its type's 40.
CREATE FUNCTION check_the_type_field() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF NEW.id <> OLD.id OR NEW.company_id <> OLD.company_id OR NEW.type_id <> OLD.type_id
           OR NEW.kind <> OLD.kind OR NEW.preset_key IS DISTINCT FROM OLD.preset_key THEN
            RAISE EXCEPTION 'a field keeps its type and kind'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW.preset_key IS NOT NULL THEN
        RETURN NEW;
    END IF;
    PERFORM pg_advisory_xact_lock(
        hashtextextended('recordant.document_type_fields:' || NEW.company_id || ':' || NEW.type_id, 0));
    IF (SELECT count(*) FROM document_type_fields f
        WHERE f.company_id = NEW.company_id AND f.type_id = NEW.type_id) >= 40 THEN
        RAISE EXCEPTION 'a Document type has at most 40 fields'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER document_type_fields_check
    BEFORE INSERT OR UPDATE ON document_type_fields
    FOR EACH ROW EXECUTE FUNCTION check_the_type_field();

CREATE FUNCTION keep_type_fields_in_use() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF current_user = 'recordant_purge' THEN
        RETURN OLD;
    END IF;
    IF OLD.preset_key IS NOT NULL THEN
        RAISE EXCEPTION 'a preset''s field is never deleted; retire it instead'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF EXISTS (SELECT 1 FROM documents d
               WHERE d.company_id = OLD.company_id AND d.document_type_id = OLD.type_id
                 AND d.type_details ? OLD.id) THEN
        RAISE EXCEPTION 'a field in use is never deleted; retire it instead'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN OLD;
END
$$;

CREATE TRIGGER document_type_fields_keep_those_in_use
    BEFORE DELETE ON document_type_fields
    FOR EACH ROW EXECUTE FUNCTION keep_type_fields_in_use();

-- 6. Whether a value fits a field (D-071, D-153): text up to 500
--    characters; numbers as exact decimals in text, never floating point;
--    an amount as an exact decimal with a currency; an ISO date; one of a
--    choice's options; yes or no.
CREATE FUNCTION type_detail_fits(kind text, options text[], value jsonb) RETURNS boolean
    LANGUAGE plpgsql IMMUTABLE PARALLEL SAFE
    AS $$
DECLARE
    s text;
BEGIN
    IF kind = 'yes_no' THEN
        RETURN jsonb_typeof(value) = 'boolean';
    END IF;
    IF kind = 'amount' THEN
        RETURN jsonb_typeof(value) = 'object'
           AND (SELECT array_agg(k ORDER BY k) FROM jsonb_object_keys(value) k) = ARRAY['amount', 'currency']
           AND jsonb_typeof(value -> 'amount') = 'string'
           AND (value ->> 'amount') ~ '^-?[0-9]{1,15}(\.[0-9]{1,2})?$'
           AND jsonb_typeof(value -> 'currency') = 'string'
           AND (value ->> 'currency') ~ '^[A-Z]{3}$';
    END IF;
    IF jsonb_typeof(value) <> 'string' THEN
        RETURN false;
    END IF;
    s := value #>> '{}';
    CASE kind
        WHEN 'text' THEN
            RETURN s = btrim(s) AND char_length(s) BETWEEN 1 AND 500;
        WHEN 'number' THEN
            RETURN s ~ '^-?[0-9]{1,15}(\.[0-9]{1,6})?$';
        WHEN 'choice' THEN
            RETURN s = ANY (options);
        WHEN 'date' THEN
            IF s !~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}$' THEN
                RETURN false;
            END IF;
            BEGIN
                RETURN to_char(s::date, 'YYYY-MM-DD') = s;
            EXCEPTION WHEN others THEN
                RETURN false;
            END;
        ELSE
            RETURN false;
    END CASE;
END
$$;

-- 7. Documents name their type and keep its fields' values. The type is
--    required once a Document is filed (below, after the spike's text is
--    moved over).
ALTER TABLE documents
    ADD COLUMN document_type_id varchar(26),
    ADD COLUMN type_details jsonb NOT NULL DEFAULT '{}'::jsonb,
    ADD CONSTRAINT documents_type_details_are_an_object CHECK (jsonb_typeof(type_details) = 'object'),
    ADD CONSTRAINT documents_type_fkey
        FOREIGN KEY (company_id, document_type_id) REFERENCES document_types (company_id, id);
CREATE INDEX documents_type_index ON documents (company_id, document_type_id);

-- Every key names a field of the Document's type. A type newly chosen is
-- not retired; a value newly written fits its field, and its field is not
-- retired. A value written before keeps standing when its field is retired
-- or its option taken out of offer (D-153).
CREATE FUNCTION check_the_type_details() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    type_changed boolean := TG_OP = 'INSERT' OR NEW.document_type_id IS DISTINCT FROM OLD.document_type_id;
    entry record;
    field record;
BEGIN
    IF jsonb_typeof(NEW.type_details) IS DISTINCT FROM 'object' THEN
        RAISE EXCEPTION 'a Document''s type details are a JSON object'
            USING ERRCODE = 'check_violation';
    END IF;
    IF NEW.document_type_id IS NULL THEN
        IF NEW.type_details <> '{}'::jsonb THEN
            RAISE EXCEPTION 'a Document without a type has no type details'
                USING ERRCODE = 'check_violation';
        END IF;
        RETURN NEW;
    END IF;
    IF type_changed AND EXISTS (
        SELECT 1 FROM document_types t
        WHERE t.company_id = NEW.company_id AND t.id = NEW.document_type_id AND t.retired_at IS NOT NULL) THEN
        RAISE EXCEPTION 'the Document type is retired'
            USING ERRCODE = 'check_violation';
    END IF;
    FOR entry IN SELECT * FROM jsonb_each(NEW.type_details) LOOP
        SELECT f.label, f.kind, f.options, f.retired_at INTO field
        FROM document_type_fields f
        WHERE f.company_id = NEW.company_id AND f.id = entry.key AND f.type_id = NEW.document_type_id;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'no field % on this Document type', entry.key
                USING ERRCODE = 'check_violation';
        END IF;
        IF NOT type_changed AND (OLD.type_details -> entry.key) IS NOT DISTINCT FROM entry.value THEN
            CONTINUE;
        END IF;
        IF field.retired_at IS NOT NULL THEN
            RAISE EXCEPTION 'the field % is retired', field.label
                USING ERRCODE = 'check_violation';
        END IF;
        IF NOT type_detail_fits(field.kind, field.options, entry.value) THEN
            RAISE EXCEPTION 'the value for % does not fit a field of kind %', field.label, field.kind
                USING ERRCODE = 'check_violation';
        END IF;
    END LOOP;
    RETURN NEW;
END
$$;

CREATE TRIGGER documents_check_type_details
    BEFORE INSERT OR UPDATE OF document_type_id, type_details ON documents
    FOR EACH ROW EXECUTE FUNCTION check_the_type_details();

-- 8. The presets as built (D-153; docs/planning/appendices/
--    document-type-catalogue.md). Fields are text unless a kind is given.
CREATE FUNCTION document_type_presets()
    RETURNS TABLE (preset_key text, name text, aliases text[], fields jsonb)
    LANGUAGE sql IMMUTABLE PARALLEL SAFE
    AS $$
        VALUES
        ('sales_invoice', 'Sales Invoice (issued)', '{}'::text[], '[
            {"key": "invoice_type", "label": "Invoice type", "kind": "choice", "options": ["Cash", "Charge", "Service", "Billing"]},
            {"key": "buyer_tin", "label": "Buyer TIN"},
            {"key": "vat", "label": "VAT", "kind": "amount"},
            {"key": "vat_class", "label": "VAT class", "kind": "choice", "options": ["VATable", "VAT-exempt", "Zero-rated"]},
            {"key": "branch_code", "label": "Branch code"}]'::jsonb),
        ('purchase_invoice', 'Invoice (purchase)', '{}', '[
            {"key": "supplier_tin", "label": "Supplier TIN"},
            {"key": "vat", "label": "VAT", "kind": "amount"},
            {"key": "vat_class", "label": "VAT class", "kind": "choice", "options": ["VATable", "VAT-exempt", "Zero-rated"]},
            {"key": "e_invoice", "label": "E-invoice", "kind": "yes_no"},
            {"key": "converted_or", "label": "Converted from an OR", "kind": "yes_no"}]'),
        ('payment_receipt', 'Payment Receipt (OR / CR / AR)',
            '{"Official Receipt", "OR", "Collection Receipt", "Acknowledgement Receipt"}', '[
            {"key": "receipt_kind", "label": "Receipt kind", "kind": "choice", "options": ["OR", "CR", "AR", "Other"]},
            {"key": "linked_invoice_no", "label": "Linked invoice no."},
            {"key": "not_valid_for_input_tax", "label": "Not valid for input tax", "kind": "yes_no"},
            {"key": "legacy_or", "label": "Legacy OR before 27 Apr 2024", "kind": "yes_no"}]'),
        ('bir_2307', 'BIR 2307', '{"2307"}', '[
            {"key": "direction", "label": "Direction", "kind": "choice", "options": ["Received", "Issued"]},
            {"key": "payor_tin", "label": "Payor TIN"},
            {"key": "payee_tin", "label": "Payee TIN"},
            {"key": "period_from", "label": "Period from", "kind": "date"},
            {"key": "period_to", "label": "Period to", "kind": "date"},
            {"key": "atc", "label": "ATC"},
            {"key": "income_payment", "label": "Income payment", "kind": "amount"},
            {"key": "tax_withheld", "label": "Tax withheld", "kind": "amount"}]'),
        ('tax_return', 'Tax Return / BIR Filing', '{}', '[
            {"key": "form_no", "label": "Form no.", "kind": "choice", "options": ["1601-C", "0619-E", "1601-EQ", "1604-C", "1604-E", "2550Q", "2551Q", "1701Q", "1701", "1702Q", "1702", "Other"]},
            {"key": "period", "label": "Period"},
            {"key": "filing_reference", "label": "Filing reference"},
            {"key": "date_filed", "label": "Date filed", "kind": "date"}]'),
        ('tax_payment', 'Tax Payment Proof', '{}', '[
            {"key": "form", "label": "Form"},
            {"key": "period", "label": "Period"},
            {"key": "channel", "label": "Channel"}]'),
        ('financial_statements', 'Financial Statements (AFS)', '{"AFS"}', '[
            {"key": "fy_end", "label": "FY end", "kind": "date"},
            {"key": "audited", "label": "Audited", "kind": "yes_no"},
            {"key": "auditor", "label": "Auditor"},
            {"key": "eafs_reference", "label": "eAFS reference"},
            {"key": "efast_reference", "label": "SEC eFAST reference"}]'),
        ('books_of_accounts', 'Books of Accounts', '{}', '[
            {"key": "book_type", "label": "Book type", "kind": "choice", "options": ["Journal", "Ledger", "Subsidiary"]},
            {"key": "format", "label": "Format", "kind": "choice", "options": ["Manual", "Loose-leaf", "CAS"]},
            {"key": "fiscal_year", "label": "Fiscal year"}]'),
        ('bir_notice', 'BIR Notice / Assessment', '{}', '[
            {"key": "notice_type", "label": "Notice type"},
            {"key": "date_received", "label": "Date received", "kind": "date"},
            {"key": "tax_type", "label": "Tax type"},
            {"key": "period", "label": "Period"},
            {"key": "response_deadline", "label": "Response deadline", "kind": "date"}]'),
        ('bank_statement', 'Bank Statement', '{}', '[
            {"key": "bank", "label": "Bank"},
            {"key": "account_last_4", "label": "Account (last 4 digits)"},
            {"key": "period_from", "label": "Period from", "kind": "date"},
            {"key": "period_to", "label": "Period to", "kind": "date"}]'),
        ('bir_registration', 'BIR Certificate of Registration (2303)', '{"COR", "2303"}', '[
            {"key": "tin", "label": "TIN"},
            {"key": "branch_code", "label": "Branch code"},
            {"key": "rdo", "label": "RDO"},
            {"key": "tax_types", "label": "Tax types"}]'),
        ('dti_business_name', 'DTI Business Name Certificate', '{}', '[
            {"key": "business_name", "label": "Business name"},
            {"key": "territorial_scope", "label": "Territorial scope", "kind": "choice", "options": ["Barangay", "City or Municipality", "Regional", "National"]}]'),
        ('sec_registration', 'SEC Registration Documents', '{}', '[
            {"key": "subtype", "label": "Subtype", "kind": "choice", "options": ["Certificate of Incorporation", "Articles", "By-laws", "Amendment", "Other"]},
            {"key": "sec_registration_no", "label": "SEC registration no."}]'),
        ('sec_gis', 'SEC General Information Sheet', '{"GIS"}', '[
            {"key": "year", "label": "Year", "kind": "number"},
            {"key": "annual_meeting_date", "label": "Annual meeting date", "kind": "date"},
            {"key": "date_filed", "label": "Date filed", "kind": "date"}]'),
        ('permit_licence', 'Permit / Licence', '{"Mayor''s Permit", "Business Permit"}', '[
            {"key": "subtype", "label": "Subtype", "kind": "choice", "options": ["Mayor''s or Business Permit", "Barangay Clearance", "FSIC", "Sanitary Permit", "PCAB Licence", "Professional Licence", "Other"]},
            {"key": "issuer", "label": "Issuer"}]'),
        ('government_employer', 'Government Employer Records', '{}', '[
            {"key": "agency", "label": "Agency", "kind": "choice", "options": ["SSS", "PhilHealth", "Pag-IBIG", "DOLE"]},
            {"key": "subtype", "label": "Subtype", "kind": "choice", "options": ["Registration", "Contribution or Remittance", "Annual register", "Other"]},
            {"key": "period", "label": "Period"}]'),
        ('employee_document', 'Employee Document', '{}', '[
            {"key": "employee", "label": "Employee"},
            {"key": "subtype", "label": "Subtype", "kind": "choice", "options": ["Contract", "Government ID", "Clearance", "Medical", "201 file item", "Payslip", "BIR 2316", "Other"]}]'),
        ('contract', 'Contract / Agreement', '{}', '[
            {"key": "parties", "label": "Parties"},
            {"key": "contract_type", "label": "Contract type", "kind": "choice", "options": ["Sales", "Supply", "Lease", "Employment", "Service", "Other"]},
            {"key": "start_date", "label": "Start date", "kind": "date"},
            {"key": "end_date", "label": "End date", "kind": "date"},
            {"key": "notarized", "label": "Notarized", "kind": "yes_no"}]'),
        ('notarized_document', 'Notarized Document (other)', '{}', '[
            {"key": "instrument_type", "label": "Instrument type"},
            {"key": "doc_no", "label": "Doc no."},
            {"key": "page_no", "label": "Page no."},
            {"key": "book_no", "label": "Book no."},
            {"key": "series_of", "label": "Series of"}]'),
        ('correspondence', 'Correspondence', '{}', '[
            {"key": "from", "label": "From"},
            {"key": "to", "label": "To"},
            {"key": "direction", "label": "Direction", "kind": "choice", "options": ["Received", "Sent"]},
            {"key": "channel", "label": "Channel", "kind": "choice", "options": ["Letter", "Email", "Courier", "Hand-delivered", "Other"]}]'),
        ('bond_insurance', 'Bond / Guarantee / Insurance Policy', '{}', '[
            {"key": "issuer", "label": "Issuer"},
            {"key": "beneficiary", "label": "Beneficiary"}]'),
        ('supporting_document', 'Supporting Document', '{}', '[
            {"key": "subtype", "label": "Subtype", "kind": "choice", "options": ["Purchase order", "Delivery receipt", "Statement of account", "Quotation", "Photo", "Other"]}]')
    $$;

CREATE FUNCTION add_document_type_presets(p_company varchar(26)) RETURNS void
    LANGUAGE plpgsql VOLATILE
    AS $$
DECLARE
    preset record;
    new_type varchar(26);
BEGIN
    FOR preset IN SELECT * FROM document_type_presets() LOOP
        new_type := new_ulid();
        INSERT INTO document_types (company_id, id, preset_key, name, aliases)
        VALUES (p_company, new_type, preset.preset_key, preset.name, preset.aliases);
        INSERT INTO document_type_fields (company_id, id, type_id, preset_key, label, kind, options, position)
        SELECT p_company, new_ulid(), new_type, f.value ->> 'key', f.value ->> 'label',
               coalesce(f.value ->> 'kind', 'text'),
               coalesce(ARRAY(SELECT jsonb_array_elements_text(f.value -> 'options')), '{}'),
               (f.ordinality - 1)::integer
        FROM jsonb_array_elements(preset.fields) WITH ORDINALITY f;
    END LOOP;
END
$$;

-- A new company starts with them too: the preset roles and General Folder
-- (0022), then the Document types.
CREATE OR REPLACE FUNCTION add_presets(p_company varchar(26)) RETURNS void
    LANGUAGE plpgsql VOLATILE
    AS $$
DECLARE
    staff varchar(26) := new_ulid();
    viewer varchar(26) := new_ulid();
    general varchar(26) := new_ulid();
BEGIN
    INSERT INTO roles (company_id, id, name, abilities) VALUES
        (p_company, new_ulid(), 'Admin', ARRAY['use', 'download', 'export', 'admin', 'inbox_review']),
        (p_company, staff, 'Staff', ARRAY['use', 'download']),
        (p_company, viewer, 'Viewer', ARRAY['use']);
    INSERT INTO folders (company_id, id, name) VALUES (p_company, general, 'General');
    INSERT INTO folder_grants (company_id, id, folder_id, role_id, level) VALUES
        (p_company, new_ulid(), general, staff, 'contribute'),
        (p_company, new_ulid(), general, viewer, 'view');
    PERFORM add_document_type_presets(p_company);
END
$$;

-- The console adds a new company's presets and never reads them back.
GRANT EXECUTE ON FUNCTION document_type_presets(), add_document_type_presets(varchar)
    TO recordant_console;
GRANT INSERT (company_id, id, preset_key, name, aliases) ON document_types TO recordant_console;
CREATE POLICY console_presets ON document_types
    FOR INSERT TO recordant_console
    WITH CHECK (true);
GRANT INSERT (company_id, id, type_id, preset_key, label, kind, options, position)
    ON document_type_fields TO recordant_console;
CREATE POLICY console_presets ON document_type_fields
    FOR INSERT TO recordant_console
    WITH CHECK (true);

-- 9. Existing companies get their presets, and the spike's typed text
--    becomes a type. Forced row-level security hides company rows from the
--    schema owner who runs migrations, so lift the forcing for this
--    transaction only and put it back below (as 0022 did).
ALTER TABLE companies NO FORCE ROW LEVEL SECURITY;
ALTER TABLE documents NO FORCE ROW LEVEL SECURITY;
ALTER TABLE document_types NO FORCE ROW LEVEL SECURITY;
ALTER TABLE document_type_fields NO FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    PERFORM add_document_type_presets(c.id) FROM companies c;
END
$$;

-- A name the spike offered maps onto its preset; a name or alias of a
-- preset finds that preset; any other text becomes a custom type of that
-- name in its company, so nothing is lost.
CREATE TEMPORARY TABLE spike_type_names (spike text PRIMARY KEY, preset_key text NOT NULL) ON COMMIT DROP;
INSERT INTO spike_type_names VALUES
    ('official receipt', 'payment_receipt'),
    ('letter', 'correspondence'),
    ('permit or licence', 'permit_licence'),
    ('bank statement', 'bank_statement'),
    ('contract', 'contract'),
    ('invoice (purchase)', 'purchase_invoice'),
    ('other', 'supporting_document');

CREATE TEMPORARY TABLE spike_types ON COMMIT DROP AS
SELECT DISTINCT ON (d.company_id, lower(btrim(left(btrim(d.doc_type), 100))))
       d.company_id, btrim(left(btrim(d.doc_type), 100)) AS name
FROM documents d
WHERE btrim(coalesce(d.doc_type, '')) <> ''
ORDER BY d.company_id, lower(btrim(left(btrim(d.doc_type), 100))), d.created_at, d.id;

ALTER TABLE spike_types ADD COLUMN type_id varchar(26);

UPDATE spike_types s
SET type_id = t.id
FROM spike_type_names m
JOIN document_types t ON t.preset_key = m.preset_key
WHERE m.spike = lower(s.name) AND t.company_id = s.company_id;

UPDATE spike_types s
SET type_id = (SELECT t.id FROM document_types t, unnest(t.name || t.aliases) n
               WHERE t.company_id = s.company_id AND lower(n) = lower(s.name)
               LIMIT 1)
WHERE s.type_id IS NULL;

ALTER TABLE spike_types ADD COLUMN custom boolean NOT NULL DEFAULT false;
UPDATE spike_types s SET type_id = new_ulid(), custom = true WHERE s.type_id IS NULL;
INSERT INTO document_types (company_id, id, name)
SELECT s.company_id, s.type_id, s.name
FROM spike_types s
WHERE s.custom
ORDER BY s.company_id, lower(s.name);

UPDATE documents d
SET document_type_id = s.type_id
FROM spike_types s
WHERE s.company_id = d.company_id AND lower(s.name) = lower(btrim(left(btrim(d.doc_type), 100)));

-- A filed Document with no type at all is Supporting Document.
UPDATE documents d
SET document_type_id = t.id
FROM document_types t
WHERE d.document_type_id IS NULL AND d.status <> 'inbox'
  AND t.company_id = d.company_id AND t.preset_key = 'supporting_document';

ALTER TABLE companies FORCE ROW LEVEL SECURITY;
ALTER TABLE documents FORCE ROW LEVEL SECURITY;

ALTER TABLE documents
    ADD CONSTRAINT documents_filed_with_a_type CHECK (status = 'inbox' OR document_type_id IS NOT NULL);
ALTER TABLE documents DROP COLUMN doc_type;

-- 10. Each company sees only its own rows. Admins change types through the
--     app's columns; preset keys are written only with the presets. The
--     purge role removes them with the company's data (D-101).
ALTER TABLE document_types ENABLE ROW LEVEL SECURITY;
ALTER TABLE document_types FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON document_types TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
ALTER TABLE document_type_fields ENABLE ROW LEVEL SECURITY;
ALTER TABLE document_type_fields FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON document_type_fields TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

GRANT SELECT, DELETE ON document_types, document_type_fields TO recordant_app;
GRANT INSERT (company_id, id, name, aliases, default_file_as, created_by) ON document_types TO recordant_app;
GRANT UPDATE (name, aliases, default_file_as, retired_at, updated_at) ON document_types TO recordant_app;
GRANT INSERT (company_id, id, type_id, label, kind, options, position) ON document_type_fields TO recordant_app;
GRANT UPDATE (label, options, position, retired_at, updated_at) ON document_type_fields TO recordant_app;
GRANT SELECT, DELETE ON document_types, document_type_fields TO recordant_purge;

-- Trigger functions run as triggers only; the presets are written by the
-- migration and the console's function only.
REVOKE ALL ON FUNCTION check_the_document_type(), keep_document_types_in_use(),
    check_the_type_field(), keep_type_fields_in_use(), check_the_type_details(),
    document_type_presets(), add_document_type_presets(varchar)
    FROM PUBLIC;

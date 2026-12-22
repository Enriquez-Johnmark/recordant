-- Paper original, sensitivity, Version labels and expiry (W2.6, D-157,
-- D-026, D-035, D-038, D-098). A Document says whether the company keeps the
-- paper it was scanned from, and may carry a sensitivity label, which never
-- grants or removes access. A Version's revision label and issue status sit
-- beside its state, since a Version never changes (D-149). Whether a
-- Document has expired is worked out when it is read, so nothing here
-- stores it.

-- Whether a text is as typed text is kept: not blank, no space at either
-- end, at most `most` characters.
CREATE FUNCTION text_is_tidy(value text, most integer) RETURNS boolean
    LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    AS $$ SELECT value = btrim(value) AND char_length(value) BETWEEN 1 AND most $$;

-- 1. The paper original and the sensitivity label, on every Document
--    whatever its type. No paper_original means nobody has said. Forced
--    row-level security hides company rows from the schema owner who runs
--    migrations, so lift the forcing for this transaction only and put it
--    back below (as 0022 did). A Document in Trash refuses every change
--    (0030), and this one is not a person's, so that rule waits as well.
ALTER TABLE documents
    ADD COLUMN paper_original text,
    ADD COLUMN paper_keeper text,
    ADD COLUMN sensitivity text;

ALTER TABLE documents NO FORCE ROW LEVEL SECURITY;
ALTER TABLE documents DISABLE TRIGGER documents_kept_in_trash;

-- Until now a location was all there was: a paper that has one is kept.
UPDATE documents SET paper_location = nullif(btrim(paper_location), '') WHERE paper_location IS NOT NULL;
UPDATE documents SET paper_original = 'kept' WHERE paper_location IS NOT NULL;

ALTER TABLE documents ENABLE TRIGGER documents_kept_in_trash;
ALTER TABLE documents FORCE ROW LEVEL SECURITY;

ALTER TABLE documents
    ADD CONSTRAINT documents_paper_original_is_known CHECK (paper_original IN ('kept', 'none')),
    ADD CONSTRAINT documents_paper_location_is_tidy CHECK (text_is_tidy(paper_location, 255)),
    ADD CONSTRAINT documents_paper_keeper_is_tidy CHECK (text_is_tidy(paper_keeper, 255)),
    ADD CONSTRAINT documents_only_a_kept_paper_is_somewhere
        CHECK (paper_original IS NOT DISTINCT FROM 'kept' OR (paper_location IS NULL AND paper_keeper IS NULL)),
    ADD CONSTRAINT documents_sensitivity_is_known
        CHECK (sensitivity IN ('public', 'internal', 'confidential', 'sensitive_personal'));

-- They are details, so a change to them counts as one (0028).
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
           NEW.currency, NEW.expiry_date, NEW.event_date, NEW.type_details,
           NEW.paper_original, NEW.paper_location, NEW.paper_keeper, NEW.sensitivity)
          IS DISTINCT FROM
          (OLD.title, OLD.document_type_id, OLD.reference, OLD.document_date, OLD.amount,
           OLD.currency, OLD.expiry_date, OLD.event_date, OLD.type_details,
           OLD.paper_original, OLD.paper_location, OLD.paper_keeper, OLD.sensitivity) THEN
        NEW.details_revision := OLD.details_revision + 1;
    ELSE
        NEW.details_revision := OLD.details_revision;
    END IF;
    RETURN NEW;
END
$$;

-- 2. What a Document type adds: the label its Documents start with, the
--    issue statuses its Versions may have (none for most types), and two
--    hints for the person filing, which never fill anything in.
ALTER TABLE document_types
    ADD COLUMN default_sensitivity text,
    ADD COLUMN issue_statuses text[] NOT NULL DEFAULT '{}',
    ADD COLUMN usually_on_paper boolean NOT NULL DEFAULT false,
    ADD COLUMN usually_expires boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT document_types_default_sensitivity_is_known
        CHECK (default_sensitivity IN ('public', 'internal', 'confidential', 'sensitive_personal')),
    ADD CONSTRAINT document_types_issue_statuses_are_tidy CHECK (names_are_tidy(issue_statuses, 20));

GRANT INSERT (default_sensitivity, issue_statuses, usually_on_paper, usually_expires),
      UPDATE (default_sensitivity, issue_statuses, usually_on_paper, usually_expires)
    ON document_types TO recordant_app;

-- The presets' settings (docs/planning/appendices/document-type-catalogue.md).
CREATE FUNCTION document_type_preset_settings()
    RETURNS TABLE (preset_key text, default_sensitivity text, usually_on_paper boolean, usually_expires boolean)
    LANGUAGE sql IMMUTABLE PARALLEL SAFE
    AS $$
        VALUES
        ('sales_invoice', 'confidential', false, false),
        ('purchase_invoice', 'confidential', false, false),
        ('payment_receipt', 'confidential', false, false),
        ('bir_2307', 'confidential', false, false),
        ('tax_return', 'confidential', false, false),
        ('tax_payment', 'confidential', false, false),
        ('financial_statements', 'confidential', false, false),
        ('books_of_accounts', 'confidential', true, false),
        ('bir_notice', 'confidential', true, false),
        ('bank_statement', 'confidential', false, false),
        ('bir_registration', 'internal', true, false),
        ('dti_business_name', 'internal', false, true),
        ('sec_registration', 'internal', false, false),
        ('sec_gis', 'internal', false, false),
        ('permit_licence', 'internal', false, true),
        ('government_employer', 'confidential', false, false),
        ('employee_document', 'sensitive_personal', false, false),
        ('contract', 'confidential', true, false),
        ('notarized_document', 'confidential', true, false),
        ('correspondence', 'internal', false, false),
        ('bond_insurance', 'confidential', true, true),
        ('supporting_document', 'internal', false, false)
    $$;

CREATE OR REPLACE FUNCTION add_document_type_presets(p_company varchar(26)) RETURNS void
    LANGUAGE plpgsql VOLATILE
    AS $$
DECLARE
    preset record;
    new_type varchar(26);
BEGIN
    FOR preset IN
        SELECT p.*, s.default_sensitivity, s.usually_on_paper, s.usually_expires
        FROM document_type_presets() p JOIN document_type_preset_settings() s USING (preset_key)
    LOOP
        new_type := new_ulid();
        INSERT INTO document_types (company_id, id, preset_key, name, aliases,
                                    default_sensitivity, usually_on_paper, usually_expires)
        VALUES (p_company, new_type, preset.preset_key, preset.name, preset.aliases,
                preset.default_sensitivity, preset.usually_on_paper, preset.usually_expires);
        INSERT INTO document_type_fields (company_id, id, type_id, preset_key, label, kind, options, position)
        SELECT p_company, new_ulid(), new_type, f.value ->> 'key', f.value ->> 'label',
               coalesce(f.value ->> 'kind', 'text'),
               coalesce(ARRAY(SELECT jsonb_array_elements_text(f.value -> 'options')), '{}'),
               (f.ordinality - 1)::integer
        FROM jsonb_array_elements(preset.fields) WITH ORDINALITY f;
    END LOOP;
END
$$;

GRANT EXECUTE ON FUNCTION document_type_preset_settings() TO recordant_console;
GRANT INSERT (default_sensitivity, usually_on_paper, usually_expires) ON document_types TO recordant_console;

-- The companies there are get them too.
ALTER TABLE document_types NO FORCE ROW LEVEL SECURITY;
UPDATE document_types t
SET default_sensitivity = s.default_sensitivity, usually_on_paper = s.usually_on_paper,
    usually_expires = s.usually_expires
FROM document_type_preset_settings() s
WHERE s.preset_key = t.preset_key;
ALTER TABLE document_types FORCE ROW LEVEL SECURITY;

-- 3. The Folder a sensitivity label suggests when filing (D-098): one per
--    label at most, chosen by the company's admins. It is a suggestion for
--    someone who may file there already and gives nobody access. It goes
--    with its Folder.
CREATE TABLE sensitivity_folders (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    sensitivity text NOT NULL
        CHECK (sensitivity IN ('public', 'internal', 'confidential', 'sensitive_personal')),
    folder_id varchar(26) NOT NULL,
    PRIMARY KEY (company_id, sensitivity),
    FOREIGN KEY (company_id, folder_id) REFERENCES folders (company_id, id) ON DELETE CASCADE
);
CREATE INDEX sensitivity_folders_folder_index ON sensitivity_folders (company_id, folder_id);

ALTER TABLE sensitivity_folders ENABLE ROW LEVEL SECURITY;
ALTER TABLE sensitivity_folders FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON sensitivity_folders TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, INSERT, DELETE ON sensitivity_folders TO recordant_app;
GRANT UPDATE (folder_id) ON sensitivity_folders TO recordant_app;
GRANT SELECT, DELETE ON sensitivity_folders TO recordant_purge;

-- 4. A Version's labels, beside its state. They change apart from the state
--    and say nothing about it. An issue status newly set is one the
--    Document's type offers; one no longer offered may stay or go.
ALTER TABLE version_states
    ADD COLUMN revision_label text,
    ADD COLUMN issue_status text,
    ADD CONSTRAINT version_states_revision_label_is_tidy CHECK (text_is_tidy(revision_label, 50)),
    ADD CONSTRAINT version_states_issue_status_is_tidy CHECK (text_is_tidy(issue_status, 100));

GRANT UPDATE (revision_label, issue_status) ON version_states TO recordant_app;

CREATE FUNCTION label_the_version() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.company_id <> OLD.company_id OR NEW.version_id <> OLD.version_id
       OR NEW.document_id <> OLD.document_id OR NEW.state <> OLD.state
       OR NEW.reason IS DISTINCT FROM OLD.reason OR NEW.changed_at <> OLD.changed_at THEN
        RAISE EXCEPTION 'a Version''s labels change apart from its state'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NEW.issue_status IS NOT NULL AND NEW.issue_status IS DISTINCT FROM OLD.issue_status
       AND NOT EXISTS (
           SELECT 1 FROM documents d
           JOIN document_types t ON t.company_id = d.company_id AND t.id = d.document_type_id
           WHERE d.company_id = NEW.company_id AND d.id = NEW.document_id
             AND NEW.issue_status = ANY (t.issue_statuses)) THEN
        RAISE EXCEPTION 'the Document''s type does not offer this issue status'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;

-- The state's own rules (0023) see only its moves, so they pass over a
-- change of labels, as they do a mark of Trash (0030).
CREATE TRIGGER version_states_label
    BEFORE UPDATE ON version_states
    FOR EACH ROW
    WHEN (OLD.revision_label IS DISTINCT FROM NEW.revision_label
          OR OLD.issue_status IS DISTINCT FROM NEW.issue_status)
    EXECUTE FUNCTION label_the_version();

DROP TRIGGER version_states_move ON version_states;
CREATE TRIGGER version_states_move
    BEFORE UPDATE ON version_states
    FOR EACH ROW
    WHEN (OLD.trashed_at IS NOT DISTINCT FROM NEW.trashed_at AND OLD.trashed_by IS NOT DISTINCT FROM NEW.trashed_by
          AND OLD.revision_label IS NOT DISTINCT FROM NEW.revision_label
          AND OLD.issue_status IS NOT DISTINCT FROM NEW.issue_status)
    EXECUTE FUNCTION move_the_version_state();

-- Going to Trash and coming back leaves the labels alone too.
CREATE OR REPLACE FUNCTION keep_a_trashed_version() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.trashed_at IS DISTINCT FROM OLD.trashed_at OR NEW.trashed_by IS DISTINCT FROM OLD.trashed_by THEN
        IF NEW.company_id <> OLD.company_id OR NEW.version_id <> OLD.version_id
           OR NEW.document_id <> OLD.document_id OR NEW.state <> OLD.state
           OR NEW.reason IS DISTINCT FROM OLD.reason OR NEW.changed_at <> OLD.changed_at
           OR NEW.revision_label IS DISTINCT FROM OLD.revision_label
           OR NEW.issue_status IS DISTINCT FROM OLD.issue_status
           OR (OLD.trashed_at IS NULL) = (NEW.trashed_at IS NULL) THEN
            RAISE EXCEPTION 'a Version in Trash stays as it was'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
        PERFORM pg_advisory_xact_lock(
            hashtextextended('recordant.versions:' || NEW.company_id || ':' || NEW.document_id, 0));
        IF NEW.trashed_at IS NOT NULL THEN
            IF OLD.state = 'official' THEN
                RAISE EXCEPTION 'the Official Version does not go to Trash alone'
                    USING ERRCODE = 'integrity_constraint_violation';
            END IF;
            IF NOT EXISTS (SELECT 1 FROM version_states s
                           WHERE s.company_id = NEW.company_id AND s.document_id = NEW.document_id
                             AND s.version_id <> NEW.version_id AND s.trashed_at IS NULL) THEN
                RAISE EXCEPTION 'the last Version not in Trash stays'
                    USING ERRCODE = 'integrity_constraint_violation';
            END IF;
        END IF;
    ELSIF OLD.trashed_at IS NOT NULL THEN
        RAISE EXCEPTION 'a Version in Trash stays as it was'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF EXISTS (SELECT 1 FROM documents d
               WHERE d.company_id = NEW.company_id AND d.id = NEW.document_id AND d.trashed_at IS NOT NULL) THEN
        RAISE EXCEPTION 'a Document in Trash stays as it was'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;

-- Trigger functions run as triggers only; the presets' settings are read by
-- the migration and the console's function only.
REVOKE ALL ON FUNCTION label_the_version(), document_type_preset_settings() FROM PUBLIC;

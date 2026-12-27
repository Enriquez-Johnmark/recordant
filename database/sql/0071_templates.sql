-- Making a Document from a template (W14.10, D-217). A template is an
-- ordinary Document, so nothing here marks one: only what is asked for, from
-- the moment someone asks until the worker has made the file.
--
-- squawk-ignore-file require-concurrent-index-creation
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- 1. An upload without a sender's file: it is made of this Version of the
--    template, with what each place says. Those values come from a Contact or
--    a Project, so the row goes once the file is made or refused.
CREATE TABLE upload_templates (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    upload_id varchar(26) NOT NULL,
    -- No reference: a template may be deleted meanwhile, and the person is
    -- told so.
    template_id varchar(26) NOT NULL,
    number bigint NOT NULL,
    says jsonb NOT NULL CHECK (jsonb_typeof(says) = 'object'),
    -- The Project it is linked to when it goes to a Contact's page.
    link_type_id varchar(26),
    project_id varchar(26),
    PRIMARY KEY (company_id, upload_id),
    CONSTRAINT upload_templates_link_whole
        CHECK ((link_type_id IS NULL) = (project_id IS NULL)),
    CONSTRAINT upload_templates_upload
        FOREIGN KEY (company_id, upload_id) REFERENCES uploads (company_id, id) ON DELETE CASCADE,
    CONSTRAINT upload_templates_link_type
        FOREIGN KEY (company_id, link_type_id) REFERENCES link_types (company_id, id),
    CONSTRAINT upload_templates_project
        FOREIGN KEY (company_id, project_id) REFERENCES projects (company_id, id)
);
CREATE INDEX upload_templates_by_link_type
    ON upload_templates (company_id, link_type_id) WHERE link_type_id IS NOT NULL;
CREATE INDEX upload_templates_by_project
    ON upload_templates (company_id, project_id) WHERE project_id IS NOT NULL;

ALTER TABLE upload_templates ENABLE ROW LEVEL SECURITY;
ALTER TABLE upload_templates FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON upload_templates TO recordant_app, recordant_purge, recordant_worker
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

GRANT SELECT, INSERT, DELETE ON upload_templates TO recordant_app;
GRANT SELECT, DELETE ON upload_templates TO recordant_purge, recordant_worker;
CREATE TRIGGER upload_templates_read_only_while_leaving BEFORE INSERT ON upload_templates
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

CREATE FUNCTION forget_what_a_template_said() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public
    AS $$
BEGIN
    DELETE FROM upload_templates WHERE company_id = NEW.company_id AND upload_id = NEW.id;
    RETURN NULL;
END
$$;
REVOKE ALL ON FUNCTION forget_what_a_template_said() FROM PUBLIC;
CREATE TRIGGER uploads_forget_what_a_template_said AFTER UPDATE OF status ON uploads
    FOR EACH ROW WHEN (NEW.status IN ('clean', 'rejected'))
    EXECUTE FUNCTION forget_what_a_template_said();

-- 2. The size of such a file is known once it is made.
GRANT UPDATE (size_bytes) ON uploads TO recordant_worker;

-- 3. The places written in the text of a file. The web app may not read that
--    text (D-211), so it is given what stands between the brackets and no
--    more: `src/templates.rs` asks who may open the Version.
CREATE INDEX page_texts_with_places ON page_texts (company_id, version_id) WHERE body LIKE '%{{%';

GRANT CREATE ON SCHEMA public TO recordant_search;
SET LOCAL ROLE recordant_search;

CREATE FUNCTION places_written() RETURNS TABLE (version_id varchar(26), places text)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT p.version_id, string_agg(DISTINCT place.written, ' ')
    FROM page_texts p
    CROSS JOIN LATERAL (SELECT found[1] AS written
                        FROM regexp_matches(p.body, '\{\{[^{}]{1,100}\}\}', 'g') AS found) place
    WHERE p.company_id = app_company_id() AND p.body LIKE '%{{%'
    GROUP BY p.version_id
$$;
REVOKE ALL ON FUNCTION places_written() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION places_written() TO recordant_app;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_search;

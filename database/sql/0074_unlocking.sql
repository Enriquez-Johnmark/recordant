-- A file that opens only with a password is unlocked by someone who knows it
-- (W14.7, D-219): beside the Original file there is then a copy without the
-- password, which was checked for viruses and is read for search.
--
-- squawk-ignore-file constraint-missing-not-valid, ban-drop-constraint
-- The check on derived_files gets one more kind and is otherwise the same.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. How it stands with a Version someone gave the password of.
CREATE TABLE unlockings (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    version_id varchar(26) NOT NULL,
    -- `removing` until the worker took the copy and its text away.
    state text NOT NULL DEFAULT 'waiting' CHECK (state IN ('waiting', 'ready', 'failed', 'removing')),
    -- Why there is no copy.
    reason text CHECK (reason IN ('wrong_password', 'virus', 'unreadable', 'too_large', 'too_late')),
    -- The virus found, as the scanner calls it. Then the Original file is not
    -- given out either.
    virus text CHECK (virus <> ''),
    -- The password, encrypted with a key that is in no database, and only
    -- until it was tried.
    sealed bytea CHECK (length(sealed) <= 2000),
    asked_by bigint NOT NULL REFERENCES users (id),
    asked_at timestamptz NOT NULL DEFAULT now(),
    -- When the people who must hear of a virus were told.
    told_at timestamptz,
    PRIMARY KEY (company_id, version_id),
    FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id) ON DELETE CASCADE,
    CONSTRAINT unlockings_keep_no_password CHECK ((state = 'waiting') = (sealed IS NOT NULL)),
    CONSTRAINT unlockings_say_why CHECK ((state = 'failed') = (reason IS NOT NULL)),
    -- One found stays known until another try finds none.
    CONSTRAINT unlockings_name_the_virus CHECK (
        (coalesce(reason, '') <> 'virus' OR virus IS NOT NULL)
        AND (state NOT IN ('ready', 'removing') OR virus IS NULL))
);
ALTER TABLE unlockings ENABLE ROW LEVEL SECURITY;
ALTER TABLE unlockings FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON unlockings TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
-- The web app writes a password and never reads one back.
GRANT SELECT (company_id, version_id, state, reason, virus, asked_by, asked_at, told_at), INSERT,
      UPDATE (state, reason, sealed, asked_by, asked_at, told_at)
    ON unlockings TO recordant_app;
GRANT SELECT, UPDATE (state, reason, virus, sealed, told_at), DELETE ON unlockings TO recordant_worker;
GRANT SELECT ON unlockings TO recordant_purge;
-- People are told of a virus even then.
CREATE TRIGGER unlockings_read_only_while_leaving
    BEFORE INSERT OR UPDATE OF state, reason, sealed, asked_by, asked_at OR DELETE ON unlockings
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 2. The copy is a Derived file, the only one of a file nobody could look
--    into when it came. What else is made of such a file is made of the copy.
ALTER TABLE derived_files
    DROP CONSTRAINT derived_files_kind_check,
    ADD CONSTRAINT derived_files_kind_check CHECK (kind IN ('text', 'preview', 'thumbnail', 'searchable', 'unlocked'));
CREATE OR REPLACE FUNCTION nothing_from_an_unchecked_file() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public
    AS $$
DECLARE
    v_unchecked text := (SELECT o.unchecked FROM original_files o
                         WHERE o.company_id = NEW.company_id AND o.version_id = NEW.version_id);
BEGIN
    IF NEW.kind = 'unlocked' AND v_unchecked IS DISTINCT FROM 'password' THEN
        RAISE EXCEPTION 'only a file with a password is unlocked'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF v_unchecked IS NOT NULL AND NEW.kind <> 'unlocked' AND NOT EXISTS (
        SELECT 1 FROM derived_files d
        WHERE d.company_id = NEW.company_id AND d.version_id = NEW.version_id AND d.kind = 'unlocked'
    ) THEN
        RAISE EXCEPTION 'nothing is made from a file that was not checked completely'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;

-- 3. What is read of a Version: its Original file, or the copy without a
--    password. One that nobody could look into is not in it. Each role sees
--    its own rows, as in the tables themselves.
CREATE VIEW readable_files WITH (security_invoker = true, security_barrier = true) AS
    SELECT o.company_id, o.version_id,
           coalesce(d.storage_key, o.storage_key) AS storage_key,
           coalesce(d.sha256, o.sha256) AS sha256,
           coalesce(d.media_type, o.media_type) AS media_type,
           d.id IS NOT NULL AS unlocked
    FROM original_files o
    LEFT JOIN derived_files d
        ON d.company_id = o.company_id AND d.version_id = o.version_id AND d.kind = 'unlocked'
    WHERE o.unchecked IS NULL OR (o.unchecked = 'password' AND d.id IS NOT NULL);
GRANT SELECT ON readable_files TO recordant_worker;

-- 4. With the copy goes what was read of it.
GRANT DELETE ON version_texts, version_findings TO recordant_worker;

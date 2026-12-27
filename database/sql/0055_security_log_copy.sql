-- A copy of our Security log outside the database (W5.5, D-102, D-198). Each
-- new row is due until the copy of it is kept, and is never deleted before.
--
-- - The app adds rows to the log and does not read it (D-147). It copies
--   them too, so it may read a row for as long as its copy is due, through
--   one function, and no longer.
-- - The rows there are today are not due: nothing real is in them yet.
SET LOCAL lock_timeout = '5s';

-- 1. The role that owns the functions, made like the chain's (0035).
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'recordant_copy') THEN
        BEGIN
            CREATE ROLE recordant_copy NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE;
        EXCEPTION
            WHEN unique_violation OR duplicate_object THEN
                NULL; -- another database on this server created it at the same moment
            WHEN insufficient_privilege THEN
                RAISE EXCEPTION 'role recordant_copy does not exist, and % cannot create it', current_user
                    USING HINT = 'A database administrator must run database/provision.sql first.';
        END;
    END IF;
    IF EXISTS (
        SELECT 1 FROM pg_roles
        WHERE rolname = 'recordant_copy' AND (rolsuper OR rolbypassrls OR rolcanlogin)
    ) THEN
        RAISE EXCEPTION 'role recordant_copy exists with SUPERUSER, BYPASSRLS or LOGIN; refusing to continue';
    END IF;
    IF NOT (SELECT rolsuper FROM pg_roles WHERE rolname = current_user)
       AND NOT pg_has_role(current_user, 'recordant_copy', 'SET') THEN
        BEGIN
            EXECUTE format('GRANT recordant_copy TO %I WITH INHERIT FALSE, SET TRUE', current_user);
        EXCEPTION WHEN insufficient_privilege THEN
            RAISE EXCEPTION 'role recordant_copy was created by another user, so % cannot take it on', current_user
                USING HINT = format('A database administrator must run once: GRANT recordant_copy TO %I WITH INHERIT FALSE, SET TRUE', current_user);
        END;
    END IF;
END
$$;

-- 2. Which rows have no copy yet.
CREATE TABLE security_copies_due (
    id varchar(26) PRIMARY KEY REFERENCES security_log (id)
);
ALTER TABLE security_copies_due ENABLE ROW LEVEL SECURITY;
ALTER TABLE security_copies_due FORCE ROW LEVEL SECURITY;
CREATE POLICY copied ON security_copies_due TO recordant_copy USING (true) WITH CHECK (true);
CREATE POLICY seen_before_deleting ON security_copies_due FOR SELECT TO recordant_purge USING (true);
GRANT SELECT, INSERT, DELETE ON security_copies_due TO recordant_copy;
GRANT SELECT ON security_copies_due TO recordant_purge;

CREATE POLICY rows_due_seen ON security_log FOR SELECT TO recordant_copy
    USING (EXISTS (SELECT 1 FROM security_copies_due d WHERE d.id = security_log.id));
GRANT SELECT ON security_log TO recordant_copy;

GRANT CREATE ON SCHEMA public TO recordant_copy;
SET LOCAL ROLE recordant_copy;

CREATE FUNCTION security_copy_is_due() RETURNS trigger
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    INSERT INTO security_copies_due (id) VALUES (NEW.id);
    RETURN NULL;
END
$$;

-- The oldest rows without a copy, each as it goes outside.
CREATE FUNCTION security_rows_to_copy() RETURNS TABLE (id varchar(26), content text)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT s.id, jsonb_build_object(
               'id', s.id, 'occurred_at', s.occurred_at, 'event', s.event, 'reason', s.reason,
               'actor_id', s.actor_id, 'subject_user_id', s.subject_user_id,
               'company_id', s.company_id, 'other_company_id', s.other_company_id,
               'ip', host(s.ip), 'device', s.device)::text
    FROM security_copies_due d JOIN security_log s ON s.id = d.id
    ORDER BY s.id LIMIT 1000
$$;
REVOKE ALL ON FUNCTION security_rows_to_copy() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION security_rows_to_copy() TO recordant_app;

-- Their copies are kept.
CREATE FUNCTION security_rows_copied(p_ids text) RETURNS void
    LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$ DELETE FROM security_copies_due WHERE id = ANY (string_to_array(p_ids, ',')) $$;
REVOKE ALL ON FUNCTION security_rows_copied(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION security_rows_copied(text) TO recordant_app;

-- Whether a row has waited for its copy since before `p_since`.
CREATE FUNCTION security_copy_waits(p_since timestamptz) RETURNS boolean
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT EXISTS (SELECT 1 FROM security_copies_due d JOIN security_log s ON s.id = d.id
                   WHERE s.occurred_at < p_since)
$$;
REVOKE ALL ON FUNCTION security_copy_waits(timestamptz) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION security_copy_waits(timestamptz) TO recordant_app;

RESET ROLE;
-- The table's owner may use the function for the trigger, and after that
-- nobody may call it.
CREATE TRIGGER security_log_is_copied
    AFTER INSERT ON security_log
    FOR EACH ROW EXECUTE FUNCTION security_copy_is_due();
SET LOCAL ROLE recordant_copy;
REVOKE ALL ON FUNCTION security_copy_is_due() FROM PUBLIC;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_copy;

-- 3. A row past its 2 years goes only once its copy is kept (D-168).
GRANT SELECT (id) ON security_log TO recordant_purge;
GRANT CREATE ON SCHEMA public TO recordant_purge;
SET LOCAL ROLE recordant_purge;
CREATE OR REPLACE FUNCTION forget_old_security_rows() RETURNS bigint
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
DECLARE
    v_gone bigint;
BEGIN
    DELETE FROM security_log s
    WHERE security_row_is_old(s.occurred_at)
      AND NOT EXISTS (SELECT 1 FROM security_copies_due d WHERE d.id = s.id);
    GET DIAGNOSTICS v_gone = ROW_COUNT;
    RETURN v_gone;
END
$$;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;

-- 4. What we are told of too.
ALTER TABLE alerts DROP CONSTRAINT alerts_kind_check;
ALTER TABLE alerts ADD CONSTRAINT alerts_kind_check
    CHECK (kind IN ('files_wait', 'scanner_silent', 'signatures_old', 'file_changed', 'checks_late',
                    'log_changed', 'log_unchecked', 'security_log_waits'));

-- How long our Security log is kept (W5.5, D-062, D-168): 2 years. The
-- period is here and not in the app: the function that deletes takes no
-- date, and the trigger refuses any row that is newer, whoever asks.

-- When a row was written is the database's clock, never the app's word, so
-- nobody can add a row that is old already.
REVOKE INSERT ON security_log FROM recordant_app;
GRANT INSERT (id, event, actor_id, subject_user_id, company_id, other_company_id, reason, ip, device)
    ON security_log TO recordant_app;

CREATE FUNCTION security_row_is_old(p_occurred_at timestamptz) RETURNS boolean
    LANGUAGE sql STABLE
    AS $$ SELECT p_occurred_at < now() - interval '2 years' $$;
REVOKE ALL ON FUNCTION security_row_is_old(timestamptz) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION security_row_is_old(timestamptz) TO recordant_purge;

-- Unlike block_changes(), it lets the purge role do one thing alone.
CREATE FUNCTION keep_security_rows() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF TG_OP = 'DELETE' AND current_user = 'recordant_purge' AND security_row_is_old(OLD.occurred_at) THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'security_log is write-once: % is not allowed', TG_OP
        USING ERRCODE = 'insufficient_privilege';
END
$$;
REVOKE ALL ON FUNCTION keep_security_rows() FROM PUBLIC;

DROP TRIGGER security_log_insert_only ON security_log;
CREATE TRIGGER security_log_insert_only
    BEFORE UPDATE OR DELETE ON security_log
    FOR EACH ROW EXECUTE FUNCTION keep_security_rows();

CREATE INDEX security_log_by_time ON security_log (occurred_at);
CREATE POLICY old_rows_seen ON security_log FOR SELECT TO recordant_purge
    USING (security_row_is_old(occurred_at));
CREATE POLICY old_rows_go ON security_log FOR DELETE TO recordant_purge
    USING (security_row_is_old(occurred_at));
GRANT SELECT (occurred_at), DELETE ON security_log TO recordant_purge;

GRANT CREATE ON SCHEMA public TO recordant_purge;
SET LOCAL ROLE recordant_purge;

-- Deletes what is past its period and says how many rows went.
CREATE FUNCTION forget_old_security_rows() RETURNS bigint
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
DECLARE
    v_gone bigint;
BEGIN
    DELETE FROM security_log WHERE security_row_is_old(occurred_at);
    GET DIAGNOSTICS v_gone = ROW_COUNT;
    RETURN v_gone;
END
$$;
REVOKE ALL ON FUNCTION forget_old_security_rows() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION forget_old_security_rows() TO recordant_app;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;

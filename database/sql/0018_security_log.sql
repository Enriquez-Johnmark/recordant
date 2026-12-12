-- Our Security log (W2.4, D-147): sign-ins, lockouts, company switches and
-- our staff's console actions, kept apart from a company's Activity log.
--
-- - The app may add rows but never read, change or delete them: a
--   compromised app server cannot cover its tracks or learn from the log.
-- - A row may have no company (a sign-in before a company is chosen, or our
--   staff creating one), so the app inserts outside a company transaction;
--   the insert policy therefore checks nothing, and the protections are the
--   missing SELECT, UPDATE and DELETE rights and the blocking triggers.
-- - Rows hold ids only: never an email address, a name or a search term.
-- - One function adds rows, security_add(), so W1.10 can move the events
--   that go to the application log today without touching the table.
-- - Reading it is for our staff, built with W1.10.

CREATE TABLE security_log (
    id               varchar(26) PRIMARY KEY CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    occurred_at      timestamptz NOT NULL DEFAULT now(),
    event            text NOT NULL,
    actor_id         bigint REFERENCES users (id),
    company_id       varchar(26) REFERENCES companies (id)
                     CHECK (company_id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    -- The company a switch left.
    other_company_id varchar(26) REFERENCES companies (id)
                     CHECK (other_company_id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    ip               inet,
    device           text
);

CREATE TRIGGER security_log_insert_only
    BEFORE UPDATE OR DELETE ON security_log
    FOR EACH ROW EXECUTE FUNCTION block_changes();
CREATE TRIGGER security_log_no_truncate
    BEFORE TRUNCATE ON security_log
    FOR EACH STATEMENT EXECUTE FUNCTION block_changes();

ALTER TABLE security_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE security_log FORCE ROW LEVEL SECURITY;
CREATE POLICY app_adds ON security_log FOR INSERT TO recordant_app WITH CHECK (true);

GRANT INSERT ON security_log TO recordant_app;

CREATE FUNCTION security_add(
    p_id varchar(26), p_event text, p_actor bigint, p_company varchar(26),
    p_other_company varchar(26), p_ip inet, p_device text
) RETURNS void
    LANGUAGE sql VOLATILE SECURITY INVOKER SET search_path = public
    AS $$
    INSERT INTO security_log (id, event, actor_id, company_id, other_company_id, ip, device)
    VALUES (p_id, p_event, p_actor, p_company, p_other_company, p_ip, p_device);
$$;
REVOKE ALL ON FUNCTION security_add(varchar, text, bigint, varchar, varchar, inet, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION security_add(varchar, text, bigint, varchar, varchar, inet, text) TO recordant_app;

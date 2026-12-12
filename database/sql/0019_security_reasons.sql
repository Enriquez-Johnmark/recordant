-- The Security log's rows say why, and about whom (W1.10, D-148).
--
-- - reason: why a step failed, was refused or ended, from a fixed list in
--   src/security.rs (wrong_password, locked, ability:admin, idle, ...). The
--   check keeps typed text out: lower-case words, one optional qualifier.
-- - subject_user_id: the person an action was about, when that is not the
--   person who did it (an admin resetting a member's two-step sign-in, our
--   staff creating a staff account).
-- - event names take the same fixed form, so no typed text arrives there
--   either.

ALTER TABLE security_log
    ADD COLUMN reason text CHECK (reason ~ '^[a-z_]+(:[a-z_]+)?$'),
    ADD COLUMN subject_user_id bigint REFERENCES users (id),
    ADD CONSTRAINT security_log_event_is_a_name CHECK (event ~ '^[a-z_]+(\.[a-z_]+)+$');

DROP FUNCTION security_add(varchar, text, bigint, varchar, varchar, inet, text);
CREATE FUNCTION security_add(
    p_id varchar(26), p_event text, p_actor bigint, p_subject_user bigint, p_company varchar(26),
    p_other_company varchar(26), p_reason text, p_ip inet, p_device text
) RETURNS void
    LANGUAGE sql VOLATILE SECURITY INVOKER SET search_path = public
    AS $$
    INSERT INTO security_log
        (id, event, actor_id, subject_user_id, company_id, other_company_id, reason, ip, device)
    VALUES
        (p_id, p_event, p_actor, p_subject_user, p_company, p_other_company, p_reason, p_ip, p_device);
$$;
REVOKE ALL ON FUNCTION security_add(varchar, text, bigint, bigint, varchar, varchar, text, inet, text)
    FROM PUBLIC;
GRANT EXECUTE ON FUNCTION security_add(varchar, text, bigint, bigint, varchar, varchar, text, inet, text)
    TO recordant_app;

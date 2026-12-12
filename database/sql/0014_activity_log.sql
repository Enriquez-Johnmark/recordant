-- W2.4 (D-147): the log is the Activity log in the glossary, so its table
-- is named after it. Its triggers, constraints and index follow; grants,
-- row-level security and policies move with the table on their own.
ALTER TABLE audit_log RENAME TO activity_log;
ALTER TABLE activity_log RENAME CONSTRAINT audit_log_pkey TO activity_log_pkey;
ALTER TABLE activity_log RENAME CONSTRAINT audit_log_actor_id_fkey TO activity_log_actor_id_fkey;
ALTER TABLE activity_log RENAME CONSTRAINT audit_log_company_id_fkey TO activity_log_company_id_fkey;
ALTER TABLE activity_log RENAME CONSTRAINT audit_log_id_check TO activity_log_id_check;
ALTER TABLE activity_log RENAME CONSTRAINT audit_log_subject_id_check TO activity_log_subject_id_check;
ALTER TRIGGER audit_log_insert_only ON activity_log RENAME TO activity_log_insert_only;
ALTER TRIGGER audit_log_no_truncate ON activity_log RENAME TO activity_log_no_truncate;

-- The console's functions name the table in their bodies, which PL/pgSQL
-- reads only when they run, so they are replaced with the new name. They
-- belong to the console's role (0012), which alone may replace them.
GRANT CREATE ON SCHEMA public TO recordant_console;
SET LOCAL ROLE recordant_console;

CREATE OR REPLACE FUNCTION console_invite_first_admin(
    p_company varchar(26), p_id varchar(26), p_email text, p_name text, p_token_hash text,
    p_staff bigint, p_sent_at timestamptz, p_expires_at timestamptz
) RETURNS text
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
DECLARE
    v_status text;
    v_role varchar(26);
    v_role_name text;
BEGIN
    SELECT c.status INTO v_status FROM companies c WHERE c.id = p_company FOR UPDATE;
    IF NOT FOUND THEN
        RETURN 'missing';
    END IF;
    IF v_status <> 'active' THEN
        RETURN 'suspended';
    END IF;
    IF EXISTS (SELECT 1 FROM memberships m WHERE m.company_id = p_company) THEN
        RETURN 'has_members';
    END IF;
    IF EXISTS (SELECT 1 FROM invitations i
               WHERE i.company_id = p_company AND i.accepted_at IS NULL AND i.cancelled_at IS NULL) THEN
        RETURN 'invited';
    END IF;
    -- A company with no members still has its presets (0008); the oldest
    -- role with the admin ability is the preset Admin.
    SELECT r.id, r.name INTO v_role, v_role_name
    FROM roles r
    WHERE r.company_id = p_company AND 'admin' = ANY (r.abilities)
    ORDER BY r.created_at, r.id
    LIMIT 1;
    IF NOT FOUND THEN
        RETURN 'no_admin_role';
    END IF;

    INSERT INTO invitations (company_id, id, email, name, role_id, token_hash, invited_by, by_staff, sent_at, expires_at)
    VALUES (p_company, p_id, p_email, p_name, v_role, p_token_hash, p_staff, true, p_sent_at, p_expires_at);
    INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, subject_id, detail)
    VALUES (p_company, new_ulid(), p_staff, 'invitation.sent', 'invitation', p_id,
            jsonb_build_object('email', p_email, 'role', v_role_name, 'by', 'staff'));
    RETURN 'sent';
END
$$;

CREATE OR REPLACE FUNCTION console_resend_first_admin(
    p_company varchar(26), p_token_hash text, p_staff bigint, p_sent_at timestamptz, p_expires_at timestamptz
) RETURNS TABLE (invitee_email text, invitee_name text)
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
DECLARE
    v_id varchar(26);
    v_email text;
    v_name text;
    v_role varchar(26);
BEGIN
    UPDATE invitations i
    SET token_hash = p_token_hash, sent_at = p_sent_at, expires_at = p_expires_at
    WHERE i.company_id = p_company AND i.by_staff AND i.accepted_at IS NULL AND i.cancelled_at IS NULL
    RETURNING i.id, i.email, i.name, i.role_id INTO v_id, v_email, v_name, v_role;
    IF NOT FOUND THEN
        RETURN;
    END IF;
    INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, subject_id, detail)
    VALUES (p_company, new_ulid(), p_staff, 'invitation.resent', 'invitation', v_id,
            jsonb_build_object('email', v_email,
                               'role', (SELECT r.name FROM roles r WHERE r.company_id = p_company AND r.id = v_role),
                               'by', 'staff'));
    invitee_email := v_email;
    invitee_name := v_name;
    RETURN NEXT;
END
$$;

CREATE OR REPLACE FUNCTION console_cancel_first_admin(p_company varchar(26), p_staff bigint, p_at timestamptz)
    RETURNS boolean
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
DECLARE
    v_id varchar(26);
    v_email text;
    v_role varchar(26);
BEGIN
    UPDATE invitations i
    SET cancelled_at = p_at
    WHERE i.company_id = p_company AND i.by_staff AND i.accepted_at IS NULL AND i.cancelled_at IS NULL
    RETURNING i.id, i.email, i.role_id INTO v_id, v_email, v_role;
    IF NOT FOUND THEN
        RETURN false;
    END IF;
    INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, subject_id, detail)
    VALUES (p_company, new_ulid(), p_staff, 'invitation.cancelled', 'invitation', v_id,
            jsonb_build_object('email', v_email,
                               'role', (SELECT r.name FROM roles r WHERE r.company_id = p_company AND r.id = v_role),
                               'by', 'staff'));
    RETURN true;
END
$$;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_console;

-- Invitations (W1.4, F1.2, D-145).
--
-- A company admin invites a person by name and email address into one of the
-- company's roles; our staff invite a new company's first admin from the
-- console. The email carries a link with a random token. The database keeps
-- only the token's SHA-256, so a copy of the database cannot be used to join.
-- A link works once, for 7 days; re-sending makes a new token, which ends the
-- old link. A company has at most one open invitation per address.

-- 1. The table: a company table like the others (ULID key, company in the
--    key, the role reference includes the company).
CREATE TABLE invitations (
    company_id   varchar(26) NOT NULL REFERENCES companies (id),
    id           varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    email        text NOT NULL
                 CHECK (email = lower(btrim(email)) AND length(email) BETWEEN 3 AND 255 AND position('@' IN email) > 1),
    name         text NOT NULL CHECK (name = btrim(name) AND length(name) BETWEEN 1 AND 255),
    role_id      varchar(26) NOT NULL,
    token_hash   text NOT NULL UNIQUE CHECK (token_hash ~ '^[0-9a-f]{64}$'),
    -- A company admin, or for the first admin one of our staff (by_staff).
    invited_by   bigint NOT NULL REFERENCES users (id),
    by_staff     boolean NOT NULL DEFAULT false,
    sent_at      timestamptz NOT NULL,
    expires_at   timestamptz NOT NULL,
    accepted_at  timestamptz,
    accepted_by  bigint REFERENCES users (id),
    cancelled_at timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    FOREIGN KEY (company_id, role_id) REFERENCES roles (company_id, id),
    CHECK (expires_at > sent_at),
    CHECK ((accepted_at IS NULL) = (accepted_by IS NULL)),
    CHECK (accepted_at IS NULL OR cancelled_at IS NULL)
);
-- One open invitation per address per company; an expired one still counts
-- until it is re-sent or cancelled, so the admin sees it in the list.
CREATE UNIQUE INDEX invitations_one_open_per_address ON invitations (company_id, email)
    WHERE accepted_at IS NULL AND cancelled_at IS NULL;
CREATE INDEX invitations_role_index ON invitations (company_id, role_id);

ALTER TABLE invitations ENABLE ROW LEVEL SECURITY;
ALTER TABLE invitations FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON invitations TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
-- Invitations are ended (accepted or cancelled), never deleted: the log
-- names them.
GRANT SELECT, INSERT, UPDATE ON invitations TO recordant_app;

-- 2. Opening a link: the token names the company before any company is set.
--    The lookup role (0003) learns two more columns and nothing else, and its
--    function returns the company of an active company's invitation only.
GRANT SELECT (company_id, token_hash) ON invitations TO recordant_lookup;
CREATE POLICY invitation_lookup ON invitations
    FOR SELECT TO recordant_lookup
    USING (true);

CREATE FUNCTION invitation_company(p_token_hash text) RETURNS varchar(26)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT i.company_id
    FROM invitations i
    JOIN companies c ON c.id = i.company_id
    WHERE i.token_hash = p_token_hash AND c.status = 'active'
$$;
REVOKE ALL ON FUNCTION invitation_company(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION invitation_company(text) TO recordant_app;

GRANT CREATE ON SCHEMA public TO recordant_lookup;
ALTER FUNCTION invitation_company(text) OWNER TO recordant_lookup;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;

-- 3. The console invites a company's first admin (D-145). Its role may touch
--    only our staff's own invitations, may read a company's roles to find
--    the admin role, and may add to the log the invitation entries it makes.
--    It still reads no document, no person and no log entry.
GRANT SELECT (company_id, id, email, name, role_id, by_staff, expires_at, accepted_at, cancelled_at),
      INSERT (company_id, id, email, name, role_id, token_hash, invited_by, by_staff, sent_at, expires_at),
      UPDATE (token_hash, sent_at, expires_at, cancelled_at)
    ON invitations TO recordant_console;
CREATE POLICY console ON invitations TO recordant_console
    USING (by_staff) WITH CHECK (by_staff);
GRANT SELECT (company_id, id, name, abilities, created_at) ON roles TO recordant_console;
CREATE POLICY console_reads ON roles
    FOR SELECT TO recordant_console
    USING (true);
GRANT INSERT (company_id, id, actor_id, action, subject_type, subject_id, detail) ON audit_log TO recordant_console;
CREATE POLICY console_invitations ON audit_log
    FOR INSERT TO recordant_console
    WITH CHECK (action IN ('invitation.sent', 'invitation.resent', 'invitation.cancelled'));

-- Invites the first admin of a company with no members and no open
-- invitation. Returns 'sent', or why not: 'missing', 'suspended',
-- 'has_members', 'invited' or 'no_admin_role'. The company row is locked so
-- two staff clicking at once send one invitation.
CREATE FUNCTION console_invite_first_admin(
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
    INSERT INTO audit_log (company_id, id, actor_id, action, subject_type, subject_id, detail)
    VALUES (p_company, new_ulid(), p_staff, 'invitation.sent', 'invitation', p_id,
            jsonb_build_object('email', p_email, 'role', v_role_name, 'by', 'staff'));
    RETURN 'sent';
END
$$;

-- Re-sends the open first-admin invitation with a new token and a new
-- expiry; the old link stops working. Returns the address and name to send
-- to, or no row when there is no open invitation.
CREATE FUNCTION console_resend_first_admin(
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
    INSERT INTO audit_log (company_id, id, actor_id, action, subject_type, subject_id, detail)
    VALUES (p_company, new_ulid(), p_staff, 'invitation.resent', 'invitation', v_id,
            jsonb_build_object('email', v_email,
                               'role', (SELECT r.name FROM roles r WHERE r.company_id = p_company AND r.id = v_role),
                               'by', 'staff'));
    invitee_email := v_email;
    invitee_name := v_name;
    RETURN NEXT;
END
$$;

-- Cancels the open first-admin invitation. False when there is none.
CREATE FUNCTION console_cancel_first_admin(p_company varchar(26), p_staff bigint, p_at timestamptz)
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
    INSERT INTO audit_log (company_id, id, actor_id, action, subject_type, subject_id, detail)
    VALUES (p_company, new_ulid(), p_staff, 'invitation.cancelled', 'invitation', v_id,
            jsonb_build_object('email', v_email,
                               'role', (SELECT r.name FROM roles r WHERE r.company_id = p_company AND r.id = v_role),
                               'by', 'staff'));
    RETURN true;
END
$$;

-- The open first-admin invitations, for the console's list: which company
-- and until when, never the address.
CREATE FUNCTION console_admin_invitations() RETURNS TABLE (company_id varchar(26), expires_at timestamptz)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT i.company_id, i.expires_at
    FROM invitations i
    WHERE i.by_staff AND i.accepted_at IS NULL AND i.cancelled_at IS NULL
    ORDER BY i.company_id
$$;

REVOKE ALL ON FUNCTION
    console_invite_first_admin(varchar, varchar, text, text, text, bigint, timestamptz, timestamptz),
    console_resend_first_admin(varchar, text, bigint, timestamptz, timestamptz),
    console_cancel_first_admin(varchar, bigint, timestamptz),
    console_admin_invitations()
    FROM PUBLIC;
GRANT EXECUTE ON FUNCTION
    console_invite_first_admin(varchar, varchar, text, text, text, bigint, timestamptz, timestamptz),
    console_resend_first_admin(varchar, text, bigint, timestamptz, timestamptz),
    console_cancel_first_admin(varchar, bigint, timestamptz),
    console_admin_invitations()
    TO recordant_app;

GRANT CREATE ON SCHEMA public TO recordant_console;
ALTER FUNCTION console_invite_first_admin(varchar, varchar, text, text, text, bigint, timestamptz, timestamptz)
    OWNER TO recordant_console;
ALTER FUNCTION console_resend_first_admin(varchar, text, bigint, timestamptz, timestamptz) OWNER TO recordant_console;
ALTER FUNCTION console_cancel_first_admin(varchar, bigint, timestamptz) OWNER TO recordant_console;
ALTER FUNCTION console_admin_invitations() OWNER TO recordant_console;
REVOKE CREATE ON SCHEMA public FROM recordant_console;

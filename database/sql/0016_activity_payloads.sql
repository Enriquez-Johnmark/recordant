-- W2.4 (D-147, D-061): each Activity log entry is split from its payload.
--
-- The entry (who, what, when, the object's id, and for access events the IP
-- address and device) can only be added to. The payload (old and new values,
-- names, addresses) sits in its own row, so it can be blanked on a client's
-- instruction without touching the entry: the hash chain (W5.1) will cover
-- entries only, and erasing a payload will not break it.

-- 1. The payloads.
CREATE TABLE activity_payloads (
    company_id  varchar(26) NOT NULL,
    entry_id    varchar(26) NOT NULL CHECK (entry_id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    payload     jsonb NOT NULL,
    -- When the purge role blanked it (D-101); NULL while it is whole.
    redacted_at timestamptz,
    PRIMARY KEY (company_id, entry_id),
    FOREIGN KEY (company_id, entry_id) REFERENCES activity_log (company_id, id),
    CHECK ((redacted_at IS NULL) OR (payload = '{}'::jsonb))
);

-- Payloads are added, never changed, except that the purge role may blank
-- one (erasure, D-061) or delete it with its entry when a company leaves
-- (exit deletion, D-083, D-101). Nothing else may change or delete them.
CREATE FUNCTION payload_changes() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF current_user <> 'recordant_purge' THEN
        RAISE EXCEPTION '% is write-once: % is not allowed', TG_TABLE_NAME, TG_OP
            USING ERRCODE = 'insufficient_privilege';
    END IF;
    IF TG_OP = 'UPDATE' AND (
        NEW.company_id IS DISTINCT FROM OLD.company_id
        OR NEW.entry_id IS DISTINCT FROM OLD.entry_id
        OR NEW.payload <> '{}'::jsonb
        OR NEW.redacted_at IS NULL
    ) THEN
        RAISE EXCEPTION 'a payload can only be blanked'
            USING ERRCODE = 'insufficient_privilege';
    END IF;
    RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
END
$$;
REVOKE ALL ON FUNCTION payload_changes() FROM PUBLIC;
CREATE TRIGGER activity_payloads_write_once
    BEFORE UPDATE OR DELETE ON activity_payloads
    FOR EACH ROW EXECUTE FUNCTION payload_changes();
CREATE TRIGGER activity_payloads_no_truncate
    BEFORE TRUNCATE ON activity_payloads
    FOR EACH STATEMENT EXECUTE FUNCTION block_changes();

ALTER TABLE activity_payloads ENABLE ROW LEVEL SECURITY;
ALTER TABLE activity_payloads FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON activity_payloads TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, INSERT ON activity_payloads TO recordant_app;
GRANT SELECT, UPDATE, DELETE ON activity_payloads TO recordant_purge;

-- The console adds the payloads of its invitation entries (0012), and only
-- those: every one of them says it was our staff.
GRANT INSERT (company_id, entry_id, payload) ON activity_payloads TO recordant_console;
CREATE POLICY console_invitations ON activity_payloads
    FOR INSERT TO recordant_console
    WITH CHECK (payload ->> 'by' = 'staff');

-- 2. Today's details move to payloads. Row-level security is forced even for
--    the owner, and a migration has no company, so the owner lifts the force
--    for this one statement and puts it back in the same transaction.
ALTER TABLE activity_log NO FORCE ROW LEVEL SECURITY;
ALTER TABLE activity_payloads NO FORCE ROW LEVEL SECURITY;
INSERT INTO activity_payloads (company_id, entry_id, payload)
SELECT company_id, id, detail FROM activity_log WHERE detail <> '{}'::jsonb;
ALTER TABLE activity_log FORCE ROW LEVEL SECURITY;
ALTER TABLE activity_payloads FORCE ROW LEVEL SECURITY;
ALTER TABLE activity_log DROP COLUMN detail;

-- 3. Access events (views, previews, downloads, exports) record the IP
--    address and the device, described as the Account page describes it
--    ("Chrome on Windows"). Views are grouped per person, per Version, per
--    10 minutes (D-060): a grouped entry names its 10-minute bucket on the
--    clock, and one unique index keeps it to one entry per bucket, also when
--    two views arrive at once.
ALTER TABLE activity_log
    ADD COLUMN ip inet,
    ADD COLUMN device text,
    ADD COLUMN bucket timestamptz,
    ADD CONSTRAINT activity_log_bucket_names_who_and_what
        CHECK (bucket IS NULL OR (actor_id IS NOT NULL AND subject_id IS NOT NULL));
CREATE UNIQUE INDEX activity_log_one_entry_per_bucket
    ON activity_log (company_id, actor_id, action, subject_type, subject_id, bucket)
    WHERE bucket IS NOT NULL;

-- 4. The one writer (0015), now writing the entry and its payload apart, and
--    access events with their IP address, device and bucket. A change event
--    names only the columns the console may insert, so the console's
--    functions, which call it with the first seven arguments, keep working.
--    A grouped event already written in its bucket adds nothing and is not
--    an error: the view stays logged.
DROP FUNCTION activity_add(varchar, varchar, bigint, text, text, varchar, jsonb);
CREATE FUNCTION activity_add(
    p_company varchar(26), p_id varchar(26), p_actor bigint, p_action text,
    p_subject_type text, p_subject_id varchar(26), p_payload jsonb,
    p_ip inet DEFAULT NULL, p_device text DEFAULT NULL, p_bucket timestamptz DEFAULT NULL
) RETURNS void
    LANGUAGE plpgsql VOLATILE SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF p_ip IS NULL AND p_device IS NULL AND p_bucket IS NULL THEN
        INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, subject_id)
        VALUES (p_company, p_id, p_actor, p_action, p_subject_type, p_subject_id);
    ELSE
        INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, subject_id, ip, device, bucket)
        VALUES (p_company, p_id, p_actor, p_action, p_subject_type, p_subject_id, p_ip, p_device, p_bucket)
        ON CONFLICT (company_id, actor_id, action, subject_type, subject_id, bucket) WHERE bucket IS NOT NULL
        DO NOTHING;
        IF NOT FOUND THEN
            RETURN;
        END IF;
    END IF;
    IF p_payload IS NOT NULL AND p_payload <> '{}'::jsonb THEN
        INSERT INTO activity_payloads (company_id, entry_id, payload)
        VALUES (p_company, p_id, p_payload);
    END IF;
END
$$;
REVOKE ALL ON FUNCTION activity_add(varchar, varchar, bigint, text, text, varchar, jsonb, inet, text, timestamptz)
    FROM PUBLIC;
GRANT EXECUTE ON FUNCTION activity_add(varchar, varchar, bigint, text, text, varchar, jsonb, inet, text, timestamptz)
    TO recordant_app, recordant_console;

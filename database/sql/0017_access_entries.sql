-- Access entries: views and downloads of a Version (W2.4, D-147).
--
-- Versions are still the spike's table, keyed by their Document and number
-- (W2.1 rebuilds them), so an access entry names the Document as its
-- subject and the Version's number in a column of its own. Views are
-- grouped per person, per Version, per 10 minutes on the clock: the bucket's
-- unique index now includes the number, so ten views of version 2 make one
-- entry and a view of version 3 in the same ten minutes makes another.
--
-- Only access entries record an IP address and device, and they always do;
-- a bucket is always on a 10-minute boundary.

ALTER TABLE activity_log
    ADD COLUMN version integer CHECK (version > 0),
    DROP CONSTRAINT activity_log_bucket_names_who_and_what,
    ADD CONSTRAINT activity_log_only_access_records_where_from CHECK (
        (version IS NULL AND ip IS NULL AND device IS NULL AND bucket IS NULL)
        OR (version IS NOT NULL AND ip IS NOT NULL AND device IS NOT NULL
            AND actor_id IS NOT NULL AND subject_type = 'document' AND subject_id IS NOT NULL)
    ),
    ADD CONSTRAINT activity_log_bucket_is_ten_minutes
        CHECK (bucket IS NULL OR extract(epoch FROM bucket) % 600 = 0);

DROP INDEX activity_log_one_entry_per_bucket;
CREATE UNIQUE INDEX activity_log_one_entry_per_bucket
    ON activity_log (company_id, actor_id, action, subject_type, subject_id, version, bucket)
    WHERE bucket IS NOT NULL;

-- The one writer (0015, 0016), now taking the Version's number. A change
-- event (no number) names only the columns the console may insert, so the
-- console's functions, which call it with the first seven arguments, keep
-- working. A view already written in its bucket adds nothing and is not an
-- error: the view stays logged.
DROP FUNCTION activity_add(varchar, varchar, bigint, text, text, varchar, jsonb, inet, text, timestamptz);
CREATE FUNCTION activity_add(
    p_company varchar(26), p_id varchar(26), p_actor bigint, p_action text,
    p_subject_type text, p_subject_id varchar(26), p_payload jsonb,
    p_version integer DEFAULT NULL, p_ip inet DEFAULT NULL, p_device text DEFAULT NULL,
    p_bucket timestamptz DEFAULT NULL
) RETURNS void
    LANGUAGE plpgsql VOLATILE SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF p_version IS NULL THEN
        INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, subject_id)
        VALUES (p_company, p_id, p_actor, p_action, p_subject_type, p_subject_id);
    ELSE
        INSERT INTO activity_log
            (company_id, id, actor_id, action, subject_type, subject_id, version, ip, device, bucket)
        VALUES
            (p_company, p_id, p_actor, p_action, p_subject_type, p_subject_id, p_version, p_ip, p_device, p_bucket)
        ON CONFLICT (company_id, actor_id, action, subject_type, subject_id, version, bucket)
            WHERE bucket IS NOT NULL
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
REVOKE ALL ON FUNCTION activity_add(varchar, varchar, bigint, text, text, varchar, jsonb, integer, inet, text, timestamptz)
    FROM PUBLIC;
GRANT EXECUTE ON FUNCTION activity_add(varchar, varchar, bigint, text, text, varchar, jsonb, integer, inet, text, timestamptz)
    TO recordant_app, recordant_console;

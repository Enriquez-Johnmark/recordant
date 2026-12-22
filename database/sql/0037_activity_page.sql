-- The Activity page (W5.4, D-162): who did what across the company, for its
-- admins, and its CSV export.

-- 1. Who acted. The page lists the people it can be filtered by, and names
--    someone who has left. An index makes both quick on a long log.
CREATE INDEX activity_log_by_actor ON activity_log (company_id, actor_id);

--    Inside a company the app sees only its members (0007), so a person who
--    has left has no name there. This function gives the name of everyone who
--    is a member, or whose own actions are in this company's log, and says
--    which: having acted here is the proof that they once belonged. Our
--    staff are in the log too (an invitation from the console, W1.4); it
--    says so and never gives their name.
GRANT SELECT (company_id, actor_id) ON activity_log TO recordant_lookup;
CREATE POLICY who_acted_lookup ON activity_log
    FOR SELECT TO recordant_lookup
    USING (company_id = app_company_id());
GRANT SELECT (name) ON users TO recordant_lookup;

CREATE FUNCTION activity_people() RETURNS TABLE (user_id bigint, name text, member boolean, staff boolean)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    -- From one actor to the next by the index, not entry by entry.
    WITH RECURSIVE acted (id) AS (
        (SELECT l.actor_id FROM activity_log l
         WHERE l.company_id = app_company_id() AND l.actor_id IS NOT NULL
         ORDER BY l.actor_id LIMIT 1)
        UNION ALL
        SELECT (SELECT l.actor_id FROM activity_log l
                WHERE l.company_id = app_company_id() AND l.actor_id > a.id
                ORDER BY l.actor_id LIMIT 1)
        FROM acted a WHERE a.id IS NOT NULL
    ), members (id) AS (
        SELECT m.user_id FROM memberships m WHERE m.company_id = app_company_id()
    )
    SELECT u.id, CASE WHEN NOT u.is_staff THEN u.name END, u.id IN (SELECT id FROM members), u.is_staff
    FROM (SELECT id FROM acted UNION SELECT id FROM members) p
    JOIN users u ON u.id = p.id
$$;
REVOKE ALL ON FUNCTION activity_people() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION activity_people() TO recordant_app;
GRANT CREATE ON SCHEMA public TO recordant_lookup;
ALTER FUNCTION activity_people() OWNER TO recordant_lookup;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;

-- 2. An export takes the log away, so its entry records where from, as a
--    view or a download does (D-147). It is about the log itself: it names
--    no Document and no Version.
ALTER TABLE activity_log
    DROP CONSTRAINT activity_log_only_access_records_where_from,
    ADD CONSTRAINT activity_log_only_access_records_where_from CHECK (
        CASE WHEN action = 'activity.exported'
            THEN version IS NULL AND bucket IS NULL AND ip IS NOT NULL AND device IS NOT NULL
                AND actor_id IS NOT NULL AND subject_type IS NOT DISTINCT FROM 'activity_log' AND subject_id IS NULL
            ELSE (version IS NULL AND ip IS NULL AND device IS NULL AND bucket IS NULL)
                OR (version IS NOT NULL AND ip IS NOT NULL AND device IS NOT NULL
                    AND actor_id IS NOT NULL AND subject_type = 'document' AND subject_id IS NOT NULL)
        END
    );

--    The one log writer (0035), which now also writes where an entry with no
--    Version came from. The rest is as it was.
CREATE OR REPLACE FUNCTION activity_add(
    p_company varchar(26), p_id varchar(26), p_actor bigint, p_action text,
    p_subject_type text, p_subject_id varchar(26), p_payload jsonb,
    p_version integer DEFAULT NULL, p_ip inet DEFAULT NULL, p_device text DEFAULT NULL,
    p_bucket timestamptz DEFAULT NULL
) RETURNS void
    LANGUAGE plpgsql VOLATILE SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF p_version IS NULL AND p_ip IS NULL THEN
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
    IF current_user <> 'recordant_app' THEN
        PERFORM chain_new_entries();
    END IF;
END
$$;

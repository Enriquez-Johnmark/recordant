-- Notifications (W10.5, D-228): what others did with the Documents a person
-- took part in. A row says who is told of what, and never a title or a name:
-- whether its person may open the Document is asked each time it is shown,
-- counted or sent.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

CREATE TABLE notifications (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    user_id bigint NOT NULL,
    kind text NOT NULL,
    document_id varchar(26) NOT NULL,
    -- The Version it is about; none when it is about the Document itself.
    version_id varchar(26),
    -- Who did it; none for the system.
    actor_id bigint REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    read_at timestamptz,
    emailed_at timestamptz,
    PRIMARY KEY (company_id, id),
    CONSTRAINT notifications_kind_is_known CHECK (kind IN ('filed', 'version_added', 'version_official', 'version_withdrawn')),
    CONSTRAINT notifications_name_the_version CHECK ((version_id IS NULL) = (kind = 'filed')),
    -- They go with the person, the Document or the Version.
    CONSTRAINT notifications_person
        FOREIGN KEY (company_id, user_id) REFERENCES memberships (company_id, user_id) ON DELETE CASCADE,
    CONSTRAINT notifications_document
        FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id) ON DELETE CASCADE,
    CONSTRAINT notifications_version
        FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id) ON DELETE CASCADE
);
CREATE INDEX notifications_by_person ON notifications (company_id, user_id, created_at DESC, id DESC);
CREATE INDEX notifications_unread ON notifications (company_id, user_id) WHERE read_at IS NULL;
CREATE INDEX notifications_to_send ON notifications (company_id, user_id) WHERE read_at IS NULL AND emailed_at IS NULL;
CREATE INDEX notifications_by_document ON notifications (company_id, document_id);
CREATE INDEX notifications_by_version ON notifications (company_id, version_id);

ALTER TABLE notifications ENABLE ROW LEVEL SECURITY;
ALTER TABLE notifications FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON notifications TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

GRANT SELECT, DELETE,
      INSERT (company_id, id, user_id, kind, document_id, version_id, actor_id),
      UPDATE (read_at, emailed_at) ON notifications TO recordant_app;
GRANT SELECT, DELETE ON notifications TO recordant_purge;
-- The worker adds the Versions people are told of, so it asks who took part.
GRANT INSERT (company_id, id, user_id, kind, document_id, version_id, actor_id) ON notifications TO recordant_worker;
GRANT SELECT (created_by, filed_by) ON documents TO recordant_worker;

-- When each person has them by email.
ALTER TABLE memberships ADD COLUMN notification_emails text NOT NULL DEFAULT 'daily'
    CONSTRAINT memberships_notification_emails_are_known CHECK (notification_emails IN ('at_once', 'daily', 'never'));

-- The companies where someone who chose `p_emails` has one to be sent. It
-- names no person and no Document.
GRANT SELECT (company_id, user_id, read_at, emailed_at) ON notifications TO recordant_console;
GRANT SELECT (user_id, notification_emails) ON memberships TO recordant_console;
CREATE POLICY console_counts ON notifications
    FOR SELECT TO recordant_console
    USING (true);

GRANT CREATE ON SCHEMA public TO recordant_console;
SET LOCAL ROLE recordant_console;
CREATE FUNCTION companies_to_notify(p_emails text) RETURNS SETOF varchar(26)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT DISTINCT n.company_id
    FROM notifications n
    JOIN memberships m ON m.company_id = n.company_id AND m.user_id = n.user_id
    WHERE n.read_at IS NULL AND n.emailed_at IS NULL
      AND m.deactivated_at IS NULL AND m.notification_emails = p_emails
$$;
REVOKE ALL ON FUNCTION companies_to_notify(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION companies_to_notify(text) TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_console;

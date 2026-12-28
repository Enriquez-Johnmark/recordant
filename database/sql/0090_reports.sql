-- Reports (W10.7, D-232): one that is taken away as a file records where
-- from, as the other exports do (0069). It is about the company.
-- The check is only made wider, so nothing that runs now can break it.
-- squawk-ignore-file ban-drop-constraint
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

ALTER TABLE activity_log
    DROP CONSTRAINT activity_log_only_access_records_where_from,
    ADD CONSTRAINT activity_log_only_access_records_where_from CHECK (
        CASE WHEN action IN ('activity.exported', 'company.export_downloaded', 'personal_data.exported', 'report.exported')
            THEN version IS NULL AND bucket IS NULL AND ip IS NOT NULL AND device IS NOT NULL
                AND actor_id IS NOT NULL AND subject_id IS NULL
                AND subject_type IS NOT DISTINCT FROM
                    CASE action WHEN 'activity.exported' THEN 'activity_log' ELSE 'company' END
            ELSE (version IS NULL AND ip IS NULL AND device IS NULL AND bucket IS NULL)
                OR (version IS NOT NULL AND ip IS NOT NULL AND device IS NOT NULL
                    AND actor_id IS NOT NULL AND subject_type = 'document' AND subject_id IS NOT NULL)
        END
    ) NOT VALID;

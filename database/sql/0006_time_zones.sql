-- Time zones (W1.12, D-063, D-121): the framework's own tables store times
-- with a time zone, like ours.
--
-- The framework sends every time as timestamptz. Into a column without a time
-- zone, PostgreSQL writes the server's local wall-clock time, and the framework
-- reads it back as if it were UTC. On a server whose TimeZone is Asia/Manila
-- every such time came back eight hours late (tests/time.rs). With timestamptz
-- the column holds the instant itself, whatever the server's setting.
--
-- Existing values were written in this server's TimeZone, so the plain cast
-- reads them the way PostgreSQL wrote them.
ALTER TABLE users
    ALTER COLUMN email_verified_at TYPE timestamptz USING email_verified_at::timestamptz,
    ALTER COLUMN created_at TYPE timestamptz USING created_at::timestamptz,
    ALTER COLUMN updated_at TYPE timestamptz USING updated_at::timestamptz;

ALTER TABLE sessions
    ALTER COLUMN last_activity TYPE timestamptz USING last_activity::timestamptz;

ALTER TABLE cache
    ALTER COLUMN expiration TYPE timestamptz USING expiration::timestamptz;

ALTER TABLE cache_locks
    ALTER COLUMN expiration TYPE timestamptz USING expiration::timestamptz;

ALTER TABLE jobs
    ALTER COLUMN reserved_at TYPE timestamptz USING reserved_at::timestamptz,
    ALTER COLUMN available_at TYPE timestamptz USING available_at::timestamptz,
    ALTER COLUMN created_at TYPE timestamptz USING created_at::timestamptz;

ALTER TABLE job_batches
    ALTER COLUMN cancelled_at TYPE timestamptz USING cancelled_at::timestamptz,
    ALTER COLUMN created_at TYPE timestamptz USING created_at::timestamptz,
    ALTER COLUMN finished_at TYPE timestamptz USING finished_at::timestamptz;

ALTER TABLE failed_jobs
    ALTER COLUMN failed_at TYPE timestamptz USING failed_at::timestamptz;

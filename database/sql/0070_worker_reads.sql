-- The worker's own login (W3.5, 0048) could touch the queue `scan` alone. The
-- text of files is read on that server too, from two queues of its own (W4.1,
-- W4.3): with this login a file sent there was refused, and those that wait
-- were not seen.
-- `queue` is read as text, so that a restored database has this in the same
-- words.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

ALTER POLICY own_queue ON jobs
    USING (queue::text IN ('scan', 'read', 'read-later')) WITH CHECK (queue::text IN ('scan', 'read', 'read-later'));
ALTER POLICY own_queue ON failed_jobs
    USING (queue::text IN ('scan', 'read', 'read-later')) WITH CHECK (queue::text IN ('scan', 'read', 'read-later'));

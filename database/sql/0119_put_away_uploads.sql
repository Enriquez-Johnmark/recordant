-- A file that was not accepted stays in its sender's Inbox for 30 days. They
-- may put it away once they have seen why (W3.7).
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- One that our staff release afterwards (D-193) is no longer rejected, and
-- whoever looks for those put away asks for the status too.
ALTER TABLE uploads ADD COLUMN put_away_at timestamptz;

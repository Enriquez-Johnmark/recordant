-- A company may shorten the idle time of its people's sessions (W1.7, D-141).
-- Empty means the standard 60 minutes. The setting screen comes with the
-- other company settings in W7.1; until then only provisioning sets it.
ALTER TABLE companies
    ADD COLUMN idle_minutes smallint,
    ADD CONSTRAINT companies_idle_minutes_check CHECK (idle_minutes BETWEEN 15 AND 60);

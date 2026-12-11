-- Two-step sign-in (W1.6, D-144): recovery codes and passkeys.
--
-- Both belong to a person, not a company, as users do, so row-level security
-- shows them as users are shown (0007): every row at sign-in, before a
-- company is chosen; inside a company, only its members' rows.

-- The id a person's passkeys carry for them: random, so it says nothing
-- about the person or how many accounts there are.
ALTER TABLE users ADD COLUMN passkey_handle uuid NOT NULL DEFAULT gen_random_uuid();
ALTER TABLE users ADD CONSTRAINT users_passkey_handle_key UNIQUE (passkey_handle);

-- Ten single-use codes, kept only as keyed hashes (HMAC-SHA-256 with the app
-- key): the codes are random, so a slow hash adds nothing.
CREATE TABLE recovery_codes (
    user_id bigint NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    code_hash char(64) NOT NULL CHECK (code_hash ~ '^[0-9a-f]{64}$'),
    used_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, code_hash)
);

-- A person's passkeys: the credential as webauthn-rs stores it, a name the
-- person chose, and when it was added and last used.
CREATE TABLE passkeys (
    id varchar(26) PRIMARY KEY CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    user_id bigint NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    credential_id text NOT NULL UNIQUE,
    name varchar(60) NOT NULL CHECK (length(btrim(name)) > 0),
    credential jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz
);
CREATE INDEX passkeys_user_id_idx ON passkeys (user_id);

ALTER TABLE recovery_codes ENABLE ROW LEVEL SECURITY;
ALTER TABLE recovery_codes FORCE ROW LEVEL SECURITY;
CREATE POLICY recovery_codes_by_person ON recovery_codes TO recordant_app
    USING (app_user_visible(user_id))
    WITH CHECK (app_user_visible(user_id));

ALTER TABLE passkeys ENABLE ROW LEVEL SECURITY;
ALTER TABLE passkeys FORCE ROW LEVEL SECURITY;
CREATE POLICY passkeys_by_person ON passkeys TO recordant_app
    USING (app_user_visible(user_id))
    WITH CHECK (app_user_visible(user_id));

GRANT SELECT, INSERT, UPDATE, DELETE ON recovery_codes, passkeys TO recordant_app;

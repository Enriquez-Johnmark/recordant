-- The hash chain (W5.1, D-161, D-061; ADR 0004). Every Activity log entry
-- gets a link in its company's chain as the transaction that writes it ends:
-- a fingerprint (SHA-256) of the whole entry together with the fingerprint
-- of the entry before it, so changing, removing or slipping in an old entry
-- breaks every link from there on. src/chain.rs works the same fingerprints
-- out again, on its own, and names the first that does not fit.
--
-- - Links are rows of their own: activity_log stays insert-only.
-- - The payload is covered through a fingerprint mixed with a random secret
--   kept beside it. Erasing the payload erases the secret with it, so the
--   chain still verifies and the erased value cannot be guessed.
-- - A link about a Document or one of its Versions also names that
--   Document's link before it, so one Document's history can be checked on
--   its own.
-- - One role owns the functions that add links, so the app's own login can
--   read the chain and never write it.
-- - An entry without a link cannot be committed.

-- 1. The role, made like the console's (0009): no login, no powers, and the
--    migrating user may switch to it but does not inherit its rights.
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'recordant_chain') THEN
        BEGIN
            CREATE ROLE recordant_chain NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE;
        EXCEPTION
            WHEN unique_violation OR duplicate_object THEN
                NULL; -- another database on this server created it at the same moment
            WHEN insufficient_privilege THEN
                RAISE EXCEPTION 'role recordant_chain does not exist, and % cannot create it', current_user
                    USING HINT = 'A database administrator must run database/provision.sql first.';
        END;
    END IF;
    IF EXISTS (
        SELECT 1 FROM pg_roles
        WHERE rolname = 'recordant_chain' AND (rolsuper OR rolbypassrls OR rolcanlogin)
    ) THEN
        RAISE EXCEPTION 'role recordant_chain exists with SUPERUSER, BYPASSRLS or LOGIN; refusing to continue';
    END IF;
    IF NOT (SELECT rolsuper FROM pg_roles WHERE rolname = current_user)
       AND NOT pg_has_role(current_user, 'recordant_chain', 'SET') THEN
        BEGIN
            EXECUTE format('GRANT recordant_chain TO %I WITH INHERIT FALSE, SET TRUE', current_user);
        EXCEPTION WHEN insufficient_privilege THEN
            RAISE EXCEPTION 'role recordant_chain was created by another user, so % cannot take it on', current_user
                USING HINT = format('A database administrator must run once: GRANT recordant_chain TO %I WITH INHERIT FALSE, SET TRUE', current_user);
        END;
    END IF;
END
$$;

-- 2. A payload's secret: 244 random bits, gone once it is blanked. Adding
--    the column gives every payload there is one of its own.
ALTER TABLE activity_payloads
    ADD COLUMN secret bytea DEFAULT uuid_send(gen_random_uuid()) || uuid_send(gen_random_uuid());

CREATE OR REPLACE FUNCTION payload_changes() RETURNS trigger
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
    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    -- What is left must not help anyone guess what was there (D-161).
    NEW.secret := NULL;
    RETURN NEW;
END
$$;

-- Those blanked before today keep none either. Row-level security is forced
-- even for the owner, and the write-once rule is for people: both wait for
-- this one statement, as in 0016 and 0031.
ALTER TABLE activity_payloads NO FORCE ROW LEVEL SECURITY;
ALTER TABLE activity_payloads DISABLE TRIGGER activity_payloads_write_once;
UPDATE activity_payloads SET secret = NULL WHERE redacted_at IS NOT NULL;
ALTER TABLE activity_payloads ENABLE TRIGGER activity_payloads_write_once;
ALTER TABLE activity_payloads FORCE ROW LEVEL SECURITY;
ALTER TABLE activity_payloads
    ADD CONSTRAINT activity_payloads_secret_goes_with_the_payload
        CHECK ((secret IS NULL) = (redacted_at IS NOT NULL) AND octet_length(secret) = 32);

-- 3. The chain.
CREATE TABLE activity_chain (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    -- 1, 2, 3 and so on in each company, in the order they were committed.
    position bigint NOT NULL CHECK (position >= 1),
    entry_id varchar(26) NOT NULL,
    -- The Document it is about, directly or through a Version. It outlives
    -- the Document, as the entry does.
    document_id varchar(26) CHECK (document_id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    -- Of the secret and the payload; none for an entry without a payload,
    -- or one whose payload was blanked before the chain began.
    payload_hash text CHECK (payload_hash ~ '^[0-9a-f]{64}$'),
    -- Of the link before this one; none for the company's first.
    previous text CHECK (previous ~ '^[0-9a-f]{64}$'),
    -- Of the last link before this one about the same Document.
    document_previous text CHECK (document_previous ~ '^[0-9a-f]{64}$'),
    -- The entry was there before the chain began: the chain says nothing of
    -- what may have happened to it until chained_at.
    from_before boolean NOT NULL,
    chained_at timestamptz NOT NULL,
    hash text NOT NULL CHECK (hash ~ '^[0-9a-f]{64}$'),
    PRIMARY KEY (company_id, position),
    CONSTRAINT activity_chain_one_link_per_entry UNIQUE (company_id, entry_id),
    CONSTRAINT activity_chain_only_the_first_follows_nothing CHECK ((position = 1) = (previous IS NULL)),
    CONSTRAINT activity_chain_links_an_entry
        FOREIGN KEY (company_id, entry_id) REFERENCES activity_log (company_id, id)
        DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX activity_chain_document_index ON activity_chain (company_id, document_id, position)
    WHERE document_id IS NOT NULL;

CREATE TRIGGER activity_chain_insert_only
    BEFORE UPDATE OR DELETE ON activity_chain
    FOR EACH ROW EXECUTE FUNCTION block_changes();
CREATE TRIGGER activity_chain_no_truncate
    BEFORE TRUNCATE ON activity_chain
    FOR EACH STATEMENT EXECUTE FUNCTION block_changes();

ALTER TABLE activity_chain ENABLE ROW LEVEL SECURITY;
ALTER TABLE activity_chain FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON activity_chain TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT ON activity_chain TO recordant_app;
GRANT SELECT, DELETE ON activity_chain TO recordant_purge;

-- What adding a link needs, and no more.
CREATE POLICY chain ON activity_chain TO recordant_chain USING (true) WITH CHECK (true);
GRANT SELECT, INSERT ON activity_chain TO recordant_chain;
CREATE POLICY chain ON activity_log FOR SELECT TO recordant_chain USING (true);
GRANT SELECT ON activity_log TO recordant_chain;
CREATE POLICY chain ON activity_payloads FOR SELECT TO recordant_chain USING (true);
GRANT SELECT ON activity_payloads TO recordant_chain;
CREATE POLICY chain ON versions FOR SELECT TO recordant_chain USING (true);
GRANT SELECT (company_id, id, document_id) ON versions TO recordant_chain;

-- 4. Adding links. Every new entry is noted for the transaction it is in,
--    whatever wrote it; a savepoint that rolls back takes its notes along.
CREATE FUNCTION note_new_entry() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM set_config('app.unchained',
        concat_ws(' ', nullif(current_setting('app.unchained', true), ''), NEW.company_id || ':' || NEW.id), true);
    RETURN NULL;
END
$$;
REVOKE ALL ON FUNCTION note_new_entry() FROM PUBLIC;
CREATE TRIGGER activity_log_note_for_the_chain
    AFTER INSERT ON activity_log
    FOR EACH ROW EXECUTE FUNCTION note_new_entry();

GRANT CREATE ON SCHEMA public TO recordant_chain;
SET LOCAL ROLE recordant_chain;

-- The text a fingerprint is taken of: each field with its length in bytes
-- before it, and a dash for one that is not set, so no two entries can read
-- the same.
CREATE FUNCTION chain_text(VARIADIC fields text[]) RETURNS text
    LANGUAGE sql IMMUTABLE
    AS $$
    SELECT string_agg(coalesce(octet_length(convert_to(f.field, 'UTF8')) || ':' || f.field, '-'), ',' ORDER BY f.n)
    FROM unnest(fields) WITH ORDINALITY AS f (field, n)
$$;

CREATE FUNCTION chain_entry(p_company varchar(26), p_entry varchar(26), p_from_before boolean) RETURNS void
    LANGUAGE plpgsql VOLATILE SET search_path = public
    AS $$
DECLARE
    v_entry activity_log;
    v_payload activity_payloads;
    v_position bigint;
    v_previous text;
    v_document varchar(26);
    v_document_previous text;
    v_payload_hash text;
    v_at timestamptz := clock_timestamp();
BEGIN
    -- One transaction at a time adds to a company's chain, until it commits.
    -- The guard asks for this last of all, so nobody who holds it still
    -- waits for something else.
    PERFORM pg_advisory_xact_lock(hashtextextended('recordant activity chain ' || p_company, 0));

    SELECT * INTO STRICT v_entry FROM activity_log l WHERE l.company_id = p_company AND l.id = p_entry;
    SELECT * INTO v_payload FROM activity_payloads p WHERE p.company_id = p_company AND p.entry_id = p_entry;
    SELECT c.position, c.hash INTO v_position, v_previous
    FROM activity_chain c WHERE c.company_id = p_company ORDER BY c.position DESC LIMIT 1;
    v_position := coalesce(v_position, 0) + 1;

    IF v_payload.secret IS NOT NULL THEN
        v_payload_hash := encode(sha256(v_payload.secret || convert_to(v_payload.payload::text, 'UTF8')), 'hex');
    END IF;
    -- A Version deleted permanently in this very transaction is named by the
    -- entry that says so.
    v_document := CASE v_entry.subject_type
        WHEN 'document' THEN v_entry.subject_id
        WHEN 'version' THEN coalesce(
            (SELECT v.document_id FROM versions v WHERE v.company_id = p_company AND v.id = v_entry.subject_id),
            v_payload.payload ->> 'document_id')
    END;
    SELECT c.hash INTO v_document_previous
    FROM activity_chain c
    WHERE c.company_id = p_company AND c.document_id = v_document
    ORDER BY c.position DESC LIMIT 1;

    INSERT INTO activity_chain
        (company_id, position, entry_id, document_id, payload_hash, previous, document_previous,
         from_before, chained_at, hash)
    VALUES
        (p_company, v_position, p_entry, v_document, v_payload_hash, v_previous, v_document_previous,
         p_from_before, v_at,
         encode(sha256(convert_to(chain_text(
             'recordant-chain-1', p_company, v_position::text, v_previous, v_document, v_document_previous,
             p_from_before::text, (extract(epoch FROM v_at) * 1000000)::bigint::text,
             v_entry.id, (extract(epoch FROM v_entry.occurred_at) * 1000000)::bigint::text,
             v_entry.actor_id::text, v_entry.action, v_entry.subject_type, v_entry.subject_id,
             v_entry.version::text, v_entry.ip::text, v_entry.device,
             (extract(epoch FROM v_entry.bucket) * 1000000)::bigint::text, v_payload_hash), 'UTF8')), 'hex'));
END
$$;

-- Link the entries this transaction wrote, in the order it wrote them. The
-- guard (src/tenancy.rs) calls it as a company's transaction ends.
CREATE FUNCTION chain_new_entries() RETURNS void
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
DECLARE
    v_noted text := current_setting('app.unchained', true);
    v_entry text;
BEGIN
    IF v_noted IS NULL OR v_noted = '' THEN
        RETURN;
    END IF;
    PERFORM set_config('app.unchained', '', true);
    FOREACH v_entry IN ARRAY string_to_array(v_noted, ' ') LOOP
        PERFORM chain_entry(split_part(v_entry, ':', 1), split_part(v_entry, ':', 2), false);
    END LOOP;
END
$$;

REVOKE ALL ON FUNCTION chain_text(text[]), chain_entry(varchar, varchar, boolean), chain_new_entries() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION chain_new_entries() TO recordant_app, recordant_console;

-- 5. The entries there are, in order, as the chain begins.
DO $$
DECLARE
    v_entry record;
BEGIN
    FOR v_entry IN SELECT l.company_id, l.id FROM activity_log l ORDER BY l.company_id, l.occurred_at, l.id LOOP
        PERFORM chain_entry(v_entry.company_id, v_entry.id, true);
    END LOOP;
END
$$;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_chain;

-- 6. From now on no entry commits without its link. It is a reference that
--    waits for the commit, which PostgreSQL checks as the table's owner
--    without row-level security (0021 says why nothing else may wait).
ALTER TABLE activity_log
    ADD CONSTRAINT activity_log_is_chained
        FOREIGN KEY (company_id, id) REFERENCES activity_chain (company_id, entry_id)
        DEFERRABLE INITIALLY DEFERRED;

-- 7. The one log writer (0015, 0017). The guard links what the app writes
--    once everything else in the transaction is done; the console's
--    functions run outside it, and the entry is the last thing they write.
CREATE OR REPLACE FUNCTION activity_add(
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
    IF current_user <> 'recordant_app' THEN
        PERFORM chain_new_entries();
    END IF;
END
$$;

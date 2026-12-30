-- A made-up company with 100,000 Documents, and a second one beside it with a
-- tenth of that (Q5, D-174). Everything is invented and the same each time.
-- It is written with every trigger on, so the database vouches for it: only
-- what the app could have written gets in.
--
--   psql ... -v password_hash='...' -v documents=100000 -f scripts/large/data.sql
\set ON_ERROR_STOP on
SET synchronous_commit = off;

-- An id that says what it is of: 01KC, two letters, twenty digits.
CREATE FUNCTION pg_temp.made(kind text, n bigint) RETURNS varchar(26) LANGUAGE sql IMMUTABLE
    AS $$ SELECT ('01KC' || kind || lpad(n::text, 20, '0'))::varchar(26) $$;
-- One of `many`, spread evenly but not in order.
CREATE FUNCTION pg_temp.one_of(n bigint, many bigint, salt bigint DEFAULT 1) RETURNS bigint LANGUAGE sql IMMUTABLE
    AS $$ SELECT mod(abs(hashint8extended(n, salt)::numeric), many)::bigint $$;

INSERT INTO companies (id, name, slug) VALUES
    (pg_temp.made('CM', 1), 'Dela Cruz Trading Corp.', 'large'),
    (pg_temp.made('CM', 2), 'Dela Cruz Trading Inc.', 'beside');

CREATE PROCEDURE pg_temp.fill(c int, many int, password_hash text) LANGUAGE plpgsql AS $$
DECLARE
    company varchar(26) := pg_temp.made('CM', c);
    -- Every id of this company starts here, so the two never meet.
    base bigint := c * 1000000000::bigint;
    people int := greatest(many / 500, 20);
    folders int := greatest(many / 200, 20);
    contacts int := many / 20;
    first_user bigint;
    types varchar(26)[];
    folder text;
    step int := 1000;
    lot int;
BEGIN
    PERFORM set_config('app.company_id', company, false);
    PERFORM add_presets(company);
    SELECT storage_folder INTO folder FROM companies WHERE id = company;
    INSERT INTO roles (company_id, id, name, abilities)
    SELECT company, pg_temp.made('RN', base + n), 'Team ' || n, ARRAY['use', 'download'] FROM generate_series(1, 10) n;

    INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
    SELECT 'Person ' || n, 'person' || n || '@' || (SELECT slug FROM companies WHERE id = company) || '.test',
           password_hash, now(), now(), now()
    FROM generate_series(1, people) n ORDER BY n;
    SELECT min(id) - 1 INTO first_user FROM users WHERE email LIKE 'person%@' || (SELECT slug FROM companies WHERE id = company) || '.test';
    -- The first is an admin, the second has the Staff role, the rest a team.
    INSERT INTO memberships (company_id, user_id, role_id)
    SELECT company, first_user + n, CASE n
               WHEN 1 THEN (SELECT id FROM roles WHERE company_id = company AND preset = 'admin')
               WHEN 2 THEN (SELECT id FROM roles WHERE company_id = company AND preset = 'staff')
               ELSE pg_temp.made('RN', base + 1 + mod(n, 10)) END
    FROM generate_series(1, people) n;

    -- One Folder in ten is at the top; the others are inside an earlier one.
    FOR lot IN 1..folders LOOP
        INSERT INTO folders (company_id, id, name, parent_id, restricted)
        VALUES (company, pg_temp.made('FD', base + lot), 'Folder ' || lot,
                CASE WHEN lot > 10 AND mod(lot, 10) <> 0 THEN pg_temp.made('FD', base + 1 + pg_temp.one_of(lot, lot / 2)) END,
                lot > 10 AND mod(lot, 25) = 1);
    END LOOP;
    -- Each top Folder is open to three teams, and to Staff.
    INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
    SELECT company, new_ulid(), f.id, r.id, CASE WHEN r.preset = 'staff' THEN 'contribute' ELSE 'view' END
    FROM (SELECT id, row_number() OVER (ORDER BY id) AS n FROM folders WHERE company_id = company AND acl_folder_id = id AND name <> 'General') f
    JOIN (SELECT id, preset, row_number() OVER (ORDER BY id) AS n FROM roles WHERE company_id = company AND (preset IS NULL OR preset = 'staff')) r
      ON r.preset = 'staff' OR mod(f.n + r.n, 4) = 0;
    INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
    SELECT DISTINCT ON (f.id, n) company, new_ulid(), f.id, first_user + n, 'manage'
    FROM generate_series(3, people) n
    JOIN LATERAL (SELECT id FROM folders WHERE company_id = company AND acl_folder_id = id
                  ORDER BY hashtext(id || n) LIMIT 2) f ON true;

    INSERT INTO contacts (company_id, id, name, kind, client, supplier, tin, email, created_by)
    SELECT company, pg_temp.made('CN', base + n), (ARRAY['Santos', 'Reyes', 'Cruz', 'Bautista', 'Ocampo'])[1 + mod(n, 5)] || ' Supply ' || n,
           'organisation', mod(n, 2) = 0, mod(n, 3) = 0, lpad(n::text, 9, '1'), 'office' || n || '@contact.test', first_user + 1
    FROM generate_series(1, contacts) n;
    INSERT INTO projects (company_id, id, name, code, contact_id, status, created_by)
    SELECT company, pg_temp.made('PR', base + n), 'Works at Lot ' || n, 'P-' || n, pg_temp.made('CN', base + 1 + pg_temp.one_of(n, contacts)),
           (ARRAY['active', 'on_hold', 'closed'])[1 + mod(n, 3)], first_user + 1
    FROM generate_series(1, contacts / 2) n;

    SELECT array_agg(id ORDER BY preset_key) INTO types FROM document_types WHERE company_id = company;

    -- The Documents, a thousand to a transaction. One in twenty is in the
    -- first Folder, so that one is long; the others are spread out.
    FOR lot IN 0..(many - 1) / step LOOP
        PERFORM set_config('app.company_id', company, false);
        INSERT INTO documents (company_id, id, title, status, folder_id, document_type_id, reference, document_date,
                               amount, currency, expiry_date, event_date, sensitivity, created_by, filed_by, created_at, filed_at)
        SELECT company, pg_temp.made('DC', base + n),
               (ARRAY['Lease of Unit', 'Sales invoice', 'Official receipt', 'Purchase order', 'Board resolution', 'Business permit'])[1 + pg_temp.one_of(n, 6, 2)] || ' ' || n,
               'filed', pg_temp.made('FD', base + CASE WHEN mod(n, 20) = 0 THEN 1 ELSE 2 + pg_temp.one_of(n, folders - 1) END),
               types[1 + pg_temp.one_of(n, array_length(types, 1), 3)],
               CASE WHEN mod(n, 3) > 0 THEN 'REF-' || n END,
               DATE '2020-01-01' + pg_temp.one_of(n, 2500, 4)::int,
               CASE WHEN mod(n, 2) = 0 THEN 100 + pg_temp.one_of(n, 900000, 5) END, CASE WHEN mod(n, 2) = 0 THEN 'PHP' END,
               CASE WHEN mod(n, 4) = 0 THEN DATE '2025-01-01' + pg_temp.one_of(n, 1500, 6)::int END,
               CASE WHEN mod(n, 5) = 0 THEN DATE '2025-01-01' + pg_temp.one_of(n, 1500, 7)::int END,
               CASE WHEN mod(n, 6) = 0 THEN 'internal' END,
               first_user + 1 + pg_temp.one_of(n, people, 8), first_user + 1 + pg_temp.one_of(n, people, 8),
               timestamptz '2024-01-01 00:00+08' + n * interval '7 minutes', timestamptz '2024-01-01 00:00+08' + n * interval '7 minutes'
        FROM generate_series(lot * step + 1, least((lot + 1) * step, many)) n;

        -- Every Document has one Version, and one in three has a second.
        FOR turn IN 1..2 LOOP
            INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
            SELECT company, pg_temp.made('V' || turn, base + n), folder || '/' || n || '/' || turn,
                   -- Two hundred are the same file as what waits in the Inbox (W3.8).
                   CASE WHEN mod(n, 500) = 0 THEN repeat('b', 64) ELSE encode(sha256((company || n || turn)::bytea), 'hex') END, 100000 + n,
                   -- One in a thousand is a template, a Word file (W14.10).
                   CASE WHEN mod(n, 1000) = 1 THEN 'application/vnd.openxmlformats-officedocument.wordprocessingml.document' ELSE 'application/pdf' END, 'scan-' || n || '.pdf'
            FROM generate_series(lot * step + 1, least((lot + 1) * step, many)) n WHERE turn = 1 OR mod(n, 3) = 0;
            INSERT INTO versions (company_id, id, document_id, created_by)
            SELECT company, pg_temp.made('V' || turn, base + n), pg_temp.made('DC', base + n), first_user + 1 + pg_temp.one_of(n, people, 8)
            FROM generate_series(lot * step + 1, least((lot + 1) * step, many)) n WHERE turn = 1 OR mod(n, 3) = 0;
            -- What is shown of each: two pages.
            INSERT INTO previews (company_id, version_id, pages, ready)
            SELECT company, pg_temp.made('V' || turn, base + n), 2, 2
            FROM generate_series(lot * step + 1, least((lot + 1) * step, many)) n WHERE turn = 1 OR mod(n, 3) = 0;
            INSERT INTO derived_files (company_id, id, version_id, kind, page, storage_key, sha256, size_bytes, media_type)
            SELECT company, new_ulid(), pg_temp.made('V' || turn, base + n), 'preview', page, folder || '/' || n || '/' || turn || '/made/' || page,
                   repeat('c', 64), 200000, 'image/jpeg'
            FROM generate_series(lot * step + 1, least((lot + 1) * step, many)) n, generate_series(1, 2) page WHERE turn = 1 OR mod(n, 3) = 0;
            -- Half of the second ones are still Drafts.
            UPDATE version_states SET state = 'official'
            WHERE company_id = company AND version_id IN (
                SELECT pg_temp.made('V' || turn, base + n)
                FROM generate_series(lot * step + 1, least((lot + 1) * step, many)) n WHERE turn = 1 OR mod(n, 6) = 0);
        END LOOP;

        INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id, sha256)
        SELECT company, pg_temp.made('VP', base + n), first_user + 1 + pg_temp.one_of(n, people, 8), 'scan-' || n || '.pdf', 'application/pdf',
               100000 + n, folder || '/' || n || '/upload', 'gone', 'clean', pg_temp.made('DC', base + n), repeat('a', 64)
        FROM generate_series(lot * step + 1, least((lot + 1) * step, many)) n;
        COMMIT;

        -- Three entries about each: uploaded, filed, and viewed by someone.
        PERFORM set_config('app.company_id', company, false);
        PERFORM activity_add(company, pg_temp.made('A' || e.k, base + n), first_user + 1 + pg_temp.one_of(n, people, CASE e.k WHEN 3 THEN 9 ELSE 8 END), e.action, 'document',
                    pg_temp.made('DC', base + n), e.payload || jsonb_build_object(e.named, 'Paper ' || n),
                    CASE e.k WHEN 3 THEN 1 END, CASE e.k WHEN 3 THEN inet '203.0.113.7' END, CASE e.k WHEN 3 THEN 'Chrome on Windows' END)
        FROM generate_series(lot * step + 1, least((lot + 1) * step, many)) n,
             (VALUES (1, 'document.uploaded', '{}'::jsonb, 'filename'),
                     (2, 'document.filed', jsonb_build_object('folder_id', pg_temp.made('FD', base + 1), 'type', 'Contract / Agreement', 'file_as', 'official'), 'title'),
                     (3, 'document.viewed', '{}'::jsonb, 'filename')) AS e (k, action, payload, named);
        COMMIT;
        -- The triggers' own queries are planned for tables this size.
        IF lot IN (0, 3, 20) THEN
            ANALYZE;
        END IF;
    END LOOP;
    PERFORM set_config('app.company_id', company, false);

    -- One in a hundred is in Trash, sixty wait in the Inbox, some are related.
    UPDATE documents SET trashed_at = now() - interval '1 day', trashed_by = first_user + 1
    WHERE company_id = company AND id IN (SELECT pg_temp.made('DC', base + n) FROM generate_series(50, many, 100) n);
    INSERT INTO documents (company_id, id, title, status, created_by)
    SELECT company, pg_temp.made('DW', base + n), 'Waiting ' || n, 'inbox', first_user + 1 + mod(n, 2) FROM generate_series(1, 60) n;
    INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
    SELECT company, pg_temp.made('VW', base + n), folder || '/w' || n, repeat('b', 64), 1, 'application/pdf', 'waiting.pdf' FROM generate_series(1, 60) n;
    INSERT INTO versions (company_id, id, document_id, created_by)
    SELECT company, pg_temp.made('VW', base + n), pg_temp.made('DW', base + n), first_user + 1 FROM generate_series(1, 60) n;
    INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id, sha256)
    SELECT company, pg_temp.made('VQ', base + n), first_user + 1 + mod(n, 2), 'waiting.pdf', 'application/pdf', 1, folder || '/w' || n, 'gone', 'clean', pg_temp.made('DW', base + n), repeat('b', 64)
    FROM generate_series(1, 60) n;
    INSERT INTO document_relations (company_id, id, kind, from_id, to_id, created_by)
    SELECT company, new_ulid(), 'attachment_of', pg_temp.made('DC', base + n), pg_temp.made('DC', base + n + 20), first_user + 1
    FROM generate_series(1, many - 20, 20) n;
    -- Each file was checked four times, 80 days apart (W5.3).
    INSERT INTO fixity_checks (company_id, version_id, checked_at, outcome)
    SELECT company, o.version_id, now() - (mod(o.size_bytes, 80) + 80 * k) * interval '1 day', 'sound'
    FROM original_files o, generate_series(0, 3) k WHERE o.company_id = company;
    -- And was shown to the virus scanner again some time ago (W16.8).
    INSERT INTO virus_checks (company_id, version_id, checked_at)
    SELECT company, o.version_id, now() - mod(o.size_bytes, 80) * interval '1 day' FROM original_files o WHERE o.company_id = company;
    -- The words of each, one page (W4.1).
    INSERT INTO version_texts (company_id, version_id, state, pages, pages_done)
    SELECT company, version_id, 'read', 1, 1 FROM original_files WHERE company_id = company;
    INSERT INTO page_texts (company_id, version_id, page, body, read_from, sure)
    SELECT company, version_id, 1, repeat('The lease between both parties is renewed for a year. ', 30) || filename
           || CASE WHEN media_type = 'application/pdf' THEN '' ELSE ' To {{contact.name}}, about {{project.name}}' END, 'picture', 97
    FROM original_files WHERE company_id = company;
    INSERT INTO page_places (company_id, version_id, page, places)
    SELECT company, version_id, 1, (SELECT jsonb_agg(jsonb_build_array('The lease between both parties', 800, 300 * line, 0, 7000, 180)) FROM generate_series(1, 40) line)
    FROM original_files WHERE company_id = company;
    INSERT INTO searchable_copies (company_id, version_id) SELECT company, version_id FROM original_files WHERE company_id = company;
    -- The number in a code, and three lines, on each of them (W14.5).
    INSERT INTO version_findings (company_id, version_id, text_of, reference, reference_page, reference_square, lines, lines_state)
    SELECT company, version_id, now(), 'SI-' || filename, 1, true,
           '{"page": 1, "columns": ["Qty", "Description", "Amount"], "amounts": 2, "rows": [["1", "Rice", "10.00"], ["2", "Oil", "20.00"], ["3", "Salt", "30.00"]], "off": [], "total": ["Total", "60.00"], "adds_up": true, "more": false}', 'proposed'
    FROM original_files WHERE company_id = company;
    -- One in fifty was split off a scan that is not there any more (W14.4).
    INSERT INTO scan_parts (company_id, id, upload_id, scan_sha256, pages, split_by)
    SELECT u.company_id, u.id, u.id, repeat('c', 64), '1-4,6', u.user_id
    FROM uploads u WHERE u.company_id = company AND hashtext(u.id) % 50 = 0;
    -- One in twenty was tried with a wrong password (W14.7).
    INSERT INTO unlockings (company_id, version_id, state, reason, asked_by)
    SELECT v.company_id, v.id, 'failed', 'wrong_password', v.created_by
    FROM versions v WHERE v.company_id = company AND hashtext(v.id) % 20 = 0 AND v.created_by IS NOT NULL;
    INSERT INTO pages_read (company_id, month, pages)
    SELECT company, (date_trunc('month', now()) - k * interval '1 month')::date, 1000 FROM generate_series(0, 11) k;
    INSERT INTO search_counts (company_id, day, searches, found_nothing, over_500_ms, over_1500_ms, text_bytes)
    SELECT company, current_date - k, 200, 9, 6, 2, 1000000000 FROM generate_series(1, 400) k;
    -- Each Document is linked to a Contact, and one in three to a Project.
    INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, project_id, created_by)
    SELECT company, new_ulid(), pg_temp.made('DC', base + n), t.id,
           CASE WHEN of = 1 THEN pg_temp.made('CN', base + 1 + pg_temp.one_of(n, contacts, 10)) END,
           CASE WHEN of = 2 THEN pg_temp.made('PR', base + 1 + pg_temp.one_of(n, contacts / 2, 11)) END, first_user + 1
    FROM generate_series(1, many) n, generate_series(1, 2) of, link_types t
    WHERE t.company_id = company AND t.name = 'About' AND (of = 1 OR mod(n, 3) = 0);
    -- One Contact and one Project have one in twenty of them besides.
    INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, project_id, created_by)
    SELECT company, new_ulid(), pg_temp.made('DC', base + n), t.id, CASE WHEN of = 1 THEN pg_temp.made('CN', base + 5) END,
           CASE WHEN of = 2 THEN pg_temp.made('PR', base + 5) END, first_user + 1
    FROM generate_series(1, many, 20) n, generate_series(1, 2) of, link_types t
    WHERE t.company_id = company AND t.name = 'Contract of';
    -- One in five says what its Contact's rent is that month (W14.12), and one Contact and one Project have 1,000 besides.
    INSERT INTO facts (company_id, id, contact_id, name, kind, amount_value, currency, valid_from, valid_to, recorded_by, source_version_id, source_page)
    SELECT company, pg_temp.made('FA', base + n), pg_temp.made('CN', base + 1 + pg_temp.one_of(n, contacts, 10)), 'Rent of lot ' || n, 'amount',
           50000 + n, 'PHP', '2026-01-01', '2026-02-01', first_user + 1, s.version_id, 1
    FROM generate_series(1, many, 5) n
    JOIN documents d ON d.company_id = company AND d.id = pg_temp.made('DC', base + n) AND d.trashed_at IS NULL
    JOIN version_states s ON s.company_id = company AND s.document_id = d.id AND s.state = 'official' AND s.trashed_at IS NULL;
    INSERT INTO facts (company_id, id, contact_id, project_id, name, kind, amount_value, currency, valid_from, valid_to, recorded_by, source_version_id, source_page)
    SELECT company, pg_temp.made('FB', base + n), CASE WHEN n % 2 = 0 THEN pg_temp.made('CN', base + 5) END, CASE WHEN n % 2 = 1 THEN pg_temp.made('PR', base + 5) END,
           'Rent of unit ' || n / 200, 'amount', 50000 + n, 'PHP', DATE '2010-01-01' + (n % 200) / 2 * 30, DATE '2010-01-01' + (n % 200) / 2 * 30 + 30, first_user + 1, s.version_id, 1
    FROM generate_series(1, least(many, 2000)) n
    JOIN documents d ON d.company_id = company AND d.id = pg_temp.made('DC', base + n) AND d.trashed_at IS NULL
    JOIN version_states s ON s.company_id = company AND s.document_id = d.id AND s.state = 'official' AND s.trashed_at IS NULL;
    INSERT INTO fact_sources (company_id, fact_id, version_id, page, added_by)
    SELECT f.company_id, f.id, f.source_version_id, 1, first_user + 1 FROM facts f WHERE f.company_id = company;
    -- One in fifty is a duplicate that was merged (W14.13, D-225), half of them into the busiest Contact and Project.
    UPDATE contacts c SET merged_into = pg_temp.made('CN', base + CASE WHEN mod(n, 100) = 33 THEN 5 ELSE n - 1 END), deleted_at = now(), deleted_by = first_user + 1
    FROM generate_series(33, contacts, 50) n WHERE c.company_id = company AND c.id = pg_temp.made('CN', base + n);
    UPDATE projects p SET merged_into = pg_temp.made('PR', base + CASE WHEN mod(n, 100) = 33 THEN 5 ELSE n - 1 END), deleted_at = now(), deleted_by = first_user + 1
    FROM generate_series(33, contacts / 2, 50) n WHERE p.company_id = company AND p.id = pg_temp.made('PR', base + n);
    -- Every type has a list of what it usually says (W14.13).
    INSERT INTO document_type_facts (company_id, id, type_id, name, kind)
    SELECT company, new_ulid(), t.id, 'Usual Fact ' || n, 'text' FROM document_types t, generate_series(1, 20) n WHERE t.company_id = company;
    -- Those of a type that asks for a day have one (W9.7).
    UPDATE documents d SET type_details = jsonb_build_object(f.id, (DATE '2025-01-01' + pg_temp.one_of(length(d.title) * 7919 + ascii(right(d.title, 1)), 700)::int)::text)
    FROM (SELECT DISTINCT ON (type_id) type_id, id FROM document_type_fields WHERE company_id = company AND kind = 'date' ORDER BY type_id, position) f
    WHERE d.company_id = company AND d.document_type_id = f.type_id AND d.folder_id = pg_temp.made('FD', base + 1);
    -- One in ten was attached on a Contact's page, and every type starts with a Folder there.
    INSERT INTO upload_attachments (company_id, upload_id, document_type_id, folder_id, link_type_id, contact_id)
    SELECT company, pg_temp.made('VP', base + n), d.document_type_id, d.folder_id, t.id, pg_temp.made('CN', base + 1 + pg_temp.one_of(n, contacts, 10))
    FROM generate_series(1, many, 10) n
    JOIN documents d ON d.company_id = company AND d.id = pg_temp.made('DC', base + n)
    JOIN link_types t ON t.company_id = company AND t.name = 'About';
    -- Five imports of one file in fifty each (W15.4), all but the last done.
    INSERT INTO imports (company_id, id, started_by, started_at, folder_id, ended_at)
    SELECT company, pg_temp.made('MP', base + k), first_user + 1, now() - k * interval '1 day', pg_temp.made('FD', base + 1),
           CASE WHEN k > 1 THEN now() END
    FROM generate_series(1, 5) k;
    INSERT INTO import_files (company_id, import_id, number, path, size_bytes, folder_id, document_type_id, file_as, upload_id)
    SELECT company, pg_temp.made('MP', base + 1 + mod(n, 5)), n / 5 + 1, 'Archive/Box ' || n % 90 || '/Paper ' || n || '.pdf', 1000,
           d.folder_id, d.document_type_id, 'official', pg_temp.made('VP', base + n)
    FROM generate_series(1, many / 10) n
    JOIN documents d ON d.company_id = company AND d.id = pg_temp.made('DC', base + n);
    -- Whoever sent a Document was told it was filed (W10.5), all of it unread.
    INSERT INTO notifications (company_id, id, user_id, kind, document_id, actor_id, created_at)
    SELECT company, pg_temp.made('NT', base + n), d.created_by, 'filed', d.id, first_user + 1, now() - mod(n, 89) * interval '1 day'
    FROM generate_series(1, many) n
    JOIN documents d ON d.company_id = company AND d.id = pg_temp.made('DC', base + n);
    -- A comment on each Document, 1,000 on one, and one in ten of them mentions someone (W10.6).
    INSERT INTO comments (company_id, id, document_id, author_id, body, created_at)
    SELECT company, pg_temp.made('CS', base + n), pg_temp.made('DC', base + CASE WHEN n > many THEN 1 ELSE n END), first_user + 1 + mod(n, 20),
           'Please check page ' || n || ' with Ana Cruz', now() - mod(n, 700) * interval '1 day'
    FROM generate_series(1, many + 1000) n;
    INSERT INTO comment_mentions (company_id, comment_id, user_id)
    SELECT company, pg_temp.made('CS', base + n), first_user + 2 FROM generate_series(1, many + 1000, 10) n;
    -- Someone was asked for one Document in ten, and a hundred of those are open (W10.3): a tenth of
    -- them for one Contact. Half the Projects have a checklist.
    INSERT INTO document_requests (company_id, id, contact_id, document_type_id, needed, asked_of, asked_by, asked_at, due_on,
                                   state, ended_at, ended_by, document_id)
    SELECT company, pg_temp.made('RQ', base + n), pg_temp.made('CN', base + CASE WHEN n <= 10 THEN 5 ELSE 1 + pg_temp.one_of(n, contacts) END),
           d.document_type_id, CASE WHEN n <= 100 THEN 'The one of Ana Cruz, page ' || n END, first_user + 1 + 3 * mod(n, 2), first_user + 4 - 3 * mod(n, 2),
           now() - interval '1 day' - mod(n, 700) * interval '1 day', CASE WHEN n <= 100 THEN current_date + mod(n, 30) END,
           CASE WHEN n <= 100 THEN 'open' ELSE 'filled' END, CASE WHEN n > 100 THEN now() - mod(n, 700) * interval '1 day' END,
           CASE WHEN n > 100 THEN first_user + 1 END, CASE WHEN n > 100 THEN d.id END
    FROM generate_series(1, many / 10) n
    JOIN documents d ON d.company_id = company AND d.id = pg_temp.made('DC', base + n);
    INSERT INTO checklists (company_id, id, name, is_for, created_by)
    SELECT company, pg_temp.made('CK', base + n), 'List ' || n, CASE WHEN n <= 40 THEN 'project' ELSE 'contact' END, first_user + 1
    FROM generate_series(1, 80) n;
    INSERT INTO checklist_types (company_id, checklist_id, document_type_id)
    SELECT company, pg_temp.made('CK', base + n), id FROM generate_series(1, 80) n CROSS JOIN unnest(types) id;
    INSERT INTO record_checklists (company_id, checklist_id, project_id)
    SELECT company, pg_temp.made('CK', base + 1 + mod(n, 40)), pg_temp.made('PR', base + n) FROM generate_series(1, contacts / 4) n;
    INSERT INTO record_checklists (company_id, checklist_id, contact_id)
    SELECT company, pg_temp.made('CK', base + 41 + mod(n, 40)), pg_temp.made('CN', base + n) FROM generate_series(1, contacts / 4) n;
    -- Every second Version that is Official was approved in two steps, and up to 600 Drafts wait for the first of them, a
    -- half for each of two people (W10.1). The types have no steps now, so that nothing here needs approval.
    INSERT INTO approvals (company_id, id, version_id, document_type_id, state, asked_by, asked_at, ended_by, ended_at)
    SELECT company, pg_temp.made('AP', base + n), pg_temp.made('V2', base + n), d.document_type_id,
           CASE WHEN mod(n, 6) = 0 THEN 'approved' ELSE 'open' END, first_user + 3, now() - interval '2 days' - mod(n, 700) * interval '1 day',
           CASE WHEN mod(n, 6) = 0 THEN first_user + 1 END, CASE WHEN mod(n, 6) = 0 THEN now() - mod(n, 700) * interval '1 day' END
    FROM generate_series(3, many, 3) n
    JOIN documents d ON d.company_id = company AND d.id = pg_temp.made('DC', base + n)
    WHERE mod(n, 6) = 0 OR n <= 3600;
    INSERT INTO approval_steps (company_id, approval_id, position, user_id, decided_by, decided_at)
    SELECT company, a.id, p, w.person, CASE WHEN a.state = 'approved' THEN w.person END, a.ended_at
    FROM approvals a CROSS JOIN generate_series(1, 2) p
    CROSS JOIN LATERAL (SELECT first_user + CASE WHEN (p = 1) = (mod(right(a.id, 9)::int, 4) < 2) THEN 1 ELSE 4 END AS person) w
    WHERE a.company_id = company;
    INSERT INTO document_type_folders (company_id, type_id, folder_id)
    SELECT company, id, pg_temp.made('FD', base + 1) FROM document_types WHERE company_id = company;
    COMMIT;
END
$$;

CALL pg_temp.fill(1, :documents, :'password_hash');
CALL pg_temp.fill(2, :documents / 10, :'password_hash');
-- Our staff asked 300 times and nobody answered, and once an admin let them into every Folder (W9.1).
INSERT INTO users (name, email, password, email_verified_at, is_staff, created_at, updated_at)
VALUES ('Sam Cruz', 'sam@recordant.test', :'password_hash', now(), true, now(), now());
INSERT INTO support_accesses (company_id, id, kind, staff_id, ticket, reason, hours, asked_at)
SELECT pg_temp.made('CM', 1), pg_temp.made('SA', n), 'asked', u.id, 'T-' || n, 'A lease of Ana Cruz does not open.', 24,
       CASE WHEN n > 300 THEN now() ELSE now() - n * interval '1 day' END
FROM users u, generate_series(1, 301) n WHERE u.is_staff;
INSERT INTO support_access_folders (company_id, access_id, folder_id, acl_folder_id, confidential)
SELECT company_id, pg_temp.made('SA', 301), id, acl_folder_id, confidential FROM folders WHERE company_id = pg_temp.made('CM', 1);
UPDATE support_accesses SET state = 'open', decided_by = 1, ends_at = now() + interval '1 day' WHERE id = pg_temp.made('SA', 301);
-- 40 legal holds, two in force: on a Folder with thousands of Documents, and on a Contact (W11.2).
INSERT INTO holds (company_id, id, name, reason, placed_by, placed_at)
SELECT pg_temp.made('CM', 1), pg_temp.made('HD', n), 'Case ' || n, 'Ana Cruz sued us over a lease.', 1, now() - n * interval '10 days'
FROM generate_series(1, 40) n;
INSERT INTO hold_items (company_id, id, hold_id, folder_id, contact_id, added_by)
SELECT pg_temp.made('CM', 1), pg_temp.made('HT', n), pg_temp.made('HD', n),
       CASE WHEN mod(n, 2) = 1 THEN pg_temp.made('FD', 1000000000 + mod(n, 8)) END, CASE WHEN mod(n, 2) = 0 THEN pg_temp.made('CN', 1000000000 + n) END, 1
FROM generate_series(1, 40) n;
SELECT set_config('app.company_id', pg_temp.made('CM', 1), false);
UPDATE holds SET released_by = 1, release_reason = 'It was settled.' WHERE id > pg_temp.made('HD', 2);
-- Every type has a retention rule, one by a day few Documents have and one by their Projects; 50 are kept longer (W11.1).
WITH types AS (SELECT id, row_number() OVER (ORDER BY id) AS n FROM document_types WHERE company_id = pg_temp.made('CM', 1))
UPDATE document_types t SET keep_years = 1 + mod(y.n, 5), keep_source = 'Our tax adviser',
       keep_from = CASE y.n WHEN 1 THEN 'event_date' WHEN 2 THEN 'project_closed' WHEN 3 THEN 'expiry_date' ELSE 'document_date' END
FROM types y WHERE t.company_id = pg_temp.made('CM', 1) AND t.id = y.id;
INSERT INTO kept_longer (company_id, document_id, keep_until, reason, kept_by)
SELECT pg_temp.made('CM', 1), pg_temp.made('DC', 1000000000 + n), DATE '2090-01-01', 'An audit of that year is not over.', 1 FROM generate_series(1, 50) n;
-- 200 disposals of 100 Documents that are done, and one of 100 that waits (W11.3).
INSERT INTO disposals (company_id, id, prepared_by, prepared_at)
SELECT pg_temp.made('CM', 1), pg_temp.made('DP', n), 1, now() - n * interval '3 days' FROM generate_series(1, 201) n;
INSERT INTO disposal_items (company_id, disposal_id, document_id, folder_id, type_name, keep_years, keep_from, keep_source, counted_from, kept_until, versions)
SELECT pg_temp.made('CM', 1), pg_temp.made('DP', d), pg_temp.made('DG', d * 1000 + n), pg_temp.made('FD', 1000000000 + mod(n, 8)), 'Lease', 5, 'expiry_date',
       'Our tax adviser', DATE '2010-01-01', DATE '2015-01-01', jsonb_build_array(jsonb_build_object('number', 1, 'filename', 'lease.pdf', 'sha256', repeat('a', 64), 'size', 10))
FROM generate_series(1, 200) d, generate_series(1, 100) n;
INSERT INTO disposal_items (company_id, disposal_id, document_id, folder_id)
SELECT d.company_id, pg_temp.made('DP', 201), d.id, d.folder_id FROM documents d WHERE d.company_id = pg_temp.made('CM', 1) AND d.status = 'filed' ORDER BY d.id LIMIT 100;
UPDATE disposals SET state = 'done', decided_by = 1, alone = true WHERE id < pg_temp.made('DP', 201);
-- 12 industry packs of 40 types with 20 fields and 30 Folders, in 5 versions. The company has all but one (W13.1).
INSERT INTO packs (id, name, draft, created_by)
SELECT pg_temp.made('PK', n), 'Pack ' || n, jsonb_build_object('name', 'Pack ' || n, 'about', 'For firms.', 'word', NULL,
    'types', (SELECT jsonb_agg(jsonb_build_object('key', 'type_' || t, 'name', 'Pack ' || n || ' type ' || t, 'aliases', '[]'::jsonb, 'default_file_as', 'official',
                  'default_sensitivity', NULL, 'issue_statuses', '[]'::jsonb, 'usually_on_paper', false, 'usually_expires', false, 'remind_days', '[]'::jsonb, 'keep', NULL,
                  'fields', (SELECT jsonb_agg(jsonb_build_object('key', 'field_' || f, 'kind', 'text', 'label', 'Field ' || f, 'options', '[]'::jsonb)) FROM generate_series(1, 20) f)))
              FROM generate_series(1, 40) t),
    'folders', (SELECT jsonb_agg(jsonb_build_object('key', 'folder_' || f, 'name', 'Pack ' || n || ' Folder ' || f, 'inside', '[]'::jsonb)) FROM generate_series(1, 30) f)), 1
FROM generate_series(1, 12) n;
INSERT INTO pack_versions (pack_id, number, content, published_by)
SELECT id, v, draft, 1 FROM packs, generate_series(1, 5) v ORDER BY id, v;
INSERT INTO company_packs (company_id, pack_id, number) SELECT pg_temp.made('CM', 1), id, 4 FROM packs WHERE id < pg_temp.made('PK', 12);
-- 50 connections that work and 450 that ended, of two people. The key of the last is known to scripts/large/pages.cjs (W15.1).
INSERT INTO connections (company_id, id, user_id, name, scopes, key_hash, key_end, created_at, expires_at)
SELECT pg_temp.made('CM', 1), pg_temp.made('CX', n), CASE WHEN n = 500 THEN 1 ELSE 1 + mod(n, 2) END, 'Software ' || n, ARRAY['read', 'write'],
       encode(sha256(convert_to('rcd_' || lpad(n::text, 40, '0'), 'UTF8')), 'hex'), right(lpad(n::text, 40, '0'), 4), now() - interval '30 days', now() + interval '300 days'
FROM generate_series(1, 500) n;
UPDATE connections SET ended_at = now(), ended_by = 1 WHERE id <= pg_temp.made('CX', 450);
-- Each that works is told of everything, and was told of 1,000 changes (W15.2).
INSERT INTO webhooks (company_id, connection_id, url, events, secret)
SELECT company_id, id, 'https://books.example.com/', ARRAY['document.filed', 'document.changed', 'document.moved', 'version.added', 'version.official', 'contact.changed', 'project.changed'], 'none'
FROM connections WHERE ended_at IS NULL;
INSERT INTO webhook_events (company_id, id, connection_id, kind, subject_id, sent_at, tries)
SELECT w.company_id, pg_temp.made('WE', (row_number() OVER ())::int), w.connection_id, 'document.changed', pg_temp.made('DC', n), now(), 1
FROM webhooks w, generate_series(1, 1000) n;
-- A share link for one Document in five, and as many as there may be for the
-- one that is opened, each opened 5 times. The token of the last is known to
-- scripts/large/pages.cjs (W12.1).
UPDATE companies SET share_links = 'manage' WHERE id = pg_temp.made('CM', 1);
INSERT INTO share_links (company_id, id, version_id, user_id, for_whom, token_hash, may_download, created_at, expires_at)
SELECT company_id, pg_temp.made('SK', n), version_id, 1, 'Santos Supply ' || n,
       encode(sha256(convert_to(lpad(n::text, 40, '0'), 'UTF8')), 'hex'), true, now() - interval '1 day', now() + interval '80 days'
FROM (SELECT s.company_id, s.version_id, row_number() OVER (ORDER BY s.document_id = pg_temp.made('DC', 1000000020), s.document_id, again)::int AS n
      FROM version_states s, generate_series(1, CASE WHEN s.document_id = pg_temp.made('DC', 1000000020) THEN 20 ELSE 1 END) again
      WHERE s.company_id = pg_temp.made('CM', 1) AND s.state = 'official' AND s.trashed_at IS NULL
        AND (s.document_id = pg_temp.made('DC', 1000000020) OR s.document_id IN (SELECT pg_temp.made('DC', 1000000000 + n * 5) FROM generate_series(1, :documents / 5) n))) made;
INSERT INTO share_link_openings (company_id, link_id, visitor, bucket, opened_at)
SELECT company_id, id, pg_temp.made('SV', n), to_timestamp(1798000200 + n * 600), to_timestamp(1798000200 + n * 600 + 90) FROM share_links, generate_series(1, 5) n;
-- 200 people outside, the most there may be, each with 20 Folders opened to them and three things asked. The first
-- signs in, has a Folder of thousands of Documents, and sent 2,000 files (W12.2).
INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
SELECT 'Outside ' || n, 'outside' || n || '@client.test', :'password_hash', now(), now(), now() FROM generate_series(1, 200) n ORDER BY n;
INSERT INTO outside_people (company_id, id, email, name, invited_by, sent_at, expires_at, accepted_at, user_id)
SELECT pg_temp.made('CM', 1), pg_temp.made('XP', n), u.email, u.name, 1, now() - interval '2 days', now() + interval '5 days', now() - interval '1 day', u.id
FROM generate_series(1, 200) n JOIN users u ON u.email = 'outside' || n || '@client.test';
INSERT INTO outside_folders (company_id, folder_id, person_id, downloads, opened_by)
SELECT p.company_id, f.id, p.id, true, 1 FROM outside_people p
JOIN LATERAL (SELECT id FROM folders WHERE company_id = p.company_id AND acl_folder_id = id AND NOT confidential
              ORDER BY id <> pg_temp.made('FD', 1000000001), hashtext(id || p.id) LIMIT 20) f ON true;
INSERT INTO document_requests (company_id, id, contact_id, document_type_id, needed, asked_outside, asked_by, asked_at)
SELECT p.company_id, new_ulid(), pg_temp.made('CN', 1000000000 + n), (SELECT min(id) FROM document_types t WHERE t.company_id = p.company_id), 'The permit, page ' || n, p.id, 2, now()
FROM outside_people p, generate_series(1, 3) n;
UPDATE uploads SET channel = 'portal', sent_from = pg_temp.made('XP', 1)
WHERE company_id = pg_temp.made('CM', 1) AND id IN (SELECT pg_temp.made('VP', 1000000000 + n * 7) FROM generate_series(1, 2000) n);
-- 4,000 upload links, of 20 people, most of them over; what one person sent through theirs waits or was filed (W12.3).
UPDATE companies SET upload_links = true WHERE id = pg_temp.made('CM', 1);
INSERT INTO upload_links (company_id, id, user_id, for_whom, needed, token_hash, most_files, most_bytes, created_at, expires_at, taken_at, taken_by, ended_at)
SELECT pg_temp.made('CM', 1), pg_temp.made('XK', n), 1 + mod(n, 20), 'Client ' || n, CASE WHEN n > 200 THEN NULL ELSE 'The permit, page ' || n END,
       encode(sha256(lpad(n::text, 40, '0')::bytea), 'hex'), 20, 52428800, now() - interval '8 days', now() + interval '6 days',
       CASE WHEN n > 200 THEN now() - interval '7 days' END, CASE WHEN n > 200 THEN repeat('a', 64) END, CASE WHEN n > 200 THEN now() - mod(n, 60) * interval '1 day' END
FROM generate_series(1, 4000) n;
UPDATE uploads SET channel = 'link', sent_from = pg_temp.made('XK', 201 + mod(right(id, 9)::bigint, 3800))
WHERE company_id = pg_temp.made('CM', 1) AND id IN (SELECT pg_temp.made('VP', 1000000000 + n * 7 + 1) FROM generate_series(1, 6000) n);
-- 100 approved senders, 5,000 emails of a year, of which 50 are held, and what they brought waits or was filed (W10.4).
SELECT set_config('app.company_id', pg_temp.made('CM', 1), false);
INSERT INTO mail_addresses (company_id, id, word, made_by) VALUES (pg_temp.made('CM', 1), pg_temp.made('ME', 1), 'scan-abcdefghjkmn', 1);
INSERT INTO mail_senders (company_id, id, email, user_id, created_by)
SELECT pg_temp.made('CM', 1), pg_temp.made('MS', n), 'copier' || n || '@large.test', 1 + mod(n, 2), 1 FROM generate_series(1, 100) n;
INSERT INTO mail_messages (company_id, id, storage_key, from_email, proven, files, arrived_at, state, why, user_id)
SELECT pg_temp.made('CM', 1), pg_temp.made('MM', n), 'arrived/' || n, CASE WHEN n <= 50 THEN 'someone' || n || '@large.test' ELSE 'copier' || 1 + mod(n, 100) || '@large.test' END,
       n > 25, 2, now() - n * interval '105 minutes', CASE WHEN n <= 50 THEN 'held' ELSE 'taken' END, CASE WHEN n <= 50 THEN 'sender' END, CASE WHEN n > 50 THEN 1 + mod(1 + mod(n, 100), 2) END
FROM generate_series(1, 5000) n;
UPDATE uploads SET channel = 'email', sent_from = pg_temp.made('MM', 51 + mod(right(id, 9)::bigint, 4950))
WHERE company_id = pg_temp.made('CM', 1) AND id IN (SELECT pg_temp.made('VP', 1000000000 + n * 7 + 2) FROM generate_series(1, 9000) n);
-- AI was asked 500 times a month for 3 years (W14.1). Whether it may be is asked of each one alone, so not here.
UPDATE companies SET ai = true WHERE id = pg_temp.made('CM', 1);
INSERT INTO ai_months (company_id, month, nanos)
SELECT pg_temp.made('CM', 1), (date_trunc('month', now() AT TIME ZONE 'Asia/Manila') - n * interval '1 month')::date, 5000000000 FROM generate_series(0, 35) n;
ALTER TABLE ai_calls DISABLE TRIGGER ai_calls_when_allowed;
INSERT INTO ai_calls (company_id, id, version_id, asked_by, feature, month, sent_at, state, nanos, input_tokens, output_tokens)
SELECT pg_temp.made('CM', 1), pg_temp.made('AC', n), (SELECT v.id FROM versions v WHERE v.company_id = pg_temp.made('CM', 1) ORDER BY v.id LIMIT 1), 1 + mod(n, 20),
       CASE WHEN mod(n, 3) = 0 THEN 'facts' ELSE 'details' END, (date_trunc('month', now() AT TIME ZONE 'Asia/Manila') - mod(n, 36) * interval '1 month')::date,
       now() - mod(n, 36) * interval '30 days', 'answered', 10000000, 4000, 300
FROM generate_series(1, 18000) n;
ALTER TABLE ai_calls ENABLE TRIGGER ai_calls_when_allowed;
-- And read an item of the Inbox in every second case (W14.2).
INSERT INTO ai_readings (company_id, version_id, feature, state, found, whole, asked_by)
SELECT v.company_id, v.id, 'details', 'ready',
       '{"document_date": {"value": "2026-03-05", "page": 1}, "amount": null, "reference": null, "supplier": {"value": "Contact 7", "page": 1}, "tin": {"value": "12345678900000", "page": 1}}', true, d.created_by
FROM documents d JOIN versions v ON v.company_id = d.company_id AND v.document_id = d.id
WHERE d.company_id = pg_temp.made('CM', 1) AND d.status = 'inbox' AND hashtext(v.id) % 2 = 0;
-- Of one Document in twenty that has an Official Version, AI proposed six Facts, and half were decided (W14.15).
INSERT INTO ai_readings (company_id, version_id, feature, state, found, whole, asked_by)
SELECT s.company_id, s.version_id, 'facts', 'ready', jsonb_build_object('type', d.document_type_id), true, d.created_by
FROM version_states s JOIN documents d ON d.company_id = s.company_id AND d.id = s.document_id
WHERE s.company_id = pg_temp.made('CM', 1) AND s.state = 'official' AND s.trashed_at IS NULL AND d.trashed_at IS NULL AND hashtext(s.version_id) % 20 = 0;
INSERT INTO fact_proposals (company_id, id, version_id, page, said, state, decided_by, decided_at)
SELECT r.company_id, new_ulid(), r.version_id, 1,
       jsonb_build_object('name', 'Usual Fact ' || n, 'kind', 'text', 'value', 'Said ' || n, 'from', NULL, 'until', NULL),
       CASE WHEN n % 2 = 0 THEN 'refused' ELSE 'waiting' END, CASE WHEN n % 2 = 0 THEN r.asked_by END, CASE WHEN n % 2 = 0 THEN now() END
FROM ai_readings r, generate_series(1, 6) n WHERE r.company_id = pg_temp.made('CM', 1) AND r.feature = 'facts';
RESET app.company_id;
INSERT INTO security_log (id, occurred_at, event, actor_id, company_id, ip, device)
SELECT pg_temp.made('SG', n), now() - n * interval '5 minutes', 'login.succeeded', 1 + mod(n, 20), pg_temp.made('CM', 1), '203.0.113.7', 'Chrome on Windows'
FROM generate_series(1, :documents) n;

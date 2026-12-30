//! Schema and privilege rules, read from PostgreSQL's own catalog (Q5).
//! These check the database as built by the migrations, so a new table or
//! function that breaks a rule fails here even before it has its own tests.

use laravel::db;
use laravel::testing::prelude::*;

/// A security-definer function runs with its owner's rights. If the owner is
/// a superuser or may bypass row-level security, the function silently skips
/// company isolation, and it also behaves differently on managed PostgreSQL
/// (where the owner is an ordinary role). Every such function must have an
/// owner without those powers.
#[laravel::test]
async fn security_definer_functions_have_an_unprivileged_owner(
    _app: Application,
) -> laravel::Result<()> {
    let rows = db::query!(
        "SELECT p.oid::regprocedure::text AS function, r.rolname AS owner
         FROM pg_proc p
         JOIN pg_namespace n ON n.oid = p.pronamespace
         JOIN pg_roles r ON r.oid = p.proowner
         WHERE n.nspname = 'public' AND p.prosecdef AND (r.rolsuper OR r.rolbypassrls)
         ORDER BY 1"
    )
    .select()
    .await?;
    let offending: Vec<String> = rows
        .iter()
        .map(|row| {
            Ok(format!(
                "{} (owner {})",
                row.try_get::<String>("function")?,
                row.try_get::<String>("owner")?
            ))
        })
        .collect::<laravel::Result<_>>()?;

    assert!(
        offending.is_empty(),
        "security-definer functions owned by a superuser or BYPASSRLS role: {offending:?}"
    );

    Ok(())
}

/// Run a catalog query whose rows are one text column named `v`.
async fn strings(sql: &'static str) -> laravel::Result<Vec<String>> {
    let rows = db::transaction(async |tx| tx.query(sql).select().await).await?;
    let mut found = rows
        .iter()
        .map(|row| row.try_get::<String>("v"))
        .collect::<laravel::Result<Vec<_>>>()?;
    // PostgreSQL's own order depends on the language it was set up with.
    found.sort();
    Ok(found)
}

/// Every company-scoped table (a `company_id` column, `companies` itself, and
/// `users`, scoped through memberships since W1.11) has row-level security
/// switched on, forced for the owner too, and at least one policy. A new
/// table that forgets any of these fails here.
#[laravel::test]
async fn company_tables_have_forced_row_level_security(_app: Application) -> laravel::Result<()> {
    let offending = strings(
        "SELECT c.relname || CASE
                    WHEN NOT c.relrowsecurity THEN ' (row-level security off)'
                    WHEN NOT c.relforcerowsecurity THEN ' (not forced)'
                    ELSE ' (no policy)' END AS v
         FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p')
           AND (c.relname IN ('companies', 'users') OR EXISTS (
                SELECT 1 FROM pg_attribute a
                WHERE a.attrelid = c.oid AND NOT a.attisdropped
                  AND (a.attname = 'company_id'
                       -- A person's own records (W1.6). The framework's
                       -- sessions table is read by its session driver.
                       OR (a.attname = 'user_id' AND c.relname <> 'sessions'))))
           AND (NOT c.relrowsecurity OR NOT c.relforcerowsecurity
                OR NOT EXISTS (SELECT 1 FROM pg_policy p WHERE p.polrelid = c.oid))
         ORDER BY 1",
    )
    .await?;

    assert!(
        offending.is_empty(),
        "company tables without full row-level security: {offending:?}"
    );

    Ok(())
}

/// The app and the worker see the rows of the company they work in and no
/// others, whatever a query asks: the rule of each table, in its own words. A
/// table with another rule is named here with it.
#[laravel::test]
async fn each_company_table_shows_one_company_alone(_app: Application) -> laravel::Result<()> {
    let others = strings(
        "SELECT p.polrelid::regclass || '.' || p.polname || ': ' || coalesce(pg_get_expr(p.polqual, p.polrelid), '-')
                || ' / ' || coalesce(pg_get_expr(p.polwithcheck, p.polrelid), '-') AS v
         FROM pg_policy p
         WHERE p.polroles && ARRAY['recordant_app'::regrole::oid, 'recordant_worker'::regrole::oid, 0::oid]
           AND NOT (p.polcmd = '*'
                AND pg_get_expr(p.polqual, p.polrelid) = '((company_id)::text = app_company_id())'
                AND pg_get_expr(p.polwithcheck, p.polrelid) = '((company_id)::text = app_company_id())')
           AND p.polrelid NOT IN ('jobs'::regclass, 'failed_jobs'::regclass)",
    )
    .await?;
    assert_eq!(
        others,
        [
            "companies.company_isolation: ((id)::text = app_company_id()) / ((id)::text = app_company_id())",
            "passkeys.passkeys_by_person: app_user_visible(user_id) / app_user_visible(user_id)",
            "recovery_codes.recovery_codes_by_person: app_user_visible(user_id) / app_user_visible(user_id)",
            // Our own log: the app only adds to it (D-147).
            "security_log.app_adds: - / true",
            "sign_in_accounts.sign_in_accounts_by_person: app_user_visible(user_id) / app_user_visible(user_id)",
            // On top of its company, the worker adds only what came by email
            // (W10.4, D-256).
            "uploads.only_what_came_by_email: - / ((channel = 'email'::text) AND (status = 'quarantined'::text))",
            "users.users_by_company: app_user_visible(id) / app_user_visible(id)",
        ]
    );
    Ok(())
}

/// A reference from one company-scoped table to another must include
/// `company_id`, so a row can never point at another company's row. Row-level
/// security checks only the row being written, not the row it points at.
#[laravel::test]
async fn company_references_include_the_company(_app: Application) -> laravel::Result<()> {
    let offending = strings(
        "SELECT k.conrelid::regclass || ' -> ' || k.confrelid::regclass || ': ' || pg_get_constraintdef(k.oid) AS v
         FROM pg_constraint k
         WHERE k.contype = 'f' AND k.connamespace = 'public'::regnamespace
           AND k.confrelid <> 'companies'::regclass
           AND EXISTS (SELECT 1 FROM pg_attribute a WHERE a.attrelid = k.conrelid AND a.attname = 'company_id')
           AND EXISTS (SELECT 1 FROM pg_attribute a WHERE a.attrelid = k.confrelid AND a.attname = 'company_id')
           AND NOT (SELECT attnum FROM pg_attribute WHERE attrelid = k.conrelid AND attname = 'company_id') = ANY (k.conkey)
         ORDER BY 1",
    )
    .await?;
    assert!(
        offending.is_empty(),
        "references that skip company_id: {offending:?}"
    );

    // An id column in a company table with no foreign key at all is how
    // uploads.document_id went unchecked. Each exception is deliberate.
    let unreferenced = strings(
        "SELECT c.relname || '.' || a.attname AS v
         FROM pg_attribute a
         JOIN pg_class c ON c.oid = a.attrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = 'public' AND c.relkind = 'r' AND a.attnum > 0 AND NOT a.attisdropped
           AND a.attname LIKE '%\\_id' AND a.atttypid IN ('bigint'::regtype, 'uuid'::regtype, 'varchar'::regtype)
           AND EXISTS (SELECT 1 FROM pg_attribute x WHERE x.attrelid = c.oid AND x.attname = 'company_id')
           AND NOT EXISTS (SELECT 1 FROM pg_constraint k
                           WHERE k.conrelid = c.oid AND k.contype = 'f' AND a.attnum = ANY (k.conkey))
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        unreferenced,
        // The log names any kind of subject and must outlive it (D-061,
        // D-101); its hash chain names the Document the same way (W5.1), and
        // so does what waits for the ledger of permanent deletes (W7.4).
        [
            "activity_chain.document_id",
            "activity_log.subject_id",
            "deletions_due.item_id",
            // What a disposal deleted, and the Folder it was in (W11.3).
            "disposal_items.document_id",
            "disposal_items.folder_id",
            // The list of people a Folder had when it was opened to our staff
            // (W9.1): it is compared, and closes the Folder when it changed.
            "support_access_folders.acl_folder_id",
            // A template may be deleted before it is used (W14.10), and is
            // looked for within the company.
            "upload_templates.template_id",
            // What software is told of may be gone, and that is what it is
            // told (W15.2).
            "webhook_events.folder_id",
            "webhook_events.subject_id"
        ],
        "id columns in company tables without a foreign key"
    );

    Ok(())
}

/// No check of our own waits for the commit (W2.1, D-149). The guard clears
/// the company before it commits, so a constraint trigger that reads a
/// company table then meets row-level security with no company set and
/// refuses everything, as the app's own login only: tests never commit, and
/// they run as a superuser. A check that must wait is a deferred reference,
/// which PostgreSQL runs as the table's owner without row-level security.
#[laravel::test]
async fn no_check_of_ours_waits_for_the_commit(_app: Application) -> laravel::Result<()> {
    let waiting = strings(
        "SELECT t.tgrelid::regclass || '.' || t.tgname AS v
         FROM pg_trigger t
         JOIN pg_class c ON c.oid = t.tgrelid
         WHERE c.relnamespace = 'public'::regnamespace
           AND NOT t.tgisinternal AND t.tgconstraint <> 0
         ORDER BY 1",
    )
    .await?;
    assert_eq!(waiting, Vec::<String>::new(), "constraint triggers");

    Ok(())
}

/// Company tables are keyed by ULIDs, never by counting numbers (D-075): the
/// keys appear in URLs, and counting numbers give away how many records exist
/// and invite guessing. Every `id` and `company_id` column is a ULID column,
/// and every `id` column refuses anything that is not an upper-case ULID.
#[laravel::test]
async fn company_keys_are_ulids(_app: Application) -> laravel::Result<()> {
    let offending = strings(
        "SELECT c.relname || '.' || a.attname || ' is ' || format_type(a.atttypid, a.atttypmod)
                || CASE WHEN a.attname = 'id' AND NOT EXISTS (
                        SELECT 1 FROM pg_constraint k
                        WHERE k.conrelid = c.oid AND k.contype = 'c' AND a.attnum = ANY (k.conkey)
                          AND pg_get_constraintdef(k.oid) LIKE '%^[0-9A-HJKMNP-TV-Z]{26}$%')
                   THEN ' with no ULID check' ELSE '' END AS v
         FROM pg_attribute a
         JOIN pg_class c ON c.oid = a.attrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = 'public' AND c.relkind = 'r' AND a.attnum > 0 AND NOT a.attisdropped
           AND a.attname IN ('id', 'company_id')
           AND (c.relname = 'companies' OR EXISTS (
                SELECT 1 FROM pg_attribute x WHERE x.attrelid = c.oid AND x.attname = 'company_id'))
           AND (format_type(a.atttypid, a.atttypmod) <> 'character varying(26)'
                OR (a.attname = 'id' AND NOT EXISTS (
                    SELECT 1 FROM pg_constraint k
                    WHERE k.conrelid = c.oid AND k.contype = 'c' AND a.attnum = ANY (k.conkey)
                      AND pg_get_constraintdef(k.oid) LIKE '%^[0-9A-HJKMNP-TV-Z]{26}$%')))
         ORDER BY 1",
    )
    .await?;

    assert!(
        offending.is_empty(),
        "company keys that are not ULIDs: {offending:?}"
    );

    Ok(())
}

/// Every table, ours and the framework's, stores times with a time zone
/// (W1.12, D-063). The framework sends times as timestamptz; a column without a
/// time zone would read back shifted by the server's offset (tests/time.rs).
/// Framework migrations make such columns, so a new one must be converted.
#[laravel::test]
async fn timestamps_carry_a_time_zone(_app: Application) -> laravel::Result<()> {
    let without_zone = strings(
        "SELECT table_name || '.' || column_name AS v
         FROM information_schema.columns
         WHERE table_schema = 'public' AND data_type = 'timestamp without time zone'
         ORDER BY 1",
    )
    .await?;

    assert_eq!(without_zone, Vec::<String>::new());

    Ok(())
}

/// The exact table rights of every Recordant role and of PUBLIC. Any new
/// grant has to be added here on purpose, so a change of rights is reviewed.
#[laravel::test]
async fn table_rights_are_exactly_as_designed(_app: Application) -> laravel::Result<()> {
    let grants = strings(
        "SELECT grantee || ' ' || table_name || ': ' || string_agg(privilege_type, ',' ORDER BY privilege_type) AS v
         FROM information_schema.role_table_grants
         WHERE table_schema = 'public'
           AND grantee IN ('PUBLIC', 'recordant_app', 'recordant_worker', 'recordant_purge', 'recordant_lookup', 'recordant_console', 'recordant_chain', 'recordant_copy', 'recordant_search')
         GROUP BY grantee, table_name
         ORDER BY 1",
    )
    .await?;

    let rw = "DELETE,INSERT,SELECT,UPDATE";
    let expected: Vec<String> = [
        // Its links are made by the database alone (W5.1, D-161).
        ("activity_chain", "SELECT"),
        ("activity_log", "INSERT,SELECT"),
        ("activity_payloads", "INSERT,SELECT"),
        // What asking AI cost, for a company's admins: the worker counts, and
        // of the requests the app reads the columns below (W14.1, D-259).
        ("ai_months", "SELECT"),
        // What AI proposes for an item in the Inbox: it is asked for here and
        // written down by the worker, by column below (W14.2, D-262).
        ("ai_readings", "DELETE,SELECT"),
        // What is wrong right now, which we were told of (W3.3, D-193).
        ("alerts", "DELETE,INSERT,SELECT"),
        // Who is asked and by whom never changes; what each said is written
        // once, through the columns below (W10.1, D-233).
        ("approval_steps", "SELECT"),
        ("approvals", "SELECT"),
        ("cache", rw),
        ("cache_locks", rw),
        // A list keeps what it is for, so it is written through columns
        // (W10.3, D-231).
        ("checklist_types", "DELETE,INSERT,SELECT"),
        ("checklists", "DELETE,SELECT"),
        // What was said never changes, and goes through a function (W10.6).
        ("comment_mentions", "INSERT,SELECT"),
        ("comments", "SELECT"),
        ("companies", "SELECT"),
        // Who asked for an export and when stay as they were (W9.6).
        ("company_exports", "INSERT,SELECT"),
        // Which packs it has, and what came from each part (W13.1, D-238).
        ("company_packs", "SELECT"),
        // What a key was given for never changes: it is used, and ended,
        // through the columns below (W15.1, D-240).
        ("connections", "SELECT"),
        // Contacts are marked deleted, never removed (W6.1, D-163).
        ("contact_people", "DELETE,INSERT,SELECT"),
        ("contacts", "INSERT,SELECT"),
        // Made by the scan worker alone, never changed (D-149, D-192).
        ("derived_files", "SELECT"),
        // A disposal is prepared, decided once and never removed (W11.3).
        ("disposal_items", "DELETE,SELECT"),
        ("disposals", "SELECT"),
        // Links are added and removed, never changed (W6.3, D-179).
        ("document_links", "DELETE,INSERT,SELECT"),
        // Added and removed, never changed (W9.2, D-166).
        ("document_relations", "DELETE,INSERT,SELECT"),
        // Who asked whom for what never changes (W10.3).
        ("document_requests", "SELECT"),
        // What a type usually says (W14.13): a type's own is never moved to
        // another, so it is written through columns too.
        ("document_type_facts", "DELETE,SELECT"),
        // Document types and their fields (W2.3, D-153): written through
        // the columns below, so a preset key is never set by the app.
        ("document_type_fields", "DELETE,SELECT"),
        // The Folder a type starts with: its Folder alone may change (W6.4).
        ("document_type_folders", "DELETE,INSERT,SELECT"),
        // Who approves a type is taken away and put again (W10.1).
        ("document_type_steps", "DELETE,INSERT,SELECT"),
        ("document_types", "DELETE,SELECT"),
        ("documents", "INSERT,SELECT,UPDATE"),
        // A Fact is written through the columns below and closed once; its
        // words go with its sources (W14.12, D-222).
        // Made from the Facts for Search, and made again (W14.18, D-246).
        ("fact_meanings", "DELETE,SELECT"),
        // What AI proposes: the app decides, and never writes what a file
        // says (W14.15, D-263).
        ("fact_proposals", "SELECT"),
        ("fact_sources", "SELECT"),
        ("facts", "SELECT"),
        ("failed_jobs", rw),
        // What a check of a stored file found is the worker's to add, and
        // whether the admins were told is the app's (W5.3, D-196).
        ("fixity_checks", "SELECT"),
        ("fixity_notices", "DELETE,INSERT,SELECT"),
        // Folders and their grants (W2.7, D-151).
        ("folder_grants", rw),
        ("folders", rw),
        // A hold is never deleted by the app, and changed once, by column
        // (W11.2, D-235).
        ("held_documents", "SELECT"),
        ("held_files", "SELECT"),
        ("hold_items", "SELECT"),
        ("holds", "SELECT"),
        // What an import is of never changes, only how far it is, through the
        // columns below (W15.4, D-220). The view says what became of each.
        ("import_files", "INSERT,SELECT"),
        ("import_results", "SELECT"),
        ("imports", "INSERT,SELECT"),
        // Ended (accepted or cancelled), never deleted: the log names them (W1.4).
        ("invitations", "INSERT,SELECT,UPDATE"),
        ("job_batch_jobs", rw),
        ("job_batches", rw),
        ("jobs", rw),
        // Which Documents are kept longer than their type says (W11.1, D-236).
        ("kept_longer", "DELETE,SELECT"),
        // Written through the columns below, and retired, never deleted
        // (W6.3, D-179).
        ("link_types", "SELECT"),
        // Made, let in and ended through the columns below (W10.4, D-256).
        ("mail_addresses", "SELECT"),
        ("mail_messages", "SELECT"),
        ("mail_senders", "DELETE,INSERT,SELECT"),
        ("memberships", rw),
        // Added through the columns below; read and sent later (W10.5).
        ("notifications", "DELETE,SELECT"),
        // Write-once: the file as received and its Version (W2.1, D-149).
        ("original_files", "INSERT,SELECT"),
        // Who is outside and what is open to them, written through the columns
        // below (W12.2, D-250).
        ("outside_folders", "DELETE,SELECT"),
        ("outside_people", "SELECT"),
        // How much was read is the worker's to count (W4.3, D-203).
        // What was published never changes, and a draft goes through the
        // columns below (W13.1).
        ("pack_parts", "SELECT"),
        ("pack_versions", "SELECT"),
        ("packs", "DELETE,SELECT"),
        ("pages_read", "SELECT"),
        ("passkeys", rw),
        // How far the pages of a file are (W3.6, D-192).
        ("previews", "SELECT"),
        // Projects are marked deleted, as Contacts are (W6.2, D-164).
        ("projects", "INSERT,SELECT"),
        // Which Documents have proposed Facts left, of those one can open (W14.15).
        ("proposals_to_check", "SELECT"),
        ("proposals_waiting", "SELECT"),
        // Which checklist a Contact or a Project has (W10.3).
        ("record_checklists", "DELETE,SELECT"),
        ("recovery_codes", rw),
        // What was reminded of; the day alone moves on (W10.2).
        ("reminders", "INSERT,SELECT"),
        // Until when each Document is kept, worked out (W11.1).
        // What the checks of restored backups found (W7.5, D-255).
        ("restore_checks", "INSERT,SELECT"),
        ("retention", "SELECT"),
        // Written through the columns below, so the app never says which role
        // is a preset (W7.1, D-165).
        ("roles", "DELETE,SELECT"),
        // Whose a saved filter is never changes: it moves through the columns
        // below (W2.12, D-160).
        ("saved_filters", "DELETE,INSERT,SELECT"),
        // Which pages of a scan each is stays as it was (W14.4, D-249).
        ("scan_parts", "INSERT,SELECT"),
        // What the worker last heard from the virus scanner (W3.3).
        ("scanner_reports", "SELECT"),
        // Asked for by the app, made by the worker (W9.5, D-213).
        ("searchable_copies", "INSERT,SELECT"),
        // Our Security log: the app adds rows and never reads them (D-147).
        // The Folder a label suggests (W2.6): its Folder alone may change.
        ("sensitivity_folders", "DELETE,INSERT,SELECT"),
        // How our servers are (W7.6, D-208).
        ("server_reports", "INSERT,SELECT"),
        ("sessions", rw),
        // Who opened a share link in which 10 minutes. The link itself is made
        // and ended through the columns below (W12.1, D-248).
        ("share_link_openings", "INSERT,SELECT"),
        ("share_links", "SELECT"),
        // Which files a Document used that another was stored for (W3.8).
        ("shared_files", "INSERT,SELECT"),
        // Which account signs a person in never changes, only when it last did
        // (W15.8, D-221).
        ("sign_in_accounts", "DELETE,INSERT,SELECT"),
        // Which Folders our staff were let into is never changed; what was
        // asked and decided is written through columns (W9.1, D-234).
        ("support_access_folders", "INSERT,SELECT"),
        ("support_accesses", "SELECT"),
        // It writes a password for the worker and never reads one (W14.7,
        // D-219): the columns are below.
        ("unlockings", "INSERT"),
        // Where a file was sent never changes (W6.4, D-180).
        ("upload_attachments", "INSERT,SELECT"),
        // Made, taken and ended through the columns below (W12.3, D-254).
        ("upload_links", "SELECT"),
        // What a file is made of goes once it is made (W14.10, D-217).
        ("upload_templates", "DELETE,INSERT,SELECT"),
        ("uploads", rw),
        ("users", rw),
        // What the worker found on its pages; the app answers for someone
        // (W14.5, D-218).
        ("version_findings", "SELECT"),
        // A Version's state: added as a Draft with each Version, then moved
        // only through its state and label columns, never deleted (W2.2, D-150).
        ("version_states", "INSERT,SELECT"),
        ("versions", "INSERT,SELECT"),
        // What the scanner said is the worker's to write; the app marks that
        // the admins were told (W16.8, D-257).
        ("virus_checks", "SELECT"),
        // Where software is told of what happens, and what waits to be told
        // (W15.2, D-241), written through the columns below.
        ("webhook_events", "DELETE,SELECT"),
        ("webhooks", "DELETE,SELECT"),
    ]
    .iter()
    .map(|(table, rights)| format!("recordant_app {table}: {rights}"))
    .chain([
        // Adds links and reads what they are made of (W5.1), and of a
        // Version only which Document it is of.
        "recordant_chain activity_chain: INSERT,SELECT".to_owned(),
        "recordant_chain activity_log: SELECT".to_owned(),
        "recordant_chain activity_payloads: SELECT".to_owned(),
        // The staff console reads how many pages were read, and how search
        // does, in counts (W7.2, W4.7).
        "recordant_console pages_read: SELECT".to_owned(),
        "recordant_console search_counts: SELECT".to_owned(),
        // What our own staff asked for (W9.1).
        "recordant_console support_accesses: SELECT".to_owned(),
        // Reads a row of the Security log until its copy is kept (W5.5).
        // And a permanent delete until it is in the ledger (W7.4).
        "recordant_copy deletions_due: DELETE,SELECT".to_owned(),
        "recordant_copy security_copies_due: DELETE,INSERT,SELECT".to_owned(),
        "recordant_copy security_log: SELECT".to_owned(),
        "recordant_purge activity_chain: DELETE,SELECT".to_owned(),
        "recordant_purge activity_log: DELETE,SELECT".to_owned(),
        // Blanks a payload on a client's instruction (D-061, D-147).
        "recordant_purge activity_payloads: DELETE,SELECT,UPDATE".to_owned(),
        "recordant_purge ai_calls: DELETE,SELECT".to_owned(),
        "recordant_purge ai_months: DELETE,SELECT".to_owned(),
        "recordant_purge ai_readings: DELETE,SELECT".to_owned(),
        "recordant_purge approval_steps: DELETE,SELECT".to_owned(),
        "recordant_purge approvals: DELETE,SELECT".to_owned(),
        "recordant_purge checklist_types: DELETE,SELECT".to_owned(),
        "recordant_purge checklists: DELETE,SELECT".to_owned(),
        "recordant_purge comment_mentions: DELETE,SELECT".to_owned(),
        "recordant_purge comments: DELETE,SELECT".to_owned(),
        "recordant_purge company_exports: DELETE,SELECT".to_owned(),
        "recordant_purge company_packs: DELETE,SELECT".to_owned(),
        "recordant_purge connections: DELETE,SELECT".to_owned(),
        "recordant_purge contact_people: DELETE,SELECT".to_owned(),
        "recordant_purge contacts: DELETE,SELECT".to_owned(),
        "recordant_purge deletions_due: SELECT".to_owned(),
        "recordant_purge derived_files: DELETE,SELECT".to_owned(),
        "recordant_purge disposal_items: DELETE,SELECT".to_owned(),
        "recordant_purge disposals: DELETE,SELECT".to_owned(),
        "recordant_purge document_links: DELETE,SELECT".to_owned(),
        "recordant_purge document_relations: DELETE,SELECT".to_owned(),
        "recordant_purge document_requests: DELETE,SELECT".to_owned(),
        "recordant_purge document_type_facts: DELETE,SELECT".to_owned(),
        "recordant_purge document_type_fields: DELETE,SELECT".to_owned(),
        "recordant_purge document_type_folders: DELETE,SELECT".to_owned(),
        "recordant_purge document_type_steps: DELETE,SELECT".to_owned(),
        "recordant_purge document_types: DELETE,SELECT".to_owned(),
        // Permanent delete from Trash (W2.10, D-155).
        "recordant_purge documents: DELETE,SELECT".to_owned(),
        // The words of a Fact go with its last source (W14.12).
        "recordant_purge fact_meanings: DELETE,SELECT".to_owned(),
        "recordant_purge fact_proposals: DELETE,SELECT".to_owned(),
        "recordant_purge fact_sources: DELETE,SELECT".to_owned(),
        "recordant_purge facts: DELETE,SELECT".to_owned(),
        // A company that left (W7.3, D-200).
        "recordant_purge fixity_checks: DELETE,SELECT".to_owned(),
        "recordant_purge fixity_notices: DELETE,SELECT".to_owned(),
        "recordant_purge folder_grants: DELETE,SELECT".to_owned(),
        "recordant_purge folders: DELETE,SELECT".to_owned(),
        "recordant_purge held_documents: DELETE,SELECT".to_owned(),
        "recordant_purge held_files: DELETE,SELECT".to_owned(),
        "recordant_purge hold_items: DELETE,SELECT".to_owned(),
        "recordant_purge holds: DELETE,SELECT".to_owned(),
        "recordant_purge import_files: DELETE,SELECT".to_owned(),
        "recordant_purge imports: DELETE,SELECT".to_owned(),
        "recordant_purge invitations: DELETE,SELECT".to_owned(),
        "recordant_purge kept_longer: DELETE,SELECT".to_owned(),
        "recordant_purge link_types: DELETE,SELECT".to_owned(),
        "recordant_purge mail_addresses: DELETE,SELECT".to_owned(),
        "recordant_purge mail_files: DELETE,SELECT".to_owned(),
        "recordant_purge mail_messages: DELETE,SELECT".to_owned(),
        "recordant_purge mail_senders: DELETE,SELECT".to_owned(),
        "recordant_purge memberships: DELETE,SELECT".to_owned(),
        "recordant_purge notifications: DELETE,SELECT".to_owned(),
        "recordant_purge original_files: DELETE,SELECT".to_owned(),
        "recordant_purge outside_folders: DELETE,SELECT".to_owned(),
        "recordant_purge outside_people: DELETE,SELECT".to_owned(),
        "recordant_purge pack_parts: DELETE,SELECT".to_owned(),
        "recordant_purge page_places: SELECT".to_owned(),
        "recordant_purge page_texts: SELECT".to_owned(),
        "recordant_purge pages_read: DELETE,SELECT".to_owned(),
        "recordant_purge previews: SELECT".to_owned(),
        "recordant_purge projects: DELETE,SELECT".to_owned(),
        "recordant_purge record_checklists: DELETE,SELECT".to_owned(),
        "recordant_purge reminders: DELETE,SELECT".to_owned(),
        "recordant_purge roles: DELETE,SELECT".to_owned(),
        "recordant_purge saved_filters: DELETE,SELECT".to_owned(),
        "recordant_purge scan_parts: DELETE,SELECT".to_owned(),
        "recordant_purge search_counts: DELETE,SELECT".to_owned(),
        "recordant_purge searchable_copies: SELECT".to_owned(),
        "recordant_purge security_copies_due: SELECT".to_owned(),
        // Only rows past their 2 years, by policy and trigger (W5.5, D-168).
        "recordant_purge security_log: DELETE".to_owned(),
        "recordant_purge sensitivity_folders: DELETE,SELECT".to_owned(),
        "recordant_purge share_link_openings: DELETE,SELECT".to_owned(),
        "recordant_purge share_links: DELETE,SELECT".to_owned(),
        "recordant_purge shared_files: DELETE,SELECT".to_owned(),
        "recordant_purge support_access_folders: DELETE,SELECT".to_owned(),
        "recordant_purge support_accesses: DELETE,SELECT".to_owned(),
        "recordant_purge unlockings: SELECT".to_owned(),
        "recordant_purge upload_attachments: DELETE,SELECT".to_owned(),
        "recordant_purge upload_links: DELETE,SELECT".to_owned(),
        "recordant_purge upload_templates: DELETE,SELECT".to_owned(),
        "recordant_purge uploads: DELETE,SELECT".to_owned(),
        "recordant_purge version_findings: SELECT".to_owned(),
        "recordant_purge version_states: DELETE,SELECT".to_owned(),
        "recordant_purge version_texts: SELECT".to_owned(),
        "recordant_purge versions: DELETE,SELECT".to_owned(),
        "recordant_purge virus_checks: SELECT".to_owned(),
        "recordant_purge webhook_events: DELETE,SELECT".to_owned(),
        "recordant_purge webhooks: DELETE,SELECT".to_owned(),
        "recordant_search search_counts: INSERT,SELECT".to_owned(),
        // What the scan worker's jobs use (W3.5, D-189); where it is fewer
        // columns, they are in `the_worker_has_the_columns_its_jobs_use`.
        "recordant_worker activity_log: INSERT".to_owned(),
        "recordant_worker activity_payloads: INSERT".to_owned(),
        // What it asked AI and what that cost (W14.1, D-259).
        "recordant_worker ai_calls: SELECT".to_owned(),
        "recordant_worker ai_months: SELECT".to_owned(),
        "recordant_worker ai_readings: DELETE,SELECT".to_owned(),
        // What it makes of a file (W3.6, W9.5, W14.7).
        "recordant_worker derived_files: DELETE,INSERT,SELECT".to_owned(),
        "recordant_worker document_links: INSERT".to_owned(),
        // Which Facts it asks AI for, and what comes back (W14.14).
        "recordant_worker document_type_facts: SELECT".to_owned(),
        "recordant_worker document_type_fields: SELECT".to_owned(),
        "recordant_worker document_types: SELECT".to_owned(),
        "recordant_worker fact_proposals: DELETE,SELECT".to_owned(),
        format!("recordant_worker failed_jobs: {rw}"),
        "recordant_worker fixity_checks: INSERT,SELECT".to_owned(),
        // Which files storage has locked is its own record (W11.2).
        "recordant_worker held_files: DELETE,SELECT".to_owned(),
        // It files what an import brought, and removes old reports (W15.4).
        "recordant_worker import_files: SELECT".to_owned(),
        "recordant_worker imports: DELETE".to_owned(),
        format!("recordant_worker jobs: {rw}"),
        "recordant_worker link_types: SELECT".to_owned(),
        // The mail it takes files out of (W10.4).
        "recordant_worker mail_files: INSERT,SELECT".to_owned(),
        "recordant_worker mail_messages: SELECT".to_owned(),
        "recordant_worker original_files: INSERT,SELECT".to_owned(),
        // Where words stand, which it reads to put them on a copy (W9.5).
        "recordant_worker page_places: DELETE,INSERT,SELECT".to_owned(),
        // The text of a file (W4.1): it never reads a page back.
        "recordant_worker page_texts: INSERT".to_owned(),
        "recordant_worker pages_read: INSERT,SELECT".to_owned(),
        // How far the pages of a file are (W3.6).
        "recordant_worker previews: DELETE,INSERT,SELECT".to_owned(),
        // The file that is read of a Version (W14.7), under the worker's own
        // rights and rows.
        "recordant_worker readable_files: SELECT".to_owned(),
        "recordant_worker scan_parts: SELECT".to_owned(),
        "recordant_worker scanner_reports: SELECT".to_owned(),
        "recordant_worker searchable_copies: SELECT".to_owned(),
        "recordant_worker server_reports: INSERT,SELECT".to_owned(),
        "recordant_worker shared_files: INSERT".to_owned(),
        // The Folder check asks who has support access (W9.1).
        "recordant_worker support_access_folders: SELECT".to_owned(),
        // The password goes once it was tried (W14.7).
        "recordant_worker unlockings: DELETE,SELECT".to_owned(),
        "recordant_worker upload_attachments: SELECT".to_owned(),
        "recordant_worker upload_templates: DELETE,SELECT".to_owned(),
        // It clears away what nobody finished sending (W3.3).
        "recordant_worker uploads: DELETE,SELECT".to_owned(),
        // The codes and lines it finds on a page (W14.5). They and the text go
        // with an unlocked copy (W14.7).
        "recordant_worker version_findings: DELETE,INSERT,SELECT".to_owned(),
        "recordant_worker version_states: INSERT,SELECT".to_owned(),
        "recordant_worker version_texts: DELETE,INSERT,SELECT".to_owned(),
        "recordant_worker versions: INSERT,SELECT".to_owned(),
        // What the scanner said of a stored file (W16.8).
        "recordant_worker virus_checks: INSERT,SELECT".to_owned(),
    ])
    .collect();
    assert_eq!(grants, expected);

    let chain_columns = strings(
        "SELECT column_name AS v FROM information_schema.column_privileges
         WHERE grantee = 'recordant_chain' AND table_name NOT LIKE 'activity%'
         ORDER BY 1",
    )
    .await?;
    assert_eq!(chain_columns, ["company_id", "document_id", "id"]);

    // The app moves a Version's state, never which Version or Document a
    // state row is for (W2.2).
    let state_columns = strings(
        "SELECT column_name AS v FROM information_schema.column_privileges
         WHERE grantee = 'recordant_app' AND table_name = 'version_states' AND privilege_type = 'UPDATE'
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        state_columns,
        [
            "changed_at",
            // Its labels (W2.6, D-157).
            "issue_status",
            "reason",
            "revision_label",
            "state",
            // The mark of being in Trash (W2.10).
            "trashed_at",
            "trashed_by",
            "unapproved"
        ]
    );

    // How far a Version's text is read, an admin's wish to have it read
    // again, and how sure the reader was of a page (W9.4); none of the text
    // (W4.3).
    let text_columns = strings(
        "SELECT privilege_type || ' ' || table_name || '.' || column_name AS v FROM information_schema.column_privileges
         WHERE grantee = 'recordant_app' AND table_name IN ('version_texts', 'page_texts', 'page_places', 'searchable_copies', 'version_findings', 'unlockings')
           AND NOT (table_name IN ('searchable_copies', 'version_findings') AND privilege_type <> 'UPDATE')
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        text_columns,
        [
            "INSERT unlockings.asked_at",
            "INSERT unlockings.asked_by",
            "INSERT unlockings.company_id",
            "INSERT unlockings.reason",
            "INSERT unlockings.sealed",
            "INSERT unlockings.state",
            "INSERT unlockings.told_at",
            "INSERT unlockings.version_id",
            "INSERT unlockings.virus",
            // That a page's words have places, for a searchable copy (W9.5).
            "SELECT page_places.company_id",
            "SELECT page_places.page",
            "SELECT page_places.version_id",
            "SELECT page_texts.company_id",
            "SELECT page_texts.page",
            "SELECT page_texts.read_from",
            "SELECT page_texts.sure",
            "SELECT page_texts.version_id",
            "SELECT unlockings.asked_at",
            "SELECT unlockings.asked_by",
            "SELECT unlockings.company_id",
            "SELECT unlockings.reason",
            "SELECT unlockings.state",
            "SELECT unlockings.told_at",
            "SELECT unlockings.version_id",
            "SELECT unlockings.virus",
            "SELECT version_texts.asked_at",
            "SELECT version_texts.company_id",
            "SELECT version_texts.pages",
            "SELECT version_texts.pages_done",
            "SELECT version_texts.state",
            "SELECT version_texts.updated_at",
            "SELECT version_texts.version_id",
            "UPDATE searchable_copies.state",
            "UPDATE unlockings.asked_at",
            "UPDATE unlockings.asked_by",
            "UPDATE unlockings.reason",
            "UPDATE unlockings.sealed",
            "UPDATE unlockings.state",
            "UPDATE unlockings.told_at",
            "UPDATE version_findings.decided_at",
            "UPDATE version_findings.decided_by",
            "UPDATE version_findings.lines_state",
            "UPDATE version_texts.asked_at",
        ]
    );

    // What an import is of stays as it was asked for (W15.4, D-220).
    let import_columns = strings(
        "SELECT table_name || '.' || column_name AS v FROM information_schema.column_privileges
         WHERE grantee = 'recordant_app' AND table_name IN ('imports', 'import_files') AND privilege_type = 'UPDATE'
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        import_columns,
        ["import_files.upload_id", "imports.ended_at"]
    );

    // Which pages of which file a paper is stays as it was given; the scan is
    // let go when it is put back (W14.4, D-249).
    let part_columns = strings(
        "SELECT grantee || ' ' || column_name AS v FROM information_schema.column_privileges
         WHERE grantee IN ('recordant_app', 'recordant_worker', 'recordant_purge') AND table_name = 'scan_parts' AND privilege_type = 'UPDATE' ORDER BY 1",
    )
    .await?;
    assert_eq!(
        part_columns,
        ["recordant_app scan_id", "recordant_purge deleted"]
    );

    // What a Fact says is given once; only how it was closed comes later
    // (W14.12, D-222).
    let fact_columns = strings(
        "SELECT privilege_type || ' ' || table_name || ': ' || string_agg(column_name, ',' ORDER BY column_name) AS v
         FROM information_schema.column_privileges
         WHERE grantee IN ('recordant_app', 'recordant_purge') AND table_name IN ('facts', 'fact_sources')
           AND privilege_type IN ('INSERT', 'UPDATE')
         GROUP BY grantee, privilege_type, table_name ORDER BY 1",
    )
    .await?;
    assert_eq!(
        fact_columns,
        [
            "INSERT fact_sources: added_by,company_id,fact_id,page,version_id",
            "INSERT facts: amount_value,beside_others,company_id,contact_id,currency,date_value,id,kind,name,number_value,project_id,recorded_by,source_page,source_version_id,text_value,unit,valid_from,valid_to",
            // Emptied, never rewritten.
            "UPDATE facts: amount_value,currency,date_value,emptied_at,name,number_value,source_page,source_version_id,text_value,unit",
            "UPDATE facts: closed_as,closed_by,held_until,replaced_by",
        ]
    );

    // What the model made of a Fact is put beside it, never which Fact it is
    // of; our staff's count reads whose it is, and none of it (W14.18, D-246).
    let meaning_columns = strings(
        "SELECT grantee || ' ' || privilege_type || ': ' || string_agg(column_name, ',' ORDER BY column_name) AS v
         FROM information_schema.column_privileges
         WHERE table_name = 'fact_meanings' AND grantee LIKE 'recordant\\_%'
           AND (privilege_type IN ('INSERT', 'UPDATE') OR grantee NOT IN ('recordant_app', 'recordant_purge'))
         GROUP BY grantee, privilege_type ORDER BY 1",
    )
    .await?;
    assert_eq!(
        meaning_columns,
        [
            "recordant_app INSERT: company_id,fact_id,record_words",
            "recordant_app UPDATE: model,numbers,record_words,since",
            "recordant_console SELECT: company_id,model",
            "recordant_purge UPDATE: model,numbers,record_words,since",
        ]
    );

    // A share link never changes but to end; which company one is of can be
    // looked up before any is known, and nothing else of it (W12.1, D-248).
    let link_columns = strings(
        "SELECT grantee || ' ' || privilege_type || ': ' || string_agg(column_name, ',' ORDER BY column_name) AS v
         FROM information_schema.column_privileges
         WHERE table_name = 'share_links' AND grantee LIKE 'recordant\\_%'
           AND (privilege_type IN ('INSERT', 'UPDATE') OR grantee NOT IN ('recordant_app', 'recordant_purge'))
         GROUP BY grantee, privilege_type ORDER BY 1",
    )
    .await?;
    assert_eq!(
        link_columns,
        [
            "recordant_app INSERT: company_id,created_at,expires_at,for_whom,id,may_download,password_hash,token_hash,user_id,version_id",
            "recordant_app UPDATE: ended_at,ended_by,for_whom",
            "recordant_lookup SELECT: company_id,ended_at,expires_at,id,token_hash",
        ]
    );

    // An email is held or taken by the worker and decided of by an admin; from
    // whom it is, only goes (W10.4, D-256).
    let mail_columns = strings(
        "SELECT grantee || ' ' || table_name || ' ' || privilege_type || ': ' || string_agg(column_name, ',' ORDER BY column_name) AS v
         FROM information_schema.column_privileges
         WHERE table_name IN ('mail_addresses', 'mail_messages') AND grantee LIKE 'recordant\\_%'
           AND (privilege_type IN ('INSERT', 'UPDATE') OR grantee NOT IN ('recordant_app', 'recordant_purge', 'recordant_worker'))
         GROUP BY grantee, table_name, privilege_type ORDER BY 1",
    )
    .await?;
    assert_eq!(
        mail_columns,
        [
            "recordant_app mail_addresses INSERT: company_id,id,made_by,word",
            "recordant_app mail_addresses UPDATE: ended_at",
            "recordant_app mail_messages UPDATE: decided_at,decided_by,from_email,state,told_at,user_id,why",
            "recordant_lookup mail_addresses SELECT: company_id,ended_at,word",
            "recordant_lookup mail_messages SELECT: company_id,id,state,storage_key",
            "recordant_worker mail_messages INSERT: company_id,files,from_email,id,proven,state,storage_key,user_id,why",
            "recordant_worker mail_messages UPDATE: state,why",
        ]
    );

    // An upload link is taken by one browser and ends; how much it takes never
    // changes (W12.3, D-254).
    let upload_link_columns = strings(
        "SELECT grantee || ' ' || privilege_type || ': ' || string_agg(column_name, ',' ORDER BY column_name) AS v
         FROM information_schema.column_privileges
         WHERE table_name = 'upload_links' AND grantee LIKE 'recordant\\_%'
           AND (privilege_type IN ('INSERT', 'UPDATE') OR grantee NOT IN ('recordant_app', 'recordant_purge'))
         GROUP BY grantee, privilege_type ORDER BY 1",
    )
    .await?;
    assert_eq!(
        upload_link_columns,
        [
            "recordant_app INSERT: company_id,created_at,expires_at,for_whom,id,most_bytes,most_files,needed,token_hash,user_id",
            "recordant_app UPDATE: ended_at,ended_by,for_whom,needed,taken_at,taken_by",
            "recordant_lookup SELECT: company_id,ended_at,expires_at,id,token_hash",
        ]
    );

    // Of someone outside, their address never changes, and what is open to
    // them is a Folder at a time (W12.2, D-250).
    let outside_columns = strings(
        "SELECT table_name || ' ' || privilege_type || ': ' || string_agg(column_name, ',' ORDER BY column_name) AS v
         FROM information_schema.column_privileges
         WHERE table_name IN ('outside_people', 'outside_folders') AND grantee = 'recordant_app'
           AND privilege_type IN ('INSERT', 'UPDATE')
         GROUP BY table_name, privilege_type ORDER BY 1",
    )
    .await?;
    assert_eq!(
        outside_columns,
        [
            "outside_folders INSERT: company_id,downloads,folder_id,opened_by,person_id",
            "outside_folders UPDATE: downloads,opened_at,opened_by",
            "outside_people INSERT: company_id,email,expires_at,id,invited_by,name,sent_at,token_hash",
            "outside_people UPDATE: accepted_at,ended_at,ended_by,expires_at,name,sent_at,token_hash,user_id",
        ]
    );

    // A saved filter keeps its owner (W2.12, D-160).
    let filter_columns = strings(
        "SELECT column_name AS v FROM information_schema.column_privileges
         WHERE grantee = 'recordant_app' AND table_name = 'saved_filters' AND privilege_type = 'UPDATE'
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        filter_columns,
        ["asked", "name", "private_to", "updated_at"]
    );

    // Who added a Project and when stay as they were; of the company itself
    // only its word for Projects changes here (W6.2).
    let columns = async |table: &str| -> laravel::Result<Vec<String>> {
        let rows = db::query!(
            "SELECT column_name::text AS v FROM information_schema.column_privileges
             WHERE grantee = 'recordant_app' AND table_name = {table} AND privilege_type = 'UPDATE'
             ORDER BY 1"
        )
        .select()
        .await?;
        rows.iter().map(|row| row.try_get("v")).collect()
    };
    assert_eq!(
        columns("projects").await?,
        [
            "code",
            "contact_id",
            "deleted_at",
            "deleted_by",
            "ends_on",
            "merged_into",
            "name",
            "revision",
            "starts_on",
            "status",
            "updated_at"
        ]
    );
    assert_eq!(
        columns("company_exports").await?,
        [
            "documents",
            "files",
            "problems",
            "size_bytes",
            "state",
            "storage_key",
            "until"
        ]
    );
    // Which pack and which part of it stay as they were (W13.1).
    assert_eq!(
        columns("company_packs").await?,
        ["number", "off_at", "updated_at"]
    );
    assert_eq!(columns("pack_parts").await?, ["number"]);
    // What a key can do and until when stay as they were given (W15.1).
    assert_eq!(
        columns("connections").await?,
        ["ended_at", "ended_by", "last_used_at"]
    );
    // What happened stays as it was written; only how the telling went is
    // added to it (W15.2).
    assert_eq!(
        columns("webhook_events").await?,
        ["gave_up_at", "next_at", "sent_at", "tries"]
    );
    assert_eq!(
        columns("webhooks").await?,
        [
            "answered",
            "answered_at",
            "events",
            "failing_since",
            "secret",
            "stopped_at",
            "updated_at",
            "url"
        ]
    );
    assert_eq!(
        columns("packs").await?,
        ["draft", "edits", "name", "updated_at", "withdrawn_at"]
    );
    // What a Link type is for stays as it was: its Links would not fit.
    assert_eq!(
        columns("link_types").await?,
        ["name", "retired_at", "updated_at"]
    );
    // The word, the idle time, the weekly email (W11.6) and how people sign in
    // (W15.8), and nothing else about the company (W7.1).
    assert_eq!(
        columns("companies").await?,
        [
            "ai",
            "fingerprint_emails",
            "idle_minutes",
            "project_word",
            "project_words",
            "share_links",
            "sign_in_organisation",
            "sign_in_provider",
            "updated_at",
            "upload_links"
        ]
    );

    // Of what AI was asked (W14.1) it reads the numbers, never for which
    // Version, and says that the admins were told.
    let ai_columns = strings(
        "SELECT table_name || ' ' || privilege_type || ': ' || string_agg(column_name, ',' ORDER BY column_name) AS v
         FROM information_schema.column_privileges
         WHERE grantee = 'recordant_app'
           AND (table_name = 'ai_calls' OR (table_name IN ('ai_months', 'ai_readings') AND privilege_type <> 'SELECT'))
         GROUP BY table_name, privilege_type
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        ai_columns,
        [
            "ai_calls SELECT: company_id,feature,input_tokens,month,nanos,output_tokens,sent_at,state",
            "ai_months UPDATE: told_at",
            // A trigger refuses anything but emptying it (W14.2, D-262).
            "ai_readings INSERT: asked_by,company_id,feature,version_id",
            "ai_readings UPDATE: asked_at,asked_by,found,state,whole,why",
        ]
    );

    // Whose a Google or Microsoft account is stays as it was (W15.8).
    assert_eq!(columns("sign_in_accounts").await?, ["last_used_at"]);

    // Who added a Contact, when and in which import stay as they were (W6.1).
    let contact_columns = strings(
        "SELECT column_name AS v FROM information_schema.column_privileges
         WHERE grantee = 'recordant_app' AND table_name = 'contacts' AND privilege_type = 'UPDATE'
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        contact_columns,
        [
            "address",
            "client",
            "deleted_at",
            "deleted_by",
            "email",
            "kind",
            "merged_into",
            "name",
            "phone",
            "revision",
            "supplier",
            "tin",
            "updated_at"
        ]
    );

    // The Security log's rows are added without their time, which is the
    // database's own, and only that time is read, to delete by, with the id
    // to see whether there is a copy (W5.5).
    let security_columns = strings(
        r"SELECT grantee || ' ' || column_name || ': ' || string_agg(privilege_type, ',' ORDER BY privilege_type) AS v
         FROM information_schema.column_privileges
         WHERE table_name = 'security_log' AND grantee LIKE 'recordant\_%' AND grantee <> 'recordant_copy'
         GROUP BY grantee, column_name
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        security_columns,
        [
            "recordant_app actor_id: INSERT",
            "recordant_app company_id: INSERT",
            "recordant_app device: INSERT",
            "recordant_app event: INSERT",
            "recordant_app id: INSERT",
            "recordant_app ip: INSERT",
            "recordant_app other_company_id: INSERT",
            "recordant_app reason: INSERT",
            "recordant_app subject_user_id: INSERT",
            "recordant_purge id: SELECT",
            "recordant_purge occurred_at: SELECT",
        ]
    );

    // Who asked for an approval, of what, and who may give it are written
    // once; then only how it went (W10.1, D-233).
    let approval_columns = strings(
        "SELECT table_name || ' ' || privilege_type || ': ' || string_agg(column_name, ',' ORDER BY column_name) AS v
         FROM information_schema.column_privileges
         WHERE grantee = 'recordant_app' AND table_name IN ('approvals', 'approval_steps')
           AND privilege_type IN ('INSERT', 'UPDATE')
         GROUP BY table_name, privilege_type
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        approval_columns,
        [
            "approval_steps INSERT: approval_id,company_id,position,role_id,user_id",
            "approval_steps UPDATE: decided_at,decided_by",
            "approvals INSERT: asked_by,company_id,document_type_id,id,version_id",
            "approvals UPDATE: ended_at,ended_by,state",
        ]
    );

    // Roles, less which one is a preset, and of the company's own record its
    // idle time alone (W7.1, D-165).
    let admin_columns = strings(
        "SELECT table_name || '.' || column_name || ': ' || string_agg(privilege_type, ',' ORDER BY privilege_type) AS v
         FROM information_schema.column_privileges
         WHERE grantee = 'recordant_app' AND table_name IN ('companies', 'roles')
           AND privilege_type IN ('INSERT', 'UPDATE')
         GROUP BY table_name, column_name
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        admin_columns,
        [
            "companies.ai: UPDATE",
            "companies.fingerprint_emails: UPDATE",
            "companies.idle_minutes: UPDATE",
            "companies.project_word: UPDATE",
            "companies.project_words: UPDATE",
            "companies.share_links: UPDATE",
            "companies.sign_in_organisation: UPDATE",
            "companies.sign_in_provider: UPDATE",
            "companies.updated_at: UPDATE",
            "companies.upload_links: UPDATE",
            "roles.abilities: INSERT,UPDATE",
            "roles.company_id: INSERT",
            "roles.id: INSERT",
            "roles.name: INSERT,UPDATE",
            "roles.updated_at: UPDATE"
        ]
    );

    // The app adds and changes Document types and fields through these
    // columns only: never a preset key, a field's type or its kind (W2.3).
    let type_columns = strings(
        "SELECT table_name || '.' || column_name || ': ' || string_agg(privilege_type, ',' ORDER BY privilege_type) AS v
         FROM information_schema.column_privileges
         WHERE grantee = 'recordant_app' AND table_name IN ('document_types', 'document_type_fields', 'document_type_facts')
           AND privilege_type IN ('INSERT', 'UPDATE')
         GROUP BY table_name, column_name
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        type_columns,
        [
            "document_type_facts.company_id: INSERT",
            "document_type_facts.id: INSERT",
            "document_type_facts.kind: INSERT,UPDATE",
            "document_type_facts.name: INSERT,UPDATE",
            "document_type_facts.several: INSERT,UPDATE",
            "document_type_facts.type_id: INSERT",
            "document_type_facts.unit: INSERT,UPDATE",
            "document_type_facts.updated_at: UPDATE",
            "document_type_fields.company_id: INSERT",
            "document_type_fields.id: INSERT",
            "document_type_fields.kind: INSERT",
            "document_type_fields.label: INSERT,UPDATE",
            "document_type_fields.options: INSERT,UPDATE",
            "document_type_fields.position: INSERT,UPDATE",
            "document_type_fields.retired_at: UPDATE",
            "document_type_fields.type_id: INSERT",
            "document_type_fields.updated_at: UPDATE",
            "document_types.aliases: INSERT,UPDATE",
            "document_types.company_id: INSERT",
            "document_types.created_by: INSERT",
            "document_types.default_file_as: INSERT,UPDATE",
            "document_types.default_sensitivity: INSERT,UPDATE",
            "document_types.id: INSERT",
            "document_types.issue_statuses: INSERT,UPDATE",
            "document_types.keep_from: UPDATE",
            "document_types.keep_source: UPDATE",
            "document_types.keep_years: UPDATE",
            "document_types.name: INSERT,UPDATE",
            "document_types.remind_days: INSERT,UPDATE",
            "document_types.retired_at: UPDATE",
            "document_types.updated_at: UPDATE",
            "document_types.usually_expires: INSERT,UPDATE",
            "document_types.usually_on_paper: INSERT,UPDATE"
        ]
    );

    // The lookup role reads who belongs where, whether a company is active,
    // whether a person is staff (W1.1) and which company an invitation link
    // is for (W1.4), and nothing else.
    let lookup_columns = strings(
        "SELECT table_name || '.' || column_name || ': ' || privilege_type AS v
         FROM information_schema.column_privileges
         WHERE grantee = 'recordant_lookup'
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        lookup_columns,
        [
            // Who acted in a company, for its Activity page (W5.4, D-162).
            "activity_log.actor_id: SELECT",
            "activity_log.company_id: SELECT",
            "companies.id: SELECT",
            // Nobody of ours goes in once a contract ended (W9.1).
            "companies.leaving_at: SELECT",
            "companies.name: SELECT",
            // What it requires people to sign in with (W15.8, D-221).
            "companies.sign_in_organisation: SELECT",
            "companies.sign_in_provider: SELECT",
            "companies.status: SELECT",
            // Whose a key is, before any company is known (W15.1, D-240).
            "connections.company_id: SELECT",
            "connections.ended_at: SELECT",
            "connections.expires_at: SELECT",
            "connections.id: SELECT",
            "connections.key_hash: SELECT",
            "connections.user_id: SELECT",
            "invitations.company_id: SELECT",
            "invitations.token_hash: SELECT",
            // Which company an address for scans is of, and which messages
            // were read; never from whom they are (W10.4).
            "mail_addresses.company_id: SELECT",
            "mail_addresses.ended_at: SELECT",
            "mail_addresses.word: SELECT",
            "mail_messages.company_id: SELECT",
            "mail_messages.id: SELECT",
            "mail_messages.state: SELECT",
            "mail_messages.storage_key: SELECT",
            "memberships.company_id: SELECT",
            "memberships.deactivated_at: SELECT",
            "memberships.last_used_at: SELECT",
            "memberships.user_id: SELECT",
            // Whose client portal someone has, and which company an invitation
            // is of; never their name or address (W12.2).
            "outside_people.company_id: SELECT",
            "outside_people.ended_at: SELECT",
            "outside_people.token_hash: SELECT",
            "outside_people.user_id: SELECT",
            // Whether one of our staff may be in a company now, and nothing
            // of why (W9.1, D-234).
            // Which company a share link is of (W12.1).
            "share_links.company_id: SELECT",
            "share_links.ended_at: SELECT",
            "share_links.expires_at: SELECT",
            "share_links.id: SELECT",
            "share_links.token_hash: SELECT",
            "support_accesses.company_id: SELECT",
            "support_accesses.ends_at: SELECT",
            "support_accesses.id: SELECT",
            "support_accesses.staff_id: SELECT",
            "support_accesses.state: SELECT",
            // Which company an upload link is of (W12.3).
            "upload_links.company_id: SELECT",
            "upload_links.ended_at: SELECT",
            "upload_links.expires_at: SELECT",
            "upload_links.id: SELECT",
            "upload_links.token_hash: SELECT",
            "users.id: SELECT",
            "users.is_staff: SELECT",
            "users.name: SELECT"
        ]
    );

    // Search looks words up without asking who may open what (W4.4, D-204),
    // so its role reads words and keys, and the text of a page it is asked
    // for by key; no title, no name, and no Folder.
    let search_columns = strings(
        "SELECT table_name || '.' || column_name || ': ' || privilege_type AS v
         FROM information_schema.column_privileges
         WHERE grantee = 'recordant_search'
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        search_columns,
        [
            // The words of what an entry says, for a report on one person
            // (W11.4): the log's reader decides who may read which.
            "activity_payloads.company_id: SELECT",
            "activity_payloads.entry_id: SELECT",
            "activity_payloads.payload: SELECT",
            // Which request to AI the text of a Version is for (W14.1).
            "ai_calls.company_id: SELECT",
            "ai_calls.id: SELECT",
            "ai_calls.sent_at: SELECT",
            "ai_calls.state: SELECT",
            "ai_calls.version_id: SELECT",
            "documents.company_id: SELECT",
            "documents.id: SELECT",
            "documents.words: SELECT",
            "page_texts.body: SELECT",
            "page_texts.company_id: SELECT",
            "page_texts.page: SELECT",
            "page_texts.version_id: SELECT",
            "page_texts.words: SELECT",
            // Counts of searches alone (W4.7, D-205).
            "search_counts.company_id: INSERT",
            "search_counts.company_id: SELECT",
            "search_counts.day: INSERT",
            "search_counts.day: SELECT",
            "search_counts.found_nothing: INSERT",
            "search_counts.found_nothing: SELECT",
            "search_counts.found_nothing: UPDATE",
            "search_counts.over_1500_ms: INSERT",
            "search_counts.over_1500_ms: SELECT",
            "search_counts.over_1500_ms: UPDATE",
            "search_counts.over_500_ms: INSERT",
            "search_counts.over_500_ms: SELECT",
            "search_counts.over_500_ms: UPDATE",
            "search_counts.searches: INSERT",
            "search_counts.searches: SELECT",
            "search_counts.searches: UPDATE",
            "search_counts.text_bytes: INSERT",
            "search_counts.text_bytes: SELECT",
            "search_counts.text_bytes: UPDATE"
        ]
    );

    // The staff console's role (W1.1, D-095): a company's own record, who
    // belongs (counted), file sizes with their names in storage (a random folder
    // and an id, so that a shared one counts once), pages read, the preset roles and General Folder of a
    // new company (W2.7, never read back), and its first admin's invitation
    // with the log entries for it (W1.4). It adds to the log but cannot read
    // it, and has no column of documents,
    // uploads or users: it cannot read document content even through a bug
    // in the console.
    let console_columns = strings(
        "SELECT table_name || '.' || column_name || ': ' || string_agg(privilege_type, ',' ORDER BY privilege_type) AS v
         FROM information_schema.column_privileges
         WHERE grantee = 'recordant_console'
         GROUP BY table_name, column_name
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        console_columns,
        [
            "activity_log.action: INSERT",
            "activity_log.actor_id: INSERT",
            "activity_log.company_id: INSERT",
            "activity_log.id: INSERT",
            "activity_log.subject_id: INSERT",
            "activity_log.subject_type: INSERT",
            "activity_payloads.company_id: INSERT",
            "activity_payloads.entry_id: INSERT",
            "activity_payloads.payload: INSERT",
            "companies.created_at: SELECT",
            "companies.deleted_at: SELECT",
            "companies.id: INSERT,SELECT",
            "companies.leaving_at: SELECT,UPDATE",
            "companies.legal_name: INSERT,SELECT,UPDATE",
            "companies.name: INSERT,SELECT,UPDATE",
            "companies.slug: INSERT,SELECT,UPDATE",
            "companies.status: SELECT,UPDATE",
            "companies.suspended_at: SELECT,UPDATE",
            "companies.tin: INSERT,SELECT,UPDATE",
            "companies.updated_at: UPDATE",
            "document_type_fields.company_id: INSERT",
            "document_type_fields.id: INSERT",
            "document_type_fields.kind: INSERT",
            "document_type_fields.label: INSERT",
            "document_type_fields.options: INSERT",
            "document_type_fields.position: INSERT",
            "document_type_fields.preset_key: INSERT",
            "document_type_fields.type_id: INSERT",
            "document_types.aliases: INSERT",
            "document_types.company_id: INSERT",
            "document_types.default_sensitivity: INSERT",
            "document_types.id: INSERT",
            "document_types.name: INSERT",
            "document_types.preset_key: INSERT",
            "document_types.usually_expires: INSERT",
            "document_types.usually_on_paper: INSERT",
            // Whether a company has Facts to read, and nothing of them (W14.18).
            "fact_meanings.company_id: SELECT",
            "fact_meanings.model: SELECT",
            "folder_grants.company_id: INSERT",
            "folder_grants.folder_id: INSERT",
            "folder_grants.id: INSERT",
            "folder_grants.level: INSERT",
            "folder_grants.role_id: INSERT",
            "folders.company_id: INSERT",
            "folders.id: INSERT",
            "folders.name: INSERT",
            // Whose files storage has yet to lock (W11.2).
            "held_documents.company_id: SELECT",
            "held_documents.document_id: SELECT",
            "held_files.company_id: SELECT",
            "held_files.storage_key: SELECT",
            "invitations.accepted_at: SELECT",
            "invitations.by_staff: INSERT,SELECT",
            "invitations.cancelled_at: SELECT,UPDATE",
            "invitations.company_id: INSERT,SELECT",
            "invitations.email: INSERT,SELECT",
            "invitations.expires_at: INSERT,SELECT,UPDATE",
            "invitations.id: INSERT,SELECT",
            "invitations.invited_by: INSERT",
            "invitations.name: INSERT,SELECT",
            "invitations.role_id: INSERT,SELECT",
            "invitations.sent_at: INSERT,UPDATE",
            "invitations.token_hash: INSERT,UPDATE",
            // The Link types a company starts with (W6.3).
            "link_types.company_id: INSERT",
            "link_types.id: INSERT",
            "link_types.name: INSERT",
            "memberships.company_id: SELECT",
            // The console counts the people who work there (W7.1).
            "memberships.deactivated_at: SELECT",
            // In which companies there is an email to send (W10.5): who has
            // something new, and never of what.
            "memberships.notification_emails: SELECT",
            "memberships.user_id: SELECT",
            "notifications.company_id: SELECT",
            "notifications.emailed_at: SELECT",
            "notifications.read_at: SELECT",
            "notifications.user_id: SELECT",
            "original_files.company_id: SELECT",
            "original_files.size_bytes: SELECT",
            "original_files.storage_key: SELECT",
            "original_files.version_id: SELECT",
            "pages_read.company_id: SELECT",
            "pages_read.month: SELECT",
            "pages_read.pages: SELECT",
            "roles.abilities: INSERT,SELECT",
            "roles.company_id: INSERT,SELECT",
            "roles.created_at: SELECT",
            "roles.id: INSERT,SELECT",
            "roles.name: INSERT,SELECT",
            "roles.preset: INSERT",
            // How many searches a company made, and of what no word (W4.7).
            "search_counts.company_id: SELECT",
            "search_counts.day: SELECT",
            "search_counts.found_nothing: SELECT",
            "search_counts.over_1500_ms: SELECT",
            "search_counts.over_500_ms: SELECT",
            "search_counts.searches: SELECT",
            "search_counts.text_bytes: SELECT",
            // What our own staff asked a company for (W9.1).
            "support_accesses.asked_at: SELECT",
            "support_accesses.company_id: SELECT",
            "support_accesses.decided_at: SELECT",
            "support_accesses.decided_by: SELECT",
            "support_accesses.downloads: SELECT",
            "support_accesses.ended_at: SELECT",
            "support_accesses.ended_by: SELECT",
            "support_accesses.ends_at: SELECT",
            "support_accesses.hours: SELECT",
            "support_accesses.id: SELECT",
            "support_accesses.kind: SELECT",
            "support_accesses.reason: SELECT",
            "support_accesses.second_name: SELECT",
            "support_accesses.staff_id: SELECT",
            "support_accesses.staff_name: SELECT",
            "support_accesses.state: SELECT",
            "support_accesses.ticket: SELECT",
            "support_accesses.wants_downloads: SELECT",
            "versions.company_id: SELECT",
            "versions.document_id: SELECT",
            "versions.id: SELECT",
            // In which companies something waits to be told to software, and
            // nothing of what (W15.2, D-241).
            "webhook_events.company_id: SELECT",
            "webhook_events.gave_up_at: SELECT",
            "webhook_events.next_at: SELECT",
            "webhook_events.sent_at: SELECT"
        ]
    );

    Ok(())
}

/// The exact database functions the web app's role may run. Functions that
/// write company rows on their own terms (`add_presets`, W1.8, W2.7) or make
/// ids (`new_ulid`) are for migrations and provisioning only, so PostgreSQL's
/// default grant to PUBLIC is revoked from them.
#[laravel::test]
async fn function_rights_are_exactly_as_designed(_app: Application) -> laravel::Result<()> {
    let runnable = strings(
        "SELECT p.oid::regprocedure::text AS v
         FROM pg_proc p
         JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname = 'public' AND has_function_privilege('recordant_app', p.oid, 'EXECUTE')
           AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_proc'::regclass AND d.objid = p.oid AND d.deptype = 'e')
         ORDER BY 1",
    )
    .await?;

    assert_eq!(
        runnable,
        [
            "activity_add(character varying,character varying,bigint,text,text,character varying,jsonb,integer,inet,text,timestamp with time zone)",
            // The people the Activity page names (W5.4, D-162).
            "activity_people()",
            "app_company_id()",
            "app_user_visible(bigint)",
            // The approvals of every Version, and whose turn it is (W10.1).
            "approvals_for(bigint)",
            // How text is cut into words for search (W4.4, D-204), called by the
            // columns that keep them as whoever writes the row.
            "bare_numbers(text)",
            // Whether someone belongs to another company too, and never to
            // which (D-261).
            "belongs_elsewhere(bigint)",
            "block_changes()",
            // Links the entries this very transaction wrote (W5.1, D-161),
            // and not `chain_entry`, which it calls.
            "chain_new_entries()",
            // Ids of companies alone (W10.5).
            "companies_to_notify(text)",
            // And where Facts wait to be read for Search (W14.18).
            "companies_with_facts_to_read(text)",
            // And where something waits to be told to software (W15.2).
            "companies_with_webhooks_due()",
            // Whose a key is, and nothing for one that does not work (W15.1).
            "connection_of_key(text)",
            "console_admin_invitations()",
            "console_cancel_first_admin(character varying,bigint,timestamp with time zone)",
            "console_companies()",
            // A company's own record, for our staff (D-264).
            "console_correct_company(character varying,text,text,text,text)",
            "console_create_company(character varying,text,text,text,text)",
            // Whose files storage is to lock, for the scheduler (W11.2).
            "console_files_to_hold()",
            "console_invite_first_admin(character varying,character varying,text,text,text,bigint,timestamp with time zone,timestamp with time zone)",
            // Counts alone, for our staff (W7.2, D-207).
            "console_pages_read(date)",
            "console_resend_first_admin(character varying,text,bigint,timestamp with time zone,timestamp with time zone)",
            // Counts alone, for our staff (W4.7, D-205).
            "console_search_counts(date)",
            "console_set_company_status(character varying,text)",
            // The end of a contract, and everything of a company that left
            // once its 30 days are over (W7.3, D-200).
            "console_set_leaving(character varying,timestamp with time zone)",
            // What our staff asked for, for our staff (W9.1).
            "console_support()",
            // Whether a legal hold is about one of these Contacts (W11.2).
            "contact_is_held(character varying[])",
            // One search more today: a day, whether it found something, and how
            // long it took; never its words.
            "count_search(date,boolean,integer)",
            "delete_comment(character varying,bigint)",
            "delete_this_company()",
            // Keeping permanent deletes outside too (W7.4).
            "deletion_copied(character varying,character varying)",
            "deletion_waits(timestamp with time zone)",
            "deletions_to_copy()",
            // Which entries of the log may lose their details (W11.4, D-215).
            "details_can_be_erased(text)",
            // Which disposals an admin may know of (W11.3).
            "disposals_seen_by(bigint,character varying)",
            // Looks words up; src/search/postgres.rs alone may (Semgrep).
            "documents_with(tsquery[])",
            // Looks words up in the log's details; src/activity.rs alone may.
            "entries_with(tsquery[])",
            // Erasing a person's data, once the ledger has it (W11.4).
            "erase_contact(character varying)",
            "erase_details(character varying[])",
            "erase_fact(character varying)",
            "erasure_is_held(text,character varying[])",
            // How a Fact reads as one line, which is what Search looks in
            // (W14.18, D-246).
            "fact_in_words(facts,text)",
            "file_is_sound(character varying,character varying)",
            "folder_access(bigint)",
            // Why someone can open a Folder, and who can (W2.9, D-154).
            "folder_access_paths(bigint)",
            "folder_role_paths()",
            // Deletes Security log rows past 2 years, and takes no date (W5.5).
            "forget_old_security_rows()",
            // What a hold reaches, which only adds, and whether one keeps
            // these (W11.2, D-235).
            "hold_reaches(character varying,character varying)",
            "invitation_company(text)",
            "is_held(character varying,character varying[])",
            "joined_numbers(text)",
            // Whether someone may give a Document to people outside (W12.1).
            // In whose Inbox goes what an address sends (W10.4).
            "mail_goes_to(text)",
            "may_share_outside(bigint,character varying)",
            "measure_text(date)",
            // Pure checks a CHECK and a trigger call as the app (W2.3).
            "names_are_tidy(text[],integer)",
            // The name of one of our staff, and of nobody else (W9.1).
            "our_staff(bigint)",
            // Who someone is to the company from outside (W12.2, D-250).
            "outside_now(bigint)",
            "page_with_most(character varying[],tsquery[])",
            // Whose account ends with a company (W7.3, D-261).
            "people_of_company_alone(character varying)",
            // What stands between the brackets, never the rest of the text
            // (W14.10); src/reading.rs alone may.
            "places_written()",
            "plain_words(text)",
            // Whose client portal someone has, and which company an
            // invitation to one is of (W12.2, D-250).
            "portal_companies(bigint)",
            "portal_invitation_company(text)",
            // Permanent delete of what is in Trash (W2.10, D-155), and not
            // `blank_payloads`, which they call.
            "purge_trashed_document(character varying,boolean)",
            "purge_trashed_version(character varying,boolean)",
            "search_for(text,boolean)",
            "search_for_any(jsonb)",
            "security_add(character varying,text,bigint,bigint,character varying,character varying,text,inet,text)",
            // Copying it outside: what has no copy yet, and no more (W5.5).
            "security_copy_waits(timestamp with time zone)",
            "security_rows_copied(text)",
            "security_rows_to_copy()",
            // Which company a share link is of, and whether it opens anything
            // (W12.1, D-248).
            "share_link_of_token(text)",
            "share_link_state(character varying)",
            // Whether one of our staff may be in a company now (W9.1).
            "support_access_of(bigint,character varying)",
            "support_now(bigint)",
            // The same kind of check for a typed text (W2.6).
            "text_is_tidy(text,integer)",
            "type_detail_fits(text,text[],jsonb)",
            // The same of an upload link (W12.3, D-254).
            "upload_link_of_token(text)",
            "upload_link_state(character varying)",
            "user_companies(bigint)",
            "user_company_ids(bigint)",
            // What each requires of a session (W15.8).
            "user_company_sign_in(bigint)",
            // Whether every company of theirs deactivated someone (W7.1).
            "user_is_deactivated(bigint)",
            "user_is_suspended(bigint)",
            "values_in(jsonb)",
            "versions_among(character varying[],tsquery[])",
            "versions_with(tsquery[])",
            "virus_in_file(character varying,character varying)",
            "where_it_stands(character varying)",
            // Why nothing of a Version is sent to AI for someone (W14.1).
            "why_not_ai(character varying,bigint)",
            "words_are_in(tsquery[],integer)",
            "words_of(text)"
        ]
    );

    Ok(())
}

/// The scan worker's rights on single columns, where it has no more than
/// those (W3.5, D-189): it asks for a Document, a Folder, a person's role, a
/// Contact or a Project by id, and never reads its name.
#[laravel::test]
async fn the_worker_has_the_columns_its_jobs_use(_app: Application) -> laravel::Result<()> {
    let columns = strings(
        "SELECT c.table_name || ' ' || c.privilege_type || ': ' || string_agg(c.column_name, ',' ORDER BY c.column_name) AS v
         FROM information_schema.column_privileges c
         WHERE c.table_schema = 'public' AND c.grantee = 'recordant_worker'
           AND NOT EXISTS (SELECT 1 FROM information_schema.role_table_grants t
                           WHERE t.table_schema = 'public' AND t.grantee = c.grantee
                             AND t.table_name = c.table_name AND t.privilege_type = c.privilege_type)
         GROUP BY c.table_name, c.privilege_type
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        columns,
        [
            // It writes a request down once, and then only how it went
            // (W14.1, D-259).
            "ai_calls INSERT: asked_by,company_id,feature,id,month,version_id",
            "ai_calls UPDATE: input_tokens,nanos,output_tokens,state",
            "ai_months INSERT: company_id,month,nanos",
            "ai_months UPDATE: nanos,reached_at",
            // One that it filed itself waits to be read (W14.14).
            "ai_readings INSERT: asked_by,company_id,feature,version_id",
            "ai_readings UPDATE: asked_at,asked_by,found,state,whole,why",
            // The name of the company's folder in storage (W3.1, D-188), and
            // whether AI may be asked for it now.
            "companies SELECT: ai,id,leaving_at,status,storage_folder",
            // Which exports to remove, and nothing else of them (W9.6).
            "company_exports SELECT: company_id,state,storage_key",
            "contacts SELECT: company_id,deleted_at,id,merged_into",
            // Of `company_id` alone, which the policy keeps as it is: the
            // right to hold the row until the commit (D-176).
            "contacts UPDATE: company_id",
            // What a file was asked for with, once it is filed (W10.3).
            "document_requests SELECT: asked_by,company_id,document_type_id,id,state",
            "document_requests UPDATE: document_id,ended_at,ended_by,needed,state",
            // Whether a type needs approval, never whose (W10.1).
            "document_type_steps SELECT: company_id,type_id",
            "document_types UPDATE: company_id",
            "documents INSERT: company_id,created_by,id,title",
            // Who took part in it, to tell them of a new Version (W10.5).
            "documents SELECT: company_id,created_by,document_type_id,filed_by,folder_id,id,put_aside_at,status,trashed_at,versions_made",
            // With what the CSV file of an import says of it (W15.4).
            "documents UPDATE: amount,currency,document_date,document_type_id,event_date,expiry_date,filed_at,filed_by,folder_id,reference,sensitivity,status,title,type_details,updated_at,versions_made",
            // What AI found of a type's list, which the worker alone writes (W14.14).
            "fact_proposals INSERT: company_id,id,page,said,version_id",
            "folder_grants SELECT: company_id,folder_id,level,role_id,user_id",
            "folders SELECT: acl_folder_id,company_id,confidential,id,parent_id",
            "folders UPDATE: company_id",
            // A Document it files goes on the holds that reach it, and never
            // learns what one is called or why (W11.2).
            "held_documents INSERT: company_id,document_id,hold_id",
            "held_documents SELECT: company_id,document_id,hold_id",
            "held_files INSERT: company_id,storage_key",
            "hold_items SELECT: company_id,contact_id,document_id,folder_id,hold_id,project_id",
            "holds SELECT: company_id,id,released_at",
            "import_files UPDATE: typed,upload_id",
            "imports SELECT: company_id,ended_at,id,started_at",
            "imports UPDATE: ended_at",
            "link_types UPDATE: company_id",
            "mail_messages INSERT: company_id,files,from_email,id,proven,state,storage_key,user_id,why",
            "mail_messages UPDATE: state,why",
            "mail_senders SELECT: company_id,email,user_id",
            "memberships SELECT: company_id,deactivated_at,role_id,user_id",
            "notifications INSERT: actor_id,company_id,document_id,id,kind,request_id,user_id,version_id",
            // Who can open a Folder, to tell them of it: never their name or
            // address (W12.2).
            "outside_folders SELECT: company_id,folder_id,person_id",
            "outside_people SELECT: company_id,ended_at,id,user_id",
            // Text read again takes the place of the old; it reads none (W4.3).
            "page_texts SELECT: company_id,page,read_from,version_id",
            "page_texts UPDATE: body,read_from,sure",
            "pages_read UPDATE: pages",
            "previews UPDATE: cut,pages,problem,ready,updated_at",
            "projects SELECT: company_id,deleted_at,id,merged_into",
            "projects UPDATE: company_id",
            "roles SELECT: abilities,company_id,id",
            "scanner_reports UPDATE: answered_at,asked_at,signatures_made_at",
            "searchable_copies UPDATE: state,text_of",
            "server_reports UPDATE: clock_off,disk_used,reported_at",
            // For the Folder check: never why, or who said yes (W9.1).
            "support_accesses SELECT: company_id,downloads,ends_at,id,staff_id,state",
            "unlockings UPDATE: reason,sealed,state,told_at,virus",
            // Of a file that came by email, and no other: a policy (W10.4).
            "uploads INSERT: channel,company_id,created_at,filename,id,mime_type,s3_upload_id,sent_from,size_bytes,status,storage_key,user_id",
            "uploads UPDATE: accepted_by,cleared_at,document_id,held_for,reject_reason,released_at,sha256,size_bytes,status,updated_at,virus",
            "version_findings UPDATE: decided_at,decided_by,lines,lines_state,papers,reference,reference_page,reference_square,text_of",
            "version_states UPDATE: changed_at,state",
            "version_texts UPDATE: asked_at,pages,pages_done,reason,state,updated_at",
            "virus_checks UPDATE: checked_at,found_at,told_at,virus",
            // It writes down what software is to be told, and never where or
            // with which secret (W15.2, D-241).
            "webhook_events INSERT: company_id,connection_id,folder_id,id,kind,number,subject_id",
            "webhooks SELECT: company_id,connection_id,events,stopped_at",
        ]
    );

    let functions = strings(
        "SELECT p.oid::regprocedure::text AS v
         FROM pg_proc p
         JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname = 'public' AND has_function_privilege('recordant_worker', p.oid, 'EXECUTE')
           AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_proc'::regclass AND d.objid = p.oid AND d.deptype = 'e')
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        functions,
        [
            "activity_add(character varying,character varying,bigint,text,text,character varying,jsonb,integer,inet,text,timestamp with time zone)",
            "app_company_id()",
            "app_user_visible(bigint)",
            // How text is cut into words for search (W4.4, D-204).
            "bare_numbers(text)",
            "block_changes()",
            "chain_new_entries()",
            // Whose an address for scans is, which messages were read, and in
            // whose Inbox they go (W10.4).
            "company_of_mail_address(text)",
            "file_is_sound(character varying,character varying)",
            "folder_access(bigint)",
            "folder_access_paths(bigint)",
            "folder_role_paths()",
            "joined_numbers(text)",
            "mail_goes_to(text)",
            "mail_read_already(text)",
            // Pure checks of what a row holds, called as whoever writes it.
            "names_are_tidy(text[],integer)",
            "outside_now(bigint)",
            // The text of one request to AI, as it is written down (W14.1).
            "pages_for_ai(character varying)",
            "plain_words(text)",
            "support_now(bigint)",
            "text_is_tidy(text,integer)",
            "type_detail_fits(text,text[],jsonb)",
            "values_in(jsonb)",
            "virus_in_file(character varying,character varying)",
            "why_not_ai(character varying,bigint)",
            "words_of(text)"
        ]
    );

    Ok(())
}

/// One database function adds to each log (W2.4, D-147): `activity_add()`
/// to the Activity log and its payloads, called by the app's typed writer
/// and the console's functions, and `security_add()` to our Security log.
/// A change to what an entry holds is made in one place; a new function
/// that inserts into a log on its own fails here.
#[laravel::test]
async fn only_one_function_adds_to_each_log(_app: Application) -> laravel::Result<()> {
    let writers = strings(
        "SELECT p.oid::regprocedure::text AS v
         FROM pg_proc p
         JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname = 'public'
           AND p.prosrc ~* 'insert\\s+into\\s+(public\\.)?(activity_(log|payloads)|security_log)\\M'
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        writers,
        [
            "activity_add(character varying,character varying,bigint,text,text,character varying,jsonb,integer,inet,text,timestamp with time zone)",
            "security_add(character varying,text,bigint,bigint,character varying,character varying,text,inet,text)"
        ]
    );

    Ok(())
}

/// No Recordant role can bypass isolation or create roles or databases. Only
/// the web app's role and the scan worker's may ever be given LOGIN (by
/// provisioning, not here).
#[laravel::test]
async fn roles_have_no_special_powers(_app: Application) -> laravel::Result<()> {
    let roles = strings(
        "SELECT rolname || ':' || CASE WHEN rolsuper OR rolbypassrls OR rolcreaterole OR rolcreatedb
                                        OR (rolcanlogin AND rolname NOT IN ('recordant_app', 'recordant_worker'))
                                   THEN ' TOO POWERFUL' ELSE ' ok' END AS v
         FROM pg_roles
         WHERE rolname IN ('recordant_app', 'recordant_worker', 'recordant_purge', 'recordant_lookup', 'recordant_console', 'recordant_chain', 'recordant_copy', 'recordant_search')
         ORDER BY 1",
    )
    .await?;

    assert_eq!(
        roles,
        [
            "recordant_app: ok",
            "recordant_chain: ok",
            "recordant_console: ok",
            "recordant_copy: ok",
            "recordant_lookup: ok",
            "recordant_purge: ok",
            "recordant_search: ok",
            "recordant_worker: ok"
        ]
    );

    Ok(())
}

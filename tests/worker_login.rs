//! W3.5 (D-189): what the processing server's own login can reach. Whoever
//! takes over that server with a file made for it finds no password, second
//! step, session or link that signs people in, sees no queue but its own,
//! and is held to one company at a time. `tests/schema.rs` has every right
//! it holds, and `tests/uploads.rs`, `tests/attaching.rs`,
//! `tests/new_versions.rs` and `tests/permanent_delete.rs` run its jobs as
//! this role.

use app::tenancy;
use app::testing::look_alike;
use laravel::db;
use laravel::testing::prelude::*;

const NO_COMPANY: &str = "no company is set";

/// What the database answers the worker's login, in a transaction that is
/// always undone: the first column of the first row, or the refusal.
async fn as_worker(company: &str, sql: &str) -> String {
    let answer = db::transaction(async |tx| {
        tx.query(db::AssertSqlSafe(format!(
            "SELECT set_config('app.company_id', '{company}', true); SET LOCAL ROLE recordant_worker"
        )))
        .unprepared()
        .await?;
        let found: Option<String> = tx.query(db::AssertSqlSafe(sql.to_owned())).scalar().await?;
        // Undone, so nothing one question does is there for the next.
        Err::<(), _>(laravel::Error::msg(format!("answer: {}", found.unwrap_or_default())))
    })
    .await;
    format!("{:#}", answer.expect_err("undone"))
}

/// Every table with something that signs a person in, resets a password or
/// says how someone signed in, and one column of each.
const SECRETS: [(&str, &str); 12] = [
    ("users", "password"),
    ("users", "mfa_secret"),
    ("users", "email"),
    ("passkeys", "credential"),
    ("recovery_codes", "code_hash"),
    ("sign_in_accounts", "subject"),
    ("sessions", "payload"),
    ("cache", "value"),
    ("cache_locks", "owner"),
    ("invitations", "token_hash"),
    ("security_log", "event"),
    ("saved_filters", "name"),
];

#[laravel::test]
async fn the_worker_reads_nothing_that_signs_people_in(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company.to_string();
    for (table, column) in SECRETS {
        // As a superuser the column is there, so the refusal below is not
        // for a name that is wrong.
        let there: Option<bool> = db::query!(
            "SELECT EXISTS (SELECT 1 FROM information_schema.columns
                            WHERE table_schema = 'public' AND table_name = {table} AND column_name = {column})"
        )
        .scalar()
        .await?;
        assert_eq!(there, Some(true), "{table}.{column}");
        for company in ["", &a] {
            let answer = as_worker(company, &format!("SELECT {column}::text FROM {table}")).await;
            assert!(
                answer.contains(&format!("permission denied for table {table}")),
                "{table}.{column}: {answer}"
            );
        }
    }

    // Nor what is written on the things it files: it asks for them by id.
    for (table, column) in [
        ("documents", "title"),
        ("folders", "name"),
        ("contacts", "name"),
        ("contacts", "tin"),
        ("projects", "name"),
        ("roles", "name"),
        ("activity_log", "action"),
        ("activity_payloads", "payload"),
        ("activity_chain", "hash"),
        ("companies", "name"),
    ] {
        let answer = as_worker(&a, &format!("SELECT {column}::text FROM {table}")).await;
        assert!(
            answer.contains(&format!("permission denied for table {table}")),
            "{table}.{column}: {answer}"
        );
    }

    Ok(())
}

/// Emails wait in the queue's table with the links in them. The worker sees
/// its own queues and its own failed jobs, and can put nothing in another.
/// Its own are those its programs on a server work on.
#[laravel::test]
async fn the_worker_sees_its_own_queues_alone(_app: Application) -> laravel::Result<()> {
    let own = [
        include_str!("../infrastructure/server/worker/recordant-scan.service"),
        include_str!("../infrastructure/server/worker/recordant-read.service"),
        include_str!("../infrastructure/server/worker/recordant-pictures.service"),
        include_str!("../infrastructure/server/worker/recordant-ai.service"),
    ]
    .map(|service| {
        let (_, rest) = service.split_once("queue:work --queue=").expect("a queue");
        rest.lines().next().expect("its names")
    })
    .join(",");
    assert_eq!(
        own,
        "scan,scan-later,read,read-later,pictures,pictures-later,ai"
    );
    let every = own.split(',').chain(["mail", "default", "export"]);
    for queue in every.clone() {
        db::query!(
            "INSERT INTO jobs (queue, payload, available_at, created_at) VALUES ({queue}, {queue}, now(), now())"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO failed_jobs (job_id, connection, queue, payload, error, failed_at)
             VALUES ({queue}, 'database', {queue}, {queue}, 'x', now())"
        )
        .insert()
        .await?;
    }

    for table in ["jobs", "failed_jobs"] {
        assert_eq!(
            as_worker(
                "",
                &format!("SELECT string_agg(payload, ',' ORDER BY id) FROM {table}")
            )
            .await,
            format!("answer: {own}"),
            "{table}"
        );
        for change in [
            format!("UPDATE {table} SET payload = 'x'"),
            format!("DELETE FROM {table}"),
        ] {
            let changed = format!(
                "WITH c AS ({change} RETURNING queue) SELECT string_agg(queue, ',') FROM c"
            );
            let mut changed: Vec<String> = as_worker("", &changed)
                .await
                .trim_start_matches("answer: ")
                .split(',')
                .map(str::to_owned)
                .collect();
            changed.sort_unstable();
            assert_eq!(
                changed,
                [
                    "ai",
                    "pictures",
                    "pictures-later",
                    "read",
                    "read-later",
                    "scan",
                    "scan-later"
                ],
                "{change}"
            );
        }
        let moved = as_worker("", &format!("UPDATE {table} SET queue = 'mail'")).await;
        assert!(moved.contains("row-level security policy"), "{moved}");
    }
    // One file it has checked waits to be read (W4.1), and no other job of
    // its making.
    for queue in every {
        let sent = as_worker(
            "",
            &format!(
                "INSERT INTO jobs (queue, payload, available_at, created_at)
                 VALUES ('{queue}', 'x', now(), now()) RETURNING queue::text"
            ),
        )
        .await;
        if own.split(',').any(|one| one == queue) {
            assert_eq!(sent, format!("answer: {queue}"));
        } else {
            assert!(
                sent.contains("row-level security policy"),
                "{queue}: {sent}"
            );
        }
    }

    // The app works on every queue: it sends the mail.
    let all: Option<i64> = db::transaction(async |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_app")
            .statement()
            .await?;
        db::query!(
            tx,
            "SELECT (SELECT count(*) FROM jobs) + (SELECT count(*) FROM failed_jobs)"
        )
        .scalar()
        .await
    })
    .await?;
    assert_eq!(all, Some(20));

    Ok(())
}

/// The same guard as the app's: one company, or an error.
#[laravel::test]
async fn the_worker_is_held_to_one_company(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);

    let seen: Vec<String> = tenancy::within_for_worker(a, async |tx| {
        db::query!(tx, "SELECT DISTINCT company_id FROM uploads UNION SELECT company_id FROM documents UNION SELECT company_id FROM versions")
            .select()
            .await?
            .iter()
            .map(|row| row.try_get("company_id"))
            .collect()
    })
    .await?;
    assert_eq!(seen, [a.to_string()]);
    let role: Option<String> = tenancy::within_for_worker(a, async |tx| {
        db::query!(tx, "SELECT current_user::text").scalar().await
    })
    .await?;
    assert_eq!(role.as_deref(), Some("recordant_worker"));

    // Every table it can read anything of.
    let tables = db::query!(
        "SELECT DISTINCT table_name::text AS name FROM information_schema.column_privileges
         WHERE grantee = 'recordant_worker' AND privilege_type = 'SELECT' AND column_name = 'company_id'
         ORDER BY 1"
    )
    .select()
    .await?;
    assert_eq!(tables.len(), 48);
    for row in &tables {
        let table: String = row.try_get("name")?;
        let nowhere = as_worker("", &format!("SELECT company_id::text FROM {table}")).await;
        assert!(nowhere.contains(NO_COMPANY), "{table}: {nowhere}");
        let other = as_worker(
            &a.to_string(),
            &format!("SELECT count(*)::text FROM {table} WHERE company_id = '{b}'"),
        )
        .await;
        assert_eq!(other, "answer: 0", "{table}");
    }

    // The right that lets it hold a row (D-176) changes nothing in it.
    // Where a table has a rule of its own on this, that comes first.
    for table in [
        "folders",
        "document_types",
        "link_types",
        "contacts",
        "projects",
    ] {
        let there = as_worker(
            &a.to_string(),
            &format!("SELECT count(*)::text FROM {table}"),
        )
        .await;
        assert_ne!(there, "answer: 0", "{table} has rows to move");
        let moved = as_worker(
            &a.to_string(),
            &format!("UPDATE {table} SET company_id = '{b}'"),
        )
        .await;
        assert!(
            moved.contains("row-level security policy") || moved.contains("keeps its id"),
            "{table}: {moved}"
        );
        let renamed = as_worker(&a.to_string(), &format!("UPDATE {table} SET name = 'x'")).await;
        assert!(renamed.contains("permission denied"), "{table}: {renamed}");
    }

    Ok(())
}

//! W15.1 (D-240): making a connection and ending it, through the app's
//! routes. The key is shown once and kept as a hash; it takes the ability to
//! connect and the password; and its maker or an admin ends it for good. What
//! a key can then do is in tests/api.rs.

mod support;

use app::connections::{self, MOST};
use app::models::User;
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};

/// The session of someone in company A who just gave their password.
fn confirmed(office: &Office) -> Value {
    let mut session = in_a(office);
    session["reentry.confirmed_at"] = json!(laravel::now().timestamp().as_second());
    session
}

fn ledger() -> Value {
    json!({ "name": "  Ledger   app ", "scopes": ["write", "read"], "days": 180 })
}

async fn make(app: &Application, office: &Office, user: &User, form: Value) -> TestResponse {
    app.post("/connections")
        .acting_as(user)
        .with_session(confirmed(office))
        .json(form)
        .await
}

/// The page as `user` has it.
async fn page(app: &Application, office: &Office, user: &User, prop: &str) -> Value {
    let page = app
        .get("/connections")
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page.assert_inertia()
        .prop(prop)
        .cloned()
        .unwrap_or_default()
}

async fn end(app: &Application, office: &Office, user: &User, id: Ulid) -> TestResponse {
    app.delete(format!("/connections/{id}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

/// A role of the company's own for its accounting system, and Pia in it.
async fn pia_may_connect(office: &Office) -> laravel::Result<()> {
    let a = office.pair.a.company;
    let role = fixtures::role(a, "Bookkeeping", &["use", "connect"]).await?;
    let pia = office.pia.id;
    db::query!(
        "UPDATE memberships SET role_id = {role} WHERE company_id = {a} AND user_id = {pia}"
    )
    .update()
    .await?;
    Ok(())
}

#[laravel::test]
async fn a_key_is_shown_once_and_only_its_hash_is_kept(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let shown = app
        .post("/connections")
        .acting_as(maria)
        .with_session(confirmed(&office))
        .follow_redirects()
        .json(ledger())
        .await;
    shown.assert_ok();
    let key = shown.assert_inertia().prop("new_key").cloned();
    let key = key.as_ref().and_then(Value::as_str).expect("the key");
    assert!(key.starts_with("rcd_") && key.len() == 44, "{key}");
    app.get("/api/v1/me").token(key).await.assert_ok();

    // Looked at again, it is gone, and nothing keeps it.
    let again = page(&app, &office, maria, "new_key").await;
    assert_eq!(again, Value::Null);
    let kept: Option<String> = db::query!(
        "SELECT (SELECT json_agg(k)::text FROM connections k WHERE k.company_id = {a})
                || (SELECT json_agg(l)::text FROM activity_log l WHERE l.company_id = {a})
                || (SELECT json_agg(p)::text FROM activity_payloads p WHERE p.company_id = {a})
                || (SELECT coalesce(json_agg(s)::text, '') FROM security_log s)"
    )
    .scalar()
    .await?;
    let kept = kept.expect("rows");
    assert!(!kept.contains(key) && !kept.contains(&key[4..]), "{kept}");

    let list = page(&app, &office, maria, "connections").await;
    let one = &list[0];
    assert_eq!(one["name"], json!("Ledger app"));
    assert_eq!(one["scopes"], json!("read,write"));
    assert_eq!(one["key_end"], json!(key[key.len() - 4..]));
    assert_eq!(one["state"], json!("works"));
    let id: Ulid = one["id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .expect("its id");
    assert_eq!(
        logged(a, "connection.made").await?,
        [(
            id,
            maria.id,
            json!({ "name": "Ledger app", "scopes": ["read", "write"], "days": 180 })
        )]
    );
    let lasts: Option<i32> = db::query!(
        "SELECT extract(day FROM expires_at - created_at)::int FROM connections WHERE id = {id}"
    )
    .scalar()
    .await?;
    assert_eq!(lasts, Some(180));
    Ok(())
}

/// It takes the ability to connect, and the password.
#[laravel::test]
async fn who_may_make_one(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    for person in [&office.jose, &office.vera] {
        make(&app, &office, person, ledger())
            .await
            .assert_status(403);
        app.get("/connections")
            .acting_as(person)
            .with_session(in_a(&office))
            .await
            .assert_status(403);
    }
    assert_eq!(refused("ability:connect").await?.len(), 4);
    let unasked = app
        .post("/connections")
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .json(ledger())
        .await;
    unasked.assert_invalid(&["reentry"]);
    app.assert_database_count("connections", 0).await;

    // Someone who is no admin, in a role the company made for this.
    pia_may_connect(&office).await?;
    make(&app, &office, &office.pia, ledger())
        .await
        .assert_redirect_to("/connections");
    // A role without downloads has no connection that downloads.
    let form = json!({ "name": "Archive", "scopes": ["read", "download"], "days": 90 });
    let refused = make(&app, &office, &office.pia, form.clone()).await;
    refused.assert_invalid(&["scopes"]);
    make(&app, &office, &office.pair.both, form)
        .await
        .assert_redirect_to("/connections");
    // Not on the word of a check made before the role changed.
    let role = fixtures::role(a, "Clerk", &["use"]).await?;
    let pia = office.pia.id;
    db::query!(
        "UPDATE memberships SET role_id = {role} WHERE company_id = {a} AND user_id = {pia}"
    )
    .update()
    .await?;
    let reentered = app::testing::reentered();
    let typed = serde_json::from_value(ledger()).expect("a form");
    let late = connections::make(&reentered, a, pia, &typed).await;
    assert_eq!(late.expect_err("refused").status().as_u16(), 403);
    Ok(())
}

#[laravel::test]
async fn what_does_not_fit_is_refused(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    for (form, field) in [
        (json!({ "scopes": ["read"], "days": 90 }), "name"),
        (
            json!({ "name": "  ", "scopes": ["read"], "days": 90 }),
            "name",
        ),
        (
            json!({ "name": "a".repeat(61), "scopes": ["read"], "days": 90 }),
            "name",
        ),
        (json!({ "name": "A", "scopes": [], "days": 90 }), "scopes"),
        (json!({ "name": "A", "scopes": ["read"] }), "days"),
        (
            json!({ "name": "A", "scopes": ["read"], "days": 366 }),
            "days",
        ),
        (
            json!({ "name": "A", "scopes": ["read"], "days": -90 }),
            "days",
        ),
    ] {
        let refused = make(&app, &office, maria, form.clone()).await;
        assert_eq!(refused.status(), 422, "{form}");
        refused.assert_invalid(&[field]);
    }
    let unknown = json!({ "name": "A", "scopes": ["admin"], "days": 90 });
    make(&app, &office, maria, unknown).await.assert_status(422);
    app.assert_database_count("connections", 0).await;

    // The company has as many as there may be; one that ended or expired is
    // none of them, nor is another company's.
    let id = maria.id;
    let fill = async |company: Ulid, how_many: i64| {
        db::query!(
            "INSERT INTO connections (company_id, id, user_id, name, scopes, key_hash, key_end, expires_at)
             SELECT {company}, new_ulid(), {id}, 'App ' || n, ARRAY['read'], encode(sha256(({company} || n)::bytea), 'hex'), 'abcd',
                    now() + interval '1 day'
             FROM generate_series(1, {how_many}) n"
        )
        .insert()
        .await
    };
    // Whoever makes one takes the company's turn first, so that two at once
    // cannot be one too many. (A test is one transaction: nobody waits here.)
    let turn_taken = async |company: Ulid| {
        db::query!(
            "SELECT EXISTS (
                 SELECT FROM pg_locks
                 WHERE locktype = 'advisory' AND pid = pg_backend_pid() AND objsubid = 1
                   AND (classid::bigint << 32) + objid::bigint
                       = hashtextextended('recordant.connections:' || {company}::text, 0))"
        )
        .scalar::<bool>()
        .await
    };
    fill(a, MOST).await?;
    fill(office.pair.b.company, 1).await?;
    assert_eq!(turn_taken(a).await?, Some(false));
    make(&app, &office, maria, ledger())
        .await
        .assert_invalid(&["name"]);
    db::query!("UPDATE connections SET ended_at = now(), ended_by = {id} WHERE company_id = {a} AND name = 'App 1'")
        .update()
        .await?;
    make(&app, &office, maria, ledger())
        .await
        .assert_redirect_to("/connections");
    assert_eq!(turn_taken(a).await?, Some(true));
    make(&app, &office, maria, ledger())
        .await
        .assert_invalid(&["name"]);
    db::query!(
        "UPDATE connections SET created_at = now() - interval '2 days', expires_at = now() - interval '1 day'
         WHERE company_id = {a} AND name = 'App 2'"
    )
    .update()
    .await?;
    make(&app, &office, maria, ledger())
        .await
        .assert_redirect_to("/connections");
    Ok(())
}

/// Each sees and ends their own; an admin every one. An ended one stays so.
#[laravel::test]
async fn who_sees_and_ends_one(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    pia_may_connect(&office).await?;
    let a = office.pair.a.company;
    let (maria, pia) = (&office.pair.both, &office.pia);
    let hers = fixtures::connection(a, pia.id, "read").await?;
    let admins = fixtures::connection(a, maria.id, "read").await?;
    let ids = async |person: &User| {
        let list = page(&app, &office, person, "connections").await;
        let list = list.as_array().expect("a list").clone();
        list.iter()
            .map(|one| {
                (
                    one["id"].as_str().expect("an id").to_owned(),
                    one["state"].clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(pia).await, [(hers.to_string(), json!("works"))]);
    assert_eq!(ids(maria).await.len(), 2);
    assert_eq!(page(&app, &office, pia, "everyones").await, json!(false));
    assert_eq!(page(&app, &office, maria, "everyones").await, json!(true));

    end(&app, &office, pia, admins).await.assert_status(404);
    end(&app, &office, &office.jose, admins)
        .await
        .assert_status(403);
    let key = fixtures::key_of(a, pia.id);
    app.get("/api/v1/me").token(&key).await.assert_ok();
    end(&app, &office, maria, hers)
        .await
        .assert_redirect_to("/connections");
    app.get("/api/v1/me").token(&key).await.assert_status(401);
    // A second time changes nothing.
    end(&app, &office, maria, hers)
        .await
        .assert_redirect_to("/connections");
    assert_eq!(
        logged(a, "connection.ended").await?,
        [(hers, maria.id, json!({ "name": "Ledger app" }))]
    );
    assert_eq!(ids(pia).await, [(hers.to_string(), json!("ended"))]);
    let list = page(&app, &office, pia, "connections").await;
    assert_eq!(list[0]["ended_by"], json!(maria.name));

    // While its maker may not connect software it says so, and expired too.
    let own = fixtures::connection(a, office.jose.id, "read").await?;
    let at = ids(maria).await;
    assert!(at.contains(&(own.to_string(), json!("idle"))), "{at:?}");
    db::query!(
        "UPDATE connections SET created_at = now() - interval '2 days', expires_at = now() - interval '1 day' WHERE id = {own}"
    )
    .update()
    .await?;
    let at = ids(maria).await;
    assert!(at.contains(&(own.to_string(), json!("expired"))), "{at:?}");
    Ok(())
}

/// Someone who is deactivated loses theirs for good, and nobody else's.
#[laravel::test]
async fn a_deactivated_person_has_none_left(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (maria, pia) = (&office.pair.both, &office.pia);
    let hers = fixtures::connection(a, pia.id, "read").await?;
    fixtures::connection(a, office.jose.id, "read").await?;
    for deactivated in [true, false] {
        app.post(format!("/people/{}/deactivated", pia.id))
            .acting_as(maria)
            .with_session(confirmed(&office))
            .json(json!({ "deactivated": deactivated }))
            .await
            .assert_redirect();
    }
    assert_eq!(
        logged(a, "connection.ended").await?,
        [(hers, maria.id, json!({ "name": "Ledger app" }))]
    );
    let left: Option<i64> =
        db::query!("SELECT count(*) FROM connections WHERE company_id = {a} AND ended_at IS NULL")
            .scalar()
            .await?;
    assert_eq!(left, Some(1));
    let key = fixtures::key_of(a, pia.id);
    app.get("/api/v1/me").token(&key).await.assert_status(401);
    Ok(())
}

/// The database itself: a connection is of one company, keeps what it was
/// given, and comes back to nobody once it ended.
#[laravel::test]
async fn the_database_holds_the_rules_too(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let maria = office.pair.both.id;
    let mine = fixtures::connection(a, maria, "read").await?;
    let other = fixtures::connection(b, maria, "read").await?;
    let new = str::ulid();
    let insert = |company: Ulid, scopes: &str, days: i32| {
        format!(
            "INSERT INTO connections (company_id, id, user_id, name, scopes, key_hash, key_end, created_at, expires_at)
             VALUES ('{company}', '{new}', {maria}, 'App', ARRAY[{scopes}]::text[], repeat('a', 64), 'abcd', now(), now() + interval '{days} days')"
        )
    };
    let seen = tenancy::within(a, async |tx| {
        db::query!(tx, "SELECT id FROM connections")
            .select_as::<(Ulid,)>()
            .await
    })
    .await?;
    assert_eq!(seen, [(mine,)]);
    let refused = async |sql: String, why: &str| {
        let done = tenancy::within(a, async |tx| {
            tx.query(db::AssertSqlSafe(sql.clone()))
                .unprepared()
                .await?;
            Ok(())
        })
        .await;
        let error = format!("{:#}", done.expect_err(&sql));
        assert!(error.contains(why), "{sql}: {error}");
    };
    for (sql, why) in [
        (insert(b, "'read'", 90), "row-level security"),
        (insert(a, "'admin'", 90), "connections_scopes_are_known"),
        (insert(a, "", 90), "connections_scopes_are_known"),
        (insert(a, "'read'", 367), "connections_last_a_year_at_most"),
        ("DELETE FROM connections".to_owned(), "permission denied"),
        (
            "UPDATE connections SET scopes = ARRAY['write']".to_owned(),
            "permission denied",
        ),
        (
            "UPDATE connections SET expires_at = now()".to_owned(),
            "permission denied",
        ),
        (
            "UPDATE connections SET key_hash = repeat('b', 64)".to_owned(),
            "permission denied",
        ),
        (
            "UPDATE connections SET ended_at = now()".to_owned(),
            "connections_say_who_ended_them",
        ),
    ] {
        refused(sql, why).await;
    }
    tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "UPDATE connections SET ended_at = now(), ended_by = {maria}"
        )
        .update()
        .await
    })
    .await?;
    refused(
        "UPDATE connections SET ended_at = NULL, ended_by = NULL".to_owned(),
        "stays ended",
    )
    .await;
    let still: Option<bool> =
        db::query!("SELECT ended_at IS NULL FROM connections WHERE id = {other}")
            .scalar()
            .await?;
    assert_eq!(still, Some(true), "another company's");
    db::query!("UPDATE companies SET leaving_at = now() WHERE id = {a}")
        .update()
        .await?;
    refused(insert(a, "'read'", 90), "read-only").await;
    Ok(())
}

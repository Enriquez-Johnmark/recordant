//! Requests that overlap do not undo each other's session (D-251). A page
//! asks for a preview or its pictures while its person works on, and each
//! request saves the session when it ends.

use app::session_store::{READ, Sessions};
use app::testing::fixtures::{self, PASSWORD};
use laravel::db;
use laravel::session::{Identity, SessionStore, Write};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Map, Value, json};
use std::time::Duration;

const HOUR: Duration = Duration::from_secs(3600);

/// Production keeps sessions in the database.
fn app_with_database_sessions() -> Application {
    app::testing::configure()
        .with_envs([("SESSION_DRIVER", "database")])
        .create()
}

/// The one session there is: its id and what it holds.
async fn kept() -> laravel::Result<(String, Map<String, Value>)> {
    let (id, payload) =
        db::query!("SELECT id, payload FROM sessions ORDER BY last_activity DESC LIMIT 1")
            .select_one_as::<(String, String)>()
            .await?
            .expect("a session");
    Ok((id, serde_json::from_str(&payload)?))
}

/// The end of a request that found `read` and leaves `mine`.
async fn ends(
    id: &str,
    read: &Map<String, Value>,
    mut mine: Map<String, Value>,
) -> laravel::Result<()> {
    mine.insert(READ.to_owned(), Value::Object(read.clone()));
    let payload = serde_json::to_string(&mine)?;
    Sessions
        .write(id, payload, HOUR, &Identity::default(), Write::Existing)
        .await
}

async fn saved(app: &Application, device: &TestResponse) -> TestResponse {
    app.post("/account/password")
        .with_cookies_from(device)
        .from("/account")
        .form([
            ("current_password", PASSWORD),
            ("password", "quiet lanterns over pasig"),
            ("password_confirmation", "quiet lanterns over pasig"),
        ])
        .await
}

#[laravel::test(app = app_with_database_sessions)]
async fn a_request_that_ends_later_undoes_nothing(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@acme.test").await?;
    let device = fixtures::sign_in(&app, &ana, PASSWORD).await?;
    let (id, read) = kept().await?;
    assert!(!read.contains_key(READ), "what was read is not kept");

    // One that began before ends after the password was typed again.
    app.travel(61.seconds());
    app.post("/confirm-password")
        .with_cookies_from(&device)
        .from("/account")
        .form([("current_password", PASSWORD)])
        .await
        .assert_redirect_to("/account");
    let (_, typed) = kept().await?;
    assert_ne!(typed["reentry"], read["reentry"]);
    let mut mine = read.clone();
    mine.insert("beside".to_owned(), json!(1));
    ends(&id, &read, mine).await?;
    let (_, both) = kept().await?;
    assert_eq!(both["reentry"], typed["reentry"]);
    assert_eq!(both["beside"], json!(1));
    assert_eq!(both.len(), typed.len() + 1);
    app.travel_back();

    // Alone, it writes what it leaves, and what it took out is gone.
    ends(&id, &both, read.clone()).await?;
    assert_eq!(kept().await?.1, read);
    // One that says nothing of what it found emptied it.
    let empty = Identity::default();
    Sessions
        .write(
            &id,
            r#"{"_token":"t"}"#.to_owned(),
            HOUR,
            &empty,
            Write::Existing,
        )
        .await?;
    assert_eq!(Value::Object(kept().await?.1), json!({ "_token": "t" }));
    Ok(())
}

#[laravel::test(app = app_with_database_sessions)]
async fn a_session_that_ended_is_not_begun_again(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@acme.test").await?;
    fixtures::sign_in(&app, &ana, PASSWORD).await?;
    let (id, read) = kept().await?;
    assert!(Sessions.read(&id, HOUR).await?.is_some());
    db::query!("UPDATE sessions SET last_activity = now() - interval '61 minutes'")
        .update()
        .await?;
    assert_eq!(Sessions.read(&id, HOUR).await?, None);
    Sessions.collect_garbage(2 * HOUR).await?;
    assert_eq!(kept().await?.0, id);
    Sessions.collect_garbage(HOUR).await?;
    ends(&id, &read, read.clone()).await?;
    let left: Option<i64> = db::query!("SELECT count(*) FROM sessions").scalar().await?;
    assert_eq!(left, Some(0));
    Ok(())
}

/// Signing out ends the one session, and signing out other devices the rest
/// of that person's and nobody else's.
#[laravel::test(app = app_with_database_sessions)]
async fn it_ends_the_sessions_it_is_told_to(app: Application) -> laravel::Result<()> {
    let mut all = Vec::new();
    for (name, devices) in [("ana", 3), ("ben", 1)] {
        let user = fixtures::user(name, &format!("{name}@acme.test")).await?;
        for _ in 0..devices {
            fixtures::sign_in(&app, &user, PASSWORD).await?;
            all.push((user.id, kept().await?.0));
        }
    }
    let left = async || -> laravel::Result<Vec<String>> {
        db::query!("SELECT id FROM sessions WHERE user_id IS NOT NULL")
            .select()
            .await?
            .iter()
            .map(|row| row.try_get("id"))
            .collect()
    };
    assert_eq!(left().await?.len(), 4);
    Sessions.destroy(&all[0].1).await?;
    let there = left().await?;
    assert!(there.len() == 3 && !there.contains(&all[0].1));
    Sessions.destroy_others(&json!(all[1].0), &all[1].1).await?;
    let there = left().await?;
    assert_eq!(there.len(), 2);
    assert!(there.contains(&all[1].1) && there.contains(&all[3].1));
    Ok(())
}

#[laravel::test(app = app_with_database_sessions)]
async fn a_message_waits_for_the_page_it_is_for(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@acme.test").await?;
    let device = fixtures::sign_in(&app, &ana, PASSWORD).await?;
    let version = app
        .get("/account")
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .page()
        .version
        .clone();
    let after = saved(&app, &device).await;
    after.assert_redirect();

    // A picture, a part of an upload and a page that asks what is new.
    for (name, value) in [("sec-fetch-dest", "image"), ("sec-fetch-dest", "empty")] {
        app.get("/account")
            .with_cookies_from(&after)
            .header(name, value)
            .await
            .assert_ok()
            .assert_inertia()
            .missing_flash("status");
    }
    app.get("/account")
        .with_cookies_from(&after)
        .header("x-inertia", "true")
        .header("x-inertia-version", version.clone())
        .header("x-asking", "1")
        .header("sec-fetch-dest", "empty")
        .await
        .assert_inertia()
        .missing_flash("status");

    app.get("/account")
        .with_cookies_from(&after)
        .header("x-inertia", "true")
        .header("x-inertia-version", version.clone())
        .header("sec-fetch-dest", "empty")
        .await
        .assert_inertia()
        .has_flash("status");
    app.get("/account")
        .with_cookies_from(&after)
        .header("sec-fetch-dest", "document")
        .await
        .assert_inertia()
        .missing_flash("status");
    Ok(())
}

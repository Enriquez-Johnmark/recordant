//! Helpers for the switch step's tests (W1.5): a person signed in with an
//! authenticator app whose secret the test knows, and the step's requests.

use app::mfa;
use app::models::User;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

/// Sign `user` in, then give them an authenticator app whose secret the test
/// knows, with no code used yet. Returns the session and the secret.
pub async fn signed_in(app: &Application, user: &User) -> laravel::Result<(TestResponse, String)> {
    let device = fixtures::sign_in(app, user, fixtures::PASSWORD).await?;
    let secret = mfa::new_secret();
    let encrypted = mfa::encrypt(&secret)?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_last_step = NULL WHERE id = {user.id}"
    )
    .update()
    .await?;
    Ok((device, secret))
}

/// The right code now.
pub fn right(secret: &str) -> String {
    mfa::code_at(secret, mfa::now()).expect("a code")
}

/// A well-formed code from ten minutes ahead: never valid now.
pub fn wrong(secret: &str) -> String {
    mfa::code_at(secret, mfa::now() + 600).expect("a code")
}

pub fn switch(company: Ulid) -> String {
    format!("/companies/{company}/switch")
}

pub async fn with_code(
    app: &Application,
    device: &TestResponse,
    company: Ulid,
    code: &str,
) -> TestResponse {
    app.post(switch(company))
        .with_cookies_from(device)
        .from(&switch(company))
        .form([("code", code)])
        .await
}

/// The company the Inbox is drawn for.
pub async fn working_in(app: &Application, device: &TestResponse, name: &str) {
    app.get("/inbox")
        .with_cookies_from(device)
        .await
        .assert_inertia()
        .component("Inbox")
        .equals("company", name);
}

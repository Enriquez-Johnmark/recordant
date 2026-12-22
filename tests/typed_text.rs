//! A NUL character in what someone sends (Q4, D-167). PostgreSQL's text
//! holds none, so one that gets as far as a query is a server error. It is
//! taken out before any form or address is read, so no form has to think of
//! it; a password is left as it was typed.

mod support;

use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::storage::{app_with_storage, storage_running};

#[laravel::test]
async fn forms_and_addresses_read_no_nul(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let mut failed = Vec::new();

    // Before anyone has signed in.
    let forms = [
        (
            "/login",
            json!({ "email": "ma\0ria@bookkeeping.test", "password": "pa\0ss" }),
        ),
        (
            "/forgot-password",
            json!({ "email": "ma\0ria@bookkeeping.test" }),
        ),
        (
            "/reset-password",
            json!({
                "token": "a\0b", "email": "ma\0ria@bookkeeping.test",
                "password": "violet kettle\0 harbour 9", "password_confirmation": "violet kettle\0 harbour 9",
            }),
        ),
    ];
    for (address, form) in forms {
        let answer = app.post(address).json(form).await;
        failed.extend(
            answer
                .status()
                .is_server_error()
                .then(|| address.to_owned()),
        );
    }
    for address in [
        "/invitations/a%00b",
        "/reset-password/a%00b?email=a%00b",
        "/login?email=a%00b",
    ] {
        let answer = app.get(address).await;
        failed.extend(
            answer
                .status()
                .is_server_error()
                .then(|| address.to_owned()),
        );
    }

    // Every form of a company that takes text.
    let (a, folder) = (&pair.a, pair.a.folders[0]);
    let filed = a.documents.last().expect("a filed Document");
    let [.., official, draft] = a.versions[..] else {
        panic!("two Versions of it");
    };
    let role: Option<String> =
        db::query!("SELECT id FROM roles WHERE company_id = {a.company} AND name = 'Staff'")
            .scalar()
            .await?;
    let details = format!("/documents/{}/details", filed);
    let forms = [
        ("/folders".to_owned(), json!({ "name": "Tax\0es" })),
        (
            format!("/folders/{folder}/folders"),
            json!({ "name": "Tax\0es" }),
        ),
        (
            format!("/folders/{folder}/rename"),
            json!({ "name": "Gene\0ral files" }),
        ),
        (
            "/document-types".to_owned(),
            json!({ "name": "Way\0 slip", "aliases": ["sl\0ip"], "default_file_as": "official" }),
        ),
        (
            format!("/document-types/{}/fields", a.document_types[0]),
            json!({ "label": "Pl\0ate", "kind": "choice", "options": ["on\0e", "tw\0o"], "required": false }),
        ),
        (
            "/saved-filters?reference=a%00b".to_owned(),
            json!({ "name": "Mi\0ne" }),
        ),
        (
            "/contacts".to_owned(),
            json!({ "name": "Re\0yes", "kind": "person", "people": [{ "name": "An\0a" }] }),
        ),
        (
            "/projects".to_owned(),
            json!({ "name": "Tow\0er", "status": "active" }),
        ),
        (
            "/projects/word".to_owned(),
            json!({ "one": "Ma\0tter", "many": "Mat\0ters" }),
        ),
        (
            "/roles".to_owned(),
            json!({ "name": "Cle\0rk", "abilities": ["use"] }),
        ),
        (
            "/people/invitations".to_owned(),
            json!({ "name": "An\0a", "email": "an\0a@delacruz.test", "role": role }),
        ),
        (
            details,
            json!({ "revision": 1, "document_type": a.document_types[0], "title": "Le\0ase", "reference": "a\0b" }),
        ),
        (
            format!("/versions/{draft}/labels"),
            json!({ "revision_label": "Rev\0 A" }),
        ),
        (
            format!("/versions/{official}/withdraw"),
            json!({ "reason": "other", "note": "a\0b" }),
        ),
    ];
    // The password was just typed again, for the forms that ask for it.
    let session = json!({
        "company_id": a.company.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    });
    for (address, form) in forms {
        let answer = app
            .post(address.clone())
            .acting_as(&pair.both)
            .with_session(session.clone())
            .json(form)
            .await;
        // Saved, so what it sent did reach the database.
        failed.extend((answer.status() != 302).then(|| format!("{address}: {}", answer.text())));
    }
    assert!(failed.is_empty(), "refused: {failed:#?}");
    Ok(())
}

#[laravel::test]
async fn a_password_is_left_as_it_was_typed(app: Application) -> laravel::Result<()> {
    fixtures::user("Alice", "alice@acme.test").await?;
    let (start, end) = fixtures::PASSWORD.split_at(7);
    app.post("/login")
        .from("/login")
        .json(json!({ "email": "alice@acme.test", "password": format!("{start}\0{end}") }))
        .await
        .assert_invalid(&["email"])
        .assert_guest();
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn a_file_name_is_kept_without_its_nul(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let started = app
        .post("/uploads")
        .acting_as(&pair.both)
        .with_session(json!({ "company_id": pair.a.company.to_string() }))
        .json(json!({ "filename": "le\0ase.pdf", "mime_type": "application/\0pdf", "size": 1000 }))
        .await;
    started.assert_ok();
    let started: Value = started.json();
    let id = started["id"].as_str().expect("id");
    let kept: Option<String> =
        db::query!("SELECT filename || ' ' || mime_type FROM uploads WHERE id = {id}")
            .scalar()
            .await?;
    assert_eq!(kept.as_deref(), Some("lease.pdf application/pdf"));
    Ok(())
}

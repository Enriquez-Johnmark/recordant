//! D-122 criterion 3 (server side): the Inbox lists captured files and the
//! filing panel files them, moving on to the next ready item (D-112).

use app::models::User;
use app::testing::fixtures;
use laravel::db;
use laravel::model::create;
use laravel::str::Ulid;
use laravel::testing::prelude::*;

/// A user in a company, with `n` scanned, ready files in their Inbox.
async fn inbox_with(
    email: &str,
    slug: &str,
    n: usize,
) -> laravel::Result<(User, Vec<(String, Ulid)>)> {
    let user = create!(User {
        name: "Alice",
        email: email,
        password: "correct horse battery"
    })
    .await?;
    let company = fixtures::company(slug, slug).await?;
    fixtures::member(company, user.id, "Staff").await?;

    let mut items = Vec::new();
    for i in 0..n {
        let name = format!("scan_{i}.pdf");
        let document = fixtures::document(company, &name, user.id).await?;
        let upload = laravel::str::ulid();
        db::query!(
            "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id, created_at)
             VALUES ({company}, {upload}, {user.id}, {name}, 'application/pdf', 10, 'k', 'u', 'clean', {document}, now() + make_interval(secs => {i}::int))"
        )
        .insert()
        .await?;
        items.push((upload.to_string(), document));
    }
    Ok((user, items))
}

fn filing(folder: &str) -> Vec<(&'static str, String)> {
    vec![
        ("doc_type", "Invoice (purchase)".into()),
        ("file_as", "official".into()),
        ("title", "Meralco March 2026".into()),
        ("reference", "MER-2026-03".into()),
        ("document_date", "2026-03-15".into()),
        ("folder", folder.into()),
        ("paper_location", "".into()),
    ]
}

#[laravel::test]
async fn the_inbox_lists_ready_items_oldest_first(app: Application) -> laravel::Result<()> {
    let (alice, items) = inbox_with("alice@acme.test", "acme", 2).await?;
    // Another company with more ready items: none of them may reach Alice's page.
    inbox_with("bob@bravo.test", "bravo", 3).await?;

    app.get("/inbox")
        .acting_as(&alice)
        .await
        .assert_inertia()
        .component("Inbox")
        .equals("company", "acme")
        .equals("waiting", 2)
        .equals("items.0.filename", "scan_0.pdf")
        .equals("selected", items[0].0.as_str())
        .missing("items.2")
        .equals("auth.user.email", "alice@acme.test")
        .missing("auth.user.password")
        .missing("auth.user.mfa_secret");

    Ok(())
}

#[laravel::test]
async fn filing_moves_on_to_the_next_item(app: Application) -> laravel::Result<()> {
    let (alice, items) = inbox_with("alice@acme.test", "acme", 2).await?;
    let (_, first_doc) = &items[0];
    let (next_upload, _) = &items[1];

    app.post(format!("/inbox/{first_doc}/file"))
        .acting_as(&alice)
        .form(filing("Finance › Payables"))
        .await
        .assert_redirect_to(format!("/inbox?item={next_upload}"));

    app.assert_database_has(
        "documents",
        json!({ "id": first_doc, "status": "filed", "doc_type": "Invoice (purchase)", "filed_to": "Finance › Payables" }),
    )
    .await;
    app.assert_database_has(
        "audit_log",
        json!({ "action": "document.filed", "subject_id": first_doc }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn a_folder_and_a_known_type_are_required(app: Application) -> laravel::Result<()> {
    let (alice, items) = inbox_with("alice@acme.test", "acme", 1).await?;
    let doc = items[0].1;

    app.post(format!("/inbox/{doc}/file"))
        .acting_as(&alice)
        .from("/inbox")
        .form(filing(""))
        .await
        .assert_invalid(&["folder"]);

    let mut unknown = filing("Finance");
    unknown[0].1 = "Spaceship".into();
    app.post(format!("/inbox/{doc}/file"))
        .acting_as(&alice)
        .from("/inbox")
        .form(unknown)
        .await
        .assert_invalid(&["doc_type"]);

    app.assert_database_has("documents", json!({ "id": doc, "status": "inbox" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn nobody_else_can_file_my_items(app: Application) -> laravel::Result<()> {
    let (_alice, items) = inbox_with("alice@acme.test", "acme", 1).await?;
    let (mallory, _) = inbox_with("mallory@bravo.test", "bravo", 0).await?;
    let doc = items[0].1;

    app.post(format!("/inbox/{doc}/file"))
        .acting_as(&mallory)
        .form(filing("Stolen"))
        .await
        .assert_not_found();
    app.assert_database_has("documents", json!({ "id": doc, "status": "inbox" }))
        .await;

    Ok(())
}

/// W1.2: another company's document id gets exactly the answer a missing id
/// gets, so Acme cannot even learn that Bravo's document exists. Malformed
/// and old-style numeric ids are answered the same way.
#[laravel::test]
async fn another_companys_document_is_not_found_like_a_missing_one(
    app: Application,
) -> laravel::Result<()> {
    let (alice, _) = inbox_with("alice@acme.test", "acme", 1).await?;
    let (_, bravo) = inbox_with("bob@bravo.test", "bravo", 1).await?;
    let bravo_doc = bravo[0].1;

    let mut answers = Vec::new();
    for id in [
        bravo_doc.to_string(),
        laravel::str::ulid().to_string(),
        bravo_doc.to_string().to_lowercase(),
        "not-a-ulid".to_owned(),
        "1".to_owned(),
    ] {
        let response = app
            .post(format!("/inbox/{id}/file"))
            .acting_as(&alice)
            .form(filing("Finance"))
            .await;
        response.assert_not_found();
        // The page echoes the URL it was asked for; everything else must match.
        let body = response
            .text()
            .replace(&format!("\\/inbox\\/{id}\\/file"), "\\/inbox\\/{id}\\/file");
        answers.push((id, body));
    }

    let first = answers[0].1.clone();
    for (id, body) in &answers {
        assert_eq!(
            body, &first,
            "the answer for {id} differs from the answer for Bravo's document"
        );
    }
    app.assert_database_has(
        "documents",
        json!({ "id": bravo_doc.to_string(), "status": "inbox", "filed_to": null }),
    )
    .await;

    Ok(())
}

/// A ready item captured by `user` in `company`: (upload id, document id).
async fn captured(company: Ulid, user: &User, name: &str) -> laravel::Result<(String, Ulid)> {
    let document = fixtures::document(company, name, user.id).await?;
    let upload = laravel::str::ulid();
    db::query!(
        "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id)
         VALUES ({company}, {upload}, {user.id}, {name}, 'application/pdf', 10, 'k', 'u', 'clean', {document})"
    )
    .insert()
    .await?;
    Ok((upload.to_string(), document))
}

/// A member of `company` with the role named `role`.
async fn colleague(company: Ulid, name: &str, email: &str, role: &str) -> laravel::Result<User> {
    let user = create!(User {
        name: name,
        email: email,
        password: "correct horse battery"
    })
    .await?;
    fixtures::member(company, user.id, role).await?;
    Ok(user)
}

/// D-092, W1.8: in the same company, an Inbox item is seen and filed only by
/// the person who captured it and by Inbox reviewers. To a colleague without
/// the ability it does not exist.
#[laravel::test]
async fn only_the_capturer_and_inbox_reviewers_see_an_item(
    app: Application,
) -> laravel::Result<()> {
    let company = fixtures::company("Dela Cruz Trading", "dela-cruz").await?;
    let ana = colleague(company, "Ana", "ana@delacruz.test", "Staff").await?;
    let ben = colleague(company, "Ben", "ben@delacruz.test", "Staff").await?;
    let rosa = colleague(company, "Rosa", "rosa@delacruz.test", "Admin").await?;
    let (ana_upload, _) = captured(company, &ana, "ana_receipt.pdf").await?;
    let (ben_upload, ben_doc) = captured(company, &ben, "ben_contract.pdf").await?;

    // Ana (Staff) sees her own item and nothing of Ben's.
    let page = app.get("/inbox").acting_as(&ana).await;
    page.assert_see(&ana_upload);
    page.assert_dont_see(&ben_upload);
    page.assert_dont_see("ben_contract.pdf");

    // Ben's item, named by id: not found, and not filed.
    app.post(format!("/inbox/{ben_doc}/file"))
        .acting_as(&ana)
        .form(filing("Legal"))
        .await
        .assert_not_found();
    app.assert_database_has("documents", json!({ "id": ben_doc, "status": "inbox" }))
        .await;

    // Rosa (Admin, an Inbox reviewer) sees both and files Ben's.
    let page = app.get("/inbox").acting_as(&rosa).await;
    page.assert_see(&ana_upload);
    page.assert_see(&ben_upload);
    app.post(format!("/inbox/{ben_doc}/file"))
        .acting_as(&rosa)
        .form(filing("Legal"))
        .await
        .assert_redirect();
    app.assert_database_has(
        "documents",
        json!({ "id": ben_doc, "status": "filed", "filed_by": rosa.id }),
    )
    .await;
    app.assert_database_has(
        "audit_log",
        json!({ "action": "document.filed", "subject_id": ben_doc, "actor_id": rosa.id }),
    )
    .await;

    Ok(())
}

//! D-122 criterion 3 (server side): the Inbox lists captured files and the
//! filing panel files them, moving on to the next ready item (D-112).

use app::models::User;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

/// A user in a company, with `n` scanned, ready files in their Inbox.
async fn inbox_with(
    email: &str,
    slug: &str,
    n: usize,
) -> laravel::Result<(User, Vec<(String, i64)>)> {
    let user = create!(User {
        name: "Alice",
        email: email,
        password: "correct horse battery"
    })
    .await?;
    let company =
        db::query!("INSERT INTO companies (name, slug) VALUES ({slug}, {slug}) RETURNING id")
            .insert_returning_id()
            .await?
            .expect("company");
    db::query!("INSERT INTO memberships (company_id, user_id, role) VALUES ({company}, {user.id}, 'member')")
        .insert()
        .await?;

    let mut items = Vec::new();
    for i in 0..n {
        let name = format!("scan_{i}.pdf");
        let document = db::query!("INSERT INTO documents (company_id, title, created_by) VALUES ({company}, {name}, {user.id}) RETURNING id")
            .insert_returning_id()
            .await?
            .expect("document");
        let upload: String = db::query!(
            "INSERT INTO uploads (company_id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id, created_at)
             VALUES ({company}, {user.id}, {name}, 'application/pdf', 10, 'k', 'u', 'clean', {document}, now() + make_interval(secs => {i}::int))
             RETURNING id::text"
        )
        .scalar()
        .await?
        .expect("upload");
        items.push((upload, document));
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

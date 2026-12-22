//! D-122 criterion 3 (server side): the Inbox lists captured files and the
//! filing panel files them, moving on to the next ready item (D-112).

use app::models::User;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use serde_json::Value;

/// A user in a company, with `n` scanned, ready files in their Inbox.
async fn inbox_with(
    email: &str,
    slug: &str,
    n: usize,
) -> laravel::Result<(User, Vec<(String, Ulid)>, Ulid)> {
    let user = fixtures::user("Alice", email).await?;
    let company = fixtures::company(slug, slug).await?;
    fixtures::member(company, user.id, "Staff").await?;

    let mut items = Vec::new();
    for i in 0..n {
        let name = format!("scan_{i}.pdf");
        let document = fixtures::document(company, &name, user.id).await?;
        fixtures::version(company, document, user.id).await?;
        let upload = laravel::str::ulid();
        db::query!(
            "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id, created_at)
             VALUES ({company}, {upload}, {user.id}, {name}, 'application/pdf', 10, 'k', 'u', 'clean', {document}, now() + make_interval(secs => {i}::int))"
        )
        .insert()
        .await?;
        items.push((upload.to_string(), document));
    }
    Ok((user, items, company))
}

/// A filing as a purchase invoice into `folder` (a Folder's id, or
/// anything typed).
async fn filing(company: Ulid, folder: impl ToString) -> Vec<(&'static str, String)> {
    let invoice = fixtures::preset_type(company, "purchase_invoice")
        .await
        .expect("the purchase invoice preset");
    vec![
        ("document_type", invoice.to_string()),
        ("file_as", "official".into()),
        ("title", "Meralco March 2026".into()),
        ("reference", "MER-2026-03".into()),
        ("document_date", "2026-03-15".into()),
        ("folder", folder.to_string()),
        ("paper_location", "".into()),
    ]
}

#[laravel::test]
async fn the_inbox_lists_ready_items_oldest_first(app: Application) -> laravel::Result<()> {
    let (alice, items, _) = inbox_with("alice@acme.test", "acme", 2).await?;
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
    let (alice, items, acme) = inbox_with("alice@acme.test", "acme", 2).await?;
    let (_, first_doc) = &items[0];
    let (next_upload, _) = &items[1];
    let general = fixtures::general(acme).await?;

    app.post(format!("/inbox/{first_doc}/file"))
        .acting_as(&alice)
        .form(filing(acme, general).await)
        .await
        .assert_redirect_to(format!("/inbox?item={next_upload}"));

    app.assert_database_has(
        "documents",
        json!({ "id": first_doc, "status": "filed", "document_type_id": fixtures::preset_type(acme, "purchase_invoice").await?, "folder_id": general }),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({ "action": "document.filed", "subject_id": first_doc }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn a_folder_and_a_known_type_are_required(app: Application) -> laravel::Result<()> {
    let (alice, items, acme) = inbox_with("alice@acme.test", "acme", 1).await?;
    let doc = items[0].1;

    app.post(format!("/inbox/{doc}/file"))
        .acting_as(&alice)
        .from("/inbox")
        .form(filing(acme, "").await)
        .await
        .assert_invalid(&["folder"]);

    let mut unknown = filing(acme, fixtures::general(acme).await?).await;
    unknown[0].1 = "Spaceship".into();
    app.post(format!("/inbox/{doc}/file"))
        .acting_as(&alice)
        .from("/inbox")
        .form(unknown)
        .await
        .assert_invalid(&["document_type"]);

    app.assert_database_has("documents", json!({ "id": doc, "status": "inbox" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn nobody_else_can_file_my_items(app: Application) -> laravel::Result<()> {
    let (_alice, items, _) = inbox_with("alice@acme.test", "acme", 1).await?;
    let (mallory, _, bravo) = inbox_with("mallory@bravo.test", "bravo", 0).await?;
    let doc = items[0].1;

    app.post(format!("/inbox/{doc}/file"))
        .acting_as(&mallory)
        .form(filing(bravo, fixtures::general(bravo).await?).await)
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
    let (alice, _, acme) = inbox_with("alice@acme.test", "acme", 1).await?;
    let (_, bravo, _) = inbox_with("bob@bravo.test", "bravo", 1).await?;
    let bravo_doc = bravo[0].1;
    let general = fixtures::general(acme).await?;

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
            .form(filing(acme, general).await)
            .await;
        response.assert_not_found();
        // The page echoes the URL it was asked for; everything else must match.
        let body = app::testing::same_text(&response)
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
        json!({ "id": bravo_doc.to_string(), "status": "inbox", "folder_id": null }),
    )
    .await;

    Ok(())
}

/// A ready item captured by `user` in `company`: (upload id, document id).
async fn captured(company: Ulid, user: &User, name: &str) -> laravel::Result<(String, Ulid)> {
    let document = fixtures::document(company, name, user.id).await?;
    fixtures::version(company, document, user.id).await?;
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
    let user = fixtures::user(name, email).await?;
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
    let general = fixtures::general(company).await?;

    // Ana (Staff) sees her own item and nothing of Ben's.
    let page = app.get("/inbox").acting_as(&ana).await;
    page.assert_see(&ana_upload);
    page.assert_dont_see(&ben_upload);
    page.assert_dont_see("ben_contract.pdf");

    // Ben's item, named by id: not found, and not filed.
    app.post(format!("/inbox/{ben_doc}/file"))
        .acting_as(&ana)
        .form(filing(company, general).await)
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
        .form(filing(company, general).await)
        .await
        .assert_redirect();
    app.assert_database_has(
        "documents",
        json!({ "id": ben_doc, "status": "filed", "filed_by": rosa.id }),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({ "action": "document.filed", "subject_id": ben_doc, "actor_id": rosa.id }),
    )
    .await;

    Ok(())
}

/// A file still being checked is no Document yet. It waits in the Inbox all
/// the same, for the person who sent it and for Inbox reviewers alone.
#[laravel::test]
async fn a_file_being_checked_waits_for_the_same_people(app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Dela Cruz Trading", "dela-cruz").await?;
    let ana = colleague(company, "Ana", "ana@delacruz.test", "Staff").await?;
    let ben = colleague(company, "Ben", "ben@delacruz.test", "Staff").await?;
    let rosa = colleague(company, "Rosa", "rosa@delacruz.test", "Admin").await?;
    let upload = laravel::str::ulid();
    db::query!(
        "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status)
         VALUES ({company}, {upload}, {ben.id}, 'ben_checking.pdf', 'application/pdf', 10, 'k', 'u', 'quarantined')"
    )
    .insert()
    .await?;
    for (user, waiting) in [(&ben, 1), (&rosa, 1), (&ana, 0)] {
        let page = app.get("/inbox").acting_as(user).await;
        page.assert_inertia().equals("waiting", waiting);
        if waiting == 0 {
            page.assert_dont_see("ben_checking.pdf");
        } else {
            page.assert_see("ben_checking.pdf");
        }
    }
    Ok(())
}

/// W2.7 (D-151): filing needs Contribute on the chosen Folder. The panel
/// offers only those Folders, and any other choice is refused with the same
/// message, whether the Folder is View-only, another company's, or does not
/// exist; the item stays in the Inbox.
#[laravel::test]
async fn filing_needs_contribute_on_the_folder(app: Application) -> laravel::Result<()> {
    let (alice, items, acme) = inbox_with("alice@acme.test", "acme", 1).await?;
    let (_, _, bravo) = inbox_with("bob@bravo.test", "bravo", 0).await?;
    let doc = items[0].1;
    let general = fixtures::general(acme).await?;
    // Staff may view Board minutes, not file there; Payroll they cannot see.
    let minutes = fixtures::folder(acme, None, "Board minutes", false).await?;
    fixtures::grant_role(acme, minutes, "Staff", "view").await?;
    let payroll = fixtures::folder(acme, None, "Payroll", false).await?;

    app.get("/inbox")
        .acting_as(&alice)
        .await
        .assert_inertia()
        .equals("folders", json!([{ "id": general, "path": "General" }]));

    for folder in [
        minutes.to_string(),
        payroll.to_string(),
        fixtures::general(bravo).await?.to_string(),
        laravel::str::ulid().to_string(),
        "Finance › Payables".to_owned(),
    ] {
        app.post(format!("/inbox/{doc}/file"))
            .acting_as(&alice)
            .from("/inbox")
            .form(filing(acme, &folder).await)
            .await
            .assert_invalid_messages(&[("folder", "Choose a Folder you can file into.")]);
    }
    app.assert_database_has(
        "documents",
        json!({ "id": doc, "status": "inbox", "folder_id": null }),
    )
    .await;

    // Given Contribute, she files there.
    fixtures::grant_person(acme, minutes, alice.id, "contribute").await?;
    app.post(format!("/inbox/{doc}/file"))
        .acting_as(&alice)
        .form(filing(acme, minutes).await)
        .await
        .assert_redirect();
    app.assert_database_has(
        "documents",
        json!({ "id": doc, "status": "filed", "folder_id": minutes }),
    )
    .await;

    Ok(())
}

/// The state of Version 1 of `document`, and how many entries say it was
/// marked Official.
async fn first_version(document: Ulid) -> laravel::Result<(String, i64)> {
    let state: Option<String> = db::query!(
        "SELECT s.state FROM version_states s JOIN versions v ON v.company_id = s.company_id AND v.id = s.version_id
         WHERE s.document_id = {document} AND v.number = 1"
    )
    .scalar()
    .await?;
    let marked: Option<i64> = db::query!(
        "SELECT count(*) FROM activity_log l JOIN versions v ON v.company_id = l.company_id AND v.id = l.subject_id
         WHERE l.action = 'version.marked_official' AND v.document_id = {document}"
    )
    .scalar()
    .await?;
    Ok((state.unwrap_or_default(), marked.unwrap_or_default()))
}

#[laravel::test]
async fn filing_as_official_or_draft_sets_version_one(app: Application) -> laravel::Result<()> {
    // W2.2 (D-036, D-150): the choice at filing is Version 1's state, and
    // marking it Official is logged; an unfiled item stays a Draft.
    let (alice, items, acme) = inbox_with("alice@acme.test", "acme", 3).await?;
    let general = fixtures::general(acme).await?;
    let (_, official) = &items[0];
    let (_, draft) = &items[1];
    let (_, waiting) = &items[2];

    app.post(format!("/inbox/{official}/file"))
        .acting_as(&alice)
        .form(filing(acme, general).await)
        .await
        .assert_redirect();
    let mut as_draft = filing(acme, general).await;
    as_draft[1] = ("file_as", "draft".into());
    app.post(format!("/inbox/{draft}/file"))
        .acting_as(&alice)
        .form(as_draft)
        .await
        .assert_redirect();

    assert_eq!(first_version(*official).await?, ("official".to_owned(), 1));
    assert_eq!(first_version(*draft).await?, ("draft".to_owned(), 0));
    assert_eq!(first_version(*waiting).await?, ("draft".to_owned(), 0));

    // A Document with no Version 1 to mark is not filed as Official at all:
    // the filing and its entry roll back with the refusal.
    let empty = fixtures::document(acme, "scan_9.pdf", alice.id).await?;
    let response = app
        .post(format!("/inbox/{empty}/file"))
        .acting_as(&alice)
        .form(filing(acme, general).await)
        .await;
    assert_eq!(response.status().as_u16(), 500);
    app.assert_database_has(
        "documents",
        json!({ "id": empty, "status": "inbox", "folder_id": null }),
    )
    .await;
    let filed: Option<i64> = db::query!(
        "SELECT count(*) FROM activity_log WHERE action = 'document.filed' AND subject_id = {empty}"
    )
    .scalar()
    .await?;
    assert_eq!(filed, Some(0));
    Ok(())
}

/// W2.3 (D-153): filing asks for the chosen type's fields and keeps their
/// values, typed by kind; a value that does not fit is a form error on its
/// field, and nothing is filed.
#[laravel::test]
async fn filing_keeps_the_values_of_the_types_fields(app: Application) -> laravel::Result<()> {
    let (alice, items, acme) = inbox_with("alice@acme.test", "acme", 2).await?;
    let (_, bravo_items, bravo) = inbox_with("bob@bravo.test", "bravo", 0).await?;
    assert!(bravo_items.is_empty());
    let doc = items[0].1;
    let general = fixtures::general(acme).await?;
    let invoice = fixtures::preset_type(acme, "purchase_invoice").await?;
    let field = async |key: &str| fixtures::preset_field(acme, invoice, key).await;
    let (tin, vat, class, e_invoice) = (
        field("supplier_tin").await?,
        field("vat").await?,
        field("vat_class").await?,
        field("e_invoice").await?,
    );
    let contract = fixtures::preset_type(acme, "contract").await?;
    let start = fixtures::preset_field(acme, contract, "start_date").await?;

    // The page offers each type with its own fields only.
    app.get("/inbox")
        .acting_as(&alice)
        .await
        .assert_inertia()
        .satisfies("document_types", |types: Value| {
            let types = types.as_array().expect("a list");
            let of = |id: Ulid| {
                types
                    .iter()
                    .find(|t| t["id"] == id.to_string())
                    .map(|t| t["fields"].as_array().expect("fields").len())
            };
            types.len() == 22 && of(invoice) == Some(5) && of(contract) == Some(5)
        });

    let with = |details: Vec<(String, &str)>, currencies: Vec<(String, &str)>| {
        let mut form = vec![
            ("document_type".to_owned(), invoice.to_string()),
            ("file_as".to_owned(), "official".to_owned()),
            ("title".to_owned(), "Meralco March 2026".to_owned()),
            ("folder".to_owned(), general.to_string()),
        ];
        form.extend(
            details
                .into_iter()
                .map(|(k, v)| (format!("details[{k}]"), v.to_owned())),
        );
        form.extend(
            currencies
                .into_iter()
                .map(|(k, v)| (format!("currencies[{k}]"), v.to_owned())),
        );
        form
    };

    // Values that do not fit, each named on its field.
    app.post(format!("/inbox/{doc}/file"))
        .acting_as(&alice)
        .from("/inbox")
        .form(with(
            vec![
                (vat.to_string(), "12.345"),
                (class.to_string(), "Taxable"),
                (e_invoice.to_string(), "maybe"),
            ],
            vec![],
        ))
        .await
        .assert_invalid_messages(&[
            (
                format!("details.{vat}").as_str(),
                "Enter VAT as an amount, such as 1,234.50.",
            ),
            (
                format!("details.{class}").as_str(),
                "Choose VAT class from the list.",
            ),
            (
                format!("details.{e_invoice}").as_str(),
                "Choose yes or no for E-invoice.",
            ),
        ]);
    // A field of another type, and a currency not on the list.
    app.post(format!("/inbox/{doc}/file"))
        .acting_as(&alice)
        .from("/inbox")
        .form(with(vec![(start.to_string(), "2026-03-01")], vec![]))
        .await
        .assert_invalid_messages(&[("details", "Fill in the details of the chosen type again.")]);
    app.post(format!("/inbox/{doc}/file"))
        .acting_as(&alice)
        .from("/inbox")
        .form(with(
            vec![(vat.to_string(), "120")],
            vec![(vat.to_string(), "XAU")],
        ))
        .await
        .assert_invalid_messages(&[(
            format!("details.{vat}").as_str(),
            "Choose the currency of VAT from the list.",
        )]);
    // Another company's type is not on the list, like nonsense.
    let mut theirs = with(vec![], vec![]);
    theirs[0].1 = fixtures::preset_type(bravo, "purchase_invoice")
        .await?
        .to_string();
    app.post(format!("/inbox/{doc}/file"))
        .acting_as(&alice)
        .from("/inbox")
        .form(theirs)
        .await
        .assert_invalid_messages(&[("document_type", "Choose a document type from the list.")]);
    app.assert_database_has("documents", json!({ "id": doc, "status": "inbox" }))
        .await;

    // Fitting values are kept by kind; blank ones are left out.
    app.post(format!("/inbox/{doc}/file"))
        .acting_as(&alice)
        .form(with(
            vec![
                (tin.to_string(), "123-456-789-000"),
                (vat.to_string(), "1,234.5"),
                (class.to_string(), "VATable"),
                (e_invoice.to_string(), "no"),
                (field("converted_or").await?.to_string(), ""),
            ],
            vec![(vat.to_string(), "USD")],
        ))
        .await
        .assert_redirect();
    let kept: Option<Value> = db::query!("SELECT type_details FROM documents WHERE id = {doc}")
        .scalar()
        .await?;
    let expected = json!({
        tin.to_string(): "123-456-789-000",
        vat.to_string(): { "amount": "1234.5", "currency": "USD" },
        class.to_string(): "VATable",
        e_invoice.to_string(): false,
    });
    assert_eq!(kept, Some(expected.clone()));
    app.assert_database_has(
        "documents",
        json!({ "id": doc, "status": "filed", "document_type_id": invoice }),
    )
    .await;
    // The entry names the type and keeps the values, in its erasable payload.
    let payload: Option<Value> = db::query!(
        "SELECT p.payload FROM activity_log l JOIN activity_payloads p ON p.entry_id = l.id
         WHERE l.action = 'document.filed' AND l.subject_id = {doc}"
    )
    .scalar()
    .await?;
    let payload = payload.expect("a payload");
    assert_eq!(payload["type_id"], json!(invoice));
    assert_eq!(payload["type"], json!("Invoice (purchase)"));
    assert_eq!(payload["details"], expected);
    Ok(())
}

/// W2.3 (D-153): a retired type is not offered, and filing as it is refused.
#[laravel::test]
async fn a_retired_type_is_not_offered(app: Application) -> laravel::Result<()> {
    let (alice, items, acme) = inbox_with("alice@acme.test", "acme", 1).await?;
    let doc = items[0].1;
    let invoice = fixtures::preset_type(acme, "purchase_invoice").await?;
    db::query!("UPDATE document_types SET retired_at = now() WHERE id = {invoice}")
        .update()
        .await?;
    // A retired field of a type still offered is left out of it.
    let contract = fixtures::preset_type(acme, "contract").await?;
    let start = fixtures::preset_field(acme, contract, "start_date").await?;
    db::query!("UPDATE document_type_fields SET retired_at = now() WHERE id = {start}")
        .update()
        .await?;

    app.get("/inbox")
        .acting_as(&alice)
        .await
        .assert_inertia()
        .satisfies("document_types", |types: Value| {
            let types = types.as_array().expect("a list");
            let contract = types
                .iter()
                .find(|t| t["id"] == contract.to_string())
                .expect("the contract type");
            let fields = contract["fields"].as_array().expect("fields");
            types.len() == 21
                && types.iter().all(|t| t["id"] != invoice.to_string())
                && fields.len() == 4
                && fields.iter().all(|f| f["id"] != start.to_string())
        });
    app.post(format!("/inbox/{doc}/file"))
        .acting_as(&alice)
        .from("/inbox")
        .form(filing(acme, fixtures::general(acme).await?).await)
        .await
        .assert_invalid_messages(&[("document_type", "Choose a document type from the list.")]);
    Ok(())
}

/// W2.3 (D-153): numbers, dates and text are checked by kind, each refusal
/// named on its field, and a retired field takes no value.
#[laravel::test]
async fn numbers_dates_and_text_are_checked_by_kind(app: Application) -> laravel::Result<()> {
    let (alice, items, acme) = inbox_with("alice@acme.test", "acme", 1).await?;
    let doc = items[0].1;
    let general = fixtures::general(acme).await?;
    let gis = fixtures::preset_type(acme, "sec_gis").await?;
    let (year, meeting, filed) = (
        fixtures::preset_field(acme, gis, "year").await?,
        fixtures::preset_field(acme, gis, "annual_meeting_date").await?,
        fixtures::preset_field(acme, gis, "date_filed").await?,
    );
    let invoice = fixtures::preset_type(acme, "purchase_invoice").await?;
    let tin = fixtures::preset_field(acme, invoice, "supplier_tin").await?;
    let post = async |document_type: Ulid, details: Vec<(Ulid, String)>| {
        let mut form = vec![
            ("document_type".to_owned(), document_type.to_string()),
            ("file_as".to_owned(), "official".to_owned()),
            ("title".to_owned(), "GIS 2026".to_owned()),
            ("folder".to_owned(), general.to_string()),
        ];
        form.extend(
            details
                .into_iter()
                .map(|(k, v)| (format!("details[{k}]"), v)),
        );
        app.post(format!("/inbox/{doc}/file"))
            .acting_as(&alice)
            .from("/inbox")
            .form(form)
            .await
    };

    post(
        gis,
        vec![
            (year, "1e5".to_owned()),
            (meeting, "2026-02-30".to_owned()),
            (filed, "20260501".to_owned()),
        ],
    )
    .await
    .assert_invalid_messages(&[
        (
            format!("details.{year}").as_str(),
            "Enter Year as a number, such as 1234.5.",
        ),
        (
            format!("details.{meeting}").as_str(),
            "Enter Annual meeting date as a date, YYYY-MM-DD.",
        ),
        (
            format!("details.{filed}").as_str(),
            "Enter Date filed as a date, YYYY-MM-DD.",
        ),
    ]);
    post(invoice, vec![(tin, "9".repeat(501))])
        .await
        .assert_invalid_messages(&[(
            format!("details.{tin}").as_str(),
            "Keep Supplier TIN to 500 characters.",
        )]);
    // A retired field is no longer asked for, so a value for it is refused.
    db::query!("UPDATE document_type_fields SET retired_at = now() WHERE id = {filed}")
        .update()
        .await?;
    post(gis, vec![(filed, "2026-05-01".to_owned())])
        .await
        .assert_invalid_messages(&[("details", "Fill in the details of the chosen type again.")]);
    app.assert_database_has("documents", json!({ "id": doc, "status": "inbox" }))
        .await;

    post(
        gis,
        vec![
            (year, "2,026".to_owned()),
            (meeting, " 2026-04-15 ".to_owned()),
        ],
    )
    .await
    .assert_redirect();
    let kept: Option<Value> = db::query!("SELECT type_details FROM documents WHERE id = {doc}")
        .scalar()
        .await?;
    assert_eq!(
        kept,
        Some(json!({ year.to_string(): "2026", meeting.to_string(): "2026-04-15" }))
    );
    Ok(())
}

/// W2.5 (D-156): filing asks for the five standard details on every type,
/// all optional; the amount is kept as an exact decimal with its currency,
/// PHP unless chosen, and the entry that starts the details history holds
/// them with the title.
#[laravel::test]
async fn filing_keeps_the_standard_details(app: Application) -> laravel::Result<()> {
    let (alice, items, acme) = inbox_with("alice@acme.test", "acme", 2).await?;
    let (first, second) = (items[0].1, items[1].1);
    let general = fixtures::general(acme).await?;
    let post = async |document: Ulid, details: &[(&'static str, &str)]| {
        let mut form = filing(acme, general).await;
        form.retain(|(key, _)| details.iter().all(|(sent, _)| sent != key));
        form.extend(
            details
                .iter()
                .map(|(key, value)| (*key, (*value).to_owned())),
        );
        app.post(format!("/inbox/{document}/file"))
            .acting_as(&alice)
            .from("/inbox")
            .form(form)
            .await
    };

    post(
        first,
        &[
            ("document_date", "15/03/2026"),
            ("amount", "1.234"),
            ("expiry_date", "1899-12-31"),
            ("event_date", "soon"),
        ],
    )
    .await
    .assert_invalid(&["document_date", "amount", "expiry_date", "event_date"]);
    post(first, &[("amount", "12"), ("currency", "XAU")])
        .await
        .assert_invalid_messages(&[("currency", "Choose the currency from the list.")]);
    app.assert_database_has("documents", json!({ "id": first, "status": "inbox" }))
        .await;

    post(
        first,
        &[
            ("amount", "1,234.5"),
            ("expiry_date", "2027-03-15"),
            ("event_date", "2026-04-01"),
        ],
    )
    .await
    .assert_redirect();
    let kept = async |document: Ulid| -> laravel::Result<Option<Value>> {
        db::query!(
            "SELECT jsonb_build_object('reference', reference, 'document_date', document_date,
                        'amount', CASE WHEN amount IS NOT NULL
                                       THEN jsonb_build_object('amount', amount::text, 'currency', currency) END,
                        'expiry_date', expiry_date, 'event_date', event_date)
             FROM documents WHERE id = {document} AND status = 'filed'"
        )
        .scalar()
        .await
    };
    let expected = json!({
        "reference": "MER-2026-03",
        "document_date": "2026-03-15",
        "amount": { "amount": "1234.50", "currency": "PHP" },
        "expiry_date": "2027-03-15",
        "event_date": "2026-04-01",
    });
    assert_eq!(kept(first).await?, Some(expected.clone()));
    let payload: Option<Value> = db::query!(
        "SELECT p.payload FROM activity_log l JOIN activity_payloads p ON p.entry_id = l.id
         WHERE l.action = 'document.filed' AND l.subject_id = {first}"
    )
    .scalar()
    .await?;
    let payload = payload.expect("a payload");
    assert_eq!(payload["title"], json!("Meralco March 2026"));
    for (name, value) in expected.as_object().expect("an object") {
        assert_eq!(&payload[name], value, "{name}");
    }

    // None of them is required.
    post(second, &[("reference", ""), ("document_date", "")])
        .await
        .assert_redirect();
    assert_eq!(
        kept(second).await?,
        Some(json!({
            "reference": null, "document_date": null, "amount": null,
            "expiry_date": null, "event_date": null,
        }))
    );
    Ok(())
}

/// W2.6 (D-157): filing keeps the paper original, the sensitivity label and
/// Version 1's labels, and its entry holds them. The label is what the
/// person chose, never the type's default put in for them.
#[laravel::test]
async fn filing_keeps_the_paper_original_and_labels(app: Application) -> laravel::Result<()> {
    let (alice, items, acme) = inbox_with("alice@acme.test", "acme", 3).await?;
    let general = fixtures::general(acme).await?;
    let (drawing, _) = fixtures::custom_type(acme, "Drawing", "Sheet").await?;
    db::query!(
        "UPDATE document_types SET default_sensitivity = 'internal',
                issue_statuses = ARRAY['For Approval', 'As-Built'] WHERE id = {drawing}"
    )
    .update()
    .await?;
    let post = async |document: Ulid, fields: &[(&'static str, &str)]| {
        let mut form = filing(acme, general).await;
        form[0].1 = drawing.to_string();
        form.retain(|(key, _)| fields.iter().all(|(sent, _)| sent != key));
        form.extend(
            fields
                .iter()
                .map(|(key, value)| (*key, (*value).to_owned())),
        );
        app.post(format!("/inbox/{document}/file"))
            .acting_as(&alice)
            .from("/inbox")
            .form(form)
            .await
    };
    let kept = async |document: Ulid| -> laravel::Result<Option<Value>> {
        db::query!(
            "SELECT jsonb_build_object('paper_original', d.paper_original, 'paper_location', d.paper_location,
                        'paper_keeper', d.paper_keeper, 'sensitivity', d.sensitivity,
                        'revision_label', s.revision_label, 'issue_status', s.issue_status)
             FROM documents d JOIN version_states s ON s.document_id = d.id
             WHERE d.id = {document} AND d.status = 'filed'"
        )
        .scalar()
        .await
    };
    let (first, second, third) = (items[0].1, items[1].1, items[2].1);

    let invoice = fixtures::preset_type(acme, "purchase_invoice")
        .await?
        .to_string();
    let long = "x".repeat(51);
    for (fields, key) in [
        (vec![("issue_status", "For Construction")], "issue_status"),
        // The purchase invoice has no issue statuses.
        (
            vec![
                ("document_type", invoice.as_str()),
                ("issue_status", "As-Built"),
            ],
            "issue_status",
        ),
        (vec![("revision_label", long.as_str())], "revision_label"),
        (vec![("paper_original", "lost")], "paper_original"),
        (vec![("paper_location", "Cabinet B")], "paper_original"),
        (
            vec![("paper_original", "none"), ("paper_keeper", "Ana")],
            "paper_original",
        ),
        (vec![("sensitivity", "secret")], "sensitivity"),
    ] {
        post(first, &fields).await.assert_invalid(&[key]);
    }
    app.assert_database_has("documents", json!({ "id": first, "status": "inbox" }))
        .await;

    post(
        first,
        &[
            ("paper_original", "kept"),
            ("paper_location", " Cabinet B, drawer 2 "),
            ("paper_keeper", "Ana Reyes"),
            ("sensitivity", "sensitive_personal"),
            ("revision_label", "Rev A"),
            ("issue_status", "For Approval"),
        ],
    )
    .await
    .assert_redirect();
    let expected = json!({
        "paper_original": "kept", "paper_location": "Cabinet B, drawer 2",
        "paper_keeper": "Ana Reyes", "sensitivity": "sensitive_personal",
        "revision_label": "Rev A", "issue_status": "For Approval",
    });
    assert_eq!(kept(first).await?, Some(expected.clone()));
    assert_eq!(first_version(first).await?.0, "official");
    let payload: Option<Value> = db::query!(
        "SELECT p.payload FROM activity_log l JOIN activity_payloads p ON p.entry_id = l.id
         WHERE l.action = 'document.filed' AND l.subject_id = {first}"
    )
    .scalar()
    .await?;
    let payload = payload.expect("a payload");
    for (name, value) in expected.as_object().expect("an object") {
        assert_eq!(&payload[name], value, "{name}");
    }

    // None of them is required, and a label left blank stays blank though
    // the type has a default.
    let nothing = json!({
        "paper_original": null, "paper_location": null, "paper_keeper": null,
        "sensitivity": null, "revision_label": null, "issue_status": null,
    });
    post(second, &[("sensitivity", "")]).await.assert_redirect();
    assert_eq!(kept(second).await?, Some(nothing.clone()));
    let mut without = nothing;
    without["paper_original"] = json!("none");
    post(third, &[("paper_original", "none")])
        .await
        .assert_redirect();
    assert_eq!(kept(third).await?, Some(without));
    Ok(())
}

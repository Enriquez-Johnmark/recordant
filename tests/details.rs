//! W2.5 (D-156, D-043, D-071): a filed Document's details. The database
//! keeps amounts as exact decimals with a currency, holds the limits and
//! counts each change (checked by reason, as the app's role); through the
//! route, Contribute on the Folder changes the title, details and type, View
//! gets a 403 and anyone else, or another company, a 404; each save is one
//! Activity log entry with the old and new values of only what changed, read
//! by Contribute and up; and a save from an older page is refused.

mod support;

use app::activity;
use app::details::{self, STALE};
use app::models::User;
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused as access_refused};

fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    match result {
        Ok(value) => panic!("expected a refusal containing {reason:?}, got {value:?}"),
        Err(error) => assert!(
            format!("{error:#}").contains(reason),
            "expected a refusal containing {reason:?}, got: {error:#}"
        ),
    }
}

/// The filed Lease contract in Contracts, the same in both companies.
fn lease(documents: &[Ulid]) -> Ulid {
    documents[documents.len() - 1]
}

/// A Document's details as stored, with its revision.
async fn stored(document: Ulid) -> laravel::Result<Value> {
    let row: Option<Value> = db::query!(
        "SELECT to_jsonb(d) FROM (
             SELECT title, document_type_id AS type, reference, document_date, amount::text AS amount,
                    currency, expiry_date, event_date, type_details AS fields, details_revision AS revision
             FROM documents WHERE id = {document}) d"
    )
    .scalar()
    .await?;
    row.ok_or_else(|| laravel::Error::msg("no such Document"))
}

/// The mark PostgreSQL leaves on a row someone locks, here even after a
/// refusal. A test is one transaction, so two saves cannot race in it.
async fn locked_by(document: Ulid) -> laravel::Result<Option<String>> {
    db::query!("SELECT xmax::text FROM documents WHERE id = {document}")
        .scalar()
        .await
}

/// Give the Lease contract the Contract type and details of its own.
async fn with_details(office: &Office) -> laravel::Result<(Ulid, Ulid)> {
    let a = office.pair.a.company;
    let document = lease(&office.pair.a.documents);
    let contract = fixtures::preset_type(a, "contract").await?;
    let parties = fixtures::preset_field(a, contract, "parties").await?;
    let fields = json!({ parties.to_string(): "ABC Realty" });
    db::query!(
        "UPDATE documents
         SET document_type_id = {contract}, type_details = {fields}::jsonb, reference = 'LC-1',
             document_date = '2026-01-05', amount = 80000.00, currency = 'USD',
             expiry_date = '2027-06-30', event_date = '2026-02-01'
         WHERE id = {document}"
    )
    .update()
    .await?;
    Ok((document, contract))
}

/// Send `fields` as `person`, working in company A, with the revision,
/// title and type the form always has unless `fields` names them.
async fn save(
    app: &Application,
    office: &Office,
    person: &User,
    document: Ulid,
    fields: &[(String, String)],
) -> laravel::Result<TestResponse> {
    let now = stored(document).await?;
    let mut form: Vec<(String, String)> = vec![
        ("revision".into(), now["revision"].to_string()),
        ("title".into(), "Lease contract".into()),
        (
            "document_type".into(),
            now["type"].as_str().unwrap_or("none").into(),
        ),
    ];
    form.retain(|(key, _)| fields.iter().all(|(sent, _)| sent != key));
    form.extend(fields.iter().cloned());
    Ok(app
        .post(format!("/documents/{document}/details"))
        .acting_as(person)
        .with_session(in_a(office))
        .from("/folders")
        .form(form)
        .await)
}

fn sent(fields: &[(&str, &str)]) -> Vec<(String, String)> {
    fields
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

#[laravel::test]
async fn the_database_keeps_amounts_exact_and_holds_the_limits(
    _app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let document = lease(&office.pair.a.documents);
    // As the app's role, one column pair at a time.
    let amount = async |amount: Option<&str>, currency: Option<&str>| {
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE documents SET amount = {amount}::text::numeric, currency = {currency} WHERE id = {document}"
            )
            .update()
            .await
        })
        .await
    };
    // Kept to the last digit, where floating point would round.
    assert_eq!(amount(Some("999999999999999.99"), Some("PHP")).await?, 1);
    let kept = stored(document).await?;
    assert_eq!(kept["amount"], json!("999999999999999.99"));
    assert_eq!(amount(Some("-0.10"), Some("USD")).await?, 1);

    for inexact in ["1.234", "1000000000000000", "NaN", "Infinity", "-Infinity"] {
        refused(
            amount(Some(inexact), Some("PHP")).await,
            "documents_amount_is_exact",
        );
    }
    refused(
        amount(Some("1.00"), None).await,
        "documents_amount_has_a_currency",
    );
    refused(
        amount(None, Some("PHP")).await,
        "documents_amount_has_a_currency",
    );
    refused(
        amount(Some("1.00"), Some("XAU")).await,
        "documents_currency_is_known",
    );

    let dates = async |document_date: &str, expiry_date: &str, event_date: &str| {
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE documents
                 SET document_date = {document_date}::text::date, expiry_date = {expiry_date}::text::date,
                     event_date = {event_date}::text::date
                 WHERE id = {document}"
            )
            .update()
            .await
        })
        .await
    };
    assert_eq!(dates("1900-01-01", "2100-12-31", "1900-01-01").await?, 1);
    for outside in ["1899-12-31", "2101-01-01", "infinity"] {
        refused(
            dates(outside, "2027-01-01", "2027-01-01").await,
            "a document date is from 1900 to 2100",
        );
        refused(
            dates("2027-01-01", outside, "2027-01-01").await,
            "documents_expiry_date_in_range",
        );
        refused(
            dates("2027-01-01", "2027-01-01", outside).await,
            "documents_event_date_in_range",
        );
    }

    let texts = async |title: String, reference: String| {
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE documents SET title = {title}, reference = {reference} WHERE id = {document}"
            )
            .update()
            .await
        })
        .await
    };
    assert_eq!(texts("t".repeat(255), "r".repeat(255)).await?, 1);
    for bad in [String::new(), " LC-1".to_owned(), "r".repeat(256)] {
        refused(
            texts("Lease".to_owned(), bad.clone()).await,
            "a reference has 1 to 255 characters",
        );
        refused(
            texts(bad, "LC-1".to_owned()).await,
            "a title has 1 to 255 characters",
        );
    }
    Ok(())
}

#[laravel::test]
async fn the_database_counts_changes_to_details(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let document = lease(&office.pair.a.documents);
    let revision =
        async || -> laravel::Result<Value> { Ok(stored(document).await?["revision"].clone()) };
    let start = revision().await?.as_i64().expect("a number");

    // Whatever a statement sets it to, it is one more for a change...
    tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "UPDATE documents SET reference = 'LC-9', details_revision = 99 WHERE id = {document}"
        )
        .update()
        .await
    })
    .await?;
    assert_eq!(revision().await?, json!(start + 1));
    // ...and the same for a move, or for writing what is already there.
    let general = office.general;
    tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "UPDATE documents SET folder_id = {general}, reference = 'LC-9', details_revision = 0
             WHERE id = {document}"
        )
        .update()
        .await
    })
    .await?;
    assert_eq!(revision().await?, json!(start + 1));
    // Every detail counts.
    let bill = fixtures::preset_type(a, "purchase_invoice").await?;
    let vat = fixtures::preset_field(a, bill, "supplier_tin").await?;
    let fields = json!({ vat.to_string(): "123" });
    let mut expected = start + 1;
    for step in 0..7 {
        tenancy::within(a, async |tx| match step {
            0 => {
                db::query!(
                    tx,
                    "UPDATE documents SET title = 'Bill' WHERE id = {document}"
                )
                .update()
                .await
            }
            1 => {
                db::query!(
                    tx,
                    "UPDATE documents SET document_type_id = {bill} WHERE id = {document}"
                )
                .update()
                .await
            }
            2 => {
                db::query!(
                    tx,
                    "UPDATE documents SET type_details = {fields}::jsonb WHERE id = {document}"
                )
                .update()
                .await
            }
            3 => {
                db::query!(
                    tx,
                    "UPDATE documents SET document_date = '2026-01-01' WHERE id = {document}"
                )
                .update()
                .await
            }
            4 => {
                db::query!(
                    tx,
                    "UPDATE documents SET amount = 1, currency = 'PHP' WHERE id = {document}"
                )
                .update()
                .await
            }
            5 => {
                db::query!(
                    tx,
                    "UPDATE documents SET expiry_date = '2026-01-01' WHERE id = {document}"
                )
                .update()
                .await
            }
            _ => {
                db::query!(
                    tx,
                    "UPDATE documents SET event_date = '2026-01-01' WHERE id = {document}"
                )
                .update()
                .await
            }
        })
        .await?;
        expected += 1;
        assert_eq!(revision().await?, json!(expected), "step {step}");
    }

    // A date stored before the rule does not stop its Document from moving.
    db::query!("ALTER TABLE documents DISABLE TRIGGER documents_check_details")
        .statement()
        .await?;
    db::query!("UPDATE documents SET document_date = '0206-03-15' WHERE id = {document}")
        .update()
        .await?;
    db::query!("ALTER TABLE documents ENABLE TRIGGER documents_check_details")
        .statement()
        .await?;
    let contracts = office.contracts;
    let moved = tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "UPDATE documents SET folder_id = {contracts} WHERE id = {document}"
        )
        .update()
        .await
    })
    .await?;
    assert_eq!(moved, 1);
    Ok(())
}

#[laravel::test]
async fn a_contributor_changes_details_and_only_changes_are_logged(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, contract) = with_details(&office).await?;
    let theirs = lease(&office.pair.b.documents);
    let their_details = stored(theirs).await?;
    let parties = fixtures::preset_field(a, contract, "parties").await?;
    let start = fixtures::preset_field(a, contract, "start_date").await?;
    let revision = stored(document).await?["revision"]
        .as_i64()
        .expect("a number");

    // Jose contributes to Contracts. The Lease has an Official Version,
    // which does not stand in the way. The expiry date is not sent, so it
    // stays; the event date is sent blank, so it goes.
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[
            ("title", "  Lease, Unit 3B "),
            ("reference", "LC-2"),
            ("document_date", "2026-01-05"),
            ("amount", "85,000.5"),
            ("event_date", ""),
            (&format!("details[{start}]"), "2026-02-01"),
        ]),
    )
    .await?
    .assert_redirect_to(format!("/documents/{document}"));

    assert_eq!(
        stored(document).await?,
        json!({
            "title": "Lease, Unit 3B",
            "type": contract,
            "reference": "LC-2",
            "document_date": "2026-01-05",
            // The amount keeps the currency it had.
            "amount": "85000.50",
            "currency": "USD",
            "expiry_date": "2027-06-30",
            "event_date": null,
            "fields": { parties.to_string(): "ABC Realty", start.to_string(): "2026-02-01" },
            "revision": revision + 1,
        })
    );
    assert_eq!(
        logged(a, "document.details_changed").await?,
        vec![(
            document,
            office.jose.id,
            json!({
                "old": {
                    "title": "Lease contract",
                    "reference": "LC-1",
                    "amount": { "amount": "80000.00", "currency": "USD" },
                    "event_date": "2026-02-01",
                    "details": { start.to_string(): null },
                },
                "new": {
                    "title": "Lease, Unit 3B",
                    "reference": "LC-2",
                    "amount": { "amount": "85000.50", "currency": "USD" },
                    "event_date": null,
                    "details": { start.to_string(): "2026-02-01" },
                },
                "labels": { start.to_string(): "Start date" },
            })
        )]
    );
    // The look-alike Document in the other company is as it was.
    assert_eq!(stored(theirs).await?, their_details);
    assert_eq!(
        logged(office.pair.b.company, "document.details_changed").await?,
        vec![]
    );

    // Saving what is there, however it is typed, changes and logs nothing.
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[
            ("title", "Lease, Unit 3B"),
            ("reference", " LC-2 "),
            ("amount", "085000.50"),
            ("currency", "USD"),
            ("expiry_date", "2027-06-30"),
            (&format!("details[{parties}]"), "ABC Realty"),
        ]),
    )
    .await?
    .assert_redirect_to(format!("/documents/{document}"));
    assert_eq!(stored(document).await?["revision"], json!(revision + 1));
    assert_eq!(logged(a, "document.details_changed").await?.len(), 1);

    // An amount sent blank takes its currency with it.
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[
            ("title", "Lease, Unit 3B"),
            ("reference", ""),
            ("amount", ""),
            ("currency", "PHP"),
        ]),
    )
    .await?
    .assert_redirect();
    let now = stored(document).await?;
    assert_eq!(
        (&now["amount"], &now["currency"]),
        (&json!(null), &json!(null))
    );
    assert_eq!(now["reference"], json!(null));
    // A new one is in PHP unless another currency is chosen.
    for (typed, currency, kept) in [("-12", "", "PHP"), ("-0.00", "JPY", "JPY")] {
        save(
            &app,
            &office,
            &office.jose,
            document,
            &sent(&[("amount", typed), ("currency", currency)]),
        )
        .await?
        .assert_redirect();
        assert_eq!(stored(document).await?["currency"], json!(kept));
    }
    // Zero has one way to be written.
    assert_eq!(stored(document).await?["amount"], json!("0.00"));
    Ok(())
}

#[laravel::test]
async fn only_contribute_on_the_folder_changes_details(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, _) = with_details(&office).await?;
    let before = stored(document).await?;
    let change = sent(&[("reference", "TAKEN")]);

    // Vera cannot open Contracts: to her the Document does not exist.
    save(&app, &office, &office.vera, document, &change)
        .await?
        .assert_not_found();
    // Given View she may read the details, not change them: 403, and logged.
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    save(&app, &office, &office.vera, document, &change)
        .await?
        .assert_forbidden();
    assert_eq!(
        access_refused("folder:contribute").await?,
        vec![(Some(office.vera.id), Some(a))]
    );
    assert_eq!(stored(document).await?, before);

    // Maria, an admin in both companies, working in A: a 404 for each of
    // B's Documents, and for A's Inbox items, whose details come at filing.
    for other in office
        .pair
        .b
        .documents
        .iter()
        .chain(&office.pair.a.documents[..2])
    {
        let was = stored(*other).await?;
        save(&app, &office, &office.pair.both, *other, &change)
            .await?
            .assert_not_found();
        assert_eq!(stored(*other).await?, was);
    }
    // A Confidential folder's Document is closed to her too (D-152).
    let secret = fixtures::document(a, "Warning letter", office.jose.id).await?;
    fixtures::file(a, secret, office.personnel).await?;
    save(&app, &office, &office.pair.both, secret, &change)
        .await?
        .assert_not_found();

    assert_eq!(logged(a, "document.details_changed").await?, vec![]);
    Ok(())
}

#[laravel::test]
async fn a_save_from_an_older_page_is_refused(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (document, _) = with_details(&office).await?;
    let drawn = stored(document).await?["revision"].to_string();

    // A save takes its turn before it looks: of two at the very same moment,
    // the second waits and meets the first's revision.
    let unlocked = locked_by(document).await?;
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[("revision", "99"), ("reference", "LC-JOSE")]),
    )
    .await?
    .assert_invalid_messages(&[("revision", STALE)]);
    assert_ne!(locked_by(document).await?, unlocked, "no lock was taken");

    // Jose and Maria open the page at the same revision; Jose saves first.
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[("revision", &drawn), ("reference", "LC-JOSE")]),
    )
    .await?
    .assert_redirect_to(format!("/documents/{document}"));
    save(
        &app,
        &office,
        &office.pair.both,
        document,
        &sent(&[("revision", &drawn), ("reference", "LC-MARIA")]),
    )
    .await?
    .assert_invalid_messages(&[("revision", STALE)]);

    assert_eq!(stored(document).await?["reference"], json!("LC-JOSE"));
    assert_eq!(
        logged(office.pair.a.company, "document.details_changed")
            .await?
            .len(),
        1
    );
    Ok(())
}

#[laravel::test]
async fn values_that_do_not_fit_are_form_errors(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, contract) = with_details(&office).await?;
    let start = fixtures::preset_field(a, contract, "start_date").await?;
    let before = stored(document).await?;

    // Every problem at once, each on its own field.
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[
            ("document_date", "0206-03-15"),
            ("amount", "12.345"),
            ("expiry_date", "2026-02-30"),
            ("event_date", "2101-01-01"),
            (&format!("details[{start}]"), "soon"),
        ]),
    )
    .await?
    .assert_invalid_messages(&[
        (
            "document_date",
            "Enter the document date as YYYY-MM-DD, from 1900 to 2100.",
        ),
        ("amount", "Enter the amount as a number, such as 1,234.50."),
        (
            "expiry_date",
            "Enter the expiry date as YYYY-MM-DD, from 1900 to 2100.",
        ),
        (
            "event_date",
            "Enter the event date as YYYY-MM-DD, from 1900 to 2100.",
        ),
        (
            format!("details.{start}").as_str(),
            "Enter Start date as a date, YYYY-MM-DD.",
        ),
    ]);
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[("amount", "12"), ("currency", "XAU")]),
    )
    .await?
    .assert_invalid_messages(&[("currency", "Choose the currency from the list.")]);
    for (field, value) in [("title", String::new()), ("reference", "r".repeat(256))] {
        save(
            &app,
            &office,
            &office.jose,
            document,
            &[(field.to_owned(), value)],
        )
        .await?
        .assert_invalid(&[field]);
    }
    assert_eq!(stored(document).await?, before);
    assert_eq!(logged(a, "document.details_changed").await?, vec![]);
    Ok(())
}

#[laravel::test]
async fn changing_the_type_keeps_the_old_values_in_the_log_only(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, contract) = with_details(&office).await?;
    let parties = fixtures::preset_field(a, contract, "parties").await?;
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    let tin = fixtures::preset_field(a, invoice, "supplier_tin").await?;
    let before = stored(document).await?;

    // Not on the list: another company's copy, a retired type, nonsense. A
    // field of the old type is not one of the new type's.
    let retired = fixtures::preset_type(a, "bank_statement").await?;
    db::query!("UPDATE document_types SET retired_at = now() WHERE id = {retired}")
        .update()
        .await?;
    let theirs = fixtures::preset_type(office.pair.b.company, "purchase_invoice").await?;
    for other in [
        theirs.to_string(),
        retired.to_string(),
        str::ulid().to_string(),
        "Spaceship".to_owned(),
    ] {
        save(
            &app,
            &office,
            &office.jose,
            document,
            &sent(&[("document_type", &other)]),
        )
        .await?
        .assert_invalid_messages(&[("document_type", "Choose a document type from the list.")]);
    }
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[
            ("document_type", &invoice.to_string()),
            (&format!("details[{parties}]"), "ABC Realty"),
        ]),
    )
    .await?
    .assert_invalid_messages(&[("details", "Fill in the details of the chosen type again.")]);
    assert_eq!(stored(document).await?, before);

    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[
            ("document_type", &invoice.to_string()),
            (&format!("details[{tin}]"), "123-456-789"),
        ]),
    )
    .await?
    .assert_redirect();
    let mut after = before.clone();
    after["type"] = json!(invoice);
    after["fields"] = json!({ tin.to_string(): "123-456-789" });
    after["revision"] = json!(before["revision"].as_i64().expect("a number") + 1);
    assert_eq!(stored(document).await?, after);
    assert_eq!(
        logged(a, "document.details_changed").await?,
        vec![(
            document,
            office.jose.id,
            json!({
                "old": {
                    "type_id": contract,
                    "type": "Contract / Agreement",
                    "details": { parties.to_string(): "ABC Realty", tin.to_string(): null },
                },
                "new": {
                    "type_id": invoice,
                    "type": "Invoice (purchase)",
                    "details": { parties.to_string(): null, tin.to_string(): "123-456-789" },
                },
                "labels": { parties.to_string(): "Parties", tin.to_string(): "Supplier TIN" },
            })
        )]
    );
    // Version 1 is still the Official one.
    let official: Option<i64> = db::query!(
        "SELECT count(*) FROM version_states WHERE document_id = {document} AND state = 'official'"
    )
    .scalar()
    .await?;
    assert_eq!(official, Some(1));
    Ok(())
}

#[laravel::test]
async fn a_retired_field_or_option_is_kept_or_cleared_never_set_anew(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, contract) = with_details(&office).await?;
    let parties = fixtures::preset_field(a, contract, "parties").await?;
    let kind = fixtures::preset_field(a, contract, "contract_type").await?;
    let end = fixtures::preset_field(a, contract, "end_date").await?;
    let bill = fixtures::preset_type(a, "purchase_invoice").await?;
    let fields = json!({ parties.to_string(): "ABC Realty", kind.to_string(): "Lease" });
    db::query!("UPDATE documents SET type_details = {fields}::jsonb WHERE id = {document}")
        .update()
        .await?;
    // Parties and End date are retired, Lease is no longer offered, and so
    // is the whole type.
    db::query!("UPDATE document_type_fields SET retired_at = now() WHERE id IN ({parties}, {end})")
        .update()
        .await?;
    db::query!("UPDATE document_type_fields SET options = '{{Sales,Supply}}' WHERE id = {kind}")
        .update()
        .await?;
    db::query!("UPDATE document_types SET retired_at = now() WHERE id = {contract}")
        .update()
        .await?;
    let (parties_key, kind_key, end_key) = (
        format!("details[{parties}]"),
        format!("details[{kind}]"),
        format!("details[{end}]"),
    );

    // Left out or sent as they are, they stay, and another detail is saved.
    for form in [
        sent(&[("reference", "LC-5")]),
        sent(&[
            ("reference", "LC-6"),
            (&parties_key, "ABC Realty"),
            (&kind_key, "Lease"),
        ]),
    ] {
        save(&app, &office, &office.jose, document, &form)
            .await?
            .assert_redirect_to(format!("/documents/{document}"));
        assert_eq!(stored(document).await?["fields"], fields);
    }
    assert_eq!(stored(document).await?["reference"], json!("LC-6"));

    // Never set anew; one it has no value for is not one of its fields.
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[(&parties_key, "XYZ Realty"), (&kind_key, "Employment")]),
    )
    .await?
    .assert_invalid_messages(&[
        (
            format!("details.{parties}").as_str(),
            "Parties is retired: keep its value or clear it.",
        ),
        (
            format!("details.{kind}").as_str(),
            "Choose Contract type from the list.",
        ),
    ]);
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[(&end_key, "2027-01-01")]),
    )
    .await?
    .assert_invalid_messages(&[("details", "Fill in the details of the chosen type again.")]);

    // The Document's page data still shows both, and leaves out End date.
    let seen = details::of(a, office.jose.id, document).await?;
    let shown: Vec<_> = seen
        .fields
        .iter()
        .map(|f| (f.field.label.as_str(), f.field.retired, f.value.clone()))
        .collect();
    assert_eq!(
        shown,
        vec![
            ("Parties", true, Some(json!("ABC Realty"))),
            ("Contract type", false, Some(json!("Lease"))),
            ("Start date", false, None),
            ("Notarized", false, None),
        ]
    );

    // Cleared, they are gone for good.
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[(&parties_key, ""), (&kind_key, "")]),
    )
    .await?
    .assert_redirect_to(format!("/documents/{document}"));
    assert_eq!(stored(document).await?["fields"], json!({}));

    // Once changed, the Document cannot go back to the retired type.
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[("document_type", &bill.to_string())]),
    )
    .await?
    .assert_redirect_to(format!("/documents/{document}"));
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[("document_type", &contract.to_string())]),
    )
    .await?
    .assert_invalid_messages(&[("document_type", "Choose a document type from the list.")]);
    Ok(())
}

/// Numbers and amounts in a type's fields are compared as numbers, and an
/// amount keeps its currency unless another is chosen.
#[laravel::test]
async fn a_type_fields_number_typed_another_way_is_no_change(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let document = lease(&office.pair.a.documents);
    let gis = fixtures::preset_type(a, "sec_gis").await?;
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    let year = fixtures::preset_field(a, gis, "year").await?;
    let vat = fixtures::preset_field(a, invoice, "vat").await?;
    let set = async |document_type: Ulid, fields: Value| {
        db::query!(
            "UPDATE documents SET document_type_id = {document_type}, type_details = {fields}::jsonb
             WHERE id = {document}"
        )
        .update()
        .await
    };
    let send = async |key: String, value: &str| {
        save(
            &app,
            &office,
            &office.jose,
            document,
            &[(key, value.to_owned())],
        )
        .await?
        .assert_redirect_to(format!("/documents/{document}"));
        Ok::<_, laravel::Error>(stored(document).await?["fields"].clone())
    };

    set(gis, json!({ year.to_string(): "2026" })).await?;
    let kept = send(format!("details[{year}]"), "02,026.0").await?;
    assert_eq!(kept, json!({ year.to_string(): "2026" }));
    let held = json!({ vat.to_string(): { "amount": "1234.5", "currency": "USD" } });
    set(invoice, held.clone()).await?;
    assert_eq!(send(format!("details[{vat}]"), "1,234.50").await?, held);
    assert_eq!(logged(a, "document.details_changed").await?, vec![]);

    // Another amount, still in dollars.
    assert_eq!(
        send(format!("details[{vat}]"), "-1,234.50").await?,
        json!({ vat.to_string(): { "amount": "-1234.50", "currency": "USD" } })
    );
    // One written with a last zero is the same without it.
    send(format!("details[{vat}]"), "-1234.5").await?;
    assert_eq!(logged(a, "document.details_changed").await?.len(), 1);
    Ok(())
}

#[laravel::test]
async fn view_reads_the_details_and_contribute_also_the_history(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, contract) = with_details(&office).await?;
    refused(details::of(a, office.vera.id, document).await, "Not Found");
    refused(
        details::of(a, office.pair.both.id, lease(&office.pair.b.documents)).await,
        "Not Found",
    );
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    // Reading takes no lock: nobody waits for someone who only looks (D-176).
    let unlocked = locked_by(document).await?;
    details::of(a, office.vera.id, document).await?;
    assert_eq!(locked_by(document).await?, unlocked, "a reader took a lock");
    save(
        &app,
        &office,
        &office.jose,
        document,
        &sent(&[("reference", "LC-2")]),
    )
    .await?
    .assert_redirect();

    let seen = details::of(a, office.vera.id, document).await?;
    assert!(!seen.can_edit);
    assert!(details::of(a, office.jose.id, document).await?.can_edit);
    let seen = json!(seen);
    assert_eq!(seen["title"], json!("Lease contract"));
    assert_eq!(seen["type_id"], json!(contract));
    assert_eq!(seen["type_name"], json!("Contract / Agreement"));
    assert_eq!(seen["revision"], stored(document).await?["revision"]);
    assert_eq!(
        seen["standard"],
        json!({
            "reference": "LC-2",
            "document_date": "2026-01-05",
            "amount": { "amount": "80000.00", "currency": "USD" },
            "expiry_date": "2027-06-30",
            "event_date": "2026-02-01",
            "review_date": null,
            "paper": { "original": null, "location": null, "keeper": null },
            "sensitivity": null,
        })
    );
    assert_eq!(seen["fields"][0]["label"], json!("Parties"));
    assert_eq!(seen["fields"][0]["value"], json!("ABC Realty"));

    // The history follows the Folder's level (D-151): Contribute and up.
    let history = async |user: &User| -> laravel::Result<usize> {
        let abilities = app::abilities::of(a, user.id).await?;
        Ok(activity::entries(a, user.id, abilities, 100)
            .await?
            .iter()
            .filter(|entry| entry.action == "document.details_changed")
            .count())
    };
    assert_eq!(history(&office.jose).await?, 1);
    assert_eq!(history(&office.pair.both).await?, 1);
    assert_eq!(history(&office.vera).await?, 0);
    Ok(())
}

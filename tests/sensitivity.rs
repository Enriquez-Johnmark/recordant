//! W2.6 (D-157, D-098): sensitivity labels. A label changes nobody's access.
//! Each preset starts with the catalogue's label and hints. A company's
//! admins choose the Folder a label suggests, among those whose names they
//! may see; filing offers it only to someone who can file there, so its name
//! never leaks; and another company's Folder is no choice at all.

mod support;

use app::access::{self, Level};
use app::models::User;
use app::sensitivity::NOT_A_CHOICE;
use app::tenancy;
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office};

fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    match result {
        Ok(value) => panic!("expected a refusal containing {reason:?}, got {value:?}"),
        Err(error) => assert!(
            format!("{error:#}").contains(reason),
            "expected a refusal containing {reason:?}, got: {error:#}"
        ),
    }
}

/// What everyone in company A may open, and at which level.
async fn access_in_a(office: &Office) -> laravel::Result<Vec<String>> {
    let people = [&office.pair.both, &office.jose, &office.pia, &office.vera];
    tenancy::within(office.pair.a.company, async |tx| {
        let mut found = Vec::new();
        for person in people {
            for folder in access::folders(tx, person.id, Level::View).await? {
                found.push(format!(
                    "{} {} {:?} {}",
                    person.name, folder.path, folder.level, folder.documents
                ));
            }
        }
        for folder in [office.contracts, office.payroll, office.personnel] {
            found.push(format!("{:?}", access::everyone(tx, folder).await?));
        }
        Ok(found)
    })
    .await
}

/// The label is a mark to read. Whatever it is on a Document, and wherever
/// labels suggest filing, each person opens the same Folders at the same
/// level.
#[laravel::test]
async fn a_label_changes_nobodys_access(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let documents = &office.pair.a.documents;
    let document = documents[documents.len() - 1];
    let before = access_in_a(&office).await?;
    assert!(before.len() > 6, "{before:?}");

    for sensitivity in ["public", "internal", "confidential", "sensitive_personal"] {
        let now: Option<i32> =
            db::query!("SELECT details_revision FROM documents WHERE id = {document}")
                .scalar()
                .await?;
        let document_type: Option<Ulid> =
            db::query!("SELECT document_type_id FROM documents WHERE id = {document}")
                .scalar()
                .await?;
        app.post(format!("/documents/{document}/details"))
            .acting_as(&office.jose)
            .with_session(in_a(&office))
            .form([
                ("revision", now.unwrap_or_default().to_string()),
                ("title", "Lease contract".to_owned()),
                ("document_type", document_type.expect("a type").to_string()),
                ("sensitivity", sensitivity.to_owned()),
            ])
            .await
            .assert_redirect();
        app.assert_database_has(
            "documents",
            json!({ "id": document, "sensitivity": sensitivity }),
        )
        .await;
        suggest(
            &app,
            &office,
            &office.pair.both,
            sensitivity,
            office.general,
        )
        .await
        .assert_redirect();
        assert_eq!(access_in_a(&office).await?, before, "{sensitivity}");
    }
    Ok(())
}

async fn suggest(
    app: &Application,
    office: &Office,
    person: &User,
    sensitivity: &str,
    folder: impl ToString,
) -> TestResponse {
    app.post("/suggested-folders")
        .acting_as(person)
        .with_session(in_a(office))
        .from("/document-types")
        .form([
            ("sensitivity", sensitivity.to_owned()),
            ("folder", folder.to_string()),
        ])
        .await
}

/// What the look-alike pair starts with and what is chosen since, by label.
async fn chosen(company: Ulid) -> laravel::Result<Value> {
    let rows: Option<Value> = db::query!(
        "SELECT coalesce(jsonb_object_agg(sensitivity, folder_id), '{{}}') FROM sensitivity_folders
         WHERE company_id = {company}"
    )
    .scalar()
    .await?;
    Ok(rows.unwrap_or_default())
}

#[laravel::test]
async fn presets_start_with_the_catalogues_label_and_hints(
    _app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    for company in [pair.a.company, pair.b.company] {
        let presets: Option<Value> = db::query!(
            "SELECT jsonb_object_agg(preset_key,
                        concat_ws(' ', default_sensitivity, CASE WHEN usually_on_paper THEN 'paper' END,
                                  CASE WHEN usually_expires THEN 'expires' END))
             FROM document_types WHERE company_id = {company} AND preset_key IS NOT NULL"
        )
        .scalar()
        .await?;
        assert_eq!(
            presets,
            Some(json!({
                "sales_invoice": "confidential",
                "purchase_invoice": "confidential",
                "payment_receipt": "confidential",
                "bir_2307": "confidential",
                "tax_return": "confidential",
                "tax_payment": "confidential",
                "financial_statements": "confidential",
                "books_of_accounts": "confidential paper",
                "bir_notice": "confidential paper",
                "bank_statement": "confidential",
                "bir_registration": "internal paper",
                "dti_business_name": "internal expires",
                "sec_registration": "internal",
                "sec_gis": "internal",
                "permit_licence": "internal expires",
                "government_employer": "confidential",
                "employee_document": "sensitive_personal",
                "contract": "confidential paper",
                "notarized_document": "confidential paper",
                "correspondence": "internal",
                "bond_insurance": "confidential paper expires",
                "supporting_document": "internal",
            }))
        );
    }
    // The database holds the names, whatever the code does.
    let a = pair.a.company;
    refused(
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE document_types SET default_sensitivity = 'secret'"
            )
            .update()
            .await
        })
        .await,
        "document_types_default_sensitivity_is_known",
    );
    refused(
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE document_types SET issue_statuses = ARRAY(SELECT 'S' || n FROM generate_series(1, 21) n)"
            )
            .update()
            .await
        })
        .await,
        "document_types_issue_statuses_are_tidy",
    );
    Ok(())
}

#[laravel::test]
async fn an_admin_chooses_the_folder_a_label_suggests(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let maria = &office.pair.both;
    let theirs = chosen(b).await?;
    assert_eq!(
        chosen(a).await?,
        json!({ "confidential": office.contracts })
    );

    // Changed, added and cleared: one entry each, naming the Folders by id.
    // Personnel is Confidential, and she knows only its name.
    suggest(&app, &office, maria, "confidential", office.personnel)
        .await
        .assert_redirect_to("/document-types");
    suggest(&app, &office, maria, "internal", office.general)
        .await
        .assert_redirect();
    suggest(&app, &office, maria, "internal", "")
        .await
        .assert_redirect();
    // The same again, or nothing where there was nothing, is no change.
    suggest(&app, &office, maria, "confidential", office.personnel)
        .await
        .assert_redirect();
    suggest(&app, &office, maria, "public", "")
        .await
        .assert_redirect();
    assert_eq!(
        chosen(a).await?,
        json!({ "confidential": office.personnel })
    );
    let entries = db::query!(
        "SELECT l.subject_type, l.actor_id, p.payload::text AS payload
         FROM activity_log l JOIN activity_payloads p ON p.entry_id = l.id
         WHERE l.company_id = {a} AND l.action = 'sensitivity.suggested_folder_changed' ORDER BY (SELECT c.position FROM activity_chain c WHERE c.company_id = l.company_id AND c.entry_id = l.id)"
    )
    .select()
    .await?;
    let entries: Vec<(String, i64, Value)> = entries
        .iter()
        .map(|row| {
            let payload: String = row.try_get("payload")?;
            Ok((
                row.try_get("subject_type")?,
                row.try_get("actor_id")?,
                serde_json::from_str(&payload)?,
            ))
        })
        .collect::<laravel::Result<_>>()?;
    let entry = |sensitivity: &str, old: Option<Ulid>, new: Option<Ulid>| {
        (
            "sensitivity".to_owned(),
            maria.id,
            json!({ "sensitivity": sensitivity, "old_folder_id": old, "new_folder_id": new }),
        )
    };
    assert_eq!(
        entries,
        [
            entry(
                "confidential",
                Some(office.contracts),
                Some(office.personnel)
            ),
            entry("internal", None, Some(office.general)),
            entry("internal", Some(office.general), None),
        ]
    );

    // Another company's Folder, one that does not exist and nonsense are no
    // choice, with the same words; so is a Folder inside the Confidential
    // one, whose name she may not see.
    let inside = fixtures::folder(a, Some(office.personnel), "Checkups 2026", false).await?;
    for folder in [
        office.pair.b.folders[0].to_string(),
        str::ulid().to_string(),
        inside.to_string(),
        "General".to_owned(),
    ] {
        suggest(&app, &office, maria, "public", folder)
            .await
            .assert_invalid_messages(&[("folder", NOT_A_CHOICE)]);
    }
    suggest(&app, &office, maria, "secret", office.general)
        .await
        .assert_invalid(&["sensitivity"]);
    // Admins only.
    suggest(&app, &office, &office.jose, "public", office.general)
        .await
        .assert_forbidden();
    assert_eq!(
        chosen(a).await?,
        json!({ "confidential": office.personnel })
    );
    assert_eq!(chosen(b).await?, theirs);
    assert_eq!(
        logged(a, "document_type.changed").await?.len(),
        0,
        "no type changed"
    );
    Ok(())
}

/// The settings page lists the Folders the admin may choose, and says that a
/// label suggests one without naming it when they may not know its name.
#[laravel::test]
async fn the_settings_page_never_names_a_folder_the_admin_may_not_know(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let inside = fixtures::folder(a, Some(office.personnel), "Checkups 2026", false).await?;
    fixtures::suggest(a, "sensitive_personal", inside).await?;
    fixtures::suggest(a, "internal", office.personnel).await?;

    let page = app
        .get("/document-types")
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .await;
    page.assert_inertia()
        .equals(
            "folders",
            json!([
                { "id": office.contracts, "path": "Contracts", "closed": false },
                { "id": office.payroll, "path": "Contracts › Payroll", "closed": false },
                { "id": office.general, "path": "General", "closed": false },
                { "id": office.personnel, "path": "Personnel", "closed": true },
            ]),
        )
        .equals(
            "suggestions",
            json!([
                { "sensitivity": "public", "folder": null, "hidden": false },
                { "sensitivity": "internal", "folder": office.personnel, "hidden": false },
                { "sensitivity": "confidential", "folder": office.contracts, "hidden": false },
                { "sensitivity": "sensitive_personal", "folder": null, "hidden": true },
            ]),
        );
    page.assert_dont_see("Checkups 2026");
    page.assert_dont_see(&inside.to_string());
    Ok(())
}

/// Filing offers a suggestion only to someone who can file into the Folder;
/// for anyone else there is none, not even its id.
#[laravel::test]
async fn filing_offers_only_a_suggestion_the_person_can_use(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    fixtures::suggest(a, "sensitive_personal", office.personnel).await?;
    fixtures::suggest(a, "internal", office.general).await?;
    // Vera may view General and nothing more.
    let inbox = async |person: &User| {
        app.get("/inbox")
            .acting_as(person)
            .with_session(in_a(&office))
            .await
    };

    // Jose manages Personnel; Pia, also Staff, cannot see it; Maria, an
    // admin, may know its name but not file there.
    inbox(&office.jose).await.assert_inertia().equals(
        "suggested_folders",
        json!({ "internal": office.general, "confidential": office.contracts,
                "sensitive_personal": office.personnel }),
    );
    for person in [&office.pia, &office.pair.both] {
        let page = inbox(person).await;
        page.assert_inertia().equals(
            "suggested_folders",
            json!({ "internal": office.general, "confidential": office.contracts }),
        );
        page.assert_dont_see(&office.personnel.to_string());
        page.assert_dont_see("Personnel");
    }
    let page = inbox(&office.vera).await;
    page.assert_inertia().equals("suggested_folders", json!({}));
    page.assert_dont_see(&office.contracts.to_string());

    // Raised to Contribute, she is offered it; View alone was not enough.
    fixtures::grant_person(a, office.general, office.vera.id, "contribute").await?;
    inbox(&office.vera)
        .await
        .assert_inertia()
        .equals("suggested_folders", json!({ "internal": office.general }));
    Ok(())
}

/// A deleted Folder is suggested no more; the database keeps one per label
/// and only a Folder of the same company; and the app cannot reach another
/// company's.
#[laravel::test]
async fn a_suggestion_goes_with_its_folder_and_stays_in_its_company(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let forms = fixtures::folder(a, None, "Forms", false).await?;
    fixtures::suggest(a, "public", forms).await?;
    app.delete(format!("/folders/{forms}"))
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .await
        .assert_redirect();
    assert_eq!(
        chosen(a).await?,
        json!({ "confidential": office.contracts })
    );

    let add = async |company: Ulid, sensitivity: &str, folder: Ulid| {
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "INSERT INTO sensitivity_folders (company_id, sensitivity, folder_id)
                 VALUES ({company}, {sensitivity}, {folder})"
            )
            .insert()
            .await
            .map(|_| ())
        })
        .await
    };
    refused(
        add(a, "confidential", office.general).await,
        "sensitivity_folders_pkey",
    );
    refused(
        add(a, "secret", office.general).await,
        "sensitivity_folders_sensitivity_check",
    );
    refused(
        add(a, "public", office.pair.b.folders[0]).await,
        "sensitivity_folders_company_id_folder_id_fkey",
    );
    refused(
        add(b, "public", office.pair.b.folders[0]).await,
        "row-level security",
    );
    let seen: Option<i64> = tenancy::within(a, async |tx| {
        db::query!(tx, "SELECT count(*) FROM sensitivity_folders")
            .scalar()
            .await
    })
    .await?;
    assert_eq!(seen, Some(1), "company B has one of its own");
    Ok(())
}

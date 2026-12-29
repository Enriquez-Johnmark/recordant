//! W3.6 (D-192): downloading a file. Every request looks at what the person
//! may open at that moment and writes its Activity log entry first, so an
//! address that worked is worth nothing once the access is gone. The browser
//! saves the file and never opens it as a page of ours.

mod support;

use app::activity::DOWNLOAD_NOT_LOGGED;
use app::models::User;
use app::serving::NOT_NOW;
use app::storage::{Folder, Marks, Storage};
use app::testing::{fixtures, same_text};
use app::{tenancy, versions};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;
use support::folders::{Office, in_a, office, refused};
use support::storage::{app_with_storage, configure_with_storage, storage_running};
use support::trash::{lease, trash_document, trash_version};

/// What the file holds: a page that would act if a browser opened it.
const CONTENT: &[u8] = b"<svg onload=\"alert(1)\"/> the Lease of 2026";

/// A Version, and how its file is asked for.
#[derive(Clone, Copy)]
struct Of {
    document: Ulid,
    id: Ulid,
    number: i32,
}

/// The next Version of `document`, a Draft, whose file is in storage.
async fn stored(office: &Office, document: Ulid, name: &str) -> laravel::Result<Of> {
    let company = office.pair.a.company;
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), CONTENT)?;
    let folder = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let size = i64::try_from(CONTENT.len())?;
    let stored = storage
        .put_original(
            (&folder, document),
            file.path(),
            "a".repeat(64),
            size,
            "text/plain",
            Marks::clean(None),
        )
        .await?;
    let version = tenancy::within(company, async |tx| {
        let by = Some(office.jose.id);
        versions::add(tx, company, document, &stored, name, by, None).await
    })
    .await?;
    Ok(Of {
        document,
        id: version.id,
        number: version.number,
    })
}

async fn get(app: &Application, office: &Office, user: &User, version: Of) -> TestResponse {
    let Of {
        document, number, ..
    } = version;
    app.get(format!("/documents/{document}/versions/{number}/download"))
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

/// The downloads in the company's Activity log: who, which Document, which
/// Version.
async fn downloads(office: &Office) -> laravel::Result<Vec<(i64, Ulid, i32)>> {
    let company = office.pair.a.company;
    db::query!(
        "SELECT actor_id, subject_id, version FROM activity_log
         WHERE company_id = {company} AND action = 'document.downloaded' ORDER BY id"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        Ok((
            row.try_get("actor_id")?,
            row.try_get("subject_id")?,
            row.try_get("version")?,
        ))
    })
    .collect()
}

/// Rico may download, and has View on Contracts.
async fn reader(office: &Office) -> laravel::Result<User> {
    let company = office.pair.a.company;
    fixtures::role(company, "Reader", &["use", "download"]).await?;
    let rico = fixtures::user("Rico Yap", "rico@delacruz.test").await?;
    fixtures::member(company, rico.id, "Reader").await?;
    fixtures::grant_person(company, office.contracts, rico.id, "view").await?;
    Ok(rico)
}

fn assert_nothing_of_it(answer: &TestResponse) {
    assert!(!answer.text().contains("the Lease of 2026"));
    answer.assert_header_missing("content-disposition");
}

#[laravel::test(app = app_with_storage)]
async fn a_download_is_the_file_itself_and_is_logged_each_time(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (document, _, _) = lease(&office);
    let version = stored(&office, document, "Kasunduan ni Peña \"2026\".svg").await?;

    for times in 1..=2 {
        let answer = get(&app, &office, &office.jose, version).await;
        answer
            .assert_ok()
            .assert_header("content-type", "text/plain")
            .assert_header("content-length", &CONTENT.len().to_string())
            .assert_header("x-content-type-options", "nosniff")
            .assert_header("content-security-policy", "sandbox; default-src 'none'")
            .assert_header("cache-control", "no-store")
            .assert_header_contains("content-disposition", "attachment; ")
            .assert_header_contains("content-disposition", "Pe%C3%B1a%20%222026%22.svg");
        assert_eq!(answer.text().as_bytes(), CONTENT);
        // Each one has an entry, however soon after the last.
        assert_eq!(
            downloads(&office).await?,
            vec![(office.jose.id, document, 3); times]
        );
    }
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn someone_with_view_gets_the_official_version_and_hears_of_no_other(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let company = office.pair.a.company;
    let rico = reader(&office).await?;
    let (document, _, _) = lease(&office);
    let version = stored(&office, document, "Lease.svg").await?;

    let none = Of {
        number: 9,
        ..version
    };
    let nowhere = same_text(&get(&app, &office, &rico, none).await);
    let hidden = get(&app, &office, &rico, version).await;
    hidden.assert_not_found();
    let nowhere = nowhere.replace("\\/9\\/download", "\\/3\\/download");
    assert_eq!(same_text(&hidden), nowhere);
    get(&app, &office, &office.jose, version).await.assert_ok();

    fixtures::state(company, version.id, "official").await?;
    get(&app, &office, &rico, version).await.assert_ok();

    // A Version that was Official once is no longer theirs to have.
    let next = stored(&office, document, "Lease 2.svg").await?;
    fixtures::state(company, next.id, "official").await?;
    for state in ["superseded", "withdrawn"] {
        let last = if state == "withdrawn" { next } else { version };
        if state == "withdrawn" {
            fixtures::state(company, next.id, "withdrawn").await?;
        }
        get(&app, &office, &rico, last).await.assert_not_found();
        get(&app, &office, &office.jose, last).await.assert_ok();
    }
    let by_rico = downloads(&office).await?;
    assert_eq!(
        by_rico.iter().filter(|(who, ..)| *who == rico.id).count(),
        1
    );
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn an_address_is_worth_nothing_once_the_access_is_gone(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let company = office.pair.a.company;
    let rico = reader(&office).await?;
    let (document, _, _) = lease(&office);
    let version = stored(&office, document, "Lease.svg").await?;
    fixtures::state(company, version.id, "official").await?;
    get(&app, &office, &rico, version).await.assert_ok();

    db::query!("DELETE FROM folder_grants WHERE company_id = {company} AND user_id = {rico.id}")
        .delete()
        .await?;
    let gone = get(&app, &office, &rico, version).await;
    gone.assert_not_found();
    assert_nothing_of_it(&gone);

    // In Trash it is nobody's, and neither is another company's.
    let draft = stored(&office, document, "Lease 2.svg").await?;
    trash_version(company, draft.id, office.jose.id).await?;
    get(&app, &office, &office.jose, draft)
        .await
        .assert_not_found();
    let theirs = Of {
        document: *office.pair.b.documents.last().expect("B's Lease"),
        number: 1,
        ..draft
    };
    get(&app, &office, &office.pair.both, theirs)
        .await
        .assert_not_found();
    trash_document(company, document, office.jose.id).await?;
    get(&app, &office, &office.jose, version)
        .await
        .assert_not_found();
    assert_eq!(downloads(&office).await?.len(), 1);
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn a_role_without_download_is_refused(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let company = office.pair.a.company;
    fixtures::grant_person(company, office.contracts, office.vera.id, "manage").await?;
    let (document, _, _) = lease(&office);
    let version = stored(&office, document, "Lease.svg").await?;
    fixtures::state(company, version.id, "official").await?;

    let answer = get(&app, &office, &office.vera, version).await;
    answer
        .assert_forbidden()
        .assert_see("Your role does not allow downloads.");
    assert_nothing_of_it(&answer);
    assert_eq!(
        refused("ability:download").await?,
        [(Some(office.vera.id), Some(company))]
    );
    assert_eq!(downloads(&office).await?, []);
    Ok(())
}

/// "No log, no access" (D-060, D-147).
#[laravel::test(app = app_with_storage)]
async fn with_the_log_unwritable_no_file_is_given(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (document, _, _) = lease(&office);
    let version = stored(&office, document, "Lease.svg").await?;
    db::query!("REVOKE INSERT ON activity_log FROM recordant_app")
        .statement()
        .await?;

    let answer = get(&app, &office, &office.jose, version).await;
    answer.assert_status(503).assert_see(DOWNLOAD_NOT_LOGGED);
    assert_nothing_of_it(&answer);
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn a_file_storage_does_not_give_is_not_logged_as_downloaded(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    // Its row names a file that is not there.
    let (document, id, _) = lease(&office);
    let official = Of {
        document,
        id,
        number: 1,
    };

    let answer = get(&app, &office, &office.jose, official).await;
    answer.assert_status(503).assert_see(NOT_NOW);
    assert_nothing_of_it(&answer);
    assert_eq!(downloads(&office).await?, []);
    Ok(())
}

/// The app where our staff can be let in (W9.1).
fn with_support() -> Application {
    configure_with_storage()
        .with_envs([("SUPPORT_ACCESS", "true")])
        .create()
}

/// W9.1 (D-234): our staff download only when the admin said that they may,
/// and then the Official Version alone.
#[laravel::test(app = with_support)]
async fn our_staff_download_only_when_the_admin_said_so(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let company = office.pair.a.company;
    let (document, _, _) = lease(&office);
    let official = stored(&office, document, "Lease.pdf").await?;
    fixtures::state(company, official.id, "official").await?;
    let draft = stored(&office, document, "Lease 2.pdf").await?;
    let sam = fixtures::staff("Sam Cruz", "sam@recordant.test").await?;

    for (allowed, of_official, of_draft) in [(false, 403, 403), (true, 200, 404)] {
        let open = fixtures::support(company, sam.id, None).await?;
        let answer = app
            .post(format!("/support-access/{open}/approve"))
            .acting_as(&office.pair.both)
            .with_session(json!({
                "company_id": company.to_string(),
                "reentry.confirmed_at": laravel::now().timestamp().as_second(),
            }))
            .json(json!({ "hours": 1, "downloads": allowed, "folders": [office.contracts] }))
            .await;
        answer.assert_redirect_to("/support-access");
        let session =
            json!({ "company_id": company.to_string(), "support_access": open.to_string() });
        for (version, status) in [(official, of_official), (draft, of_draft)] {
            let uri = format!("/documents/{document}/versions/{}/download", version.number);
            let answer = app
                .get(uri)
                .acting_as(&sam)
                .with_session(session.clone())
                .await;
            assert_eq!(answer.status(), status, "downloads: {allowed}");
            if status != 200 {
                assert_nothing_of_it(&answer);
            }
        }
        app.post(format!("/support-access/{open}/end"))
            .acting_as(&office.pair.both)
            .with_session(json!({ "company_id": company.to_string() }))
            .await
            .assert_redirect_to("/support-access");
    }
    assert_eq!(
        downloads(&office).await?,
        [(sam.id, document, official.number)]
    );
    Ok(())
}

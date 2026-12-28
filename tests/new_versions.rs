//! W2.13 (D-158): a new Version is uploaded on the Document page by someone
//! with Contribute, goes through the same checks as any upload and arrives as
//! a Draft "based on vN". The right to add it is checked again when those
//! checks finish. Until then only its uploader knows of it, and nobody learns
//! from a file's name of a Document they cannot open (D-056).

mod support;

use app::abilities::Abilities;
use app::activity;
use app::jobs::ScanUpload;
use app::models::User;
use app::storage::{Folder, Kept, Storage};
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};
use support::storage::{app_with_storage, pdf, put_part, storage_running};
use support::tools::tools_ready;
use support::trash::{filed, lease, trash_document};

const SIGNED: &[u8] = include_bytes!("files/signed.pdf");

async fn send(
    app: &Application,
    office: &Office,
    user: &User,
    uri: &str,
    body: Value,
) -> TestResponse {
    app.post(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .json(body)
        .await
}

async fn start(
    app: &Application,
    office: &Office,
    user: &User,
    document: Ulid,
    size: usize,
) -> TestResponse {
    let file =
        json!({ "filename": "Lease rev B.pdf", "mime_type": "application/pdf", "size": size });
    send(
        app,
        office,
        user,
        &format!("/documents/{document}/versions"),
        file,
    )
    .await
}

/// Start a new Version of `document` and send the whole file, short of
/// saying so: the checks run once [`finish`] does.
async fn sent(
    app: &Application,
    office: &Office,
    user: &User,
    document: Ulid,
    file: &[u8],
) -> laravel::Result<String> {
    let started = start(app, office, user, document, file.len()).await;
    started.assert_ok();
    let id = started.json()["id"].as_str().expect("id").to_owned();
    let signed = send(
        app,
        office,
        user,
        &format!("/uploads/{id}/parts"),
        json!({ "parts": [1] }),
    )
    .await;
    let url = signed.json()["parts"][0]["url"]
        .as_str()
        .expect("url")
        .to_owned();
    put_part(&url, file.to_vec()).await?;
    Ok(id)
}

/// Finish the upload. Jobs run at once in tests, so it is checked by then.
async fn finish(app: &Application, office: &Office, user: &User, id: &str) {
    send(
        app,
        office,
        user,
        &format!("/uploads/{id}/complete"),
        json!({}),
    )
    .await
    .assert_ok();
}

async fn page(app: &Application, office: &Office, user: &User, path: &str) -> TestResponse {
    let page = app
        .get(path)
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page
}

fn prop(page: &TestResponse, name: &str) -> Option<Value> {
    page.assert_inertia().prop(name).cloned()
}

/// What became of the upload: its state, and why it was refused.
async fn outcome(id: &str) -> laravel::Result<(String, Option<String>)> {
    let row = db::query!("SELECT status, reject_reason FROM uploads WHERE id = {id}")
        .select_one()
        .await?
        .expect("the upload");
    Ok((row.try_get("status")?, row.try_get("reject_reason")?))
}

async fn versions_of(document: Ulid) -> laravel::Result<Option<i64>> {
    db::query!("SELECT count(*) FROM versions WHERE document_id = {document}")
        .scalar()
        .await
}

/// Whether the originals bucket holds `file` for company A.
async fn kept(office: &Office, file: &[u8]) -> laravel::Result<bool> {
    let company = office.pair.a.company;
    let folder = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let copies = storage
        .originals()?
        .list_object_versions()
        .bucket(&storage.originals_bucket)
        .prefix(folder.prefix())
        .send()
        .await
        .expect("the copies");
    // What never became a Version leaves no copy to bring back (D-188).
    assert!(copies.delete_markers().is_empty(), "only removed");
    for found in storage.files_in(&folder, Kept::Originals, None).await?.0 {
        let held = storage.original(&found.key).await?.expect("just listed");
        if held.collect().await.expect("its body").into_bytes() == file {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A new Version being checked, without a storage server.
async fn checking(office: &Office, user: &User, document: Ulid) -> laravel::Result<Ulid> {
    let (company, id) = (office.pair.a.company, str::ulid());
    db::query!(
        "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, for_document_id)
         VALUES ({company}, {id}, {user.id}, 'Lease rev B.pdf', 'application/pdf', 10, (SELECT storage_folder || '/k' FROM companies WHERE id = {company}), 'u', 'quarantined', {document})"
    )
    .insert()
    .await?;
    Ok(id)
}

#[laravel::test(app = app_with_storage)]
async fn a_new_version_arrives_as_a_draft_of_its_document(app: Application) -> laravel::Result<()> {
    // Whether its signature is intact is for the real tool (W14.9).
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, _, _) = lease(&office);
    let path = format!("/documents/{document}");
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let veras = async || {
        let page = page(&app, &office, &office.vera, &path).await;
        [
            "document", "folder", "versions", "why", "arriving", "types", "activity",
        ]
        .map(|name| prop(&page, name))
    };
    let before = veras().await;
    let documents: Option<i64> = db::query!("SELECT count(*) FROM documents")
        .scalar()
        .await?;

    let id = sent(&app, &office, &office.pia, document, SIGNED).await?;
    finish(&app, &office, &office.pia, &id).await;

    assert_eq!(outcome(&id).await?, ("clean".to_owned(), None));
    let pias = page(&app, &office, &office.pia, &path).await;
    let newest = prop(&pias, "versions").expect("versions")["all"][0].clone();
    for (name, value) in [
        ("number", json!(3)),
        ("state", json!("draft")),
        // Version 2 is only a Draft: it is made against the Official one.
        ("based_on", json!(1)),
        ("signature", json!("intact")),
        ("added_by", json!({ "kind": "member", "name": "Pia Lim" })),
    ] {
        assert_eq!(newest[name], value, "{name}");
    }
    assert_eq!(prop(&pias, "arriving"), Some(json!([])));
    let entry = prop(&pias, "activity").expect("activity")["entries"][0].clone();
    assert_eq!(entry["action"], json!("version.added"));
    assert_eq!(entry["who"], json!("Pia Lim"));
    assert_eq!(entry["did"], json!("added v3 from Lease rev B.pdf"));
    let written = logged(a, "version.added").await?;
    assert_eq!(written.len(), 1);
    assert_eq!(json!(written[0].0), newest["id"]);
    assert_eq!(written[0].1, office.pia.id);
    assert_eq!(logged(a, "document.uploaded").await?, vec![]);
    assert!(kept(&office, SIGNED).await?);

    // It is a Version and nothing else, and View is not told of it.
    let now: Option<i64> = db::query!("SELECT count(*) FROM documents")
        .scalar()
        .await?;
    assert_eq!(now, documents);
    page(&app, &office, &office.pia, "/inbox")
        .await
        .assert_dont_see("Lease rev B");
    assert_eq!(veras().await, before);
    assert_eq!(before[4], None);

    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn only_someone_who_contributes_starts_one(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let (document, _, _) = lease(&office);
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let hidden = filed(a, office.personnel, "Contract of J. Reyes", office.jose.id).await?;
    let trashed = filed(a, office.contracts, "Old lease", maria).await?;
    trash_document(a, trashed, maria).await?;
    let in_the_inbox = fixtures::document(a, "scan.pdf", office.pia.id).await?;

    start(&app, &office, &office.vera, document, 10)
        .await
        .assert_forbidden();
    assert_eq!(
        refused("folder:contribute").await?,
        vec![(Some(office.vera.id), Some(a))]
    );
    for closed in [hidden, trashed, in_the_inbox] {
        start(&app, &office, &office.pia, closed, 10)
            .await
            .assert_not_found();
    }
    start(&app, &office, &office.pia, document, 1 << 50)
        .await
        .assert_invalid(&["size"]);
    let started: Option<i64> =
        db::query!("SELECT count(*) FROM uploads WHERE for_document_id IS NOT NULL")
            .scalar()
            .await?;
    assert_eq!(started, Some(0));

    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn the_right_to_add_it_is_checked_again_when_the_checks_finish(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let vera = &office.vera;
    let lost = "You can no longer add Versions to this Document.";
    let trashed = "The Document is in Trash, so this Version was not added.";
    // What happens while the file is checked, and what she is told.
    for (number, (change, told)) in [
        (&["none"][..], Some(lost)),
        (&["view"], Some(lost)),
        (&["left"], Some(lost)),
        (&["closed folder"], Some(lost)),
        (&["trash"], Some(trashed)),
        // Not that it is in Trash: she cannot know of it any more.
        (&["trash", "none"], Some(lost)),
        (&["open folder"], None),
    ]
    .into_iter()
    .enumerate()
    {
        let document = filed(a, office.contracts, "Permit", office.jose.id).await?;
        let grant = fixtures::grant_person(a, office.contracts, vera.id, "contribute").await?;
        // Each file is another one, so each is stored by itself.
        let file = pdf(4096 + number);
        let id = sent(&app, &office, vera, document, &file).await?;
        for step in change {
            match *step {
                "none" => {
                    db::query!("DELETE FROM folder_grants WHERE id = {grant}")
                        .delete()
                        .await?
                }
                "view" => {
                    db::query!("UPDATE folder_grants SET level = 'view' WHERE id = {grant}")
                        .update()
                        .await?
                }
                "left" => {
                    db::query!(
                        "DELETE FROM folder_grants WHERE company_id = {a} AND user_id = {vera.id}"
                    )
                    .delete()
                    .await?
                }
                "trash" => {
                    trash_document(a, document, office.jose.id).await?;
                    1
                }
                "closed folder" => {
                    db::query!(
                        "UPDATE documents SET folder_id = {office.personnel} WHERE id = {document}"
                    )
                    .update()
                    .await?
                }
                _ => {
                    let folder = fixtures::folder(a, None, "Permits", false).await?;
                    fixtures::grant_person(a, folder, vera.id, "contribute").await?;
                    db::query!("UPDATE documents SET folder_id = {folder} WHERE id = {document}")
                        .update()
                        .await?
                }
            };
        }
        finish(&app, &office, vera, &id).await;

        let status = if told.is_some() { "rejected" } else { "clean" };
        assert_eq!(
            outcome(&id).await?,
            (status.to_owned(), told.map(str::to_owned)),
            "{change:?}"
        );
        let added = i64::from(told.is_none());
        assert_eq!(versions_of(document).await?, Some(1 + added), "{change:?}");
        // The file goes too when nothing names it (D-075).
        assert_eq!(kept(&office, &file).await?, told.is_none(), "{change:?}");
        if let Some(reason) = told {
            let entries = logged(a, "upload.rejected").await?;
            let (_, by, payload) = entries.last().expect("an entry");
            assert_eq!(*by, vera.id);
            assert_eq!(payload["reason"], json!(reason));
        }
        db::query!("DELETE FROM folder_grants WHERE company_id = {a} AND user_id = {vera.id}")
            .delete()
            .await?;
    }
    assert_eq!(logged(a, "version.added").await?.len(), 1);

    Ok(())
}

/// Maria reviews everyone's Inbox items, and may not know what is in
/// Personnel (W2.8).
#[laravel::test(app = app_with_storage)]
async fn a_refused_file_is_told_to_its_uploader_alone(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let (jose, maria) = (&office.jose, &office.pair.both);
    let document = filed(a, office.personnel, "Contract of J. Reyes", jose.id).await?;
    let program = [b"MZ\x90\x00\x03\x00\x00\x00".as_slice(), &[0; 4096]].concat();
    let id = sent(&app, &office, jose, document, &program).await?;
    finish(&app, &office, jose, &id).await;
    let (status, reason) = outcome(&id).await?;
    assert_eq!(status, "rejected");
    let reason = reason.expect("a reason");

    // On the Document page, and in his Inbox with the other refused files.
    let path = format!("/documents/{document}");
    let shown = prop(&page(&app, &office, jose, &path).await, "arriving").expect("arriving");
    assert_eq!(
        shown,
        json!([{ "id": id, "filename": "Lease rev B.pdf", "status": "rejected", "reject_reason": reason, "slow": false }])
    );
    page(&app, &office, jose, "/inbox")
        .await
        .assert_see("Lease rev B");
    page(&app, &office, maria, "/inbox")
        .await
        .assert_dont_see("Lease rev B");

    // Nor does the log tell her. Someone who contributes there is told.
    let all = Abilities::from_names(["use", "download", "export", "admin", "inbox_review"])?;
    let told = async |user: &User| -> laravel::Result<bool> {
        let entries = activity::entries(a, user.id, all, 100).await?;
        Ok(entries
            .iter()
            .any(|entry| entry.action == "upload.rejected"))
    };
    assert!(told(jose).await?);
    assert!(!told(maria).await?);
    let grant = fixtures::grant_person(a, office.personnel, maria.id, "view").await?;
    assert!(!told(maria).await?);
    db::query!("UPDATE folder_grants SET level = 'contribute' WHERE id = {grant}")
        .update()
        .await?;
    assert!(told(maria).await?);
    // It is among everything about the Document (W5.4).
    let about = activity::Filter {
        about: Some(document),
        ..activity::Filter::default()
    };
    let reader = activity::Reader {
        user: maria.id,
        abilities: all,
    };
    let rows = app::tenancy::within(a, async |tx| {
        activity::read(tx, reader, &about, activity::From::Newest, 10).await
    })
    .await?;
    assert!(rows.iter().any(|row| row.action == "upload.rejected"));

    // A day later the page has said it long enough.
    db::query!("UPDATE uploads SET updated_at = now() - interval '25 hours' WHERE id = {id}")
        .update()
        .await?;
    let later = prop(&page(&app, &office, jose, &path).await, "arriving");
    assert_eq!(later, Some(json!([])));

    Ok(())
}

#[laravel::test]
async fn one_being_checked_shows_on_its_document_to_its_uploader(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (document, _, _) = lease(&office);
    let path = format!("/documents/{document}");
    let id = checking(&office, &office.pia, document).await?;

    let pias = page(&app, &office, &office.pia, &path).await;
    assert_eq!(
        prop(&pias, "arriving"),
        Some(
            json!([{ "id": id, "filename": "Lease rev B.pdf", "status": "quarantined", "reject_reason": null, "slow": false }])
        )
    );
    for other in [&office.jose, &office.pair.both] {
        let theirs = page(&app, &office, other, &path).await;
        assert_eq!(prop(&theirs, "arriving"), Some(json!([])));
    }
    // Neither in her Inbox, nor on another Document.
    for person in [&office.pia, &office.pair.both] {
        page(&app, &office, person, "/inbox")
            .await
            .assert_dont_see("Lease rev B");
    }
    let a = office.pair.a.company;
    let another = filed(a, office.contracts, "Permit", office.pia.id).await?;
    let page = page(&app, &office, &office.pia, &format!("/documents/{another}")).await;
    assert_eq!(prop(&page, "arriving"), Some(json!([])));

    Ok(())
}

/// The Document is deleted permanently (W2.10) while its new Version is
/// checked: the upload goes with it, and the job finds nothing to do.
#[laravel::test]
async fn a_permanent_delete_takes_what_was_on_its_way(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let document = filed(a, office.contracts, "Permit", maria).await?;
    let gone = checking(&office, &office.pia, document).await?;
    let (other, _, _) = lease(&office);
    let stays = checking(&office, &office.pia, other).await?;
    trash_document(a, document, maria).await?;

    app::tenancy::within(a, async |tx| {
        let item = app::ledger::Item::Document(document);
        app::ledger::note(tx, a, item, app::trash::Category::CleanUp).await?;
        db::query!(
            tx,
            "SELECT storage_key FROM purge_trashed_document({document}, false)"
        )
        .select()
        .await?;
        Ok(())
    })
    .await?;

    for (upload, left) in [(gone, 0_i64), (stays, 1)] {
        let found: Option<i64> = db::query!("SELECT count(*) FROM uploads WHERE id = {upload}")
            .scalar()
            .await?;
        assert_eq!(found, Some(left));
    }
    app.job(ScanUpload {
        company_id: a,
        upload_id: gone,
    })
    .await
    .assert_succeeded();
    assert_eq!(logged(a, "upload.rejected").await?, vec![]);

    Ok(())
}

/// The database holds an upload to its own company's Document, and to the
/// one it was started for.
#[laravel::test]
async fn an_upload_goes_to_the_document_it_is_for(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (document, _, _) = lease(&office);
    let theirs = office.pair.b.documents[0];
    let upload = checking(&office, &office.pia, document).await?;
    let another = office.pair.a.documents[0];
    let foreign = db::transaction(async |tx| {
        db::query!(
            tx,
            "UPDATE uploads SET for_document_id = {theirs} WHERE id = {upload}"
        )
        .update()
        .await
    })
    .await;
    let moved = db::transaction(async |tx| {
        db::query!(
            tx,
            "UPDATE uploads SET document_id = {another} WHERE id = {upload}"
        )
        .update()
        .await
    })
    .await;
    for (result, reason) in [
        (foreign, "uploads_for_a_document_of_the_company"),
        (moved, "uploads_go_to_the_document_they_are_for"),
    ] {
        let error = result.expect_err(reason).to_string();
        assert!(error.contains(reason), "{error}");
    }

    Ok(())
}

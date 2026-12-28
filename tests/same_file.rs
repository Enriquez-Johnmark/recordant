//! W3.8 (D-042, D-056, D-194): someone who sends a file that is in Recordant
//! already reads which Documents have it, as far as they can open them, and
//! uses one of those or files theirs. Of any other nothing is said to them:
//! the managers of its Folder read that it was filed again. An admin about to
//! delete one reads that a copy stays.

mod support;

use app::links::TOO_MANY;
use app::models::User;
use app::testing::fixtures;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::arriving::{scan, sent};
use support::folders::{Office, in_a, logged, office};
use support::storage::{app_with_storage, pdf, storage_running};
use support::trash::{trash_document, trash_version};

/// A Version of `document` whose file has this content, as the scan records
/// it.
async fn version(company: Ulid, document: Ulid, by: i64, content: char) -> laravel::Result<Ulid> {
    version_of(company, document, by, &content.to_string().repeat(64)).await
}

async fn version_of(company: Ulid, document: Ulid, by: i64, sha256: &str) -> laravel::Result<Ulid> {
    let id = str::ulid();
    db::query!(
        "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
         SELECT {company}, {id}, storage_folder || '/' || {sha256}, {sha256}, 10, 'application/pdf', 'Lease.pdf'
         FROM companies WHERE id = {company}"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO versions (company_id, id, document_id, created_by) VALUES ({company}, {id}, {document}, {by})"
    )
    .insert()
    .await?;
    Ok(id)
}

/// A Document filed in `folder` with a Draft of this content.
async fn draft(
    company: Ulid,
    folder: Ulid,
    title: &str,
    by: i64,
    content: char,
) -> laravel::Result<(Ulid, Ulid)> {
    let document = fixtures::document(company, title, by).await?;
    fixtures::file(company, document, folder).await?;
    let version = version(company, document, by, content).await?;
    Ok((document, version))
}

async fn official(
    company: Ulid,
    folder: Ulid,
    title: &str,
    by: i64,
    content: char,
) -> laravel::Result<Ulid> {
    let (document, version) = draft(company, folder, title, by, content).await?;
    db::query!("UPDATE version_states SET state = 'official' WHERE version_id = {version}")
        .update()
        .await?;
    Ok(document)
}

/// An item in the Inbox of `user`, by its Document.
async fn item(company: Ulid, user: &User, title: &str, content: char) -> laravel::Result<Ulid> {
    let document = fixtures::document(company, title, user.id).await?;
    version(company, document, user.id, content).await?;
    fixtures::upload(company, user.id, title, "clean", Some(document)).await?;
    Ok(document)
}

async fn get(app: &Application, office: &Office, user: &User, uri: &str) -> TestResponse {
    let page = app
        .get(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page
}

async fn prop(app: &Application, office: &Office, user: &User, uri: &str, name: &str) -> Value {
    let page = get(app, office, user, uri).await;
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// What the Inbox of `user` says of the same file as `item`: title, place
/// and whether they may link it.
async fn told(
    app: &Application,
    office: &Office,
    user: &User,
    item: Ulid,
) -> Vec<(String, String, bool)> {
    let items = prop(app, office, user, "/inbox", "items").await;
    let item = items
        .as_array()
        .expect("items")
        .iter()
        .find(|one| one["document_id"] == json!(item))
        .expect("the item");
    item["same"]
        .as_array()
        .expect("the same file")
        .iter()
        .map(|same| {
            (
                same["title"].as_str().expect("a title").to_owned(),
                same["place"].as_str().expect("a place").to_owned(),
                same["can_link"].as_bool().expect("whether"),
            )
        })
        .collect()
}

async fn post(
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

async fn use_existing(
    app: &Application,
    office: &Office,
    user: &User,
    item: Ulid,
    existing: impl ToString,
) -> TestResponse {
    let uri = format!("/inbox/{item}/use-existing");
    let body = json!({ "document": existing.to_string() });
    post(app, office, user, &uri, body).await
}

async fn file(
    app: &Application,
    office: &Office,
    user: &User,
    item: Ulid,
    (folder, title): (Ulid, &str),
) -> laravel::Result<TestResponse> {
    let a = office.pair.a.company;
    let body = json!({
        "document_type": fixtures::preset_type(a, "contract").await?,
        "file_as": "official", "title": title, "folder": folder,
    });
    Ok(post(app, office, user, &format!("/inbox/{item}/file"), body).await)
}

/// The roadmap's third criterion, by each kind of person: only what they can
/// open, in Trash only what they may restore, and no Inbox but their own.
#[laravel::test]
async fn the_notice_names_only_what_the_person_may_open(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let (jose, pia, vera, maria) = (&office.jose, &office.pia, &office.vera, &office.pair.both);
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;
    let lease = official(a, office.contracts, "Lease", jose.id, 'c').await?;
    // It holds the file twice, once in Trash: it can still be used.
    let twice = version(a, lease, jose.id, 'c').await?;
    trash_version(a, twice, maria.id).await?;
    draft(a, office.contracts, "Lease draft", jose.id, 'c').await?;
    official(a, office.contracts, "Another file", jose.id, 'd').await?;
    official(a, office.payroll, "Payroll lease", jose.id, 'c').await?;
    official(a, office.personnel, "Personnel lease", jose.id, 'c').await?;
    let gone = official(a, office.contracts, "Trashed lease", jose.id, 'c').await?;
    trash_document(a, gone, maria.id).await?;
    // The one Version with this file is in Trash; the Document is not.
    let (kept, old) = draft(a, office.contracts, "Lease, first try", jose.id, 'c').await?;
    version(a, kept, jose.id, 'e').await?;
    trash_version(a, old, maria.id).await?;
    let theirs = fixtures::general(b).await?;
    official(b, theirs, "Lease of company B", maria.id, 'c').await?;

    let mut items = Vec::new();
    for person in [jose, pia, vera, maria] {
        items.push(item(a, person, &format!("Scan of {}", person.name), 'c').await?);
    }
    item(a, pia, "Second scan", 'c').await?;
    let same = |list: &[(&str, &str, bool)]| -> Vec<(String, String, bool)> {
        list.iter()
            .map(|(title, place, link)| ((*title).to_owned(), (*place).to_owned(), *link))
            .collect()
    };
    let expected = [
        same(&[
            ("Lease", "filed", true),
            ("Lease draft", "filed", true),
            ("Payroll lease", "filed", true),
            ("Personnel lease", "filed", true),
        ]),
        same(&[
            ("Lease", "filed", true),
            ("Lease draft", "filed", true),
            ("Second scan", "inbox", false),
        ]),
        // With View: the Official Version, and no word of a Draft.
        same(&[("Lease", "filed", false)]),
        same(&[
            ("Lease", "filed", true),
            ("Lease draft", "filed", true),
            ("Payroll lease", "filed", true),
            ("Lease, first try", "trash", true),
            ("Trashed lease", "trash", true),
        ]),
    ];
    for ((person, item), expected) in [jose, pia, vera, maria]
        .into_iter()
        .zip(items)
        .zip(expected)
    {
        assert_eq!(
            told(&app, &office, person, item).await,
            expected,
            "{}",
            person.name
        );
    }
    Ok(())
}

/// The third criterion's second half, and the second criterion's: with a
/// duplicate they may not know of, everything they are given is what it was
/// without one, and trying it by its id is a 404 like any other.
#[laravel::test]
async fn a_duplicate_out_of_sight_changes_nothing(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b, pia) = (office.pair.a.company, office.pair.b.company, &office.pia);
    let mine = item(a, pia, "Scan", 'c').await?;
    let seen = async || {
        let page = get(&app, &office, pia, "/inbox").await;
        let page = page.assert_inertia();
        ["items", "waiting", "selected", "folders", "held"].map(|name| page.prop(name).cloned())
    };
    let before = seen().await;
    let jose = office.jose.id;
    let hidden = [
        official(a, office.payroll, "Payroll lease", jose, 'c').await?,
        official(a, office.personnel, "Personnel lease", jose, 'c').await?,
        item(a, &office.jose, "Scan of Jose", 'c').await?,
        official(b, fixtures::general(b).await?, "Lease of B", jose, 'c').await?,
    ];
    assert_eq!(seen().await, before);
    let missing = use_existing(&app, &office, pia, mine, str::ulid()).await;
    missing.assert_not_found();
    for document in hidden {
        let refused = use_existing(&app, &office, pia, mine, document).await;
        refused.assert_not_found();
        assert_eq!(refused.text(), missing.text());
    }
    assert_eq!(seen().await, before);
    Ok(())
}

/// A form that is filed over and over lists twenty and counts the others.
#[laravel::test]
async fn an_item_lists_twenty_of_many(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, pia) = (office.pair.a.company, &office.pia);
    let mine = item(a, pia, "Scan", 'c').await?;
    let mut counted = Vec::new();
    for n in 1..=22 {
        official(
            a,
            office.contracts,
            &format!("Form {n:02}"),
            office.jose.id,
            'c',
        )
        .await?;
        if n >= 20 {
            let items = prop(&app, &office, pia, "/inbox", "items").await;
            counted.push((
                told(&app, &office, pia, mine).await.len(),
                items[0]["same_more"].clone(),
            ));
        }
    }
    assert_eq!(counted, [(20, json!(0)), (20, json!(1)), (20, json!(2))]);
    Ok(())
}

/// The roadmap's first criterion: the item leaves the Inbox for good, and
/// nothing about either Document changes.
#[laravel::test]
async fn the_one_that_is_there_is_used_instead(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, pia) = (office.pair.a.company, &office.pia);
    let lease = official(a, office.contracts, "Lease", office.jose.id, 'c').await?;
    let other = official(a, office.contracts, "Another file", office.jose.id, 'd').await?;
    let gone = official(a, office.contracts, "Trashed lease", office.jose.id, 'c').await?;
    trash_document(a, gone, office.jose.id).await?;
    let mine = item(a, pia, "Scan", 'c').await?;

    // Not another file's, not one in Trash, not by someone else.
    use_existing(&app, &office, pia, mine, other)
        .await
        .assert_not_found();
    let maria = &office.pair.both;
    use_existing(&app, &office, maria, mine, gone)
        .await
        .assert_not_found();
    use_existing(&app, &office, &office.jose, mine, lease)
        .await
        .assert_not_found();
    // Nor itself, which would leave none.
    use_existing(&app, &office, pia, mine, mine)
        .await
        .assert_not_found();
    use_existing(&app, &office, pia, mine, "no id at all")
        .await
        .assert_not_found();
    assert!(logged(a, "document.put_aside").await?.is_empty());

    use_existing(&app, &office, pia, mine, lease)
        .await
        .assert_redirect_to(format!("/documents/{lease}"));
    let waiting = prop(&app, &office, pia, "/inbox", "waiting").await;
    assert_eq!(waiting, json!(0));
    for person in [pia, maria] {
        let items = prop(&app, &office, person, "/inbox", "items").await;
        let there = items.as_array().expect("items").iter();
        assert_eq!(
            there
                .filter(|one| one["document_id"] == json!(mine))
                .count(),
            0,
            "{}",
            person.name
        );
    }
    assert_eq!(
        logged(a, "document.put_aside").await?,
        [(mine, pia.id, json!({ "why": "same_file" }))]
    );
    // It is not filed any more, nor put aside twice, and its file stays.
    file(&app, &office, pia, mine, (office.contracts, "Scan"))
        .await?
        .assert_not_found();
    use_existing(&app, &office, pia, mine, lease)
        .await
        .assert_not_found();
    let left: Option<i64> =
        db::query!("SELECT count(*) FROM versions WHERE document_id IN ({mine}, {lease})")
            .scalar()
            .await?;
    assert_eq!(left, Some(2));
    // Another item with the same file hears of the Lease alone.
    let next = item(a, pia, "Scan again", 'c').await?;
    assert_eq!(
        told(&app, &office, pia, next).await,
        [("Lease".to_owned(), "filed".to_owned(), true)]
    );
    Ok(())
}

/// Of two items with the same file one goes and one stays, whichever is
/// chosen: never both.
#[laravel::test]
async fn of_two_items_one_stays(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, pia) = (office.pair.a.company, &office.pia);
    let first = item(a, pia, "Scan", 'c').await?;
    let second = item(a, pia, "Scan again", 'c').await?;
    use_existing(&app, &office, pia, second, first)
        .await
        .assert_redirect_to("/inbox");
    use_existing(&app, &office, pia, first, second)
        .await
        .assert_not_found();
    assert!(told(&app, &office, pia, first).await.is_empty());
    // A reviewer files anyone's, and is told of no colleague's Inbox.
    item(a, pia, "Scan 3", 'c').await?;
    let maria = &office.pair.both;
    assert!(told(&app, &office, maria, first).await.is_empty());
    Ok(())
}

fn entries(activity: &Value) -> Vec<(String, String)> {
    activity["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry["action"] == "document.same_file_filed")
        .map(|entry| {
            (
                entry["by"]["name"].as_str().unwrap_or_default().to_owned(),
                entry["did"].as_str().expect("words").to_owned(),
            )
        })
        .collect()
}

/// D-056: whoever manages a Folder reads that a file in it was filed again,
/// once for each Folder, and which Document it is only when they can open
/// that. Nobody else reads it, on either page.
#[laravel::test]
async fn managers_read_that_it_was_filed_again(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, pia, jose) = (office.pair.a.company, &office.pia, &office.jose);
    let maria = &office.pair.both;
    let payroll = official(a, office.payroll, "Payroll lease", jose.id, 'c').await?;
    let second = official(a, office.payroll, "Payroll lease 2", jose.id, 'c').await?;
    let personnel = official(a, office.personnel, "Personnel lease", jose.id, 'c').await?;
    let lease = official(a, office.contracts, "Lease", jose.id, 'c').await?;
    let trashed = official(a, office.general, "Trashed", jose.id, 'c').await?;
    trash_document(a, trashed, maria.id).await?;
    let waiting = item(a, jose, "Scan of Jose", 'c').await?;
    // Pia contributes to a Folder that Jose cannot open.
    let plans = fixtures::folder(a, None, "Plans", true).await?;
    fixtures::grant_person(a, plans, pia.id, "contribute").await?;
    let vera = &office.vera;
    fixtures::grant_person(a, office.payroll, vera.id, "contribute").await?;

    let mine = item(a, pia, "Scan", 'c').await?;
    file(&app, &office, pia, mine, (plans, "Lease of the new site"))
        .await?
        .assert_redirect();
    let told: Vec<Ulid> = logged(a, "document.same_file_filed")
        .await?
        .into_iter()
        .map(|entry| {
            assert_eq!((entry.1, &entry.2), (pia.id, &json!({ "other_id": mine })));
            entry.0
        })
        .collect();
    for document in [payroll, personnel, lease] {
        assert!(told.contains(&document));
    }
    assert_eq!(told.len(), 3, "not {second}, {trashed} or {waiting}");

    let of = async |person: &User, document: Ulid| {
        let uri = format!("/documents/{document}");
        entries(&prop(&app, &office, person, &uri, "activity").await)
    };
    let said = |words: &str| vec![("Pia Lim".to_owned(), words.to_owned())];
    // Jose manages Payroll and cannot open Plans; Maria, an admin, can.
    assert_eq!(of(jose, payroll).await, said("filed the same file again"));
    assert_eq!(
        of(maria, payroll).await,
        said("filed the same file again, in “Lease of the new site”")
    );
    // Contribute shows changes, but not this one.
    assert_eq!(of(vera, payroll).await, []);
    assert_eq!(of(jose, lease).await, []);

    let page = async |person: &User| {
        let page = get(&app, &office, person, "/activity").await;
        page.assert_inertia()
            .prop("entries")
            .expect("entries")
            .as_array()
            .expect("a list")
            .iter()
            .filter(|entry| entry["action"] == "document.same_file_filed")
            .count()
    };
    // An admin outside the Confidential Folder reads of the other two, and
    // of the third only when they manage it, not when they can file there.
    assert_eq!(page(maria).await, 2);
    fixtures::grant_person(a, office.personnel, maria.id, "contribute").await?;
    assert_eq!(page(maria).await, 2);
    db::query!(
        "DELETE FROM folder_grants WHERE folder_id = {office.personnel} AND user_id = {maria.id}"
    )
    .delete()
    .await?;

    // Filed where that admin cannot look: that it was, and never in what.
    let secret = item(a, jose, "Scan 2", 'c').await?;
    file(
        &app,
        &office,
        jose,
        secret,
        (office.personnel, "Secret lease"),
    )
    .await?
    .assert_redirect();
    let last = of(maria, payroll).await.remove(0);
    assert_eq!(
        last,
        (jose.name.clone(), "filed the same file again".to_owned())
    );
    // Two of the first time, and three now that Plans has it as well.
    assert_eq!(page(maria).await, 5);
    get(&app, &office, maria, "/activity")
        .await
        .assert_dont_see("Secret lease");
    Ok(())
}

/// Before a permanent delete an admin reads where a copy stays: by title what
/// they can open, and otherwise only that there is one.
#[laravel::test]
async fn an_admin_reads_that_a_copy_stays(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let (maria, jose) = (&office.pair.both, &office.jose);
    let alone = official(a, office.contracts, "Alone", jose.id, 'b').await?;
    // Another Version of its own goes with it.
    version(a, alone, jose.id, 'b').await?;
    official(b, fixtures::general(b).await?, "Of B", maria.id, 'b').await?;
    let open = official(a, office.contracts, "Lease", jose.id, 'c').await?;
    official(a, office.contracts, "Lease copy", jose.id, 'c').await?;
    let closed = official(a, office.contracts, "Letter", jose.id, 'd').await?;
    official(a, office.personnel, "Letter to J. Reyes", jose.id, 'd').await?;
    // Waiting in a colleague's Inbox, or taken out of it: in no Folder.
    let memo = official(a, office.contracts, "Memo", jose.id, 'f').await?;
    item(a, jose, "Scan of the memo", 'f').await?;
    for document in [alone, open, closed, memo] {
        trash_document(a, document, jose.id).await?;
    }
    // One Version of two that are the same file.
    let (twice, first) = draft(a, office.contracts, "Twice", jose.id, 'e').await?;
    version(a, twice, jose.id, 'e').await?;
    trash_version(a, first, jose.id).await?;

    let elsewhere = async |person: &User| {
        let items = prop(&app, &office, person, "/trash", "items").await;
        let mut said: Vec<_> = items
            .as_array()
            .expect("items")
            .iter()
            .map(|item| {
                (
                    item["title"].as_str().expect("a title").to_owned(),
                    item["elsewhere"].clone(),
                )
            })
            .collect();
        said.sort_by(|x, y| x.0.cmp(&y.0));
        said
    };
    assert_eq!(
        elsewhere(maria).await,
        [
            ("Alone".to_owned(), Value::Null),
            (
                "Lease".to_owned(),
                json!({ "titles": ["Lease copy"], "hidden": false, "inbox": false })
            ),
            (
                "Letter".to_owned(),
                json!({ "titles": [], "hidden": true, "inbox": false })
            ),
            (
                "Memo".to_owned(),
                json!({ "titles": [], "hidden": false, "inbox": true })
            ),
            (
                "Twice".to_owned(),
                json!({ "titles": ["Twice"], "hidden": false, "inbox": false })
            ),
        ]
    );
    // Someone who restores and never deletes is not told that there is one.
    fixtures::grant_person(a, office.contracts, jose.id, "manage").await?;
    for (title, said) in elsewhere(jose).await {
        assert_eq!(said, Value::Null, "{title}");
    }
    Ok(())
}

/// A new Version that is the same file as an earlier one says so.
#[laravel::test]
async fn a_version_says_which_one_it_repeats(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let (lease, _) = draft(a, office.contracts, "Lease", jose.id, 'c').await?;
    for content in ['d', 'c', 'e', 'c'] {
        version(a, lease, jose.id, content).await?;
    }
    let versions = prop(
        &app,
        &office,
        jose,
        &format!("/documents/{lease}"),
        "versions",
    )
    .await;
    let same: Vec<_> = versions["all"]
        .as_array()
        .expect("versions")
        .iter()
        .map(|version| (version["number"].clone(), version["same_as"].clone()))
        .collect();
    assert_eq!(
        json!(same),
        json!([[5, 1], [4, null], [3, 1], [2, null], [1, null]])
    );
    Ok(())
}

/// An upload of `content` sent by `user` on the page of a Contact, to be
/// filed in Contracts, and through its checks.
async fn attached(
    app: &Application,
    office: &Office,
    user: &User,
    contact: Ulid,
    content: &[u8],
) -> laravel::Result<Ulid> {
    let a = office.pair.a.company;
    let upload = sent(a, user, "Lease.pdf", content, None).await?;
    let contract = fixtures::preset_type(a, "contract").await?;
    db::query!(
        "INSERT INTO upload_attachments (company_id, upload_id, document_type_id, folder_id, link_type_id, contact_id)
         SELECT {a}, {upload}, {contract}, {office.contracts}, t.id, {contact}
         FROM link_types t WHERE t.company_id = {a} AND t.name = 'About'"
    )
    .insert()
    .await?;
    app.job(scan(a, upload)).await.assert_succeeded();
    let document: Option<Ulid> = db::query!("SELECT document_id FROM uploads WHERE id = {upload}")
        .scalar()
        .await?;
    Ok(document.expect("its Document"))
}

async fn state(document: Ulid) -> laravel::Result<(String, i64)> {
    let row = db::query!(
        "SELECT status, (SELECT count(*) FROM document_links l WHERE l.document_id = d.id) AS links
         FROM documents d WHERE id = {document}"
    )
    .select_one()
    .await?
    .expect("the Document");
    Ok((row.try_get("status")?, row.try_get("links")?))
}

/// On a Contact's page the same file waits for a choice, and the Document
/// that is there gets the Link. One that its sender may not know of keeps
/// nothing from being filed at once, and its managers are told.
#[laravel::test(app = app_with_storage)]
async fn a_file_attached_twice_waits_for_a_choice(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, pia, jose) = (office.pair.a.company, &office.pia, &office.jose);
    let contact = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let page = format!("/contacts/{contact}");

    // In Payroll, which Pia cannot open.
    let secret = attached(&app, &office, jose, contact, &pdf(40)).await?;
    db::query!("UPDATE documents SET folder_id = {office.payroll} WHERE id = {secret}")
        .update()
        .await?;
    let first = attached(&app, &office, pia, contact, &pdf(40)).await?;
    assert_eq!(state(first).await?, ("filed".to_owned(), 1));
    let told = logged(a, "document.same_file_filed").await?;
    assert_eq!(told, [(secret, pia.id, json!({ "other_id": first }))]);

    // Now there is one she can open.
    let second = attached(&app, &office, pia, contact, &pdf(40)).await?;
    assert_eq!(state(second).await?, ("inbox".to_owned(), 0));
    let arriving = prop(&app, &office, pia, &page, "arriving").await;
    assert_eq!(arriving[0]["status"], "same_file", "{arriving}");
    let items = prop(&app, &office, pia, "/inbox", "items").await;
    assert_eq!(items[0]["sent_to"], "Ang Realty");
    // It is linked already, which is all she asked for.
    use_existing(&app, &office, pia, second, first)
        .await
        .assert_redirect_to(format!("/documents/{first}"));
    assert_eq!(state(first).await?, ("filed".to_owned(), 1));
    assert_eq!(prop(&app, &office, pia, &page, "arriving").await, json!([]));

    // On another Contact's page, the Link is what she came for.
    let bank = fixtures::contact(a, "Bank of the South", None, jose.id).await?;
    let third = attached(&app, &office, pia, bank, &pdf(40)).await?;
    db::query!("DELETE FROM folder_grants WHERE folder_id = {office.contracts}")
        .delete()
        .await?;
    fixtures::grant_person(a, office.contracts, pia.id, "view").await?;
    use_existing(&app, &office, pia, third, first)
        .await
        .assert_forbidden();
    assert_eq!(state(third).await?.0, "inbox");
    assert_eq!(
        prop(&app, &office, pia, "/inbox", "waiting").await,
        json!(1)
    );
    db::query!(
        "UPDATE folder_grants SET level = 'contribute' WHERE folder_id = {office.contracts}"
    )
    .update()
    .await?;
    use_existing(&app, &office, pia, third, first)
        .await
        .assert_redirect_to(format!("/documents/{first}"));
    assert_eq!(state(first).await?.1, 2);
    assert_eq!(logged(a, "document.linked").await?.len(), 3);
    Ok(())
}

/// With no room for the Link the item stays, and the person reads why. On a
/// Project's page the Link is to the Project.
#[laravel::test]
async fn a_link_that_does_not_fit_is_said(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, pia, jose) = (office.pair.a.company, &office.pia, &office.jose);
    let lease = official(a, office.contracts, "Lease", jose.id, 'c').await?;
    for n in 0..50 {
        let contact = fixtures::contact(a, &format!("Supplier {n}"), None, jose.id).await?;
        db::query!(
            "INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, created_by)
             SELECT {a}, new_ulid(), {lease}, t.id, {contact}, {jose.id}
             FROM link_types t WHERE t.company_id = {a} AND t.name = 'About'"
        )
        .insert()
        .await?;
    }
    let project = fixtures::project(a, "Makati fit-out", None, None, jose.id).await?;
    let mine = item(a, pia, "Scan", 'c').await?;
    db::query!(
        "INSERT INTO upload_attachments (company_id, upload_id, document_type_id, folder_id, link_type_id, project_id)
         SELECT {a}, u.id, y.id, {office.contracts}, t.id, {project}
         FROM uploads u, link_types t, document_types y
         WHERE u.document_id = {mine} AND t.company_id = {a} AND t.name = 'About'
           AND y.company_id = {a} AND y.preset_key = 'contract'"
    )
    .insert()
    .await?;

    use_existing(&app, &office, pia, mine, lease)
        .await
        .assert_invalid_messages(&[("id", TOO_MANY)]);
    assert_eq!(state(mine).await?.0, "inbox");
    let items = prop(&app, &office, pia, "/inbox", "items").await;
    assert_eq!(items[0]["sent_to"], "Makati fit-out");

    db::query!("DELETE FROM document_links WHERE id = (SELECT min(id) FROM document_links WHERE company_id = {a})")
        .delete()
        .await?;
    use_existing(&app, &office, pia, mine, lease)
        .await
        .assert_redirect_to(format!("/documents/{lease}"));
    let linked: Option<i64> = db::query!(
        "SELECT count(*) FROM document_links WHERE document_id = {lease} AND project_id = {project}"
    )
    .scalar()
    .await?;
    assert_eq!(linked, Some(1));
    Ok(())
}

/// Linked there through a duplicate that was merged since (D-225), it needs
/// no second Link.
#[laravel::test]
async fn a_link_through_a_duplicate_is_there_already(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, pia, jose) = (office.pair.a.company, &office.pia, &office.jose);
    let link = async |document: Ulid, contact: Option<Ulid>, project: Option<Ulid>| {
        db::query!(
            "INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, project_id, created_by)
             SELECT {a}, new_ulid(), {document}, t.id, {contact}, {project}, {jose.id}
             FROM link_types t WHERE t.company_id = {a} AND t.name = 'About'"
        )
        .insert()
        .await
    };
    let [kept, twin] = [
        fixtures::contact(a, "Ang Realty", None, jose.id).await?,
        fixtures::contact(a, "Realty of Ang", None, jose.id).await?,
    ];
    let [stays, goes] = [
        fixtures::project(a, "Makati fit-out", None, None, jose.id).await?,
        fixtures::project(a, "Fit-out, Makati", None, None, jose.id).await?,
    ];
    db::query!(
        "UPDATE contacts SET merged_into = {kept}, deleted_at = now(), deleted_by = {jose.id} WHERE id = {twin}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE projects SET merged_into = {stays}, deleted_at = now(), deleted_by = {jose.id} WHERE id = {goes}"
    )
    .update()
    .await?;
    for (n, contact, project, name) in [
        ('c', Some(twin), None, "Ang Realty"),
        ('d', None, Some(goes), "Makati fit-out"),
    ] {
        let lease = official(a, office.contracts, "Lease", jose.id, n).await?;
        link(lease, contact, project).await?;
        let mine = item(a, pia, "Scan", n).await?;
        db::query!(
            "INSERT INTO upload_attachments (company_id, upload_id, document_type_id, folder_id, link_type_id, contact_id, project_id)
             SELECT {a}, u.id, y.id, {office.contracts}, t.id, {contact}, {project}
             FROM uploads u, link_types t, document_types y
             WHERE u.document_id = {mine} AND t.company_id = {a} AND t.name = 'About'
               AND y.company_id = {a} AND y.preset_key = 'contract'"
        )
        .insert()
        .await?;
        let items = prop(&app, &office, pia, "/inbox", "items").await;
        assert_eq!(items[0]["sent_to"], name);
        use_existing(&app, &office, pia, mine, lease)
            .await
            .assert_redirect_to(format!("/documents/{lease}"));
        assert_eq!(state(lease).await?.1, 1);
    }
    assert!(logged(a, "document.linked").await?.is_empty());
    Ok(())
}

/// What the sender could not use instead holds nothing back: a copy in
/// Trash, a Version in Trash, and a Draft where they have View alone.
#[laravel::test(app = app_with_storage)]
async fn only_what_can_be_used_holds_a_file_back(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, pia, jose) = (office.pair.a.company, &office.pia, &office.jose);
    let contact = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let plans = fixtures::folder(a, None, "Plans", true).await?;
    fixtures::grant_person(a, plans, pia.id, "view").await?;
    let sha256 = |content: &[u8]| hex::encode(Sha256::digest(content));
    let there = async |folder: Ulid, content: &[u8]| -> laravel::Result<(Ulid, Ulid)> {
        let document = fixtures::document(a, "There", jose.id).await?;
        fixtures::file(a, document, folder).await?;
        let version = version_of(a, document, jose.id, &sha256(content)).await?;
        Ok((document, version))
    };
    let trashed = there(office.contracts, &pdf(41)).await?.0;
    trash_document(a, trashed, jose.id).await?;
    let (document, old) = there(office.contracts, &pdf(42)).await?;
    version(a, document, jose.id, 'd').await?;
    trash_version(a, old, jose.id).await?;
    let (_, draft) = there(plans, &pdf(43)).await?;
    for size in [41, 42, 43] {
        let sent = attached(&app, &office, pia, contact, &pdf(size)).await?;
        assert_eq!(state(sent).await?.0, "filed", "{size}");
    }

    // The Draft becomes Official, which she can open.
    let (_, other) = there(plans, &pdf(44)).await?;
    for version in [draft, other] {
        db::query!("UPDATE version_states SET state = 'official' WHERE version_id = {version}")
            .update()
            .await?;
    }
    let sent = attached(&app, &office, pia, contact, &pdf(44)).await?;
    assert_eq!(state(sent).await?.0, "inbox");
    Ok(())
}

/// A new Version with a file that is elsewhere too is told to those who
/// manage that Folder, as a new Document is.
#[laravel::test(app = app_with_storage)]
async fn a_version_filed_again_is_told_to_managers(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, pia, jose) = (office.pair.a.company, &office.pia, &office.jose);
    let contact = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let there = attached(&app, &office, jose, contact, &pdf(40)).await?;
    let (lease, _) = draft(a, office.contracts, "Lease", jose.id, 'c').await?;
    for content in [41, 40] {
        let upload = sent(a, pia, "New.pdf", &pdf(content), Some(lease)).await?;
        app.job(scan(a, upload)).await.assert_succeeded();
    }
    assert_eq!(
        logged(a, "document.same_file_filed").await?,
        [(there, pia.id, json!({ "other_id": lease }))]
    );
    Ok(())
}

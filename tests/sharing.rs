//! Share links (W12.1, D-248): what someone without an account sees of one
//! Document, for as long as whoever made the link could still share it.

mod support;

use std::io::Write;
use std::net::{IpAddr, Ipv4Addr};

use app::abilities;
use app::activity::{DOWNLOAD_NOT_LOGGED, Origin, VIEW_NOT_LOGGED};
use app::models::User;
use app::serving;
use app::sharing::{
    self, By, CLOSED, MOST, NOT_CHECKED, NOT_OFFICIAL, NOTHING_TO_SEE, TOO_MANY, WRONG_PASSWORD,
};
use app::storage::{Folder, Storage};
use app::tenancy;
use app::testing::{fixtures, reentered, same_text};
use app::trash::{self, Category};
use app::viruses::INFECTED;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};
use support::storage::{app_with_storage, storage_running, stored};
use support::trash::{filed, lease, trash_document};

const TYPED: &str = "Notaryo Santos";
/// A link nobody ever made.
const NEVER: &str = "/shared/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// Working in company A with the password just typed.
fn confirmed(office: &Office) -> Value {
    let mut session = in_a(office);
    session["reentry.confirmed_at"] = json!(laravel::now().timestamp().as_second());
    session
}

/// Change what a trigger protects, whatever way it came to be so.
async fn run(sql: String) -> laravel::Result<()> {
    let sql = format!(
        "SET LOCAL session_replication_role = replica; {sql}; SET LOCAL session_replication_role = origin"
    );
    db::transaction(async |tx| {
        tx.query(db::AssertSqlSafe(sql.clone()))
            .unprepared()
            .await
            .map(|_| ())
    })
    .await
}

/// A link to Version 1, for 7 days, that gives no file.
fn for_santos() -> Value {
    json!({ "version": 1, "for_whom": TYPED, "days": 7 })
}

async fn share(
    app: &Application,
    office: &Office,
    user: &User,
    document: Ulid,
    typed: Value,
) -> TestResponse {
    app.post(format!("/documents/{document}/share-links"))
        .acting_as(user)
        .with_session(confirmed(office))
        .json(typed)
        .await
}

/// Make one that has to be made, and give its path.
async fn made(
    app: &Application,
    office: &Office,
    user: &User,
    document: Ulid,
    typed: Value,
) -> String {
    let page = app
        .post(format!("/documents/{document}/share-links"))
        .acting_as(user)
        .with_session(confirmed(office))
        .follow_redirects()
        .json(typed)
        .await;
    page.assert_ok();
    // That page is the one time it is shown.
    let again = app
        .get(format!("/documents/{document}"))
        .acting_as(user)
        .with_cookies_from(&page)
        .await;
    again.assert_ok();
    assert_eq!(
        again.assert_inertia().prop("new_link"),
        Some(&Value::Null),
        "it is shown twice"
    );
    let link = page.assert_inertia().prop("new_link").cloned();
    let link = link.as_ref().and_then(Value::as_str).expect("the link");
    let at = link.find("/shared/").expect("its path");
    assert_eq!(link[at..].len(), "/shared/".len() + 40);
    link[at..].to_owned()
}

/// What the Document's page says of its links.
async fn listed(app: &Application, office: &Office, user: &User, document: Ulid) -> Value {
    let page = app
        .get(format!("/documents/{document}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page.assert_inertia()
        .prop("sharing")
        .cloned()
        .unwrap_or(Value::Null)
}

async fn state(app: &Application, path: &str) -> String {
    let page = app.get(path).await;
    let state = page.assert_inertia().prop("state").cloned();
    let state = state.as_ref().and_then(Value::as_str).expect("a state");
    let status = if state == "gone" { 404 } else { 200 };
    page.assert_status(status);
    state.to_owned()
}

/// The entries of what people outside did: the action, the Version, whether
/// it says where from, and whom the link is for. None names who it was.
async fn outside(company: Ulid) -> laravel::Result<Vec<(String, i32, Value)>> {
    db::query!(
        "SELECT l.action, l.version, p.payload::text AS payload FROM activity_log l
         JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND l.action IN ('document.link_opened', 'document.link_downloaded')
           AND l.actor_id IS NULL AND l.ip IS NOT NULL AND l.device IS NOT NULL
         ORDER BY l.id"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        let payload: String = row.try_get("payload")?;
        let action: String = row.try_get("action")?;
        Ok((
            action.replace("document.link_", ""),
            row.try_get("version")?,
            serde_json::from_str(&payload)?,
        ))
    })
    .collect()
}

/// Say that the Version's only page is there to be seen, with `content` in
/// storage.
async fn previewed(company: Ulid, version: Ulid, content: &[u8]) -> laravel::Result<()> {
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(content)?;
    let folder = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let key = storage
        .put_derived((&folder, version), file.path(), "image/png")
        .await?;
    let (id, size) = (str::ulid(), i64::try_from(content.len())?);
    db::query!(
        "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, media_type, size_bytes, page)
         VALUES ({company}, {id}, {version}, 'preview', {key}, repeat('c', 64), 'image/png', {size}, 1)"
    )
    .insert()
    .await?;
    db::query!("INSERT INTO previews (company_id, version_id, pages, ready) VALUES ({company}, {version}, 1, 1)")
        .insert()
        .await?;
    Ok(())
}

/// The Version 1 of a Document that is Official from now on.
async fn official(document: Ulid) -> laravel::Result<Ulid> {
    let version: Option<Ulid> =
        db::query!("SELECT id FROM versions WHERE document_id = {document} AND number = 1")
            .scalar()
            .await?;
    let version = version.expect("Version 1");
    db::query!("UPDATE version_states SET state = 'official' WHERE version_id = {version}")
        .update()
        .await?;
    Ok(version)
}

#[laravel::test(app = app_with_storage)]
async fn someone_outside_looks_or_downloads(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    fixtures::sharing(a, "manage").await?;
    let document = stored(a, office.contracts, maria.id, b"%PDF-1.7 the deed").await?;
    let version = official(document).await?;
    previewed(a, version, b"a picture of the deed").await?;

    let look = made(&app, &office, maria, document, for_santos()).await;
    // It is shown once, and only its hash is kept.
    let again = app
        .get(format!("/documents/{document}"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .await;
    assert_eq!(again.assert_inertia().prop("new_link"), Some(&Value::Null));
    let kept: Option<String> = db::query!(
        "SELECT (SELECT json_agg(k)::text FROM share_links k) || (SELECT json_agg(l)::text FROM activity_log l)
                || (SELECT json_agg(p)::text FROM activity_payloads p)"
    )
    .scalar()
    .await?;
    assert!(!kept.expect("rows").contains(&look["/shared/".len()..]));
    assert_eq!(
        logged(a, "document.shared").await?,
        [(
            document,
            maria.id,
            json!({ "number": 1, "for": TYPED, "days": 7, "download": false, "password": false })
        )]
    );

    // It works for exactly the days it says.
    let lasts: Option<i64> =
        db::query!("SELECT extract(epoch FROM expires_at - created_at)::bigint FROM share_links")
            .scalar()
            .await?;
    assert_eq!(lasts, Some(7 * 86_400));

    // Opening it is one entry for each browser and 10 minutes, with the
    // pages they turn to in that time.
    let opened = app.get(&look).await;
    opened
        .assert_ok()
        .assert_header("x-robots-tag", "noindex, nofollow");
    let shown = opened.assert_inertia().prop("shared").cloned();
    let mut shown = shown.expect("what is shared");
    assert_eq!(shown["preview"]["ready"], json!(1));
    for part in ["preview", "until", "size"] {
        shown.as_object_mut().expect("fields").remove(part);
    }
    assert_eq!(
        shown,
        json!({
            "company": "Dela Cruz Trading", "by": maria.name, "title": "Deed of sale",
            "name": "Deed, Peña.pdf", "media_type": "application/pdf", "download": false,
        })
    );
    let entry = |what: &str| (what.to_owned(), 1, json!({ "for": TYPED }));
    assert_eq!(outside(a).await?, [entry("opened")]);
    let page = app
        .get(format!("{look}/pages/1"))
        .with_cookies_from(&opened)
        .await;
    page.assert_ok()
        .assert_header("content-type", "image/png")
        .assert_header("content-security-policy", "sandbox; default-src 'none'");
    assert_eq!(page.text(), "a picture of the deed");
    app.get(format!("{look}/pages/2"))
        .with_cookies_from(&opened)
        .await
        .assert_not_found();
    assert_eq!(outside(a).await?, [entry("opened")]);
    // Another browser; and one that asks for a page without the link's own.
    app.get(&look).await.assert_ok();
    app.get(format!("{look}/pages/1")).await.assert_ok();
    assert_eq!(outside(a).await?.len(), 3);
    app.travel(10.minutes());
    app.get(&look).with_cookies_from(&opened).await.assert_ok();
    assert_eq!(outside(a).await?.len(), 4);

    // It gives no file; one that does is an entry for each time.
    app.get(format!("{look}/download")).await.assert_not_found();
    assert_eq!(outside(a).await?.len(), 4);
    let mut typed = for_santos();
    typed["download"] = json!(true);
    let take = made(&app, &office, maria, document, typed).await;
    for _ in 0..2 {
        let file = app.get(format!("{take}/download")).await;
        file.assert_ok()
            .assert_header("content-security-policy", "sandbox; default-src 'none'");
        assert_eq!(file.text(), "%PDF-1.7 the deed");
    }
    assert_eq!(
        outside(a).await?[4..],
        [entry("downloaded"), entry("downloaded")]
    );

    // One that ends while its file is on the way gives nothing any more.
    let opened = sharing::open(&take["/shared/".len()..]).await?;
    let opened = opened.expect("it works");
    let storage = laravel::config().section::<Storage>().clone();
    let origin = Origin::new(IpAddr::V4(Ipv4Addr::LOCALHOST), "curl/8.0");
    sharing::set(&reentered(), a, maria.id, By::Nobody).await?;
    let file = serving::shared(&storage, &opened, &origin).await;
    assert_eq!(file.err().expect("refused").status(), 404);
    let page = serving::shared_page(&storage, &opened, str::ulid(), 1, &origin).await;
    assert_eq!(page.err().expect("refused").status(), 404);
    sharing::set(&reentered(), a, maria.id, By::Manage).await?;
    assert_eq!(outside(a).await?.len(), 6);

    // What cannot be written down is not given.
    db::query!("REVOKE INSERT ON activity_log FROM recordant_app")
        .statement()
        .await?;
    app.get(&take)
        .await
        .assert_status(503)
        .assert_see(VIEW_NOT_LOGGED);
    let page = app.get(format!("{take}/pages/1")).await;
    page.assert_status(503);
    assert!(!page.text().contains("a picture"));
    let file = app.get(format!("{take}/download")).await;
    file.assert_status(503).assert_see(DOWNLOAD_NOT_LOGGED);
    assert!(!file.text().contains("the deed"));
    Ok(())
}

#[laravel::test]
async fn who_may_share_is_what_the_company_set(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let (maria, jose, vera) = (&office.pair.both, &office.jose, &office.vera);
    let (document, ..) = lease(&office);
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;
    let secret = fixtures::document(a, "Warning letter", jose.id).await?;
    fixtures::file(a, secret, office.personnel).await?;
    fixtures::version(a, secret, jose.id).await?;
    official(secret).await?;
    // Pia adds to the Confidential folder, and manages nothing.
    fixtures::grant_person(a, office.personnel, office.pia.id, "contribute").await?;
    // The other company's setting is its own.
    fixtures::sharing(b, "contribute").await?;

    // (who, which, nobody, manage, contribute)
    let answers = [
        ("Maria, who manages", maria, document, [403, 302, 302]),
        ("Jose, who contributes", jose, document, [403, 403, 302]),
        ("Vera, who looks", vera, document, [403, 403, 403]),
        ("Jose, who manages it", jose, secret, [403, 302, 302]),
        ("Pia, who contributes", &office.pia, secret, [403, 403, 403]),
        ("Maria, an admin", maria, secret, [404, 404, 404]),
    ];
    for (at, by) in ["nobody", "manage", "contribute"].into_iter().enumerate() {
        fixtures::sharing(a, by).await?;
        for (who, user, which, wanted) in &answers {
            share(&app, &office, user, *which, for_santos())
                .await
                .assert_status(wanted[at]);
            let page = app
                .get(format!("/documents/{which}"))
                .acting_as(*user)
                .with_session(in_a(&office))
                .await;
            if wanted[at] == 404 {
                page.assert_not_found();
                continue;
            }
            let shown = page.assert_inertia().prop("sharing").cloned();
            let may = shown.as_ref().is_some_and(|shown| shown["may"] == true);
            assert_eq!(may, wanted[at] == 302, "{who} with {by}");
        }
        // Where nobody may, what the Folder would let them do is no reason.
        assert_eq!(
            refused("folder:manage").await?.is_empty(),
            by == "nobody",
            "with {by}"
        );
    }
    let theirs = office.pair.b.documents[office.pair.b.documents.len() - 1];
    share(&app, &office, maria, theirs, for_santos())
        .await
        .assert_not_found();

    // The password is asked for again.
    app.post(format!("/documents/{document}/share-links"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .json(for_santos())
        .await
        .assert_invalid(&["reentry"]);

    // Whoever may not download may not share either.
    let role = fixtures::role(a, "Reader", &["use"]).await?;
    fixtures::grant_role(a, office.contracts, "Reader", "manage").await?;
    db::query!(
        "UPDATE memberships SET role_id = {role} WHERE company_id = {a} AND user_id = {jose.id}"
    )
    .update()
    .await?;
    share(&app, &office, jose, document, for_santos())
        .await
        .assert_forbidden();
    assert_eq!(listed(&app, &office, jose, document).await["may"], false);
    Ok(())
}

#[laravel::test]
async fn one_that_does_not_work_is_like_one_that_never_was(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let (document, version, _) = lease(&office);
    fixtures::sharing(a, "contribute").await?;
    let mut typed = for_santos();
    typed["download"] = json!(true);
    typed["password"] = json!("eight letters");
    let path = made(&app, &office, jose, document, typed).await;
    assert_eq!(state(&app, &path).await, "password");

    let never = NEVER;
    let like_never = |page: &TestResponse, path: &str| {
        let token = path.trim_start_matches("/shared/");
        same_text(page).replace(token, "TOKEN")
    };
    let nothing = app.get(never).await;
    nothing.assert_status(404);
    let nothing = like_never(&nothing, never);
    assert!(!nothing.contains("Dela Cruz"));

    let (jose, contracts) = (jose.id, office.contracts);
    let id: Option<Ulid> = db::query!("SELECT id FROM share_links").scalar().await?;
    let id = id.expect("the link");
    let viewer: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {a} AND name = 'Viewer'")
            .scalar()
            .await?;
    let viewer = viewer.expect("a role").to_string();
    let staff: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {a} AND name = 'Staff'")
            .scalar()
            .await?;
    let staff = staff.expect("a role").to_string();
    let link = format!("UPDATE share_links SET {{}} WHERE id = '{id}'");
    let company = format!("UPDATE companies SET {{}} WHERE id = '{a}'");
    let member =
        format!("UPDATE memberships SET {{}} WHERE company_id = '{a}' AND user_id = {jose}");
    let role = format!("UPDATE roles SET {{}} WHERE id = '{staff}'");
    let grant = format!(
        "UPDATE folder_grants SET {{}} WHERE company_id = '{a}' AND folder_id = '{contracts}'"
    );
    let filed = format!("UPDATE documents SET {{}} WHERE id = '{document}'");
    let state_of = format!("UPDATE version_states SET {{}} WHERE version_id = '{version}'");
    let left = format!("deactivated_at = now(), deactivated_by = {}", maria.id);
    let trashed = format!("trashed_at = now(), trashed_by = {jose}");
    let vault = fixtures::folder(a, None, "Vault", true).await?;
    let vault = format!("folder_id = '{vault}'");
    let contracts = format!("folder_id = '{contracts}'");
    let (as_viewer, as_staff) = (
        format!("role_id = '{viewer}'"),
        format!("role_id = '{staff}'"),
    );
    // What makes it stop, and what puts it back.
    for (why, of, stop, back) in [
        (
            "it expired",
            &link,
            "created_at = now() - interval '8 days', expires_at = now() - interval '1 minute'",
            "created_at = now(), expires_at = now() + interval '7 days'",
        ),
        (
            "the setting",
            &company,
            "share_links = 'manage'",
            "share_links = 'contribute'",
        ),
        (
            "turned off",
            &company,
            "share_links = 'nobody'",
            "share_links = 'contribute'",
        ),
        (
            "suspended",
            &company,
            "status = 'suspended', suspended_at = now()",
            "status = 'active', suspended_at = NULL",
        ),
        (
            "leaving",
            &company,
            "leaving_at = now()",
            "leaving_at = NULL",
        ),
        (
            "he left",
            &member,
            left.as_str(),
            "deactivated_at = NULL, deactivated_by = NULL",
        ),
        ("another role", &member, &as_viewer, &as_staff),
        (
            "no downloads",
            &role,
            "abilities = ARRAY['use']",
            "abilities = ARRAY['use', 'download']",
        ),
        (
            "he only looks",
            &grant,
            "level = 'view'",
            "level = 'contribute'",
        ),
        ("moved", &filed, &vault, &contracts),
        (
            "the Document in Trash",
            &filed,
            &trashed,
            "trashed_at = NULL, trashed_by = NULL",
        ),
        (
            "superseded",
            &state_of,
            "state = 'superseded'",
            "state = 'official'",
        ),
        (
            "withdrawn",
            &state_of,
            "state = 'withdrawn', reason = 'The wrong copy'",
            "state = 'official', reason = NULL",
        ),
        (
            "ended",
            &link,
            "ended_at = now(), for_whom = NULL",
            "ended_at = NULL, for_whom = 'Santos'",
        ),
    ] {
        // The routes have limits of their own, for one address and minute.
        app.travel(61.seconds());
        run(of.replace("{}", stop)).await?;
        let page = app.get(&path).await;
        assert_eq!(like_never(&page, &path), nothing, "{why}");
        page.assert_status(404);
        for part in ["download", "pages/1"] {
            let gone = app.get(format!("{path}/{part}")).await;
            gone.assert_status(404);
            let never = app.get(format!("{never}/{part}")).await;
            let (gone, never) = (like_never(&gone, &path), like_never(&never, NEVER));
            assert_eq!(gone, never, "{why}");
        }
        app.post(&path)
            .json(json!({ "password": "wrong password" }))
            .await
            .assert_redirect_to(path.clone());
        run(of.replace("{}", back)).await?;
        assert_eq!(state(&app, &path).await, "password", "after {why}");
    }
    assert_eq!(outside(a).await?, []);
    Ok(())
}

#[laravel::test]
async fn a_password_keeps_it_closed(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (document, ..) = lease(&office);
    fixtures::sharing(a, "manage").await?;
    let mut typed = for_santos();
    // The shortest there may be.
    typed["password"] = json!("8 titik!");
    made(&app, &office, maria, document, typed.clone()).await;
    typed["password"] = json!("ang aming lihim");
    let path = made(&app, &office, maria, document, typed.clone()).await;
    let other = made(&app, &office, maria, document, typed).await;
    let kept: Option<String> =
        db::query!("SELECT string_agg(k::text, '') || (SELECT string_agg(p::text, '') FROM activity_payloads p) FROM share_links k")
            .scalar()
            .await?;
    assert!(!kept.expect("rows").contains("lihim"));

    // Until it is typed, the page says nothing but that.
    let closed = app.get(&path).await;
    let page = closed.assert_inertia();
    assert_eq!(page.prop("state"), Some(&json!("password")));
    assert_eq!(page.prop("shared"), Some(&Value::Null));
    for said in ["Lease", "Dela Cruz", TYPED, maria.name.as_str()] {
        assert!(!closed.text().contains(said), "{said}");
    }
    for part in ["download", "pages/1"] {
        app.get(format!("{path}/{part}")).await.assert_not_found();
    }
    assert_eq!(outside(a).await?, []);

    let try_one = async |path: &str, password: &str| {
        app.post(path)
            .with_cookies_from(&closed)
            .json(json!({ "password": password }))
            .await
    };
    try_one(&path, "Ang aming lihim")
        .await
        .assert_invalid_messages(&[("password", WRONG_PASSWORD)]);
    assert_eq!(outside(a).await?, []);
    let right = try_one(&path, "ang aming lihim").await;
    right.assert_redirect_to(path.clone());
    let open = async |path: &str| {
        let page = app.get(path).with_cookies_from(&right).await;
        page.assert_inertia().prop("state").cloned()
    };
    assert_eq!(open(&path).await, Some(json!("open")));
    assert_eq!(outside(a).await?.len(), 1);
    // Neither for another browser, nor for another link.
    assert_eq!(state(&app, &path).await, "password");
    assert_eq!(open(&other).await, Some(json!("password")));

    // Ten wrong ones close it for everyone for 15 minutes, and that one alone.
    app.travel(2.minutes());
    for n in 0..10 {
        // The route has a limit of its own, for one address.
        if n == 5 {
            app.travel(2.minutes());
        }
        try_one(&other, "a guess at it")
            .await
            .assert_invalid_messages(&[("password", WRONG_PASSWORD)]);
    }
    app.travel(2.minutes());
    try_one(&other, "ang aming lihim")
        .await
        .assert_invalid_messages(&[("password", CLOSED)]);
    try_one(&path, "ang aming lihim")
        .await
        .assert_redirect_to(path.clone());
    app.travel(15.minutes());
    try_one(&other, "ang aming lihim")
        .await
        .assert_redirect_to(other.clone());
    Ok(())
}

#[laravel::test]
async fn what_cannot_be_shared_says_why(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (document, version, _) = lease(&office);
    fixtures::sharing(a, "manage").await?;
    let with = |field: &str, value: Value| {
        let mut typed = for_santos();
        typed[field] = value;
        typed
    };
    let wrong = async |typed: Value, field: &str, why: &str| {
        share(&app, &office, maria, document, typed)
            .await
            .assert_invalid_messages(&[(field, why)]);
    };
    wrong(with("version", json!(2)), "version", NOT_OFFICIAL).await;
    wrong(with("version", json!(9)), "version", NOT_OFFICIAL).await;
    wrong(
        with("for_whom", json!("  ")),
        "for_whom",
        "Say who it is for.",
    )
    .await;
    wrong(
        with("days", json!(8)),
        "days",
        "Choose how long the link works.",
    )
    .await;
    wrong(
        with("password", json!("seven77")),
        "password",
        "Use at least 8 characters, or leave it empty.",
    )
    .await;
    share(
        &app,
        &office,
        maria,
        document,
        with("for_whom", json!("é".repeat(101))),
    )
    .await
    .assert_invalid(&["for_whom"]);

    // A file we show nothing of can still be given.
    db::query!("INSERT INTO previews (company_id, version_id, pages, problem) VALUES ({a}, {version}, 0, 'kind')")
        .insert()
        .await?;
    wrong(for_santos(), "download", NOTHING_TO_SEE).await;
    let path = made(
        &app,
        &office,
        maria,
        document,
        with("download", json!(true)),
    )
    .await;

    // One that nobody could check, or with a virus found later, cannot.
    run(format!(
        "UPDATE original_files SET unchecked = 'unfinished' WHERE version_id = '{version}'"
    ))
    .await?;
    wrong(with("download", json!(true)), "version", NOT_CHECKED).await;
    run(format!(
        "UPDATE original_files SET unchecked = NULL WHERE version_id = '{version}'"
    ))
    .await?;
    db::query!(
        "INSERT INTO unlockings (company_id, version_id, state, reason, asked_by, virus) VALUES ({a}, {version}, 'failed', 'virus', {maria.id}, 'Eicar')"
    )
    .insert()
    .await?;
    wrong(with("download", json!(true)), "version", INFECTED).await;
    app.get(format!("{path}/download")).await.assert_status(503);
    app.get(&path)
        .await
        .assert_inertia()
        .equals("shared.download", false);
    db::query!("DELETE FROM unlockings").delete().await?;

    // Twenty that work, and no more; one that is over makes room.
    db::query!(
        "INSERT INTO share_links (company_id, id, version_id, user_id, for_whom, token_hash, may_download, expires_at)
         SELECT {a}, new_ulid(), {version}, {maria.id}, 'No. ' || n, encode(sha256(n::text::bytea), 'hex'), true, now() + interval '1 day'
         FROM generate_series(2, {MOST}) n"
    )
    .insert()
    .await?;
    wrong(with("download", json!(true)), "for_whom", TOO_MANY).await;
    let brought_back = db::query!(
        "UPDATE share_links SET created_at = now() - interval '2 days', expires_at = now() - interval '1 day' WHERE for_whom = 'No. 2'"
    )
    .update()
    .await;
    assert!(brought_back.is_err(), "a link only ends");
    Ok(())
}

#[laravel::test]
async fn each_sees_the_links_they_may_and_ends_them(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria, jose) = (office.pair.a.company, &office.pair.both, &office.jose);
    let (document, ..) = lease(&office);
    let names = |shown: &Value| -> Vec<String> {
        shown["links"]
            .as_array()
            .map(|links| {
                links
                    .iter()
                    .map(|link| format!("{} {}", link["for_whom"], link["state"]).replace('"', ""))
                    .collect()
            })
            .unwrap_or_default()
    };
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    // Off, and none there: nobody is told of it.
    assert_eq!(listed(&app, &office, maria, document).await, Value::Null);
    fixtures::sharing(a, "contribute").await?;
    let hers = made(&app, &office, maria, document, for_santos()).await;
    let mut typed = for_santos();
    typed["for_whom"] = json!("The bank");
    // Only the page of its own Document shows a new one.
    let other = filed(a, office.contracts, "Another", maria.id).await?;
    let sent = share(&app, &office, maria, document, for_santos()).await;
    let elsewhere = app
        .get(format!("/documents/{other}"))
        .acting_as(maria)
        .with_cookies_from(&sent)
        .await;
    elsewhere.assert_ok();
    assert_eq!(
        elsewhere.assert_inertia().prop("new_link"),
        Some(&Value::Null)
    );
    run(format!("DELETE FROM share_links WHERE id = (SELECT max(id) FROM share_links WHERE company_id = '{a}')")).await?;
    let his = made(&app, &office, jose, document, typed).await;
    // Past the start of its ten minutes, which is not when it was opened.
    let into = laravel::now().timestamp().as_second() % 600;
    app.travel((300 + 600 - into).seconds());
    let before = laravel::now().timestamp().as_second();
    app.get(&his).await.assert_ok();

    let all = listed(&app, &office, maria, document).await;
    assert_eq!(names(&all), ["The bank works", "Notaryo Santos works"]);
    // One past its time stays there, and says so.
    let whose = format!("WHERE company_id = '{a}' AND for_whom = 'The bank'");
    let past = "created_at = now() - interval '2 days', expires_at = now() - interval '1 day'";
    run(format!("UPDATE share_links SET {past} {whose}")).await?;
    let late = listed(&app, &office, maria, document).await;
    assert_eq!(names(&late), ["Notaryo Santos works", "The bank expired"]);
    let still = "created_at = now() + interval '1 minute', expires_at = now() + interval '1 day'";
    run(format!("UPDATE share_links SET {still} {whose}")).await?;
    assert_eq!(all["links"][0]["by"], json!(jose.name));
    assert_eq!(all["links"][0]["opened"], json!(1));
    let when = all["links"][0]["opened_at"].as_str().expect("a time");
    let when = when.parse::<Timestamp>()?.as_second();
    assert!((before..before + 60).contains(&when), "{when} {before}");
    assert_eq!(all["links"][1]["opened_at"], Value::Null);
    let own = listed(&app, &office, jose, document).await;
    assert_eq!(names(&own), ["The bank works"]);
    assert_eq!(
        listed(&app, &office, &office.vera, document).await,
        Value::Null
    );
    // Whoever only adds to the Folder reads that it was shared, and not who
    // opened it.
    let entries = async |user: &User| {
        let page = app
            .get(format!("/documents/{document}"))
            .acting_as(user)
            .with_session(in_a(&office))
            .await;
        page.assert_inertia()
            .prop("activity")
            .cloned()
            .unwrap_or_default()
            .to_string()
    };
    let (he_reads, she_reads) = (entries(jose).await, entries(maria).await);
    assert!(
        he_reads.contains("made a share link for The bank to v1, for 7 days"),
        "{he_reads}"
    );
    assert!(!he_reads.contains("opened v1"));
    assert!(she_reads.contains("Someone with the share link for The bank opened v1"));

    // It stops with the setting, which leaves them there to be ended.
    fixtures::sharing(a, "manage").await?;
    assert_eq!(
        names(&listed(&app, &office, maria, document).await),
        ["The bank stopped", "Notaryo Santos works"]
    );
    let id = |shown: &Value, at: usize| -> Ulid {
        shown["links"][at]["id"]
            .as_str()
            .and_then(|id| id.parse().ok())
            .expect("an id")
    };
    let end = async |user: &User, document: Ulid, link: Ulid| {
        app.delete(format!("/documents/{document}/share-links/{link}"))
            .acting_as(user)
            .with_session(in_a(&office))
            .await
    };
    let (bank, santos) = (id(&all, 0), id(&all, 1));
    end(jose, document, santos).await.assert_not_found();
    end(&office.vera, document, bank).await.assert_not_found();
    end(maria, office.pair.a.documents[0], bank)
        .await
        .assert_not_found();
    end(maria, document, bank).await.assert_redirect();
    end(maria, document, bank).await.assert_not_found();
    fixtures::sharing(a, "contribute").await?;
    assert_eq!(state(&app, &his).await, "gone");
    assert_eq!(state(&app, &hers).await, "open");
    assert_eq!(
        logged(a, "document.link_ended").await?,
        [(
            document,
            maria.id,
            json!({ "number": 1, "for": "The bank" })
        )]
    );
    // Whom it was for is in the log alone, where it can be erased.
    let kept: Option<i64> =
        db::query!("SELECT count(*) FROM share_links WHERE for_whom = 'The bank'")
            .scalar()
            .await?;
    assert_eq!(kept, Some(0));

    // After a restore from backup every one is ended.
    let backup = laravel::now().timestamp();
    assert_eq!(sharing::end_all(a, backup - 1.hour()).await?, 0);
    assert_eq!(state(&app, &hers).await, "open", "made since the backup");
    assert_eq!(sharing::end_all(a, backup).await?, 1);
    assert_eq!(state(&app, &hers).await, "gone");
    let said: Option<String> = db::query!(
        "SELECT p.payload::text FROM activity_log l JOIN activity_payloads p ON p.entry_id = l.id
         WHERE l.company_id = {a} AND l.action = 'company.share_links_ended' AND l.actor_id IS NULL"
    )
    .scalar()
    .await?;
    assert_eq!(said.as_deref(), Some(r#"{"links": 1}"#));
    assert_eq!(sharing::end_all(a, backup).await?, 0);

    // They go with their Document, and who opened them too.
    let left = async || -> laravel::Result<Option<i64>> {
        db::query!(
            "SELECT (SELECT count(*) FROM share_links WHERE company_id = {a})
                  + (SELECT count(*) FROM share_link_openings WHERE company_id = {a})"
        )
        .scalar()
        .await
    };
    assert_eq!(left().await?, Some(5));
    trash_document(a, document, maria.id).await?;
    let (held, why) = (abilities::of(a, maria.id).await?, "Entered twice");
    let as_what = Category::CleanUp;
    trash::delete_document(&reentered(), a, maria.id, held, document, as_what, why).await?;
    assert_eq!(left().await?, Some(0));
    Ok(())
}

#[laravel::test]
async fn an_admin_says_who_may(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let set = async |user: &User, by: &str, session: Value| {
        app.post("/company-settings/sharing")
            .acting_as(user)
            .with_session(session)
            .json(json!({ "by": by }))
            .await
    };
    set(&office.jose, "manage", confirmed(&office))
        .await
        .assert_forbidden();
    set(maria, "everyone", confirmed(&office))
        .await
        .assert_invalid(&["by"]);
    set(maria, "manage", in_a(&office))
        .await
        .assert_invalid(&["reentry"]);
    for _ in 0..2 {
        set(maria, "manage", confirmed(&office))
            .await
            .assert_redirect_to("/company-settings");
    }
    let page = app
        .get("/company-settings")
        .acting_as(maria)
        .with_session(in_a(&office))
        .await;
    page.assert_inertia()
        .equals("settings.share_links", "manage");
    let entries: Vec<_> = logged_about_company(a, "company.sharing_changed").await?;
    assert_eq!(
        entries,
        [(maria.id, json!({ "old": "nobody", "new": "manage" }))]
    );
    let theirs: Option<String> =
        db::query!("SELECT share_links FROM companies WHERE id = {office.pair.b.company}")
            .scalar()
            .await?;
    assert_eq!(theirs.as_deref(), Some("nobody"));
    // Turned off, on the page too.
    set(maria, "nobody", confirmed(&office))
        .await
        .assert_redirect_to("/company-settings");
    let entries = logged_about_company(a, "company.sharing_changed").await?;
    assert_eq!(entries[1].1, json!({ "old": "manage", "new": "nobody" }));
    // The check in the function, past the page's own.
    let not_his = sharing::set(&reentered(), a, office.jose.id, sharing::By::Nobody).await;
    assert!(not_his.is_err(), "an admin alone");
    Ok(())
}

async fn logged_about_company(company: Ulid, action: &str) -> laravel::Result<Vec<(i64, Value)>> {
    db::query!(
        "SELECT l.actor_id, p.payload::text AS payload FROM activity_log l
         JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND l.action = {action} ORDER BY l.id"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        let payload: String = row.try_get("payload")?;
        Ok((row.try_get("actor_id")?, serde_json::from_str(&payload)?))
    })
    .collect()
}

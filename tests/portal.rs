//! The client portal (W12.2, D-250): how someone outside a company gets in,
//! what they see of a Folder opened to them, what they can send, and that
//! none of it reaches further.

mod support;

use app::access::{self, Level, Via};
use app::invitations;
use app::jobs::ScanUpload;
use app::links::To;
use app::mail::{PortalAsked, PortalInvitation, PortalOpened};
use app::models::User;
use app::portal;
use app::requests;
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::hash::Password;
use laravel::mail;
use laravel::queue;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office};
use support::storage::{app_with_storage, pdf, put_part, storage_running, stored};
use support::trash::filed;

const PASSWORD: &str = "a quiet harbour in Iloilo";
const LIST: &str = "/people/outside";

/// Working in company A with the password just typed.
fn confirmed(office: &Office) -> Value {
    let mut session = in_a(office);
    session["reentry.confirmed_at"] = json!(laravel::now().timestamp().as_second());
    session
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
        .with_session(confirmed(office))
        .json(body)
        .await
}

/// A page or a file, as someone outside who works for nobody.
async fn visit(app: &Application, user: &User, uri: &str) -> TestResponse {
    app.get(uri).acting_as(user).await
}

async fn prop(app: &Application, office: &Office, user: &User, uri: &str, name: &str) -> Value {
    let page = app
        .get(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

fn shown(page: &TestResponse, name: &str) -> Value {
    page.assert_ok();
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

fn text_of(list: &Value, key: &str) -> Vec<String> {
    list.as_array()
        .expect("a list")
        .iter()
        .map(|one| one[key].as_str().unwrap_or("-").to_owned())
        .collect()
}

/// Nina, a client, who is outside company A.
struct Client {
    user: User,
    person: Ulid,
}

async fn client(office: &Office) -> laravel::Result<Client> {
    let user = fixtures::user("Nina Uy", "nina@client.test").await?;
    let person = fixtures::outside(office.pair.a.company, &user, office.pair.both.id).await?;
    Ok(Client { user, person })
}

/// The path of the link in the last invitation.
fn link(mail: &mail::MailFake) -> String {
    let queued = mail.queued::<PortalInvitation>();
    let url = &queued.last().expect("an invitation").mailable().url;
    let at = url.find("/portal/invitations/").expect("its path");
    url[at..].to_owned()
}

async fn person(email: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> = db::query!("SELECT id FROM outside_people WHERE email = {email}")
        .scalar()
        .await?;
    Ok(id.expect("someone outside"))
}

/// Make Version 1 of a filed Document Official.
async fn official(document: Ulid) -> laravel::Result<()> {
    db::query!(
        "UPDATE version_states s SET state = 'official' FROM versions v
         WHERE v.id = s.version_id AND v.document_id = {document} AND v.number = 1"
    )
    .update()
    .await?;
    Ok(())
}

#[laravel::test]
async fn an_admin_invites_and_the_link_lets_one_person_in_once(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria, jose) = (office.pair.a.company, &office.pair.both, &office.jose);
    let mail = mail::fake();
    let nina = json!({ "name": "Nina Uy", "email": "Nina@Client.test" });

    // Only an admin, and only with the password.
    post(&app, &office, jose, LIST, nina.clone())
        .await
        .assert_forbidden();
    app.post(LIST)
        .acting_as(maria)
        .with_session(in_a(&office))
        .json(nina.clone())
        .await
        .assert_invalid(&["reentry"]);
    // Nobody who works there, and nobody twice.
    let works = json!({ "name": "Jose", "email": jose.email });
    post(&app, &office, maria, LIST, works)
        .await
        .assert_invalid(&["email"]);
    assert!(mail.queued::<PortalInvitation>().is_empty());
    post(&app, &office, maria, LIST, nina.clone())
        .await
        .assert_redirect_to(LIST);
    post(&app, &office, maria, LIST, nina)
        .await
        .assert_invalid(&["email"]);
    let person = person("nina@client.test").await?;
    assert_eq!(
        logged(a, "portal.invited").await?,
        [(person, maria.id, json!({ "outside_id": person }))]
    );

    // The page names the company and who invited, and never a role.
    let first = link(&mail);
    let page = app.get(&first).await;
    page.assert_ok();
    page.assert_inertia()
        .component("invitations/Show")
        .equals("offer", "new")
        .equals("invitation.company", office.pair.a.name)
        .equals("invitation.inviter", "Maria Santos")
        .equals("invitation.role", Value::Null)
        .missing("invitation.company_id");

    // Sent again, the one before is over.
    let again = format!("{LIST}/{person}/invite");
    post(&app, &office, maria, &again, json!({}))
        .await
        .assert_redirect_to(LIST);
    let second = link(&mail);
    assert_ne!(first, second);
    app.get(&first)
        .await
        .assert_inertia()
        .equals("offer", "gone");

    let form = [
        ("name", "Nina Uy-Tan"),
        ("password", PASSWORD),
        ("password_confirmation", PASSWORD),
    ];
    let accepted = app.post(&second).form(form).await;
    accepted.assert_redirect_to("/mfa/setup");
    let nina = User::with_email("nina@client.test").await?.expect("Nina");
    assert!(nina.email_verified_at.is_some());
    assert_eq!(
        logged(a, "portal.joined").await?,
        [(person, nina.id, json!({ "outside_id": person }))]
    );
    assert!(tenancy::company_ids_for(nina.id).await?.is_empty());
    let companies = portal::companies_of(nina.id).await?;
    assert_eq!(companies.iter().map(|one| one.id).collect::<Vec<_>>(), [a]);
    assert_eq!(
        text_of(&prop(&app, &office, maria, LIST, "people").await, "name"),
        ["Nina Uy-Tan"],
        "they say how they are called"
    );
    // It worked once, and there is nothing to send again.
    app.get(&second)
        .await
        .assert_inertia()
        .equals("offer", "gone");
    app.post(&second)
        .form(form)
        .await
        .assert_redirect_to(&second);
    post(&app, &office, maria, &again, json!({}))
        .await
        .assert_not_found();
    // With one portal, that one is where they go.
    let home = format!("/portal/{a}");
    visit(&app, &nina, "/portal")
        .await
        .assert_redirect_to(&home);
    visit(&app, &nina, "/inbox")
        .await
        .assert_redirect_to("/portal");
    visit(&app, &nina, &home).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn a_link_works_for_seven_days_and_for_its_own_address(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let mail = mail::fake();
    let lea = fixtures::user("Lea Tan", "lea@client.test").await?;
    let other = fixtures::user("Rey Go", "rey@client.test").await?;
    let staff = fixtures::staff("Sol Diaz", "sol@recordant.test").await?;
    let invite = async |email: &str| {
        let body = json!({ "name": "Someone", "email": email });
        post(&app, &office, maria, LIST, body)
            .await
            .assert_redirect_to(LIST);
        link(&mail)
    };
    let path = invite(&lea.email).await;
    let join = format!("{path}/join");
    app.get(&path)
        .await
        .assert_inertia()
        .equals("offer", "sign_in");
    app.get(&join).await.assert_redirect_to("/login");
    // The form for a new person takes nobody's account over.
    app.post(&path)
        .form([
            ("name", "Not Lea"),
            ("password", PASSWORD),
            ("password_confirmation", PASSWORD),
        ])
        .await
        .assert_redirect_to(&path);
    assert!(portal::companies_of(lea.id).await?.is_empty());

    let page = visit(&app, &other, &path).await;
    page.assert_inertia()
        .equals("offer", "other_account")
        .equals("signed_in_as", other.email.as_str());
    app.post(&join)
        .acting_as(&other)
        .await
        .assert_redirect_to(&path);
    assert!(portal::companies_of(other.id).await?.is_empty());
    let for_staff = invite(&staff.email).await;
    app.get(&for_staff)
        .await
        .assert_inertia()
        .equals("offer", "staff");
    app.post(format!("{for_staff}/join"))
        .acting_as(&staff)
        .await
        .assert_redirect_to(&for_staff);
    assert!(portal::companies_of(staff.id).await?.is_empty());

    visit(&app, &lea, &path)
        .await
        .assert_inertia()
        .equals("offer", "join");
    app.travel(7.days());
    visit(&app, &lea, &path)
        .await
        .assert_inertia()
        .equals("offer", "gone");
    app.post(&join)
        .acting_as(&lea)
        .await
        .assert_redirect_to(&path);
    assert!(portal::companies_of(lea.id).await?.is_empty());
    let people = prop(&app, &office, maria, LIST, "people").await;
    assert_eq!(text_of(&people, "state"), ["expired", "expired"]);
    // Sent again, it works once more.
    let body = format!("{LIST}/{}/invite", person(&lea.email).await?);
    post(&app, &office, maria, &body, json!({}))
        .await
        .assert_redirect_to(LIST);
    let join = format!("{}/join", link(&mail));
    app.post(&join)
        .acting_as(&lea)
        .await
        .assert_redirect_to(format!("/portal/{a}"));
    assert_eq!(portal::companies_of(lea.id).await?.len(), 1);
    Ok(())
}

/// Whose work it is to open a Folder, and what someone outside then sees.
#[laravel::test]
async fn a_folder_shows_only_its_official_documents(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, contracts) = (office.pair.a.company, office.contracts);
    let (maria, jose) = (&office.pair.both, &office.jose);
    let nina = client(&office).await?;
    let lease = *office.pair.a.documents.last().expect("the lease");
    let inside = fixtures::folder(a, Some(contracts), "Closed deals", false).await?;
    let deal = filed(a, inside, "Deed of sale", jose.id).await?;
    let draft = filed(a, contracts, "Draft contract", jose.id).await?;
    official(deal).await?;
    let mail = mail::fake();
    let home = format!("/portal/{a}");
    let open = format!("/folders/{contracts}/outside");
    let look = json!({ "person": nina.person, "may": "look" });

    let page = visit(&app, &nina.user, &home).await;
    assert_eq!(shown(&page, "folders"), json!([]));
    // Contribute is not enough, and neither is no password.
    post(&app, &office, jose, &open, look.clone())
        .await
        .assert_forbidden();
    app.post(&open)
        .acting_as(maria)
        .with_session(in_a(&office))
        .json(look.clone())
        .await
        .assert_invalid(&["reentry"]);
    assert!(mail.queued::<PortalOpened>().is_empty());
    post(&app, &office, maria, &open, look.clone())
        .await
        .assert_redirect();
    let told = mail.queued::<PortalOpened>();
    assert_eq!(told.len(), 1);
    assert!(
        !format!("{:?}", told[0].mailable()).contains("Contracts"),
        "the email names the Folder"
    );
    assert_eq!(
        logged(a, "folder.outside_changed").await?,
        [(
            contracts,
            maria.id,
            json!({ "outside_id": nina.person, "old": null, "new": false })
        )]
    );

    // The Folder and the one inside that follows it, not Payroll, which has
    // a list of its own.
    let page = visit(&app, &nina.user, &home).await;
    assert_eq!(
        text_of(&shown(&page, "folders"), "path"),
        ["Contracts", "Contracts › Closed deals"]
    );
    // As someone outside alone: they look, whatever else the company allows.
    for folder in [contracts, inside] {
        let why =
            tenancy::within(a, async |tx| access::why(tx, nina.user.id, folder).await).await?;
        let ways: Vec<_> = why.iter().map(|way| (way.way.via, way.way.level)).collect();
        assert_eq!(ways, [(Via::Outside, Level::View)]);
    }
    let listing = async |folder: Ulid| {
        let page = visit(&app, &nina.user, &format!("{home}/folders/{folder}")).await;
        shown(&page, "listing")
    };
    let found = listing(contracts).await;
    assert_eq!(text_of(&found["documents"], "title"), ["Lease contract"]);
    assert_eq!(found["total"], 1, "a Draft is counted");
    let keys: Vec<_> = found["documents"][0]
        .as_object()
        .expect("a Document")
        .keys()
        .collect();
    assert_eq!(keys, ["id", "title", "type_name", "document_date"]);
    assert_eq!(
        text_of(&listing(inside).await["documents"], "title"),
        ["Deed of sale"]
    );
    for closed in [office.payroll, office.personnel, office.general] {
        visit(&app, &nina.user, &format!("{home}/folders/{closed}"))
            .await
            .assert_not_found();
    }

    // Of a Document, the Official Version and nothing that says more.
    let page = visit(&app, &nina.user, &format!("{home}/documents/{lease}")).await;
    let document = shown(&page, "document");
    assert_eq!(
        (&document["number"], &document["downloads"]),
        (&json!(1), &json!(false))
    );
    for word in ["Maria Santos", "Jose Reyes", "draft", "versions"] {
        assert!(!page.text().contains(word), "it says {word}");
    }
    let inbox = office.pair.a.documents[0];
    for closed in [draft, inbox] {
        visit(&app, &nina.user, &format!("{home}/documents/{closed}"))
            .await
            .assert_not_found();
    }

    // What is open to Nina is open to nobody else from outside.
    let rey = fixtures::user("Rey Go", "rey@client.test").await?;
    fixtures::outside(a, &rey, maria.id).await?;
    let page = visit(&app, &rey, &home).await;
    assert_eq!(shown(&page, "folders"), json!([]));
    for closed in [
        format!("{home}/folders/{contracts}"),
        format!("{home}/documents/{lease}"),
    ] {
        visit(&app, &rey, &closed).await.assert_not_found();
    }

    // In Trash it is not there.
    support::trash::trash_document(a, lease, jose.id).await?;
    assert_eq!(listing(contracts).await["total"], 0);
    visit(&app, &nina.user, &format!("{home}/documents/{lease}"))
        .await
        .assert_not_found();

    // Whoever manages the Folder reads who it is open to, and closes it.
    let uri = format!("/folders?folder={contracts}&tab=access");
    let panel = prop(&app, &office, maria, &uri, "access").await;
    assert_eq!(text_of(&panel["outside"]["open_to"], "name"), ["Nina Uy"]);
    assert_eq!(text_of(&panel["outside"]["people"], "name"), ["Rey Go"]);
    let close = format!("{open}/{}", nina.person);
    let remove = async |user: &User| {
        app.delete(&close)
            .acting_as(user)
            .with_session(in_a(&office))
            .await
    };
    remove(jose).await.assert_forbidden();
    remove(maria).await.assert_redirect();
    remove(maria).await.assert_not_found();
    visit(&app, &nina.user, &format!("{home}/folders/{contracts}"))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn only_a_folder_with_an_open_list_of_its_own_is_opened(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, contracts) = (office.pair.a.company, office.contracts);
    let (maria, jose) = (&office.pair.both, &office.jose);
    let nina = client(&office).await?;
    let look = json!({ "person": nina.person, "may": "look" });
    let inside = fixtures::folder(a, Some(contracts), "Closed deals", false).await?;
    let to = |folder: Ulid| format!("/folders/{folder}/outside");

    post(&app, &office, maria, &to(inside), look.clone())
        .await
        .assert_invalid(&["person"]);
    // Jose manages the Confidential one; Maria is not told of it.
    post(&app, &office, jose, &to(office.personnel), look.clone())
        .await
        .assert_invalid(&["person"]);
    post(&app, &office, maria, &to(office.personnel), look.clone())
        .await
        .assert_not_found();
    // Nobody else's person, and nobody whose access ended.
    let b = office.pair.b.company;
    let theirs = fixtures::outside(b, &nina.user, maria.id).await?;
    let ended = fixtures::user("Rey Go", "rey@client.test").await?;
    let ended = fixtures::outside(a, &ended, maria.id).await?;
    portal::end(a, maria.id, ended).await?;
    for person in [json!(theirs), json!(ended), json!(null), json!("x")] {
        let body = json!({ "person": person, "may": "look" });
        post(&app, &office, maria, &to(contracts), body)
            .await
            .assert_invalid(&["person"]);
    }

    // Someone whose role downloads nothing gives nobody that.
    let keeper = fixtures::role(a, "Keeper", &["use"]).await?;
    let kim = fixtures::user("Kim Lao", "kim@delacruz.test").await?;
    db::query!(
        "INSERT INTO memberships (company_id, user_id, role_id) VALUES ({a}, {kim.id}, {keeper})"
    )
    .insert()
    .await?;
    fixtures::grant_person(a, contracts, kim.id, "manage").await?;
    let take = json!({ "person": nina.person, "may": "download" });
    post(&app, &office, &kim, &to(contracts), take.clone())
        .await
        .assert_invalid(&["may"]);
    post(&app, &office, &kim, &to(contracts), look)
        .await
        .assert_redirect();
    post(&app, &office, maria, &to(contracts), take)
        .await
        .assert_redirect();
    let said = logged(a, "folder.outside_changed").await?;
    assert_eq!(said[1].2["old"], false);
    assert_eq!(said[1].2["new"], true);

    // Marked Confidential it is closed to them, and stays so.
    let home = format!("/portal/{a}/folders/{contracts}");
    visit(&app, &nina.user, &home).await.assert_ok();
    let mark = format!("/folders/{contracts}/confidential");
    // As an admin alone she would not open it again.
    db::query!("UPDATE folder_grants SET level = 'manage' WHERE folder_id = {contracts} AND user_id = {maria.id}")
        .update()
        .await?;
    for (word, open_to) in [("yes", 0), ("no", 0)] {
        post(&app, &office, maria, &mark, json!({ "confidential": word }))
            .await
            .assert_redirect();
        let left: Option<i64> =
            db::query!("SELECT count(*) FROM outside_folders WHERE company_id = {a} AND folder_id = {contracts}")
                .scalar()
                .await?;
        assert_eq!(left, Some(open_to), "after {word}");
        visit(&app, &nina.user, &home).await.assert_not_found();
    }

    // The check says so too, whatever the list of who it is open to says.
    fixtures::open_outside(a, contracts, nina.person, (false, maria.id)).await?;
    visit(&app, &nina.user, &home).await.assert_ok();
    db::transaction(async |tx| {
        tx.query("SET LOCAL session_replication_role = replica")
            .statement()
            .await?;
        db::query!(
            tx,
            "UPDATE folders SET confidential = true WHERE id = {contracts}"
        )
        .update()
        .await?;
        tx.query("SET LOCAL session_replication_role = origin")
            .statement()
            .await?;
        Ok(())
    })
    .await?;
    visit(&app, &nina.user, &home).await.assert_not_found();
    Ok(())
}

/// Looking and downloading are written in the Activity log, and downloading
/// is only where it was given.
#[laravel::test(app = app_with_storage)]
async fn what_they_open_is_logged(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria, contracts) = (office.pair.a.company, &office.pair.both, office.contracts);
    let nina = client(&office).await?;
    fixtures::open_outside(a, contracts, nina.person, (false, maria.id)).await?;
    let document = stored(a, contracts, office.jose.id, b"%PDF-1.7 the deed").await?;
    let file = |number: i32| format!("/portal/{a}/documents/{document}/versions/{number}/file");
    visit(&app, &nina.user, &file(1)).await.assert_not_found();
    official(document).await?;
    visit(&app, &nina.user, &file(1)).await.assert_not_found();
    assert!(logged(a, "document.downloaded").await?.is_empty());

    db::query!("UPDATE outside_folders SET downloads = true WHERE person_id = {nina.person}")
        .update()
        .await?;
    let given = visit(&app, &nina.user, &file(1)).await;
    given.assert_ok();
    assert_eq!(given.text(), "%PDF-1.7 the deed");
    let said = logged(a, "document.downloaded").await?;
    assert_eq!(
        said.iter().map(|one| (one.0, one.1)).collect::<Vec<_>>(),
        [(document, nina.user.id)]
    );

    // A virus was found in it since: there is nothing to download (D-257).
    db::query!(
        "INSERT INTO virus_checks (company_id, version_id, checked_at, virus, found_at)
         SELECT company_id, id, now(), 'Eicar', now() FROM versions WHERE document_id = {document}"
    )
    .insert()
    .await?;
    visit(&app, &nina.user, &file(1)).await.assert_not_found();
    let page = format!("/portal/{a}/documents/{document}");
    let page = visit(&app, &nina.user, &page).await;
    assert_eq!(shown(&page, "document")["downloads"], json!(false));
    db::query!("DELETE FROM virus_checks").delete().await?;
    // A Draft beside it is no more theirs than before.
    fixtures::version(a, document, office.jose.id).await?;
    visit(&app, &nina.user, &file(2)).await.assert_not_found();
    // Its page in the Activity log names them as someone outside.
    let page = prop(&app, &office, maria, "/activity", "entries").await;
    assert_eq!(text_of(&page, "who")[0], "Nina Uy (outside the company)");
    // The company's own pages give them nothing, not even this file.
    visit(
        &app,
        &nina.user,
        &format!("/documents/{document}/versions/1/download"),
    )
    .await
    .assert_forbidden();
    Ok(())
}

/// A Contact of company A, and the type Permit.
async fn a_contact(office: &Office) -> laravel::Result<(Ulid, Ulid)> {
    let a = office.pair.a.company;
    let contact = fixtures::contact(a, "Ang Realty", None, office.jose.id).await?;
    Ok((contact, fixtures::preset_type(a, "permit_licence").await?))
}

async fn asked_of(person: Ulid) -> laravel::Result<Vec<Ulid>> {
    db::query!("SELECT id FROM document_requests WHERE asked_outside = {person} ORDER BY id")
        .select()
        .await?
        .iter()
        .map(|row| row.try_get("id"))
        .collect()
}

async fn begin(app: &Application, user: &User, company: Ulid, request: Ulid) -> TestResponse {
    begin_of(app, user, company, request, 4096).await
}

async fn begin_of(
    app: &Application,
    user: &User,
    company: Ulid,
    request: Ulid,
    size: usize,
) -> TestResponse {
    app.post(format!("/portal/{company}/requests/{request}/files"))
        .acting_as(user)
        .json(json!({ "filename": "permit.pdf", "mime_type": "application/pdf", "size": size }))
        .await
}

/// Send all of `bytes` for `request`, up to the checks.
async fn send(
    app: &Application,
    user: &User,
    company: Ulid,
    request: Ulid,
    bytes: Vec<u8>,
) -> laravel::Result<Ulid> {
    let started = begin_of(app, user, company, request, bytes.len()).await;
    started.assert_ok();
    let id = started.json()["id"].as_str().expect("an id").to_owned();
    let upload = format!("/portal/{company}/uploads/{id}");
    let signed = app
        .post(format!("{upload}/parts"))
        .acting_as(user)
        .json(json!({ "parts": [1] }))
        .await;
    let url = signed.json()["parts"][0]["url"]
        .as_str()
        .expect("an address")
        .to_owned();
    put_part(&url, bytes).await?;
    visit(app, user, &upload)
        .await
        .assert_ok()
        .assert_json_path("uploaded", json!([1]));
    app.post(format!("{upload}/complete"))
        .acting_as(user)
        .json(json!({}))
        .await
        .assert_ok();
    Ok(id.parse().expect("an id"))
}

/// The roadmap's second criterion: a portal upload is scanned before anyone
/// sees it. What they send then waits for the colleague who asked.
#[laravel::test(app = app_with_storage)]
async fn what_they_send_is_checked_and_waits_for_whoever_asked(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let (jose, pia, maria) = (&office.jose, &office.pia, &office.pair.both);
    let nina = client(&office).await?;
    let (contact, permit) = a_contact(&office).await?;
    let mail = mail::fake();
    let page = format!("/contacts/{contact}");

    let offered = prop(&app, &office, jose, &page, "requests").await;
    assert_eq!(text_of(&offered["outside"], "name"), ["Nina Uy"]);
    let ask = |person: Value| json!({ "document_type": permit, "needed": "The 2027 one", "outside": person, "due_on": "2099-01-31" });
    for wrong in [json!("x"), json!(office.pair.b.company)] {
        post(&app, &office, jose, &format!("{page}/requests"), ask(wrong))
            .await
            .assert_invalid(&["person"]);
    }
    // Someone who did not accept yet either; their row is held while that is
    // looked up, so that nobody's access ends in between.
    let invited = laravel::str::ulid();
    db::query!(
        "INSERT INTO outside_people (company_id, id, email, name, token_hash, invited_by, sent_at, expires_at)
         VALUES ({a}, {invited}, 'rosa@client.test', 'Rosa Go', repeat('a', 64), {maria.id}, now(), now() + interval '7 days')"
    )
    .insert()
    .await?;
    let lock = async || {
        db::query!("SELECT xmax::text FROM outside_people WHERE id = {invited}")
            .scalar::<String>()
            .await
    };
    let before = lock().await?;
    post(
        &app,
        &office,
        jose,
        &format!("{page}/requests"),
        ask(json!(invited)),
    )
    .await
    .assert_invalid(&["person"]);
    assert_ne!(lock().await?, before, "nobody held the person");
    assert!(mail.queued::<PortalAsked>().is_empty());
    post(
        &app,
        &office,
        jose,
        &format!("{page}/requests"),
        ask(json!(nina.person)),
    )
    .await
    .assert_redirect();
    let told = mail.queued::<PortalAsked>();
    assert_eq!(told.len(), 1);
    let said = format!("{:?}", told[0].mailable());
    for word in ["2027 one", "Ang Realty", "Permit"] {
        assert!(!said.contains(word), "the email says {word}");
    }
    let [request] = asked_of(nina.person).await?[..] else {
        panic!("one request")
    };

    // They read what was written for them, and nothing of the Contact.
    let home = format!("/portal/{a}");
    let theirs = visit(&app, &nina.user, &home).await;
    let asked = shown(&theirs, "requests");
    assert_eq!(asked[0]["needed"], "The 2027 one");
    assert_eq!(asked[0]["by"], "Jose Reyes");
    assert!(!theirs.text().contains("Ang Realty"));

    // Before the check nobody is shown it, and nothing is a Document.
    let queue = queue::fake();
    let bad = b"MZ\x90\x00\x03 not a document".to_vec();
    let id = send(&app, &nina.user, a, request, bad).await?;
    queue.assert_pushed_times::<ScanUpload>(1);
    let none: Option<Ulid> = db::query!("SELECT document_id FROM uploads WHERE id = {id}")
        .scalar::<Option<Ulid>>()
        .await?
        .flatten();
    assert_eq!(none, None);
    let sent = shown(&visit(&app, &nina.user, &home).await, "sent");
    assert_eq!(text_of(&sent, "state"), ["checking"]);
    let job = ScanUpload {
        company_id: a,
        upload_id: id,
    };
    app.job(job).await.assert_succeeded();
    let sent = shown(&visit(&app, &nina.user, &home).await, "sent");
    assert_eq!(text_of(&sent, "state"), ["refused"]);
    let there: Option<i64> = db::query!("SELECT count(*) FROM versions WHERE channel = 'portal'")
        .scalar()
        .await?;
    assert_eq!(there, Some(0), "a refused file became a record");

    let id = send(&app, &nina.user, a, request, pdf(4096)).await?;
    let job = ScanUpload {
        company_id: a,
        upload_id: id,
    };
    app.job(job).await.assert_succeeded();
    let sent = shown(&visit(&app, &nina.user, &home).await, "sent");
    assert_eq!(text_of(&sent, "state"), ["received", "refused"]);

    // It waits for Jose, who asked, with what it is for. Pia sees nothing.
    let items = prop(&app, &office, jose, "/inbox", "items").await;
    let item = items
        .as_array()
        .expect("items")
        .iter()
        .find(|one| one["id"] == json!(id))
        .expect("Nina's file")
        .clone();
    assert_eq!(
        item["answers"],
        json!({ "from": "Nina Uy", "type_id": permit, "to": "contact", "record": contact, "name": "Ang Realty" })
    );
    let pias = prop(&app, &office, pia, "/inbox", "items").await;
    assert!(!pias.to_string().contains(&id.to_string()));
    let document: Ulid = item["document_id"]
        .as_str()
        .expect("a Document")
        .parse()
        .expect("an id");
    let captured =
        db::query!("SELECT channel, sent_from FROM versions WHERE document_id = {document}")
            .select_as::<(String, String)>()
            .await?;
    assert_eq!(captured, [("portal".to_owned(), nina.person.to_string())]);

    // In the Activity log it is theirs, not Jose's, in whose name it waits;
    // and so is the one that was refused.
    let by = async |action: &str| -> laravel::Result<Vec<i64>> {
        Ok(logged(a, action).await?.iter().map(|one| one.1).collect())
    };
    assert_eq!(by("document.uploaded").await?, [nina.user.id]);
    assert_eq!(by("upload.rejected").await?, [nina.user.id]);

    // Filed, it fills the request; they learn only that it was received.
    let body = json!({ "document_type": permit, "file_as": "draft", "title": "Permit 2027", "folder": office.contracts });
    post(
        &app,
        &office,
        jose,
        &format!("/inbox/{document}/file"),
        body,
    )
    .await
    .assert_redirect();
    let state: Option<String> =
        db::query!("SELECT state FROM document_requests WHERE id = {request}")
            .scalar()
            .await?;
    assert_eq!(state.as_deref(), Some("filled"));
    let after = visit(&app, &nina.user, &home).await;
    assert_eq!(shown(&after, "requests"), json!([]));
    assert_eq!(
        text_of(&shown(&after, "sent"), "state"),
        ["received", "refused"]
    );
    assert!(!after.text().contains("Permit 2027"));
    begin(&app, &nina.user, a, request).await.assert_not_found();
    let shown = prop(
        &app,
        &office,
        maria,
        &format!("/documents/{document}"),
        "versions",
    )
    .await;
    assert_eq!(
        shown["all"][0]["capture"]["sent_from"],
        "Nina Uy (nina@client.test)"
    );
    Ok(())
}

/// Without a request of their own they send nothing, and touch no upload but
/// their own.
#[laravel::test(app = app_with_storage)]
async fn they_send_only_what_they_are_asked_for(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let (jose, maria) = (&office.jose, &office.pair.both);
    let nina = client(&office).await?;
    let rey = fixtures::user("Rey Go", "rey@client.test").await?;
    let reys = fixtures::outside(a, &rey, maria.id).await?;
    let (contact, permit) = a_contact(&office).await?;
    let to = (To::Contact, contact);
    let request = fixtures::request(a, to, (permit, None), (jose.id, maria.id), None).await?;
    begin(&app, &nina.user, a, request).await.assert_not_found();
    for (person, id) in [(reys, request)] {
        db::query!(
            "UPDATE document_requests SET asked_of = NULL, asked_outside = {person} WHERE id = {id}"
        )
        .update()
        .await?;
    }
    begin(&app, &nina.user, a, request).await.assert_not_found();
    begin(&app, &rey, b, request).await.assert_not_found();
    let started = begin(&app, &rey, a, request).await;
    started.assert_ok();
    let id = started.json()["id"].as_str().expect("an id").to_owned();

    // Nina is not told of Rey's, and neither do the company's pages take it.
    let upload = format!("/portal/{a}/uploads/{id}");
    visit(&app, &nina.user, &upload).await.assert_not_found();
    app.delete(&upload)
        .acting_as(&nina.user)
        .await
        .assert_not_found();
    let own = office.pair.a.uploads[0];
    visit(&app, &rey, &format!("/portal/{a}/uploads/{own}"))
        .await
        .assert_not_found();
    app.delete(&upload).acting_as(&rey).await.assert_ok();
    visit(&app, &rey, &upload).await.assert_not_found();

    // Twenty files for one request, and no more.
    for _ in 0..requests::MOST_FILES {
        begin(&app, &rey, a, request).await.assert_ok();
    }
    let over = begin(&app, &rey, a, request).await;
    over.assert_invalid(&["size"]);
    // They leave the colleague room for their own.
    app.post("/uploads")
        .acting_as(maria)
        .with_session(in_a(&office))
        .json(json!({ "filename": "a.pdf", "mime_type": "application/pdf", "size": 10 }))
        .await
        .assert_ok();
    Ok(())
}

/// However it ends, nothing is left open, and what was asked is cancelled.
#[laravel::test]
async fn access_ends_at_once_and_for_good(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, contracts) = (office.pair.a.company, office.contracts);
    let (maria, jose) = (&office.pair.both, &office.jose);
    let nina = client(&office).await?;
    fixtures::open_outside(a, contracts, nina.person, (true, maria.id)).await?;
    let (contact, permit) = a_contact(&office).await?;
    let to = (To::Contact, contact);
    let request = fixtures::request(a, to, (permit, None), (jose.id, maria.id), None).await?;
    db::query!("UPDATE document_requests SET asked_of = NULL, asked_outside = {nina.person} WHERE id = {request}")
        .update()
        .await?;
    let home = format!("/portal/{a}");
    let end = format!("{LIST}/{}/end", nina.person);
    visit(&app, &nina.user, &home).await.assert_ok();
    post(&app, &office, jose, &end, json!({}))
        .await
        .assert_forbidden();
    visit(&app, &nina.user, &home).await.assert_ok();
    post(&app, &office, maria, &end, json!({}))
        .await
        .assert_redirect_to(LIST);
    for uri in [home.clone(), format!("{home}/folders/{contracts}")] {
        visit(&app, &nina.user, &uri).await.assert_not_found();
    }
    visit(&app, &nina.user, "/portal")
        .await
        .assert_inertia()
        .equals("companies", json!([]));
    let state: Option<String> =
        db::query!("SELECT state FROM document_requests WHERE id = {request}")
            .scalar()
            .await?;
    assert_eq!(state.as_deref(), Some("cancelled"));
    assert_eq!(logged(a, "portal.ended").await?.len(), 1);
    post(&app, &office, maria, &end, json!({}))
        .await
        .assert_not_found();
    // The database gives it back to nobody.
    let back = db::query!("UPDATE outside_people SET ended_at = NULL WHERE id = {nina.person}")
        .update()
        .await;
    assert!(back.is_err(), "access that ended came back");
    Ok(())
}

#[laravel::test]
async fn someone_who_joins_the_company_is_outside_it_no_more(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let nina = client(&office).await?;
    fixtures::open_outside(a, office.contracts, nina.person, (true, maria.id)).await?;
    let mail = mail::fake();
    let staff: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {a} AND name = 'Viewer'")
            .scalar()
            .await?;
    let body = json!({ "name": "Nina Uy", "email": nina.user.email, "role": staff });
    post(&app, &office, maria, "/people/invitations", body)
        .await
        .assert_redirect();
    let queued = mail.queued::<invitations::InvitationEmail>();
    let url = &queued.last().expect("an invitation").mailable().url;
    let at = url.find("/invitations/").expect("its path");
    app.post(format!("{}/join", &url[at..]))
        .acting_as(&nina.user)
        .await
        .assert_redirect();
    assert!(portal::companies_of(nina.user.id).await?.is_empty());
    visit(&app, &nina.user, &format!("/portal/{a}"))
        .await
        .assert_not_found();
    assert_eq!(logged(a, "portal.ended").await?.len(), 1);
    // Leaving again, they are nobody.
    db::query!("UPDATE memberships SET deactivated_at = now(), deactivated_by = {maria.id} WHERE company_id = {a} AND user_id = {nina.user.id}")
        .update()
        .await?;
    visit(&app, &nina.user, &format!("/portal/{a}"))
        .await
        .assert_not_found();
    Ok(())
}

/// A company that is suspended or leaving has no portal, and neither does its
/// link.
#[laravel::test]
async fn a_closed_company_has_no_portal(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let nina = client(&office).await?;
    let mail = mail::fake();
    let body = json!({ "name": "Lea", "email": "lea@client.test" });
    post(&app, &office, maria, LIST, body)
        .await
        .assert_redirect();
    let path = link(&mail);
    for (close, open) in [
        (
            "status = 'suspended', suspended_at = now()",
            "status = 'active', suspended_at = NULL",
        ),
        ("leaving_at = now()", "leaving_at = NULL"),
    ] {
        for (change, there) in [(close, false), (open, true)] {
            db::transaction(async |tx| {
                let sql = format!("UPDATE companies SET {change} WHERE id = '{a}'");
                tx.query(db::AssertSqlSafe(sql))
                    .unprepared()
                    .await
                    .map(|_| ())
            })
            .await?;
            let page = visit(&app, &nina.user, &format!("/portal/{a}")).await;
            page.assert_status(if there { 200 } else { 404 });
            let offer = if there { "new" } else { "gone" };
            app.get(&path).await.assert_inertia().equals("offer", offer);
        }
    }
    Ok(())
}

/// Someone who works elsewhere finds their own company's pages as before.
#[laravel::test]
async fn an_employee_of_one_company_is_outside_another(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let pia = &office.pia;
    let theirs = async |user: &User| {
        let page = app
            .get("/account")
            .acting_as(user)
            .with_session(in_a(&office))
            .await;
        shown(&page, "auth")["portal"].clone()
    };
    assert_eq!(theirs(pia).await, json!(false));
    let person = fixtures::outside(b, pia, office.pair.both.id).await?;
    fixtures::open_outside(
        b,
        office.pair.b.folders[1],
        person,
        (false, office.pair.both.id),
    )
    .await?;
    assert_eq!(theirs(pia).await, json!(true));
    let go = async |uri: String| {
        app.get(uri)
            .acting_as(pia)
            .with_session(in_a(&office))
            .await
    };
    let page = go(format!("/portal/{b}")).await;
    assert_eq!(text_of(&shown(&page, "folders"), "path"), ["Contracts"]);
    go(format!("/portal/{a}")).await.assert_not_found();
    // Work goes on in their own company alone, whatever the switcher is told.
    go("/inbox".to_owned())
        .await
        .assert_ok()
        .assert_inertia()
        .component("Inbox");
    go(format!("/companies/{b}/switch"))
        .await
        .assert_not_found();
    Ok(())
}

/// What `end_all` does after a restore from backup, to those of its time.
#[laravel::test]
async fn a_restore_lets_nobody_outside_back_in(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let nina = client(&office).await?;
    fixtures::open_outside(a, office.contracts, nina.person, (false, maria.id)).await?;
    let backup = Timestamp::now() - 1.hour();
    let rey = fixtures::user("Rey Go", "rey@client.test").await?;
    let reys = fixtures::outside(a, &rey, maria.id).await?;
    db::query!("UPDATE outside_people SET created_at = now() WHERE id = {reys}")
        .update()
        .await?;
    assert_eq!(portal::end_all(a, backup).await?, 1);
    assert!(portal::companies_of(nina.user.id).await?.is_empty());
    assert_eq!(portal::companies_of(rey.id).await?.len(), 1);
    let open: Option<i64> =
        db::query!("SELECT count(*) FROM outside_folders WHERE company_id = {a}")
            .scalar()
            .await?;
    assert_eq!(open, Some(0));
    assert_eq!(portal::end_all(a, backup).await?, 0, "twice");
    // Said once, for the one it was.
    let said: Vec<String> = db::query!(
        "SELECT p.payload->>'people' AS people FROM activity_log l
         JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {a} AND l.action = 'portal.all_ended'"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get("people"))
    .collect::<Result<_, _>>()?;
    assert_eq!(said, ["1"]);
    Ok(())
}

/// An invitation that is sent again while someone accepts it makes no
/// account, and anything else that goes wrong is no used link.
#[laravel::test]
async fn an_invitation_that_changes_meanwhile_makes_no_account(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let mail = mail::fake();
    let nina = json!({ "name": "Nina Uy", "email": "nina@client.test" });
    post(&app, &office, &office.pair.both, LIST, nina).await;
    let path = link(&mail);
    let token = path.rsplit('/').next().expect("its token");
    let password = Password::from(PASSWORD);

    // The database takes no such name.
    let refused = portal::accept_as_new_person(token, "Nina\0Uy", &password).await;
    assert!(refused.is_err(), "{refused:?}");

    // Sent again between the moment it is read and the moment it is used.
    db::transaction(async |tx| {
        tx.query(
            "CREATE FUNCTION sent_again() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                 UPDATE outside_people SET token_hash = repeat('a', 64);
                 RETURN NEW;
             END $$;
             CREATE TRIGGER sent_again AFTER INSERT ON users FOR EACH ROW EXECUTE FUNCTION sent_again()",
        )
        .unprepared()
        .await
    })
    .await?;
    let accepted = portal::accept_as_new_person(token, "Nina Uy", &password).await;
    assert_eq!(accepted?, None);
    assert!(User::with_email("nina@client.test").await?.is_none());
    Ok(())
}

/// Whoever has not come in yet gets the invitation alone, and nobody gets an
/// email about a Folder that was open to them already.
#[laravel::test]
async fn a_folder_is_told_of_once_and_to_who_came_in(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let mail = mail::fake();
    let nina = client(&office).await?;
    let rey = json!({ "name": "Rey Go", "email": "rey@client.test" });
    post(&app, &office, maria, LIST, rey).await;
    let rey = person("rey@client.test").await?;
    let to = format!("/folders/{}/outside", office.contracts);
    for (person, may) in [
        (rey, "look"),
        (nina.person, "look"),
        (nina.person, "download"),
    ] {
        post(
            &app,
            &office,
            maria,
            &to,
            json!({ "person": person, "may": may }),
        )
        .await
        .assert_redirect();
    }
    let told = mail.queued::<PortalOpened>();
    let told: Vec<_> = told
        .iter()
        .map(|one| (one.mailable().name.as_str(), one.mailable().url.as_str()))
        .collect();
    let url = format!("{}/portal/{a}", laravel::config().app.url);
    assert_eq!(told, [("Nina Uy", url.as_str())]);
    Ok(())
}

/// The list of those who may come in is an admin's to read, and says which
/// Folders each can open.
#[laravel::test]
async fn an_admin_reads_who_is_outside(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let nina = client(&office).await?;
    fixtures::open_outside(a, office.contracts, nina.person, (true, maria.id)).await?;
    app.get(LIST)
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .await
        .assert_forbidden();
    let people = prop(&app, &office, maria, LIST, "people").await;
    assert_eq!(people.as_array().map(Vec::len), Some(1));
    assert_eq!(people[0]["state"], "active");
    assert_eq!(
        people[0]["folders"],
        json!([{ "id": office.contracts, "name": "Contracts", "downloads": true }])
    );
    Ok(())
}

//! W2.8 (D-152, D-055, D-056): Confidential folders through the app. Marking
//! one needs Manage, a re-entry and someone besides the admins to manage
//! it; an admin without a grant gets nothing of what is inside (Documents,
//! counts, subfolders, the filing picker, Version routes, Activity log
//! entries) and sees only the Folder's name and who may open it; an admin
//! who adds themselves is logged, and the people who manage the Folder, or
//! else the other admins, get an email. Company B's look-alike Personnel
//! folder is swept with every route (tests/isolation.rs).

mod support;

use app::abilities;
use app::activity;
use app::folders::{
    ALREADY_HELD, CANNOT_FILE_THERE, CONFIDENTIAL_KEEPS_ITS_LIST, CONFIDENTIAL_NEEDS_A_MANAGER,
    CONFIDENTIAL_NEEDS_OWN_LIST, CONFIDENTIAL_STAYS_RESTRICTED, NOT_EMPTY,
};
use app::mail::ConfidentialFolderJoined;
use app::models::User;
use app::reentry::NEEDED;
use app::tenancy;
use app::testing::{self, fixtures};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office};

/// Working in company A, with the password typed a moment ago.
fn reentered(office: &Office) -> Value {
    json!({
        "company_id": office.pair.a.company.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    })
}

async fn post(
    app: &Application,
    office: &Office,
    user: &User,
    uri: String,
    form: &[(&str, &str)],
) -> TestResponse {
    app.post(uri)
        .acting_as(user)
        .with_session(reentered(office))
        .form(form.to_vec())
        .await
}

/// `user`'s level on `folder`, by the database's own reckoning.
async fn opens(user: &User, folder: Ulid) -> laravel::Result<Option<i16>> {
    let company: Option<Ulid> = db::query!("SELECT company_id FROM folders WHERE id = {folder}")
        .scalar()
        .await?;
    tenancy::within(company.expect("the folder"), async |tx| {
        db::query!(
            tx,
            "SELECT level_rank FROM folder_access({user.id}) WHERE folder_id = {folder}"
        )
        .scalar()
        .await
    })
    .await
}

/// The person's own grant on `folder`, if any.
async fn own_grant(user: &User, folder: Ulid) -> laravel::Result<Option<String>> {
    db::query!("SELECT level FROM folder_grants WHERE folder_id = {folder} AND user_id = {user.id}")
        .scalar()
        .await
}

/// The Activity log entries `user` may read in company A, as (action,
/// subject).
async fn reads(office: &Office, user: &User) -> laravel::Result<Vec<(String, Option<Ulid>)>> {
    let company = office.pair.a.company;
    let abilities = abilities::of(company, user.id).await?;
    Ok(activity::entries(company, user.id, abilities, 500)
        .await?
        .into_iter()
        .map(|entry| (entry.action, entry.subject_id))
        .collect())
}

#[laravel::test]
async fn marking_needs_manage_a_reentry_and_a_manager(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let both = &office.pair.both;

    // Without a recent re-entry, nothing changes.
    app.post(format!("/folders/{}/confidential", office.payroll))
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .form([("confidential", "yes")])
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    // A Viewer of General cannot; a Folder they cannot open is a 404.
    post(
        &app,
        &office,
        &office.vera,
        format!("/folders/{}/confidential", office.general),
        &[("confidential", "yes")],
    )
    .await
    .assert_forbidden();
    post(
        &app,
        &office,
        &office.vera,
        format!("/folders/{}/confidential", office.payroll),
        &[("confidential", "yes")],
    )
    .await
    .assert_not_found();
    // Contracts is managed by the admins alone: someone else must manage it
    // first.
    post(
        &app,
        &office,
        both,
        format!("/folders/{}/confidential", office.contracts),
        &[("confidential", "yes")],
    )
    .await
    .assert_invalid_messages(&[("confidential", CONFIDENTIAL_NEEDS_A_MANAGER)]);
    // A Folder that follows the one above has no list of its own.
    let drafts = fixtures::folder(a, Some(office.contracts), "Drafts", false).await?;
    post(
        &app,
        &office,
        both,
        format!("/folders/{drafts}/confidential"),
        &[("confidential", "yes")],
    )
    .await
    .assert_invalid_messages(&[("confidential", CONFIDENTIAL_NEEDS_OWN_LIST)]);
    assert!(logged(a, "folder.confidential_changed").await?.is_empty());

    // Jose manages Payroll: he marks it, and the admin no longer opens it.
    assert_eq!(opens(both, office.payroll).await?, Some(3));
    post(
        &app,
        &office,
        &office.jose,
        format!("/folders/{}/confidential", office.payroll),
        &[("confidential", "yes")],
    )
    .await
    .assert_redirect_to(format!("/folders?folder={}&tab=access", office.payroll));
    assert_eq!(opens(both, office.payroll).await?, None);
    assert_eq!(opens(&office.jose, office.payroll).await?, Some(3));
    app.assert_database_has(
        "folders",
        json!({ "id": office.payroll, "marked_confidential": true, "confidential": true }),
    )
    .await;
    // Marking it again changes nothing and logs nothing.
    post(
        &app,
        &office,
        &office.jose,
        format!("/folders/{}/confidential", office.payroll),
        &[("confidential", "yes")],
    )
    .await
    .assert_redirect_to(format!("/folders?folder={}&tab=access", office.payroll));
    assert_eq!(logged(a, "folder.confidential_changed").await?.len(), 1);
    // The admin now gets a 404 there, like anyone without View.
    post(
        &app,
        &office,
        both,
        format!("/folders/{}/rename", office.payroll),
        &[("name", "Pay")],
    )
    .await
    .assert_not_found();

    // While marked, it keeps its own list.
    fixtures::grant_person(a, office.payroll, both.id, "manage").await?;
    post(
        &app,
        &office,
        both,
        format!("/folders/{}/restricted", office.payroll),
        &[("restricted", "no")],
    )
    .await
    .assert_invalid_messages(&[("restricted", CONFIDENTIAL_STAYS_RESTRICTED)]);
    fixtures::grant_person(a, office.personnel, both.id, "manage").await?;
    post(
        &app,
        &office,
        both,
        format!("/folders/{}/move", office.personnel),
        &[("parent", &office.general.to_string())],
    )
    .await
    .assert_invalid_messages(&[("parent", CONFIDENTIAL_KEEPS_ITS_LIST)]);

    // Unmarked by someone who manages it through a grant, admins manage it
    // again.
    post(
        &app,
        &office,
        &office.jose,
        format!("/folders/{}/confidential", office.payroll),
        &[("confidential", "no")],
    )
    .await
    .assert_redirect_to(format!("/folders?folder={}&tab=access", office.payroll));
    assert_eq!(
        logged(a, "folder.confidential_changed").await?,
        vec![
            (
                office.payroll,
                office.jose.id,
                json!({ "old": false, "new": true })
            ),
            (
                office.payroll,
                office.jose.id,
                json!({ "old": true, "new": false })
            ),
        ]
    );
    Ok(())
}

#[laravel::test]
async fn an_admin_who_adds_themselves_is_logged_and_announced(
    app: Application,
) -> laravel::Result<()> {
    let mail = laravel::mail::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let both = &office.pair.both;
    let uri = format!("/folders/{}/admins", office.personnel);

    // A re-entry first; only admins; only a Confidential folder.
    app.post(&uri)
        .acting_as(both)
        .with_session(in_a(&office))
        .form([("level", "view")])
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    post(
        &app,
        &office,
        &office.pia,
        uri.clone(),
        &[("level", "view")],
    )
    .await
    .assert_forbidden();
    for folder in [office.general, office.payroll] {
        post(
            &app,
            &office,
            both,
            format!("/folders/{folder}/admins"),
            &[("level", "view")],
        )
        .await
        .assert_not_found();
    }
    mail.assert_nothing_sent();
    assert!(logged(a, "folder.admin_added_themselves").await?.is_empty());

    // View: a grant of her own, an entry, and Jose, who manages it, is told.
    post(&app, &office, both, uri.clone(), &[("level", "view")])
        .await
        .assert_redirect_to(format!("/folders?folder={}&tab=access", office.personnel));
    assert_eq!(
        own_grant(both, office.personnel).await?.as_deref(),
        Some("view")
    );
    assert_eq!(opens(both, office.personnel).await?, Some(1));
    mail.assert_queued_times::<ConfidentialFolderJoined>(1);
    mail.assert_queued_where::<ConfidentialFolderJoined>(|queued| {
        queued.has_to(office.pair.a.colleague_email)
            && !queued.has_to("maria@bookkeeping.test")
            && queued.subject() == "An admin added themselves to a Confidential folder"
            && queued.html().is_some_and(|html| {
                html.contains("Maria Santos")
                    && html.contains("Personnel")
                    && html.contains("gave themselves View")
                    && html.contains(&format!("folder={}&amp;tab=access", office.personnel))
                    && html.contains("Dela Cruz Trading")
            })
    });

    // The same level again is a form error, and nobody is told twice.
    post(&app, &office, both, uri.clone(), &[("level", "view")])
        .await
        .assert_invalid_messages(&[("level", ALREADY_HELD)]);
    mail.assert_queued_times::<ConfidentialFolderJoined>(1);
    // A higher one raises her grant.
    post(&app, &office, both, uri.clone(), &[("level", "manage")])
        .await
        .assert_redirect_to(format!("/folders?folder={}&tab=access", office.personnel));
    assert_eq!(
        own_grant(both, office.personnel).await?.as_deref(),
        Some("manage")
    );
    mail.assert_queued_times::<ConfidentialFolderJoined>(2);
    assert_eq!(
        logged(a, "folder.admin_added_themselves").await?,
        vec![
            (
                office.personnel,
                both.id,
                json!({ "old": null, "new": "view" })
            ),
            (
                office.personnel,
                both.id,
                json!({ "old": "view", "new": "manage" })
            ),
        ]
    );
    Ok(())
}

#[laravel::test]
async fn with_nobody_else_managing_it_the_other_admins_are_told(
    app: Application,
) -> laravel::Result<()> {
    let mail = laravel::mail::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let ana = fixtures::user("Ana Admin", "ana@delacruz.test").await?;
    fixtures::member(a, ana.id, "Admin").await?;
    // Jose's grant goes: nobody but the admins could manage Personnel now.
    db::query!("DELETE FROM folder_grants WHERE folder_id = {office.personnel}")
        .delete()
        .await?;

    post(
        &app,
        &office,
        &office.pair.both,
        format!("/folders/{}/admins", office.personnel),
        &[("level", "manage")],
    )
    .await
    .assert_redirect_to(format!("/folders?folder={}&tab=access", office.personnel));
    mail.assert_queued_times::<ConfidentialFolderJoined>(1);
    mail.assert_queued_where::<ConfidentialFolderJoined>(|queued| {
        queued.has_to("ana@delacruz.test") && !queued.has_to("maria@bookkeeping.test")
    });
    Ok(())
}

#[laravel::test]
async fn an_admin_without_a_grant_gets_nothing_from_inside(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let both = &office.pair.both;
    let jose = &office.jose;

    // Inside Personnel: a filed Document with two Versions, and a
    // Restricted subfolder with a telling name, made through the app's own
    // writers so the Activity log has their entries.
    let letter = fixtures::document(a, "Termination letter", jose.id).await?;
    fixtures::file(a, letter, office.personnel).await?;
    let first = fixtures::version(a, letter, jose.id).await?;
    fixtures::state(a, first, "official").await?;
    let second = fixtures::version(a, letter, jose.id).await?;
    let cases = app::folders::create(
        a,
        jose.id,
        abilities::of(a, jose.id).await?,
        Some(office.personnel),
        "Cases – J. Cruz",
    )
    .await?;
    app::folders::set_restricted(&testing::reentered(), a, jose.id, cases, true).await?;
    let gone = app::folders::create(
        a,
        jose.id,
        abilities::of(a, jose.id).await?,
        Some(office.personnel),
        "Gone – R. Lim",
    )
    .await?;
    app::folders::delete(a, jose.id, gone).await?;
    app::folders::move_document(a, jose.id, letter, cases).await?;
    app::folders::move_document(a, jose.id, letter, office.personnel).await?;

    // The Folders page: Personnel is not among her Folders, and appears
    // only as a closed Folder, with its name and who may open it, and no
    // count.
    for tab in ["", "&tab=access"] {
        let page = app
            .get(format!("/folders?folder={}{tab}", office.personnel))
            .acting_as(both)
            .with_session(in_a(&office))
            .await;
        page.assert_ok();
        for hidden in [
            "Termination letter",
            "Cases",
            "Gone",
            &letter.to_string(),
            &cases.to_string(),
            &first.to_string(),
        ] {
            page.assert_dont_see(hidden);
        }
    }
    let page = app
        .get(format!("/folders?folder={}", office.personnel))
        .acting_as(both)
        .with_session(in_a(&office))
        .await;
    let inertia = page.assert_inertia();
    let folders = inertia.prop("folders").cloned().unwrap_or(Value::Null);
    assert!(
        folders
            .as_array()
            .is_some_and(|all| all.iter().all(|f| f["id"] != json!(office.personnel)))
    );
    assert_ne!(
        inertia.prop("selected").cloned(),
        Some(json!(office.personnel))
    );
    assert_eq!(
        inertia.prop("closed").cloned(),
        Some(json!([{
            "id": office.personnel,
            "name": "Personnel",
            "grants": [{
                "id": office.pair.a.grants[3],
                "grantee": format!("person:{}", jose.id),
                "kind": "person",
                "name": "Jose Reyes",
                "email": office.pair.a.colleague_email,
                "deactivated": false,
                "level": "manage",
            }],
        }]))
    );
    // Only admins are offered a closed Folder: Pia, Staff with no grant
    // there, gets nothing about it at all.
    let pia_page = app
        .get("/folders")
        .acting_as(&office.pia)
        .with_session(in_a(&office))
        .await;
    pia_page.assert_dont_see("Personnel");
    assert_eq!(
        pia_page.assert_inertia().prop("closed").cloned(),
        Some(json!([]))
    );

    // The filing picker leaves it out; filing or moving into it is refused.
    let inbox = app
        .get("/inbox")
        .acting_as(both)
        .with_session(in_a(&office))
        .await;
    inbox.assert_ok();
    let picker = inbox
        .assert_inertia()
        .prop("folders")
        .cloned()
        .unwrap_or(Value::Null);
    assert!(picker.as_array().is_some_and(
        |all| !all.is_empty() && all.iter().all(|f| f["id"] != json!(office.personnel))
    ));
    let lease = office.pair.a.documents[office.pair.a.documents.len() - 1];
    post(
        &app,
        &office,
        both,
        format!("/documents/{lease}/move"),
        &[("folder", &office.personnel.to_string())],
    )
    .await
    .assert_invalid_messages(&[("folder", CANNOT_FILE_THERE)]);
    // Its Document and Versions are a 404.
    post(
        &app,
        &office,
        both,
        format!("/documents/{letter}/move"),
        &[("folder", &office.general.to_string())],
    )
    .await
    .assert_not_found();
    post(
        &app,
        &office,
        both,
        format!("/versions/{second}/official"),
        &[],
    )
    .await
    .assert_not_found();
    post(
        &app,
        &office,
        both,
        format!("/versions/{first}/withdraw"),
        &[("reason", "Not needed")],
    )
    .await
    .assert_not_found();

    // The Activity log: Jose reads everything about his Folder; the admin
    // reads nothing about what is inside, including the subfolders' names.
    let jose_reads = reads(&office, jose).await?;
    // (A deleted Folder's entries were for admins only (D-151); deleted
    // while Confidential, they are for nobody here.)
    for subject in [letter, cases] {
        assert!(
            jose_reads.iter().any(|(_, s)| *s == Some(subject)),
            "Jose should read the entries about {subject}"
        );
    }
    let admin_reads = reads(&office, both).await?;
    for subject in [letter, first, second, cases, gone] {
        assert!(
            admin_reads.iter().all(|(_, s)| *s != Some(subject)),
            "the admin read an entry about {subject} inside a Confidential folder"
        );
    }

    // Deleting a Folder that holds a Confidential one answers as for any
    // Folder that is not empty, naming nothing.
    let holder = fixtures::folder(a, None, "Archive", false).await?;
    let minutes = fixtures::folder(a, Some(holder), "Minutes", true).await?;
    fixtures::grant_person(a, minutes, jose.id, "manage").await?;
    fixtures::confidential(a, minutes).await?;
    app.delete(format!("/folders/{holder}"))
        .acting_as(both)
        .with_session(in_a(&office))
        .from("/folders")
        .await
        .assert_invalid_messages(&[("folder", NOT_EMPTY)]);
    Ok(())
}

#[laravel::test]
async fn a_closed_folder_inside_shows_once_the_one_above_opens(
    app: Application,
) -> laravel::Result<()> {
    let _mail = laravel::mail::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let both = &office.pair.both;
    // A Restricted subfolder of Personnel, managed by Jose alone.
    let cases = fixtures::folder(a, Some(office.personnel), "Cases", true).await?;
    fixtures::grant_person(a, cases, office.jose.id, "manage").await?;

    let closed = async || -> Value {
        app.get("/folders")
            .acting_as(both)
            .with_session(in_a(&office))
            .await
            .assert_inertia()
            .prop("closed")
            .cloned()
            .unwrap_or(Value::Null)
    };
    let names = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .map(|all| {
                all.iter()
                    .map(|f| f["name"].as_str().unwrap_or_default().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    };

    // Only Personnel at first: its subfolder stays unnamed, and adding
    // herself there is a 404.
    assert_eq!(names(&closed().await), vec!["Personnel"]);
    post(
        &app,
        &office,
        both,
        format!("/folders/{cases}/admins"),
        &[("level", "view")],
    )
    .await
    .assert_not_found();
    // Once she opens Personnel, Cases shows, so it is never out of reach.
    post(
        &app,
        &office,
        both,
        format!("/folders/{}/admins", office.personnel),
        &[("level", "view")],
    )
    .await
    .assert_redirect_to(format!("/folders?folder={}&tab=access", office.personnel));
    assert_eq!(names(&closed().await), vec!["Cases"]);
    post(
        &app,
        &office,
        both,
        format!("/folders/{cases}/admins"),
        &[("level", "contribute")],
    )
    .await
    .assert_redirect_to(format!("/folders?folder={cases}&tab=access"));
    assert_eq!(names(&closed().await), Vec::<String>::new());
    Ok(())
}

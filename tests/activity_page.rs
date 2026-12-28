//! W5.4 (D-162): the Activity page and its export. An admin sees who did
//! what across the company, but nothing of a Confidential folder they cannot
//! open: not its entries, its name or how many there are (D-152). The file
//! holds what the filters find, needs `export` and a recent password, and is
//! given only with its own entry in the log. Company B's look-alike log is
//! swept in tests/isolation.rs too.

mod support;

use std::collections::BTreeMap;

use app::abilities::Abilities;
use app::access::Level;
use app::activity::{self, Access, EXPORT_NOT_LOGGED, Origin, Reader};
use app::activity_list::{self, Asked, ERASED, PER_PAGE};
use app::folders::{self, GranteeId};
use app::models::User;
use app::reentry::NEEDED;
use app::tenancy;
use app::testing::{fixtures, reentered};
use app::trash::{self, Category};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};
use support::trash::{filed, lease, trash_document};

async fn opened(app: &Application, office: &Office, user: &User, query: &str) -> TestResponse {
    app.get(format!("/activity{query}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

/// The page's props for `user`, `query` after the address.
async fn page(app: &Application, office: &Office, user: &User, query: &str) -> Value {
    let page = opened(app, office, user, query).await;
    page.assert_ok();
    let inertia = page.assert_inertia();
    inertia.component("activity/Index");
    let props: serde_json::Map<String, Value> = [
        "entries", "asked", "about", "people", "older", "newer", "kinds",
    ]
    .into_iter()
    .map(|name| {
        let value = inertia.prop(name).cloned().unwrap_or(Value::Null);
        (name.to_owned(), value)
    })
    .collect();
    Value::Object(props)
}

fn entries(page: &Value) -> &Vec<Value> {
    page["entries"].as_array().expect("entries")
}

/// Each entry as "who did what [about]", newest first.
fn lines(page: &Value) -> Vec<String> {
    entries(page)
        .iter()
        .map(|entry| {
            let text = |value: &Value| value.as_str().unwrap_or("-").to_owned();
            format!(
                "{} {} [{}]",
                text(&entry["who"]),
                text(&entry["did"]),
                text(&entry["about"]["name"])
            )
        })
        .collect()
}

/// The session of someone who typed their password a moment ago.
fn reentered_in_a(office: &Office) -> Value {
    json!({
        "company_id": office.pair.a.company.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    })
}

async fn export(app: &Application, office: &Office, user: &User, query: &str) -> TestResponse {
    app.post(format!("/activity/export{query}"))
        .acting_as(user)
        .with_session(reentered_in_a(office))
        .await
}

/// The rows of a CSV whose every cell is quoted, the first being the columns.
fn cells(file: &str) -> Vec<Vec<String>> {
    let body = file.strip_prefix('\u{feff}').expect("the mark for Excel");
    body.strip_suffix("\"\r\n")
        .expect("a last line")
        .split("\"\r\n")
        .map(|line| {
            line.strip_prefix('"')
                .expect("a quoted cell")
                .split("\",\"")
                .map(|cell| cell.replace("\"\"", "\""))
                .collect()
        })
        .collect()
}

/// Every ability, as the preset Admin role has.
fn admin() -> Abilities {
    Abilities::from_names(["use", "download", "export", "admin", "inbox_review"])
        .expect("abilities there are")
}

fn origin() -> Origin {
    Origin::new(
        [203, 0, 113, 7].into(),
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36",
    )
}

async fn view(company: Ulid, user: i64, document: Ulid) -> laravel::Result<()> {
    let _receipt =
        activity::record_access(company, user, Access::Viewed, document, 1, &origin()).await?;
    Ok(())
}

/// Set when the entries of `action` happened, as nothing in the app can.
async fn happened(action: &str, at: &str) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query(db::AssertSqlSafe(format!(
            "SET CONSTRAINTS ALL IMMEDIATE; SET LOCAL session_replication_role = replica;
             UPDATE activity_log SET occurred_at = '{at}' WHERE action = '{action}';
             SET LOCAL session_replication_role = origin; SET CONSTRAINTS ALL DEFERRED"
        )))
        .unprepared()
        .await?;
        Ok(())
    })
    .await
}

/// Some of everything, by several people: a Document moved, one opened, a
/// Folder made and its grants changed, a role changed.
async fn some_work(office: &Office) -> laravel::Result<Ulid> {
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let (lease, _, _) = lease(office);
    view(a, office.jose.id, lease).await?;
    folders::move_document(a, maria, lease, office.general).await?;
    let plans = folders::create(a, maria, admin(), None, "Plans").await?;
    folders::set_grant(
        &reentered(),
        a,
        maria,
        plans,
        GranteeId::Person(office.pia.id),
        Level::View,
    )
    .await?;
    Ok(plans)
}

#[laravel::test]
async fn an_admin_reads_who_did_what_newest_first(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    let (lease, _, _) = lease(&office);
    let plans = some_work(&office).await?;

    let shown = page(&app, &office, maria, "").await;
    assert_eq!(
        lines(&shown),
        [
            "Maria Santos gave Pia Lim View on it [Plans]",
            "Maria Santos created it as Plans [Plans]",
            "Maria Santos moved it from Contracts to General [Lease contract]",
            "Jose Reyes viewed v1 [Lease contract]",
        ]
    );
    let seen = entries(&shown);
    // Who opened something is told with where from.
    assert_eq!(seen[3]["notes"], json!(["Chrome on Windows · 203.0.113.7"]));
    // What it is about is a link where she can open it.
    assert_eq!(
        seen[2]["about"],
        json!({ "id": lease, "name": "Lease contract", "href": format!("/documents/{lease}") })
    );
    assert_eq!(
        seen[0]["about"]["href"],
        json!(format!("/folders?folder={plans}&tab=access"))
    );
    // Neither the raw values nor anyone's id is sent.
    for entry in seen {
        let mut names: Vec<_> = entry.as_object().expect("an entry").keys().collect();
        names.sort();
        assert_eq!(
            names,
            [
                "about", "action", "at", "changes", "did", "id", "notes", "who"
            ]
        );
    }

    // In Trash the Document has no page to open; deleted, only the title its
    // last entry keeps.
    trash_document(office.pair.a.company, lease, maria.id).await?;
    let trashed = page(&app, &office, maria, "").await;
    assert_eq!(
        entries(&trashed)[2]["about"],
        json!({ "id": lease, "name": "Lease contract", "href": null })
    );
    trash::delete_document(
        &reentered(),
        office.pair.a.company,
        maria.id,
        admin(),
        lease,
        Category::Disposal,
        "Past its term",
    )
    .await?;
    let gone = page(&app, &office, maria, "").await;
    let last = &entries(&gone)[0];
    assert_eq!(last["did"], json!("deleted it permanently"));
    assert_eq!(
        last["notes"],
        json!(["Category: Disposal", "Reason: Past its term"])
    );
    assert_eq!(
        last["about"],
        json!({ "id": lease, "name": "Lease contract", "href": null })
    );
    Ok(())
}

/// ROADMAP W5.4: a View-only user never sees IPs or views; nor does anyone
/// who is not an admin, on the page or in a file.
#[laravel::test]
async fn only_an_admin_has_the_page(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    some_work(&office).await?;
    for user in [&office.vera, &office.jose] {
        for answer in [
            opened(&app, &office, user, "").await,
            export(&app, &office, user, "").await,
        ] {
            answer.assert_status(403);
            answer.assert_dont_see("203.0.113.7");
            answer.assert_dont_see("Lease contract");
        }
    }
    let a = office.pair.a.company;
    assert_eq!(
        refused("ability:admin").await?.len(),
        4,
        "each refusal is in the Security log"
    );
    assert!(logged(a, "activity.exported").await?.is_empty());
    Ok(())
}

/// The leak test (D-056, D-152): with a Confidential folder she cannot open,
/// the page is the same as if nothing had happened there.
#[laravel::test]
async fn a_confidential_folder_leaves_no_trace_for_an_admin_outside_it(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria, jose) = (office.pair.a.company, &office.pair.both, &office.jose);
    let personnel = office.personnel;
    some_work(&office).await?;
    let before = page(&app, &office, maria, "").await;
    let file_before = export(&app, &office, maria, "").await.text();

    // All of it by Jose, who manages Personnel.
    let letter = filed(a, personnel, "Warning letter", jose.id).await?;
    view(a, jose.id, letter).await?;
    let staff = Abilities::NONE;
    let inside = folders::create(a, jose.id, staff, Some(personnel), "Hearings").await?;
    folders::rename(a, jose.id, inside, "Hearings 2026").await?;
    folders::set_grant(
        &reentered(),
        a,
        jose.id,
        personnel,
        GranteeId::Person(office.vera.id),
        Level::View,
    )
    .await?;
    let empty = folders::create(a, jose.id, staff, Some(personnel), "Old cases").await?;
    folders::delete(a, jose.id, empty).await?;
    // And another admin gives herself access, which its managers see.
    let rosa = fixtures::user("Rosa Diaz", "rosa@delacruz.test").await?;
    fixtures::member(a, rosa.id, "Admin").await?;
    folders::add_admin(&reentered(), a, rosa.id, admin(), personnel, Level::Manage).await?;

    let mut after = page(&app, &office, maria, "").await;
    // Her own export is new, and Rosa is a member now; nothing else is.
    assert_eq!(
        lines(&after)[0],
        "Maria Santos exported the Activity log (4 entries) [-]"
    );
    after["entries"].as_array_mut().expect("entries").remove(0);
    after["people"] = before["people"].clone();
    assert_eq!(after, before);
    let file_after = export(&app, &office, maria, "?kind=folders").await.text();
    for hidden in ["Personnel", "Hearings", "Old cases", "Warning letter"] {
        assert!(!file_before.contains(hidden) && !file_after.contains(hidden));
    }
    assert_eq!(cells(&file_after).len(), 3, "{file_after}");

    // Asking about it is asking about nothing: the same answer as for an id
    // that never was, or company B's.
    let unknown = page(&app, &office, maria, &format!("?about={}", str::ulid())).await;
    assert_eq!(unknown["about"], json!({ "name": null }));
    assert!(entries(&unknown).is_empty());
    for id in [personnel, inside, letter, empty, office.pair.b.folders[1]] {
        let asked = page(&app, &office, maria, &format!("?about={id}")).await;
        assert_eq!(asked, unknown, "{id}");
    }
    // Nor does a place in the list that is not there give anything but the
    // newest page.
    let newest = page(&app, &office, maria, &format!("?before={}", str::ulid())).await;
    assert_eq!(newest, page(&app, &office, maria, "").await);

    // Rosa, let in, reads it all.
    let hers = lines(&page(&app, &office, &rosa, "").await);
    for line in [
        "Rosa Diaz added themselves as an admin, with Manage [Personnel]",
        "Jose Reyes gave Vera Cruz View on it [Personnel]",
        "Jose Reyes renamed it from Hearings to Hearings 2026 [Personnel › Hearings 2026]",
        "Jose Reyes viewed v1 [Warning letter]",
    ] {
        assert!(hers.contains(&line.to_owned()), "{line}: {hers:?}");
    }
    // But not what Maria exported: how much would tell of entries that one
    // of them cannot see.
    assert!(
        hers.contains(&"Maria Santos exported the Activity log [-]".to_owned()),
        "{hers:?}"
    );
    Ok(())
}

/// A Folder she cannot open is left out of the sentence, and nothing says so.
#[laravel::test]
async fn a_move_out_of_a_confidential_folder_does_not_name_it(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let letter = filed(a, office.personnel, "Clearance", office.jose.id).await?;
    folders::set_grant(
        &reentered(),
        a,
        office.pair.both.id,
        office.contracts,
        GranteeId::Person(office.jose.id),
        Level::Manage,
    )
    .await?;
    folders::move_document(a, office.jose.id, letter, office.contracts).await?;
    let shown = page(&app, &office, &office.pair.both, "?kind=documents").await;
    assert_eq!(
        lines(&shown),
        ["Jose Reyes moved it to Contracts [Clearance]"]
    );
    let page = opened(&app, &office, &office.pair.both, "?kind=documents").await;
    page.assert_dont_see(&office.personnel.to_string());
    Ok(())
}

#[laravel::test]
async fn the_filters_narrow_the_list(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (maria, jose) = (&office.pair.both, &office.jose);
    let (lease, _, _) = lease(&office);
    let plans = some_work(&office).await?;
    // Manila's 22 December is from 16:00 on the 21st to 16:00 UTC.
    happened("document.viewed", "2026-12-21T15:59:59Z").await?;
    happened("document.moved", "2026-12-21T16:00:00Z").await?;
    happened("folder.created", "2026-12-22T15:59:59Z").await?;
    happened("folder.grant_changed", "2026-12-22T16:00:00Z").await?;

    let actions = async |query: String| -> Vec<String> {
        entries(&page(&app, &office, maria, &query).await)
            .iter()
            .map(|entry| entry["action"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    let (viewed, moved, created, granted) = (
        "document.viewed",
        "document.moved",
        "folder.created",
        "folder.grant_changed",
    );
    for (query, expected) in [
        (String::new(), vec![granted, created, moved, viewed]),
        (format!("?person={}", jose.id), vec![viewed]),
        (
            format!("?person={}", maria.id),
            vec![granted, created, moved],
        ),
        ("?kind=documents".to_owned(), vec![moved]),
        ("?kind=access".to_owned(), vec![viewed]),
        ("?kind=folders".to_owned(), vec![granted, created]),
        ("?kind=people".to_owned(), vec![]),
        (format!("?about={lease}"), vec![moved, viewed]),
        (format!("?about={plans}"), vec![granted, created]),
        ("?from=2026-12-22".to_owned(), vec![granted, created, moved]),
        ("?to=2026-12-22".to_owned(), vec![created, moved, viewed]),
        (
            "?from=2026-12-22&to=2026-12-22".to_owned(),
            vec![created, moved],
        ),
        ("?from=2026-12-23&to=2026-12-22".to_owned(), vec![]),
        (
            format!("?about={lease}&person={}&kind=access", jose.id),
            vec![viewed],
        ),
        (format!("?about={lease}&person={}", office.pia.id), vec![]),
        // What does not fit is dropped: no such day, or a person who is not
        // of this company.
        (
            "?from=0001-01-01&person=999999".to_owned(),
            vec![granted, created, moved, viewed],
        ),
    ] {
        assert_eq!(actions(query.clone()).await, expected, "{query}");
    }

    let shown = page(
        &app,
        &office,
        maria,
        &format!("?about={lease}&from=2026-12-01&kind=access"),
    )
    .await;
    assert_eq!(shown["about"], json!({ "name": "Lease contract" }));
    assert_eq!(
        shown["asked"],
        json!({ "person": null, "kind": "access", "from": "2026-12-01", "to": null })
    );
    let folder = page(&app, &office, maria, &format!("?about={plans}")).await;
    assert_eq!(folder["about"], json!({ "name": "Plans" }));
    assert_eq!(
        shown["people"],
        json!([
            { "id": jose.id, "name": "Jose Reyes" },
            { "id": maria.id, "name": "Maria Santos" },
            { "id": office.pia.id, "name": "Pia Lim" },
            { "id": office.vera.id, "name": "Vera Cruz" },
        ])
    );
    assert_eq!(shown["kinds"].as_array().map(Vec::len), Some(7));
    Ok(())
}

/// "Everything about this" of a Document is also its Versions and what was
/// deleted of it. A deleted Version's other entries are gone from every
/// reader (D-155), here that Version 1 became Superseded.
#[laravel::test]
async fn everything_about_a_document_includes_its_versions(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (lease, _, draft) = lease(&office);
    let other = filed(a, office.contracts, "Another", maria.id).await?;
    app::versions::mark_official(a, maria.id, draft, None).await?;
    support::trash::trash_version(a, office.pair.a.versions[2], maria.id).await?;
    trash::delete_version(
        &reentered(),
        a,
        maria.id,
        admin(),
        office.pair.a.versions[2],
        Category::CleanUp,
        "A copy",
    )
    .await?;
    folders::move_document(a, maria.id, other, office.general).await?;
    let shown = page(&app, &office, maria, &format!("?about={lease}")).await;
    assert_eq!(
        lines(&shown),
        [
            "Maria Santos deleted v1 permanently [Lease contract]",
            "Maria Santos marked v2 Official [Lease contract]",
        ]
    );
    Ok(())
}

/// The page looks at a few entries at a time (Q5, D-174): a long stretch she
/// may not see neither ends her list nor shows in it, in either direction.
#[laravel::test]
async fn a_long_stretch_she_may_not_see_does_not_end_the_list(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria, jose) = (office.pair.a.company, &office.pair.both, &office.jose);
    for number in 1..=40 {
        folders::rename(a, maria.id, office.contracts, &format!("Early {number}")).await?;
    }
    for number in 1..=230 {
        folders::rename(a, jose.id, office.personnel, &format!("Hidden {number}")).await?;
    }
    for number in 1..=30 {
        folders::rename(a, maria.id, office.contracts, &format!("Late {number}")).await?;
    }
    let renamed = |page: &Value| -> Vec<String> {
        let name = |entry: &Value| {
            let did = entry["did"].as_str().unwrap_or_default();
            did.rsplit(" to ").next().unwrap_or_default().to_owned()
        };
        entries(page).iter().map(name).collect()
    };
    let named = |name: &str, from: i32, to: i32| -> Vec<String> {
        (to..=from).rev().map(|n| format!("{name} {n}")).collect()
    };

    let first = page(&app, &office, maria, "").await;
    assert_eq!(
        renamed(&first),
        [named("Late", 30, 1), named("Early", 40, 21)].concat()
    );
    let place = first["older"].as_str().expect("older ones");
    let second = page(&app, &office, maria, &format!("?before={place}")).await;
    assert_eq!(renamed(&second), named("Early", 20, 1));
    assert_eq!(second["older"], json!(null));

    // Newer than the fifth of the early ones, across the same stretch.
    let fifth = entries(&second)[15]["id"].as_str().expect("an id");
    let back = page(&app, &office, maria, &format!("?after={fifth}")).await;
    assert_eq!(
        renamed(&back),
        [named("Late", 15, 1), named("Early", 40, 6)].concat()
    );
    Ok(())
}

#[laravel::test]
async fn pages_of_fifty_go_older_and_back(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    // One transaction: every entry has the same time, so only their order in
    // the chain tells them apart.
    for number in 1..=120 {
        folders::rename(a, maria.id, office.contracts, &format!("Name {number}")).await?;
    }
    let numbers = |page: &Value| -> Vec<i32> {
        entries(page)
            .iter()
            .filter_map(|entry| entry["did"].as_str()?.rsplit(' ').next()?.parse().ok())
            .collect()
    };
    let down = |from: i32, to: i32| (to..=from).rev().collect::<Vec<_>>();
    let id = |value: &Value| value.as_str().expect("a place").to_owned();

    let first = page(&app, &office, maria, "").await;
    assert_eq!(numbers(&first), down(120, 71));
    assert_eq!(first["newer"], json!(null));
    let older =
        async |from: &Value| page(&app, &office, maria, &format!("?before={}", id(from))).await;
    let newer =
        async |from: &Value| page(&app, &office, maria, &format!("?after={}", id(from))).await;
    let second = older(&first["older"]).await;
    assert_eq!(numbers(&second), down(70, 21));
    let third = older(&second["older"]).await;
    assert_eq!(numbers(&third), down(20, 1));
    assert_eq!(third["older"], json!(null));

    let back = newer(&third["newer"]).await;
    assert_eq!(numbers(&back), down(70, 21));
    assert_eq!(back["older"], second["older"]);
    let start = newer(&back["newer"]).await;
    assert_eq!(numbers(&start), down(120, 71));
    assert_eq!(start["newer"], json!(null));
    assert_eq!(start["older"], first["older"]);
    // Fewer than a page newer: the newest page, whole.
    let entry = entries(&first)[10]["id"].clone();
    assert_eq!(numbers(&newer(&entry).await), down(120, 71));
    // The filters go along.
    let none = page(
        &app,
        &office,
        maria,
        &format!("?kind=people&before={}", id(&first["older"])),
    )
    .await;
    assert!(entries(&none).is_empty());
    assert_eq!(PER_PAGE, 50);
    Ok(())
}

#[laravel::test]
async fn people_who_left_keep_their_name_and_staff_have_none(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria, jose) = (office.pair.a.company, &office.pair.both, &office.jose);
    let (lease, _, _) = lease(&office);
    view(a, jose.id, lease).await?;
    // Company B's Jose has the same name, and is nobody here.
    let theirs = User::with_email(office.pair.b.colleague_email)
        .await?
        .expect("B's colleague");
    let filed_in_b = office.pair.b.documents[2];
    view(office.pair.b.company, theirs.id, filed_in_b).await?;
    let ana = fixtures::staff("Ana Staff", "ana@recordant.test").await?;
    tenancy::within(a, async |tx| {
        activity::record(
            tx,
            a,
            Some(ana.id),
            &activity::Event::FolderRenamed {
                folder: office.general,
                old: "A",
                new: "B",
            },
        )
        .await
    })
    .await?;
    // Nor is he asked for a Document any more (W10.3).
    db::query!("DELETE FROM approvals WHERE company_id = {a}")
        .delete()
        .await?;
    db::query!("DELETE FROM document_requests WHERE company_id = {a}")
        .delete()
        .await?;
    db::query!("DELETE FROM folder_grants WHERE company_id = {a} AND user_id = {jose.id}")
        .delete()
        .await?;
    db::query!("DELETE FROM memberships WHERE company_id = {a} AND user_id = {jose.id}")
        .delete()
        .await?;

    let shown = page(&app, &office, maria, "").await;
    assert_eq!(
        lines(&shown),
        [
            "Recordant renamed it from A to B [General]",
            "Jose Reyes (no longer in the company) viewed v1 [Lease contract]",
        ]
    );
    let choices = shown["people"].as_array().expect("people");
    assert_eq!(
        choices.last(),
        Some(&json!({ "id": jose.id, "name": "Jose Reyes (no longer in the company)" }))
    );
    assert_eq!(choices.len(), 4, "{choices:?}");
    assert!(!shown.to_string().contains("Ana Staff"));
    let his = page(&app, &office, maria, &format!("?person={}", jose.id)).await;
    assert_eq!(entries(&his).len(), 1);
    // Neither a member of staff nor someone of B is a person to ask for.
    for id in [ana.id, theirs.id] {
        let asked = page(&app, &office, maria, &format!("?person={id}")).await;
        assert_eq!(asked["asked"]["person"], json!(null), "{id}");
    }

    // As the app role itself: the function gives nobody of company B.
    let people = tenancy::within(a, async |tx| activity::people(tx).await).await?;
    let ids: Vec<i64> = people.iter().map(|person| person.user_id).collect();
    assert!(!ids.contains(&theirs.id), "{people:?}");
    assert_eq!(ids.len(), 5);
    let staff = people.iter().find(|person| person.user_id == ana.id);
    assert_eq!(
        staff.map(|person| (person.staff, person.name.as_deref())),
        Some((true, None)),
        "the database itself gives no staff name"
    );
    let nowhere = db::transaction(async |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_app")
            .statement()
            .await?;
        activity::people(tx).await
    })
    .await
    .expect_err("people of no company");
    assert!(
        format!("{nowhere:#}").contains("no company is set"),
        "{nowhere:#}"
    );
    Ok(())
}

#[laravel::test]
async fn blanked_details_are_said_to_be_erased(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    let plans = folders::create(office.pair.a.company, maria.id, admin(), None, "Plans").await?;
    // As the purge role, the only one that may (D-061).
    db::transaction(async |tx| {
        let a = office.pair.a.company;
        tx.query(db::AssertSqlSafe(format!(
            "SELECT set_config('app.company_id', '{a}', true); SET LOCAL ROLE recordant_purge;
             UPDATE activity_payloads SET payload = '{{}}', secret = NULL, redacted_at = now()
             WHERE entry_id IN (SELECT id FROM activity_log WHERE subject_id = '{plans}');
             SET LOCAL ROLE NONE; SELECT set_config('app.company_id', '', true)"
        )))
        .unprepared()
        .await?;
        Ok(())
    })
    .await?;
    let shown = page(&app, &office, maria, "").await;
    assert_eq!(lines(&shown), ["Maria Santos created it [Plans]"]);
    assert_eq!(entries(&shown)[0]["notes"], json!([ERASED]));
    let file = export(&app, &office, maria, "").await.text();
    assert_eq!(cells(&file)[1][4], ERASED);
    Ok(())
}

#[laravel::test]
async fn the_file_holds_what_the_filters_find_and_is_logged(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (lease, _, _) = lease(&office);
    let plans = some_work(&office).await?;
    folders::rename(a, maria.id, plans, "Plans, \"new\"").await?;
    app::versions::withdraw(a, maria.id, office.pair.a.versions[2], "=1+1", Some("ok")).await?;
    happened("document.viewed", "2026-12-21T16:05:07Z").await?;

    for (query, filters) in [
        ("", json!({})),
        ("?kind=folders", json!({ "kind": "folders" })),
        (
            "?from=2026-12-22&to=2026-12-22&about=LEASE&person=JOSE",
            json!({ "from": "2026-12-22", "to": "2026-12-22", "about": lease, "person": office.jose.id }),
        ),
    ] {
        let query = query
            .replace("LEASE", &lease.to_string())
            .replace("JOSE", &office.jose.id.to_string());
        let shown = page(&app, &office, maria, &query).await;
        let answer = export(&app, &office, maria, &query).await;
        answer.assert_ok();
        answer.assert_header_contains("content-type", "text/csv");
        answer.assert_header_contains("content-disposition", "attachment");
        answer.assert_header_contains("content-disposition", "recordant-activity-20");
        let text = answer.text();
        if text.contains("created it as Plans") {
            assert!(text.contains(r#","Plans, ""new""","#), "{text}");
        }
        let file = cells(&text);
        assert_eq!(
            file[0],
            [
                "Time (Asia/Manila)",
                "Who",
                "What happened",
                "About",
                "Details",
                "IP address",
                "Device"
            ]
        );
        let told: Vec<String> = file[1..]
            .iter()
            .map(|row| {
                let about = if row[3].is_empty() { "-" } else { &row[3] };
                format!("{} {} [{about}]", row[1], row[2])
            })
            .collect();
        assert!(!told.is_empty());
        assert_eq!(told, lines(&shown), "{query}");
        for row in &file[1..] {
            assert!(row[0].ends_with(" +08:00"), "{row:?}");
        }

        // Its own entry: who, how many rows, which filters, where from.
        let exports = logged_exports(a).await?;
        let (by, payload, ip, device) = exports.last().expect("an entry");
        let mut expected = filters;
        expected["rows"] = json!(told.len());
        assert_eq!((*by, payload), (maria.id, &expected), "{query}");
        assert!(ip.is_some() && device.is_some());
    }
    assert_eq!(logged_exports(a).await?.len(), 3);

    let his = format!("?kind=access&person={}", office.jose.id);
    let viewed = export(&app, &office, maria, &his).await;
    let row = &cells(&viewed.text())[1];
    assert_eq!(
        row[..],
        [
            "2026-12-22 00:05:07 +08:00",
            "Jose Reyes",
            "viewed v1",
            "Lease contract",
            "",
            "203.0.113.7",
            "Chrome on Windows"
        ]
    );
    // The page tells her of her export with its filters.
    let shown = page(&app, &office, maria, "?kind=access").await;
    let newest = &entries(&shown)[0];
    assert_eq!(newest["did"], json!("exported the Activity log (1 entry)"));
    assert_eq!(
        newest["notes"].as_array().expect("notes")[..2],
        [
            json!("Person: Jose Reyes"),
            json!("Kind: Views, downloads and exports")
        ]
    );
    Ok(())
}

/// Every export's entry, oldest first: who, its values, and where from.
async fn logged_exports(
    company: Ulid,
) -> laravel::Result<Vec<(i64, Value, Option<String>, Option<String>)>> {
    db::query!(
        "SELECT l.actor_id, p.payload::text AS payload, host(l.ip) AS ip, l.device
         FROM activity_log l
         JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         JOIN activity_chain c ON c.company_id = l.company_id AND c.entry_id = l.id
         WHERE l.company_id = {company} AND l.action = 'activity.exported' ORDER BY c.position"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        let payload: String = row.try_get("payload")?;
        Ok((
            row.try_get("actor_id")?,
            serde_json::from_str(&payload).map_err(|e| laravel::Error::msg(e.to_string()))?,
            row.try_get("ip")?,
            row.try_get("device")?,
        ))
    })
    .collect()
}

/// The file gives the old and new values as the page does, and a Folder that
/// is gone keeps the name its last entry has, with no page to open.
#[laravel::test]
async fn changed_values_and_deleted_folders_are_told_in_both(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (lease, _, _) = lease(&office);
    let old_plans = folders::create(a, maria.id, admin(), None, "Old plans").await?;
    folders::delete(a, maria.id, old_plans).await?;
    let (id, by) = (str::ulid(), maria.id);
    let payload = json!({
        "old": { "title": "Lease", "reference": null, "expiry_date": "2027-01-31" },
        "new": { "title": "Lease contract", "reference": "LC-1", "expiry_date": null },
        "labels": {},
    })
    .to_string();
    tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "SELECT activity_add({a}, {id}, {by}, 'document.details_changed', 'document', {lease}, {payload}::jsonb)"
        )
        .statement()
        .await
    })
    .await?;

    let shown = page(&app, &office, maria, "").await;
    let seen = entries(&shown);
    assert_eq!(
        seen[0]["changes"],
        json!([
            { "label": "Title", "from": "Lease", "to": "Lease contract" },
            { "label": "Reference", "from": null, "to": "LC-1" },
            { "label": "Expiry date", "from": "Jan 31, 2027", "to": null },
        ])
    );
    assert_eq!(seen[1]["did"], json!("deleted it"));
    assert_eq!(
        seen[1]["about"],
        json!({ "id": old_plans, "name": "Old plans", "href": null })
    );
    let file = cells(&export(&app, &office, maria, "").await.text());
    assert_eq!(
        file[1][4],
        "Title: Lease → Lease contract; Reference: added LC-1; Expiry date: removed Jan 31, 2027"
    );
    assert_eq!(file[2][2..4], ["deleted it", "Old plans"]);
    Ok(())
}

/// A title is typed by anyone: in a spreadsheet it must stay text.
#[laravel::test]
async fn no_cell_is_a_formula(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let mut expected = BTreeMap::new();
    for title in ["=1+1", "+63 917", "-5", "@SUM(A1)", "\tx", "Plain = text"] {
        let document = filed(a, office.general, title, maria.id).await?;
        view(a, maria.id, document).await?;
        let cell = if title == "Plain = text" {
            title.to_owned()
        } else {
            format!("'{title}")
        };
        expected.insert(cell, 1);
    }
    let file = export(&app, &office, maria, "").await.text();
    let mut found = BTreeMap::new();
    for row in &cells(&file)[1..] {
        *found.entry(row[3].clone()).or_insert(0) += 1;
    }
    assert_eq!(found, expected);
    Ok(())
}

#[laravel::test]
async fn an_export_needs_the_ability_and_a_recent_password(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    some_work(&office).await?;
    let asked = app
        .post("/activity/export")
        .from("/activity")
        .acting_as(maria)
        .with_session(in_a(&office))
        .await;
    asked.assert_redirect_to("/activity");
    asked.assert_invalid_messages(&[("reentry", NEEDED)]);
    asked.assert_dont_see("Lease contract");

    // An admin whose role leaves out `export` has the page and no file,
    // however recent the password.
    fixtures::role(a, "Office manager", &["use", "admin"]).await?;
    let rosa = fixtures::user("Rosa Diaz", "rosa@delacruz.test").await?;
    fixtures::member(a, rosa.id, "Office manager").await?;
    let hers = opened(&app, &office, &rosa, "").await;
    hers.assert_ok();
    hers.assert_inertia().equals("auth.can.export", false);
    let answer = export(&app, &office, &rosa, "").await;
    answer.assert_status(403);
    answer.assert_dont_see("Lease contract");
    assert_eq!(refused("ability:export").await?, [(Some(rosa.id), Some(a))]);
    assert!(logged_exports(a).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn no_file_without_its_entry_or_beyond_the_limit(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    some_work(&office).await?;
    let reader = Reader {
        user: maria.id,
        abilities: admin(),
    };
    let made = async |most: i64| {
        let asked = Asked::default();
        activity_list::export(&reentered(), a, reader, asked, most, &origin()).await
    };
    // Four entries: a limit of four is enough, and three is not.
    let error = made(3).await.expect_err("a file beyond the limit");
    assert!(
        format!("{error:?}").contains(&activity::too_many(3)),
        "{error:?}"
    );
    assert!(logged_exports(a).await?.is_empty());
    let (file, _) = made(4).await?;
    assert_eq!(cells(&file).len(), 5);
    assert_eq!(logged_exports(a).await?.len(), 1);
    assert_eq!(
        activity::too_many(activity_list::MOST_ROWS),
        "These filters find more than 50,000 entries, the most one file can hold. Choose a shorter period."
    );

    db::query!("REVOKE INSERT ON activity_log FROM recordant_app")
        .statement()
        .await?;
    let answer = export(&app, &office, maria, "").await;
    answer.assert_status(503);
    answer.assert_dont_see("Lease contract");
    let error = made(100).await.expect_err("a file with no entry");
    assert_eq!(error.status(), 503);
    assert!(
        format!("{error:#}").contains(EXPORT_NOT_LOGGED),
        "{error:#}"
    );
    assert_eq!(logged_exports(a).await?.len(), 1);
    Ok(())
}

/// The database holds the shape of an export's entry too.
#[laravel::test]
async fn an_exports_entry_says_where_from_and_names_no_document(
    _app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let (lease, _, _) = lease(&office);
    let add = async |action: &'static str,
                     kind: &'static str,
                     about: Option<Ulid>,
                     ip: Option<&'static str>| {
        let id = str::ulid();
        let device = ip.map(|_| "Chrome on Windows");
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "SELECT activity_add({a}, {id}, {maria}, {action}, {kind}, {about}, NULL, NULL, {ip}::inet, {device})"
            )
            .statement()
            .await
        })
        .await
    };
    let ip = Some("203.0.113.7");
    add("activity.exported", "activity_log", None, ip).await?;
    for (action, kind, about, ip) in [
        ("activity.exported", "activity_log", None, None),
        ("activity.exported", "document", Some(lease), ip),
        ("document.moved", "document", Some(lease), ip),
    ] {
        let error = add(action, kind, about, ip)
            .await
            .expect_err("a wrong entry was kept");
        assert!(
            format!("{error:#}").contains("activity_log_only_access_records_where_from"),
            "{action} {kind}: {error:#}"
        );
    }
    Ok(())
}

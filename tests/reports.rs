//! Reports (W10.7, D-232): each counts for the person who looks, from what
//! they can open, and says nothing of what they cannot; and what taking one
//! away as a CSV needs.

mod support;

use app::abilities::Abilities;
use app::activity::Origin;
use app::links::To;
use app::models::User;
use app::reports::{self, Asked, Report, Viewer};
use app::testing::{fixtures, reentered};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde_json::{Value, json};
use support::folders::{Office, in_a, office, refused};
use support::trash::{filed, trash_document};

/// The report at `query` as `user` sees it, with the page around it.
async fn shown(app: &Application, office: &Office, user: &User, query: &str) -> Value {
    let page = app
        .get(format!("/reports{query}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page.assert_inertia().prop("shown").cloned().expect("shown")
}

/// Its lines, each as these of its values.
fn lines(shown: &Value, keys: &[&str]) -> Vec<String> {
    let text = |value: &Value| {
        value
            .as_str()
            .map_or_else(|| value.to_string(), ToOwned::to_owned)
    };
    shown["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| {
            keys.iter()
                .map(|key| text(&line[key]))
                .collect::<Vec<_>>()
                .join(" | ")
        })
        .collect()
}

async fn export(app: &Application, office: &Office, user: &User, query: &str) -> TestResponse {
    app.post(format!("/reports/export{query}"))
        .acting_as(user)
        .with_session(json!({
            "company_id": office.pair.a.company.to_string(),
            "reentry.confirmed_at": laravel::now().timestamp().as_second(),
        }))
        .await
}

/// Who took which reports, as the log says it: its entry is about the company,
/// so it names no record.
async fn taken(company: Ulid) -> laravel::Result<Vec<(i64, Value)>> {
    let rows = db::query!(
        "SELECT l.actor_id, p.payload::text AS payload FROM activity_log l
         JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND l.action = 'report.exported' AND l.subject_id IS NULL ORDER BY l.id"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            let payload: String = row.try_get("payload")?;
            let payload = serde_json::from_str(&payload);
            Ok((
                row.try_get("actor_id")?,
                payload.map_err(|e| laravel::Error::msg(e.to_string()))?,
            ))
        })
        .collect()
}

fn today() -> laravel::Result<Date> {
    app::details::today()
}

/// A Document of `document_type` in `folder`, Official or a Draft alone, that
/// expires on `expires`.
async fn document(
    office: &Office,
    (folder, title): (Ulid, &str),
    document_type: Ulid,
    official: bool,
    expires: Option<Date>,
) -> laravel::Result<Ulid> {
    let (a, by) = (office.pair.a.company, office.jose.id);
    let id = filed(a, folder, title, by).await?;
    db::query!(
        "UPDATE documents SET document_type_id = {document_type}, expiry_date = {expires} WHERE id = {id}"
    )
    .update()
    .await?;
    if official {
        let version: Option<Ulid> = db::query!("SELECT id FROM versions WHERE document_id = {id}")
            .scalar()
            .await?;
        fixtures::state(a, version.expect("a Version"), "official").await?;
    }
    Ok(id)
}

#[laravel::test]
async fn documents_are_counted_by_type_for_whoever_looks(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, pia, vera, maria) = (&office.jose, &office.pia, &office.vera, &office.pair.both);
    let a = office.pair.a.company;
    let plan = fixtures::custom_type(a, "A plan", "Number").await?.0;
    let memo = fixtures::custom_type(a, "B memo", "Number").await?.0;
    let day = today()?;
    let yesterday = day.checked_sub(1.day())?;
    document(&office, (office.contracts, "One"), plan, true, Some(day)).await?;
    document(
        &office,
        (office.contracts, "Two"),
        plan,
        false,
        Some(yesterday),
    )
    .await?;
    let gone = document(&office, (office.contracts, "Gone"), plan, true, None).await?;
    trash_document(a, gone, maria.id).await?;
    // Restricted, which Pia cannot open, and Confidential, which only Jose can.
    document(&office, (office.payroll, "Pay"), plan, true, None).await?;
    document(&office, (office.personnel, "Letter"), memo, true, None).await?;

    let counts = async |user: &User| {
        let found = shown(&app, &office, user, "").await;
        assert_eq!(found["report"], json!("types"));
        let mut mine = lines(&found, &["name", "documents", "no_official", "expired"]);
        mine.retain(|line| line.starts_with("A plan") || line.starts_with("B memo"));
        mine
    };
    assert_eq!(
        counts(jose).await,
        ["A plan | 3 | 1 | 1", "B memo | 1 | 0 | 0"]
    );
    // An admin is told of no Confidential folder: not even that there is a type.
    assert_eq!(counts(maria).await, ["A plan | 3 | 1 | 1"]);
    assert_eq!(counts(pia).await, ["A plan | 2 | 1 | 1"]);
    assert!(counts(vera).await.is_empty());
    Ok(())
}

#[laravel::test]
async fn what_expires_is_listed_nearest_first(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, pia, a) = (&office.jose, &office.pia, office.pair.a.company);
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    let day = today()?;
    for (title, days) in [
        ("Long ago", -400),
        ("Yesterday", -1),
        ("Today", 0),
        ("In 30", 30),
        ("In 31", 31),
        ("In 60", 60),
        ("In 61", 61),
        ("In 90", 90),
        ("In 91", 91),
    ] {
        let expires = Some(day.checked_add(days.days())?);
        document(
            &office,
            (office.contracts, title),
            permit,
            days == 0,
            expires,
        )
        .await?;
    }
    document(&office, (office.contracts, "Never"), permit, true, None).await?;
    document(&office, (office.payroll, "Hidden"), permit, true, Some(day)).await?;
    let gone = document(&office, (office.contracts, "Gone"), permit, true, Some(day)).await?;
    trash_document(a, gone, jose.id).await?;

    let titles = async |user: &User, when: &str| {
        let query = format!("?report=expiring&when={when}");
        let found = shown(&app, &office, user, &query).await;
        let lines = lines(&found, &["title"]);
        assert_eq!(found["total"], json!(lines.len()));
        lines
    };
    assert_eq!(titles(pia, "30").await, ["Today", "In 30"]);
    assert_eq!(
        titles(pia, "60").await,
        ["Today", "In 30", "In 31", "In 60"]
    );
    assert_eq!(
        titles(pia, "90").await,
        ["Today", "In 30", "In 31", "In 60", "In 61", "In 90"]
    );
    assert_eq!(titles(pia, "passed").await, ["Yesterday", "Long ago"]);
    assert_eq!(titles(jose, "30").await, ["Hidden", "Today", "In 30"]);
    let found = shown(&app, &office, pia, "?report=expiring&when=passed").await;
    assert_eq!(lines(&found, &["days"]), ["-1", "-400"]);
    let found = shown(&app, &office, jose, "?report=expiring").await;
    assert_eq!(
        lines(&found, &["type_name", "folder", "official"])[..2],
        [
            "Permit / Licence | Contracts › Payroll | true",
            "Permit / Licence | Contracts | true"
        ]
    );

    // A page holds 50, and past the end one starts again.
    for n in 0..50 {
        let title = format!("More {n:02}");
        document(
            &office,
            (office.contracts, &title),
            permit,
            false,
            Some(day),
        )
        .await?;
    }
    for (page, held, on) in [(1, 50, 1), (2, 2, 2), (9, 50, 1), (-3, 50, 1)] {
        let query = format!("?report=expiring&page={page}");
        let found = shown(&app, &office, pia, &query).await;
        assert_eq!(lines(&found, &["title"]).len(), held, "page {page}");
        assert_eq!((&found["page"], &found["total"]), (&json!(on), &json!(52)));
    }
    // The eighth is there as well, when there are so many.
    db::query!(
        "INSERT INTO documents (company_id, id, title, document_type_id, created_by, folder_id, status, filed_by, filed_at, expiry_date)
         SELECT company_id, new_ulid(), title, document_type_id, created_by, folder_id, status, filed_by, filed_at, expiry_date
         FROM documents, generate_series(1, 300) WHERE title = 'More 00'"
    )
    .insert()
    .await?;
    let found = shown(&app, &office, pia, "?report=expiring&page=8").await;
    assert_eq!(lines(&found, &["title"]).len(), 2);
    assert_eq!((&found["page"], &found["total"]), (&json!(8), &json!(352)));
    Ok(())
}

#[laravel::test]
async fn what_waits_in_the_inbox_is_counted_by_its_age(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, pia, maria, a) = (
        &office.jose,
        &office.pia,
        &office.pair.both,
        office.pair.a.company,
    );
    let by = maria.id;
    // Those the Office comes with would be counted too.
    db::query!(
        "UPDATE documents SET put_aside_at = now(), put_aside_by = {by}, put_aside_for = 'same_file' WHERE company_id = {a} AND status = 'inbox'"
    )
    .update()
    .await?;
    // At noon in Manila, so that a day is a day whenever this runs.
    let day = today()?;
    let wait = async |by: &User, name: &str, days: i32| -> laravel::Result<Ulid> {
        let item = fixtures::document(a, name, by.id).await?;
        let id = fixtures::upload(a, by.id, name, "clean", Some(item)).await?;
        let sent = day.checked_sub(days.days())?;
        db::query!(
            "UPDATE uploads SET created_at = ({sent}::date + time '12:00') AT TIME ZONE 'Asia/Manila' WHERE id = {id}"
        )
        .update()
        .await?;
        Ok(item)
    };
    for (name, days) in [
        ("0.pdf", 0),
        ("1.pdf", 1),
        ("7.pdf", 7),
        ("8.pdf", 8),
        ("30.pdf", 30),
        ("31.pdf", 31),
    ] {
        wait(pia, name, days).await?;
    }
    wait(jose, "his.pdf", 9).await?;
    let aside = wait(jose, "aside.pdf", 3).await?;
    db::query!("UPDATE documents SET put_aside_at = now(), put_aside_by = {by}, put_aside_for = 'same_file' WHERE id = {aside}")
        .update()
        .await?;

    let found = shown(&app, &office, pia, "?report=inbox").await;
    assert_eq!(
        found["ages"],
        json!({ "today": 1, "week": 2, "month": 2, "longer": 1 })
    );
    assert_eq!(
        lines(&found, &["filename", "days", "sender"]),
        [
            "31.pdf | 31 | Pia Lim",
            "30.pdf | 30 | Pia Lim",
            "8.pdf | 8 | Pia Lim",
            "7.pdf | 7 | Pia Lim",
            "1.pdf | 1 | Pia Lim",
            "0.pdf | 0 | Pia Lim"
        ]
    );
    // Someone who reviews everyone's sees what each sent.
    let found = shown(&app, &office, maria, "?report=inbox").await;
    assert_eq!(
        found["ages"],
        json!({ "today": 1, "week": 2, "month": 3, "longer": 1 })
    );
    assert_eq!(found["total"], json!(7));
    let found = shown(&app, &office, jose, "?report=inbox").await;
    assert_eq!(lines(&found, &["filename"]), ["his.pdf"]);
    Ok(())
}

/// Link `document` to a Contact or a Project.
async fn link(office: &Office, document: Ulid, (to, record): (To, Ulid)) -> laravel::Result<()> {
    let (a, by, id) = (office.pair.a.company, office.jose.id, str::ulid());
    let (contact, project) = match to {
        To::Contact => (Some(record), None),
        To::Project => (None, Some(record)),
    };
    db::query!(
        "INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, project_id, created_by)
         SELECT {a}, {id}, {document}, id, {contact}, {project}, {by} FROM link_types WHERE company_id = {a} AND name = 'About'"
    )
    .insert()
    .await?;
    Ok(())
}

async fn give(office: &Office, list: Ulid, (to, record): (To, Ulid)) -> laravel::Result<()> {
    let a = office.pair.a.company;
    let (contact, project) = match to {
        To::Contact => (Some(record), None),
        To::Project => (None, Some(record)),
    };
    db::query!(
        "INSERT INTO record_checklists (company_id, checklist_id, contact_id, project_id) VALUES ({a}, {list}, {contact}, {project})"
    )
    .insert()
    .await?;
    Ok(())
}

const MISSING: [&str; 6] = ["to", "name", "checklist", "types", "missing", "expired"];

#[laravel::test]
async fn a_checklist_that_is_not_complete_is_listed(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, pia, a) = (&office.jose, &office.pia, office.pair.a.company);
    // The renovation the Office comes with has one too.
    db::query!("DELETE FROM record_checklists WHERE company_id = {a}")
        .delete()
        .await?;
    let permit = fixtures::custom_type(a, "Permit", "Number").await?.0;
    let contract = fixtures::custom_type(a, "Contract", "Number").await?.0;
    let types = [permit, contract];
    let supplier = fixtures::checklist(a, "Supplier", To::Contact, &types, jose.id).await?;
    let fit_out = fixtures::checklist(a, "Fit-out", To::Project, &types, jose.id).await?;
    let ang = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let bay = fixtures::project(a, "Bay fit-out", None, None, jose.id).await?;
    let none = fixtures::contact(a, "No list", None, jose.id).await?;
    let left = fixtures::contact(a, "Left out", None, jose.id).await?;
    give(&office, supplier, (To::Contact, ang)).await?;
    give(&office, fit_out, (To::Project, bay)).await?;
    give(&office, supplier, (To::Contact, left)).await?;
    let by = jose.id;
    db::query!("UPDATE contacts SET deleted_at = now(), deleted_by = {by} WHERE id = {left}")
        .update()
        .await?;

    let list = async |user: &User| {
        let found = shown(&app, &office, user, "?report=missing").await;
        let lines = lines(&found, &MISSING);
        assert_eq!(found["total"], json!(lines.len()));
        lines
    };
    let nothing_there = [
        r#"contact | Ang Realty | Supplier | 2 | ["Contract","Permit"] | []"#,
        r#"project | Bay fit-out | Fit-out | 2 | ["Contract","Permit"] | []"#,
    ];
    assert_eq!(list(jose).await, nothing_there);

    // A Draft alone is not there, and one of another Contact is not its.
    let day = today()?;
    let draft = document(&office, (office.contracts, "Draft"), permit, false, None).await?;
    link(&office, draft, (To::Contact, ang)).await?;
    let theirs = document(&office, (office.contracts, "Theirs"), permit, true, None).await?;
    link(&office, theirs, (To::Contact, none)).await?;
    assert_eq!(list(jose).await, nothing_there);

    // One that expired yesterday, one that holds today, and one Pia cannot open.
    let yesterday = Some(day.checked_sub(1.day())?);
    let old = document(
        &office,
        (office.contracts, "Old"),
        contract,
        true,
        yesterday,
    )
    .await?;
    link(&office, old, (To::Contact, ang)).await?;
    link(&office, old, (To::Project, bay)).await?;
    let holds = document(&office, (office.payroll, "Holds"), permit, true, Some(day)).await?;
    link(&office, holds, (To::Contact, ang)).await?;
    link(&office, holds, (To::Project, bay)).await?;
    assert_eq!(
        list(jose).await,
        [
            r#"contact | Ang Realty | Supplier | 2 | [] | ["Contract"]"#,
            r#"project | Bay fit-out | Fit-out | 2 | [] | ["Contract"]"#,
        ]
    );
    assert_eq!(
        list(pia).await,
        [
            r#"contact | Ang Realty | Supplier | 2 | ["Permit"] | ["Contract"]"#,
            r#"project | Bay fit-out | Fit-out | 2 | ["Permit"] | ["Contract"]"#,
        ]
    );

    // Complete for Jose, and with it off his list alone.
    let new = document(&office, (office.payroll, "New"), contract, true, None).await?;
    link(&office, new, (To::Contact, ang)).await?;
    assert_eq!(
        list(jose).await,
        [r#"project | Bay fit-out | Fit-out | 2 | [] | ["Contract"]"#]
    );
    assert_eq!(list(pia).await.len(), 2);
    trash_document(a, new, jose.id).await?;
    assert_eq!(list(jose).await.len(), 2);
    Ok(())
}

/// What is linked to a duplicate, and its checklist, are of the one that was
/// kept (D-225), here as on its page.
#[laravel::test]
async fn a_duplicate_counts_for_the_one_that_was_kept(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, a) = (&office.jose, office.pair.a.company);
    db::query!("DELETE FROM record_checklists WHERE company_id = {a}")
        .delete()
        .await?;
    let permit = fixtures::custom_type(a, "Permit", "Number").await?.0;
    let contract = fixtures::custom_type(a, "Contract", "Number").await?.0;
    let both = fixtures::checklist(a, "Both", To::Contact, &[permit, contract], jose.id).await?;
    let one = fixtures::checklist(a, "One", To::Contact, &[contract], jose.id).await?;
    let kept = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let twin = fixtures::contact(a, "Ang Realty Inc", None, jose.id).await?;
    give(&office, both, (To::Contact, twin)).await?;
    let paper = document(&office, (office.contracts, "Permit"), permit, true, None).await?;
    link(&office, paper, (To::Contact, twin)).await?;
    app.post(format!("/contacts/{kept}/merge"))
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .form([("duplicate", twin.to_string())])
        .await
        .assert_redirect();
    let list = async || {
        lines(
            &shown(&app, &office, jose, "?report=missing").await,
            &MISSING,
        )
    };
    assert_eq!(
        list().await,
        [r#"contact | Ang Realty | Both | 2 | ["Contract"] | []"#]
    );
    // Its own list goes before that of the duplicate.
    give(&office, one, (To::Contact, kept)).await?;
    assert_eq!(
        list().await,
        [r#"contact | Ang Realty | One | 1 | ["Contract"] | []"#]
    );
    Ok(())
}

#[laravel::test]
async fn a_csv_needs_export_and_the_password_and_is_logged(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, pia, a) = (&office.jose, &office.pia, office.pair.a.company);
    // Whoever only works here looks, and takes nothing away.
    for report in ["types", "expiring", "inbox", "missing"] {
        let query = format!("?report={report}");
        assert_eq!(
            shown(&app, &office, pia, &query).await["report"],
            json!(report)
        );
        export(&app, &office, pia, &query).await.assert_forbidden();
    }
    assert_eq!(refused("ability:export").await?.len(), 4);
    db::query!("UPDATE roles SET abilities = abilities || ARRAY['export'] WHERE company_id = {a} AND name = 'Staff'")
        .update()
        .await?;
    app.post("/reports/export")
        .acting_as(pia)
        .with_session(in_a(&office))
        .await
        .assert_invalid(&["reentry"]);
    assert!(taken(a).await?.is_empty());

    let permit = fixtures::custom_type(a, "Permit", "Number").await?.0;
    let day = today()?;
    document(
        &office,
        (office.contracts, "=Fire permit"),
        permit,
        true,
        Some(day),
    )
    .await?;
    document(&office, (office.payroll, "Hidden"), permit, true, Some(day)).await?;
    let supplier = fixtures::checklist(a, "Supplier", To::Contact, &[permit], jose.id).await?;
    let ang = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    give(&office, supplier, (To::Contact, ang)).await?;
    let sent = fixtures::document(a, "scan.pdf", pia.id).await?;
    let sent = fixtures::upload(a, pia.id, "scan.pdf", "clean", Some(sent)).await?;
    db::query!("UPDATE uploads SET created_at = '2026-01-02 20:00Z' WHERE id = {sent}")
        .update()
        .await?;
    let waited = day.since("2026-01-03".parse::<Date>()?)?.get_days();

    for (report, columns, line) in [
        (
            "types",
            r#""Document type","Documents","Without an Official Version","Expired","As of (Asia/Manila)""#,
            r#""Permit","1","0","0",""#.to_owned(),
        ),
        (
            "expiring",
            r#""Expiry date","Title","Document type","Folder","Reference","Has an Official Version","As of (Asia/Manila)""#,
            format!(r#""{day}","'=Fire permit","Permit","Contracts","","Yes",""#),
        ),
        (
            "inbox",
            r#""Sent (Asia/Manila)","Days waiting","File","Sent by","As of (Asia/Manila)""#,
            format!(r#""2026-01-03 04:00:00 +08:00","{waited}","scan.pdf","Pia Lim",""#),
        ),
        (
            "missing",
            r#""Kind","Name","Checklist","Missing","Expired","As of (Asia/Manila)""#,
            r#""Contact","Ang Realty","Supplier","Permit","",""#.to_owned(),
        ),
    ] {
        let file = export(&app, &office, pia, &format!("?report={report}")).await;
        file.assert_ok();
        file.assert_header(
            "content-disposition",
            &format!("attachment; filename=\"recordant-report-{report}-{day}.csv\""),
        );
        let text = file.text();
        assert!(
            text.starts_with(&format!("\u{feff}{columns}\r\n")),
            "{text}"
        );
        let found = text.lines().find(|one| one.starts_with(&line));
        let found = found.unwrap_or_else(|| panic!("no {line} in {text}"));
        assert!(found.ends_with(" +08:00\""), "{found}");
        assert!(!text.contains("Hidden"), "{text}");
    }
    let said = taken(a).await?;
    let expected: Vec<_> = ["types", "expiring", "inbox", "missing"]
        .map(|report| (pia.id, json!({ "report": report })))
        .into();
    assert_eq!(said, expected);
    let from: Option<bool> = db::query!(
        "SELECT bool_and(ip IS NOT NULL AND device IS NOT NULL) FROM activity_log WHERE action = 'report.exported'"
    )
    .scalar()
    .await?;
    assert_eq!(from, Some(true));
    Ok(())
}

/// Someone who works in both companies, which look alike, sees each one's own.
#[laravel::test]
async fn a_report_is_of_one_company(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (maria, a, b) = (&office.pair.both, &office.pair.a, &office.pair.b);
    let day = today()?;
    db::query!("UPDATE documents SET expiry_date = {day} WHERE status = 'filed'")
        .update()
        .await?;
    for report in ["expiring", "inbox", "missing"] {
        let query = format!("?report={report}");
        for (mine, other) in [(a, b), (b, a)] {
            let page = app
                .get(format!("/reports{query}"))
                .acting_as(maria)
                .with_session(json!({ "company_id": mine.company.to_string() }))
                .await;
            page.assert_ok();
            let text = page
                .assert_inertia()
                .prop("shown")
                .expect("shown")
                .to_string();
            assert!(
                mine.ids().iter().any(|id| text.contains(&id.to_string())),
                "{report}: {text}"
            );
            for id in other.ids() {
                page.assert_dont_see(&id.to_string());
            }
        }
    }
    Ok(())
}

/// Too many lines for one file: no file, and nothing in the log.
#[laravel::test]
async fn a_file_holds_so_many_lines_and_no_more(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, a) = (&office.jose, office.pair.a.company);
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    for title in ["One", "Two", "Three"] {
        document(
            &office,
            (office.contracts, title),
            permit,
            true,
            Some(today()?),
        )
        .await?;
    }
    let viewer = Viewer {
        user: jose.id,
        abilities: Abilities::from_names(["use", "export"])?,
    };
    let asked = Asked {
        report: Report::Expiring,
        ..Asked::default()
    };
    let origin = Origin::new([203, 0, 113, 7].into(), "Firefox");
    let take =
        async |most: i64| reports::export(&reentered(), a, viewer, asked, most, &origin).await;
    let refused = take(2).await.map(|_| ()).expect_err("three lines");
    assert!(
        format!("{refused:?}").contains("more than 2 lines"),
        "{refused:?}"
    );
    assert!(taken(a).await?.is_empty());
    let (file, _) = take(3).await?;
    assert_eq!(file.lines().count(), 4);
    assert_eq!(taken(a).await?.len(), 1);
    Ok(())
}

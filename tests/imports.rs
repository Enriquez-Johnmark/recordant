//! W15.4 (D-220): an admin imports a folder or ZIP of up to 10,000 files.
//! What will happen, and everything that is wrong, is said before a file is
//! sent; each file then goes through every check, behind what people send
//! themselves, and the report says what became of each.

mod support;

use std::time::Instant;

use app::attaching::CHOOSE_FOLDER;
use app::document_types::NOT_OFFERED;
use app::imports::{self, COLUMNS, LATER, MOST_FILES};
use app::jobs::{ClearQuarantine, ReadVersion, ScanUpload};
use app::models::User;
use app::storage::Storage;
use app::testing::{fixtures, reentered};
use app::trash::{self, Category};
use app::{abilities, alerts, servers, tenancy};
use laravel::db;
use laravel::queue;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::antivirus::test_virus;
use support::folders::{Office, folder_named, in_a, logged, office};
use support::storage::{app_with_storage, configure_with_storage, pdf, put_part, storage_running};
use support::trash::{filed, trash_document};

async fn get(app: &Application, office: &Office, user: &User, uri: &str) -> TestResponse {
    app.get(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .await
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

async fn prop(app: &Application, office: &Office, user: &User, uri: &str, name: &str) -> Value {
    let page = get(app, office, user, uri).await;
    page.assert_ok();
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// What the page sends: files into Contracts, as invoices.
async fn asked(office: &Office, files: &[(&str, usize)]) -> laravel::Result<Value> {
    let invoice = fixtures::preset_type(office.pair.a.company, "purchase_invoice").await?;
    let files: Vec<_> = files
        .iter()
        .map(|(path, size)| json!({ "path": path, "size": size }))
        .collect();
    Ok(json!({ "folder": office.contracts, "document_type": invoice, "files": files }))
}

fn with(mut asked: Value, name: &str, value: impl serde::Serialize) -> Value {
    asked[name] = json!(value);
    asked
}

async fn start(app: &Application, office: &Office, asked: Value) -> String {
    let started = post(app, office, &office.pair.both, "/imports", asked).await;
    started.assert_ok();
    started.json()["id"].as_str().expect("an id").to_owned()
}

/// Send file `number` of the import, all of it. Jobs run at once in tests
/// unless the app has a queue, so it is checked by then.
async fn send(
    app: &Application,
    office: &Office,
    (import, number): (&str, i64),
    bytes: &[u8],
) -> laravel::Result<Ulid> {
    let maria = &office.pair.both;
    let uri = format!("/imports/{import}/files/{number}");
    let file = json!({ "filename": "x", "mime_type": "application/pdf", "size": bytes.len() });
    let started = post(app, office, maria, &uri, file).await;
    started.assert_ok();
    let id = started.json()["id"].as_str().expect("id").to_owned();
    finish(app, office, maria, &id, bytes).await?;
    id.parse().map_err(|_| laravel::Error::msg("no id"))
}

async fn finish(
    app: &Application,
    office: &Office,
    user: &User,
    id: &str,
    bytes: &[u8],
) -> laravel::Result<()> {
    let parts = format!("/uploads/{id}/parts");
    let signed = post(app, office, user, &parts, json!({ "parts": [1] })).await;
    let url = signed.json()["parts"][0]["url"]
        .as_str()
        .expect("url")
        .to_owned();
    put_part(&url, bytes.to_vec()).await?;
    post(
        app,
        office,
        user,
        &format!("/uploads/{id}/complete"),
        json!({}),
    )
    .await
    .assert_ok();
    Ok(())
}

/// The Document that file `number` became, as someone who opens it reads it.
async fn document(import: &str, number: i64) -> laravel::Result<Value> {
    let found: Option<Value> = db::query!(
        "SELECT json_build_object('status', d.status, 'title', d.title, 'folder', fo.name, 'in', up.name,
                'type', t.name, 'reference', d.reference, 'date', d.document_date, 'amount', d.amount::text,
                'currency', d.currency, 'expiry', d.expiry_date, 'event', d.event_date, 'details', d.type_details,
                'sensitivity', d.sensitivity, 'filed_by', d.filed_by, 'id', d.id,
                'state', (SELECT s.state FROM version_states s WHERE s.document_id = d.id),
                'links', (SELECT count(*) FROM document_links l WHERE l.document_id = d.id),
                'typed', f.typed)
         FROM import_files f JOIN uploads u ON u.id = f.upload_id JOIN documents d ON d.id = u.document_id
         LEFT JOIN folders fo ON fo.id = d.folder_id LEFT JOIN folders up ON up.id = fo.parent_id
         LEFT JOIN document_types t ON t.id = d.document_type_id
         WHERE f.import_id = {import} AND f.number = {number}"
    )
    .scalar()
    .await?;
    Ok(found.unwrap_or(Value::Null))
}

async fn count(table: &'static str) -> laravel::Result<i64> {
    let rows = match table {
        "imports" => db::query!("SELECT count(*) FROM imports").scalar().await?,
        "folders" => db::query!("SELECT count(*) FROM folders").scalar().await?,
        _ => {
            db::query!("SELECT count(*) FROM import_files")
                .scalar()
                .await?
        }
    };
    Ok(rows.unwrap_or(0))
}

/// The problems of a check, as (row, place, message).
fn problems(answer: &TestResponse) -> Vec<(Option<u64>, String, String)> {
    answer.assert_ok();
    answer.json()["problems"]
        .as_array()
        .expect("problems")
        .iter()
        .map(|one| {
            let text = |name: &str| one[name].as_str().expect("text").to_owned();
            (one["row"].as_u64(), text("place"), text("message"))
        })
        .collect()
}

#[laravel::test]
async fn the_check_says_what_will_happen_and_keeps_nothing(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    let before = count("folders").await?;
    let files = [
        ("Lease.pdf", 10),
        // Payroll is there, inside Contracts, whatever the capitals.
        ("PAYROLL/2024/January.pdf", 20),
        ("Payroll/2024/February.pdf", 30),
        ("payroll/2024/Q1/Note.txt", 0),
        ("Scans\\Old\\Map.tif", 40),
        ("Scans/Film.mov", usize::MAX >> 1),
    ];
    let answer = post(
        &app,
        &office,
        maria,
        "/imports/check",
        asked(&office, &files).await?,
    )
    .await;
    answer.assert_ok();
    let said = answer.json();
    for (name, value) in [
        ("files", json!(4)),
        ("bytes", json!(100)),
        ("new_folders", json!(4)),
        (
            "folders",
            json!([
                "PAYROLL › 2024",
                "payroll › 2024 › Q1",
                "Scans",
                "Scans › Old"
            ]),
        ),
        (
            "left_out",
            json!([
                ["payroll/2024/Q1/Note.txt", "empty"],
                ["Scans/Film.mov", "too_large"]
            ]),
        ),
        ("all_left_out", json!(2)),
        ("problems", json!([])),
        ("all_problems", json!(0)),
    ] {
        assert_eq!(said[name], value, "{name}");
    }
    assert_eq!(count("folders").await?, before);
    assert_eq!(count("imports").await?, 0);
    Ok(())
}

#[laravel::test]
async fn everything_wrong_with_the_files_and_folders_is_said_first(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    // Confidential, managed by Jose alone: she may know its name is taken.
    let board = fixtures::folder(a, Some(office.contracts), "Board", true).await?;
    fixtures::grant_person(a, board, office.jose.id, "manage").await?;
    fixtures::confidential(a, board).await?;
    let long = "x".repeat(121);
    let (deep, name) = (
        format!("{long}/Lease.pdf"),
        format!("{}.pdf", "y".repeat(252)),
    );
    let files = [
        ("../Lease.pdf", 1),
        ("Lease.pdf", 1),
        ("LEASE.pdf", 1),
        (deep.as_str(), 1),
        (name.as_str(), 1),
        ("Board/Minutes.pdf", 1),
    ];
    let wanted = asked(&office, &files).await?;
    let answer = post(&app, &office, maria, "/imports/check", wanted.clone()).await;
    let said = problems(&answer);
    let expected = [
        ("../Lease.pdf", "not the path of a file"),
        ("LEASE.pdf", "Two files have this name"),
        (long.as_str(), "can have 120 characters"),
        (&name[..200], "too long"),
        ("Board", "you can't file in it"),
    ];
    assert_eq!(said.len(), expected.len(), "{said:?}");
    for ((row, place, message), (at, why)) in said.iter().zip(expected) {
        assert_eq!((row, place.as_str()), (&None, at));
        assert!(message.contains(why), "{message}");
    }
    // And with anything wrong, nothing starts.
    let refused = post(&app, &office, maria, "/imports", wanted).await;
    refused.assert_invalid_messages(&[("files", imports::CHANGED)]);
    // Of two with one name the CSV file speaks of the first, also when there
    // is nothing after them.
    let twice = asked(&office, &[("Lease.pdf", 1), ("LEASE.pdf", 1)]).await?;
    let twice = with(twice, "details", "File,Title\nlease.pdf,The lease");
    let answer = post(&app, &office, maria, "/imports/check", twice).await;
    let said = problems(&answer);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].2.contains("Two files have this name"));
    // Nor when nothing in it can be sent.
    let empty = asked(&office, &[("Empty.pdf", 0)]).await?;
    let refused = post(&app, &office, maria, "/imports", empty).await;
    refused.assert_invalid_messages(&[("files", imports::CHANGED)]);
    assert_eq!(count("imports").await?, 0);

    // What cannot be planned at all.
    let good = asked(&office, &[("Lease.pdf", 1)]).await?;
    let b = &office.pair.b;
    let theirs = fixtures::preset_type(b.company, "purchase_invoice").await?;
    let many: Vec<_> = (0..=MOST_FILES)
        .map(|n| json!({ "path": format!("{n}.pdf"), "size": 1 }))
        .collect();
    let deep: Vec<_> = (0..1001)
        .map(|n| json!({ "path": format!("{n}/a.pdf"), "size": 1 }))
        .collect();
    for (wrong, field, why) in [
        (with(good.clone(), "folder", ""), "folder", CHOOSE_FOLDER),
        (
            with(good.clone(), "document_type", theirs),
            "document_type",
            NOT_OFFERED,
        ),
        (
            with(good.clone(), "files", json!([])),
            "files",
            "There is no file in it.",
        ),
        (
            with(good.clone(), "files", many),
            "files",
            "That is more than 10,000 files. Import the folders in it one after another.",
        ),
        (
            with(good.clone(), "files", deep),
            "files",
            "It would make more than 1,000 Folders. Import the folders in it one after another.",
        ),
    ] {
        for uri in ["/imports/check", "/imports"] {
            post(&app, &office, maria, uri, wrong.clone())
                .await
                .assert_invalid_messages(&[(field, why)]);
        }
    }
    // Nor into a Folder she cannot open, or B's.
    for folder in [board, office.personnel, b.folders[1]] {
        for uri in ["/imports/check", "/imports"] {
            post(
                &app,
                &office,
                maria,
                uri,
                with(good.clone(), "folder", folder),
            )
            .await
            .assert_not_found();
        }
    }
    // Nor into one she can only file in: Folders are made in it.
    fixtures::grant_person(a, office.personnel, maria.id, "contribute").await?;
    for uri in ["/imports/check", "/imports"] {
        let into = with(good.clone(), "folder", office.personnel);
        post(&app, &office, maria, uri, into)
            .await
            .assert_forbidden();
    }
    // In a Confidential one that she manages, there may be one in which she
    // only files.
    let reviews = fixtures::folder(a, Some(office.personnel), "Reviews", true).await?;
    fixtures::grant_person(a, reviews, office.jose.id, "manage").await?;
    fixtures::grant_person(a, reviews, maria.id, "contribute").await?;
    db::query!("UPDATE folder_grants SET level = 'manage' WHERE folder_id = {office.personnel} AND user_id = {maria.id}")
        .update()
        .await?;
    let into = asked(
        &office,
        &[("Reviews/One.pdf", 1), ("Reviews/2026/Two.pdf", 1)],
    )
    .await?;
    let into = with(into, "folder", office.personnel);
    let answer = post(&app, &office, maria, "/imports/check", into).await;
    let said = problems(&answer);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].1, "Reviews › 2026");
    assert!(said[0].2.contains("You can't make a Folder there"));
    // Nor for someone who is no admin, whatever Folders they manage.
    let payroll = with(good, "folder", office.payroll);
    for uri in ["/imports/check", "/imports"] {
        post(&app, &office, &office.jose, uri, payroll.clone())
            .await
            .assert_forbidden();
    }
    Ok(())
}

/// What is just short enough, small enough or few enough is taken, and one
/// more is not.
#[laravel::test]
async fn as_much_as_is_allowed_is_taken(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    let check = async |body: Value| post(&app, &office, maria, "/imports/check", body).await;
    let largest = laravel::config().section::<Storage>().max_size();
    let largest = usize::try_from(largest).expect("a size");
    let folder = "x".repeat(120);
    let name = |long: usize| format!("{}.pdf", "y".repeat(long - 4));
    // Eight Folders of 120 letters, and what is left of the 1,000.
    let path = |long: usize| {
        let folders = format!("{folder}/").repeat(8);
        let left = long - folders.len();
        format!("{folders}{}", name(left))
    };
    let (longest_name, longest_path) = (name(255), path(1000));
    let files = [
        (longest_name.as_str(), largest),
        (longest_path.as_str(), largest + 1),
    ];
    let answer = check(asked(&office, &files).await?).await;
    assert_eq!(problems(&answer), []);
    assert_eq!(answer.json()["files"], 1);
    assert_eq!(
        answer.json()["left_out"],
        json!([[longest_path, "too_large"]])
    );
    for long in [name(256), name(300), path(1001), path(1024)] {
        let said = problems(&check(asked(&office, &[(&long, 1)]).await?).await);
        assert_eq!(said.len(), 1, "{long}");
        assert!(said[0].2.contains("or its path is too long"), "{said:?}");
    }

    let many: Vec<_> = (0..1000)
        .map(|n| json!({ "path": format!("{n}/a.pdf"), "size": 1 }))
        .collect();
    let good = asked(&office, &[("One.pdf", 1)]).await?;
    let answer = check(with(good.clone(), "files", many)).await;
    assert_eq!(problems(&answer), []);
    assert_eq!(answer.json()["new_folders"], 1000);

    for (long, wrong) in [(255, false), (256, true), (300, true)] {
        let text = "ñ".repeat(long);
        let csv = format!("File,Title,Reference\nOne.pdf,{text},{text}\n");
        let said = problems(&check(with(good.clone(), "details", csv)).await);
        let places: Vec<_> = said
            .iter()
            .filter(|(.., why)| why == "Keep this to 255 characters.")
            .map(|(_, place, _)| place.as_str())
            .collect();
        let expected: &[&str] = if wrong { &["Title", "Reference"] } else { &[] };
        assert_eq!(places, expected, "{long}: {said:?}");
        assert_eq!(said.is_empty(), !wrong, "{long}: {said:?}");
    }
    Ok(())
}

#[laravel::test]
async fn everything_wrong_with_the_csv_file_is_said_by_row(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    let files = [("One.pdf", 1), ("2024/Two.pdf", 1), ("Three.pdf", 1)];
    let good = asked(&office, &files).await?;
    let check = async |csv: &str| {
        let body = with(good.clone(), "details", csv);
        post(&app, &office, maria, "/imports/check", body).await
    };
    for (csv, why) in [
        (
            "Title\nx",
            "Row 1 must have the heading “File”, with the path of each file under it.",
        ),
        (
            "File,Titel\n",
            "“Titel” in row 1 is neither a heading from our list nor a field of a Document type. Rename or remove that column.",
        ),
        (
            "File,\n",
            "One of the headings in row 1 is empty. Name it, or remove the column.",
        ),
        ("File,Title,title\n", "The heading “title” is there twice."),
        (
            "File\n\"One.pdf\n",
            "A quotation mark that starts on row 2 is never closed.",
        ),
    ] {
        check(csv)
            .await
            .assert_invalid_messages(&[("details", why)]);
    }

    let csv = "\u{feff}file,TITLE,Document type,Status,Document date,Amount,Currency,End date\r\n\
        Gone.pdf,,,,,,,\r\n\
        One.pdf,,Napkin,,,,,\r\n\
        Three.pdf,,,Final,,,,\r\n\
        2024/Two.pdf,,,,31/12/2026,twelve,XYZ,\r\n\
        2024/Two.pdf,,,,,,,\r\n\
        ,,,,,,,\r\n\
        One.pdf,a,,,,,,,too much\r\n";
    let said = problems(&check(csv).await);
    let expected = [
        (2, "File", "no such file"),
        (3, "Document type", "no such Document type"),
        (4, "Status", "Official or Draft"),
        (5, "Amount", ""),
        (5, "Document date", ""),
        (6, "File", "a row above already"),
        (8, "File", "more cells than there are headings"),
    ];
    let places: Vec<_> = said
        .iter()
        .map(|(row, place, _)| (row.unwrap_or(0), place.as_str()))
        .collect();
    let wanted: Vec<_> = expected
        .iter()
        .map(|(row, place, _)| (*row, *place))
        .collect();
    assert_eq!(places, wanted, "{said:?}");
    for ((.., message), (.., why)) in said.iter().zip(expected) {
        assert!(message.contains(why), "{message}");
    }

    // Only a contract has an end, and its date is read as any other.
    let ends =
        |kind: &str, day: &str| format!("File,Document type,end date\nOne.pdf,{kind},{day}\n");
    let said = problems(&check(&ends("", "12/31/2026")).await);
    assert_eq!(said.len(), 1);
    assert_eq!((said[0].0, said[0].1.as_str()), (Some(2), "End date"));
    assert!(said[0].2.contains("“Invoice (purchase)” has no such field"));
    let contract = "Contract / Agreement";
    assert_eq!(problems(&check(&ends(contract, "12/31/2026")).await), []);
    let said = problems(&check(&ends(contract, "31/12/2026")).await);
    assert_eq!((said[0].0, said[0].1.as_str()), (Some(2), "End date"));

    // A field that is retired is none, though another type (the office's
    // Waybill) has one like it.
    let a = office.pair.a.company;
    let (_, retired) = fixtures::custom_type(a, "Trip ticket", "Driver").await?;
    db::query!("UPDATE document_type_fields SET retired_at = now() WHERE id = {retired}")
        .update()
        .await?;
    let drives = |kind: &str| format!("File,Document type,Driver\nOne.pdf,{kind},Ben\n");
    assert_eq!(problems(&check(&drives("Waybill")).await), []);
    let said = problems(&check(&drives("Trip ticket")).await);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].2.contains("“Trip ticket” has no such field"));

    // With the day first the same date is right.
    let dated = "File,Document date\nOne.pdf,31/12/2026\n";
    let said = problems(&check(dated).await);
    assert_eq!(said.len(), 1);
    assert!(said[0].2.contains("as 12/31/2026 or 2026-12-31"));
    assert!(said[0].2.contains("start with the day, tick that"));
    let body = with(with(good.clone(), "details", dated), "day_first", true);
    let answer = post(&app, &office, maria, "/imports/check", body).await;
    assert_eq!(problems(&answer), []);
    assert_eq!(answer.json()["without_details"], json!(2));
    // One that is left out anyway is not counted.
    let empty = asked(&office, &[("One.pdf", 1), ("Two.pdf", 1), ("Empty.pdf", 0)]).await?;
    let body = with(with(empty, "details", dated), "day_first", true);
    let answer = post(&app, &office, maria, "/imports/check", body).await;
    assert_eq!(answer.json()["without_details"], json!(1));
    let large = with(
        good.clone(),
        "details",
        format!("File\n{}x", " ".repeat(4_000_000)),
    );
    post(&app, &office, maria, "/imports/check", large)
        .await
        .assert_invalid_messages(&[(
            "details",
            "This CSV file is too large. Import the folders one after another, each with its own.",
        )]);
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn each_file_is_filed_where_and_as_the_list_says(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let contract = fixtures::preset_type(a, "contract").await?;
    let field: Option<String> = db::query!(
        "SELECT label FROM document_type_fields WHERE type_id = {contract} AND kind = 'text' AND retired_at IS NULL
         ORDER BY position LIMIT 1"
    )
    .scalar()
    .await?;
    let field = field.expect("a text field of a contract");
    let files = [
        ("Lease.pdf", 900),
        ("2024/Bill.pdf", 901),
        ("2024/Letter.pdf", 902),
        ("Empty.pdf", 0),
    ];
    let csv = format!(
        "File,Title,Document type,Status,Reference,Document date,Amount,Currency,Expiry date,Event date,{field}\n\
         ./Lease.pdf,Lease of the Makati office,contract / agreement,Draft,L-9,1/31/2024,\"1,250.5\",usd,2027-01-31,2/14/2024,Peñafrancia Realty\n\
         2024/bill.PDF,,,official,,,,,,,\n"
    );
    let wanted = with(asked(&office, &files).await?, "details", csv);
    let import = start(&app, &office, wanted).await;

    // Its Folder was made, and both are in the log without what was typed.
    let made = folder_named(a, "2024").await?.expect("the Folder");
    let started = logged(a, "import.started").await?;
    assert_eq!(
        started,
        [(
            office.contracts,
            maria.id,
            json!({ "import_id": import, "files": 4, "folders": 1 })
        )]
    );
    assert_eq!(logged(a, "folder.created").await?[0].0, made);

    let to_send = get(&app, &office, maria, &format!("/imports/{import}/files")).await;
    assert_eq!(
        to_send.json(),
        json!([
            { "number": 1, "path": "Lease.pdf", "size": 900 },
            { "number": 2, "path": "2024/Bill.pdf", "size": 901 },
            { "number": 3, "path": "2024/Letter.pdf", "size": 902 },
        ])
    );
    for (number, size) in [(1, 900), (2, 901), (3, 902)] {
        send(&app, &office, (&import, number), &pdf(size)).await?;
    }

    let lease = document(&import, 1).await?;
    for (name, value) in [
        ("status", json!("filed")),
        ("title", json!("Lease of the Makati office")),
        ("folder", json!("Contracts")),
        ("type", json!("Contract / Agreement")),
        ("reference", json!("L-9")),
        ("date", json!("2024-01-31")),
        ("amount", json!("1250.50")),
        ("currency", json!("USD")),
        ("expiry", json!("2027-01-31")),
        ("event", json!("2024-02-14")),
        ("state", json!("draft")),
        ("sensitivity", json!("confidential")),
        ("filed_by", json!(maria.id)),
        ("links", json!(0)),
        // It is in the Document now, and nowhere else.
        ("typed", Value::Null),
    ] {
        assert_eq!(lease[name], value, "{name}");
    }
    assert_eq!(
        lease["details"]
            .as_object()
            .map(|all| all.values().cloned().collect::<Vec<_>>()),
        Some(vec![json!("Peñafrancia Realty")])
    );
    let bill = document(&import, 2).await?;
    assert_eq!(
        [
            &bill["title"],
            &bill["folder"],
            &bill["in"],
            &bill["type"],
            &bill["state"]
        ],
        [
            "Bill",
            "2024",
            "Contracts",
            "Invoice (purchase)",
            "official"
        ]
    );
    // One the list says nothing of has its name and the type chosen for all.
    let letter = document(&import, 3).await?;
    assert_eq!(
        [&letter["title"], &letter["type"], &letter["amount"]],
        [&json!("Letter"), &json!("Invoice (purchase)"), &Value::Null]
    );
    assert_eq!(logged(a, "document.filed").await?.len(), 3);

    let page = format!("/imports/{import}");
    let shown = prop(&app, &office, maria, &page, "import").await;
    for (name, value) in [
        ("files", json!(4)),
        ("filed", json!(3)),
        ("left_out", json!(1)),
        ("to_send", json!(0)),
        ("checking", json!(0)),
        ("open", json!(true)),
        ("folder_name", json!("Contracts")),
    ] {
        assert_eq!(shown[name], value, "{name}");
    }
    let files = prop(&app, &office, maria, &page, "files").await;
    assert_eq!(files.as_array().map(Vec::len), Some(1));
    assert_eq!(files[0]["path"], json!("Empty.pdf"));

    let report = get(&app, &office, maria, &format!("{page}/report")).await;
    report.assert_ok();
    assert_eq!(
        report.text(),
        "\u{feff}\"File\",\"Result\",\"Why\"\r\n\
         \"Lease.pdf\",\"Filed\",\"\"\r\n\
         \"2024/Bill.pdf\",\"Filed\",\"\"\r\n\
         \"2024/Letter.pdf\",\"Filed\",\"\"\r\n\
         \"Empty.pdf\",\"Left out\",\"The file is empty.\"\r\n"
    );
    Ok(())
}

/// AI looks for the Facts of no file of an import, also when it is filed as
/// Official and its type has a list of them: nobody could look at so many at
/// once, and each costs (W14.14, D-263).
#[laravel::test(app = app_with_storage)]
async fn an_import_has_nothing_read_by_ai(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    support::ai::on(a).await?;
    let id = str::ulid();
    db::query!(
        "INSERT INTO document_type_facts (company_id, id, type_id, name, kind, created_at)
         SELECT {a}, {id}, t.id, 'Total', 'amount', now() FROM document_types t
         WHERE t.company_id = {a} AND t.preset_key = 'purchase_invoice'"
    )
    .insert()
    .await?;
    let import = start(&app, &office, asked(&office, &[("Bill.pdf", 900)]).await?).await;
    send(&app, &office, (&import, 1), &pdf(900)).await?;
    let bill = document(&import, 1).await?;
    assert_eq!(
        [&bill["status"], &bill["state"], &bill["type"]],
        ["filed", "official", "Invoice (purchase)"]
    );
    let read: i64 = db::query!("SELECT count(*) FROM ai_readings WHERE company_id = {a}")
        .scalar()
        .await?
        .unwrap_or(-1);
    assert_eq!(read, 0);
    Ok(())
}

/// What needs approval is filed as a Draft, also when its type got its steps
/// after the import had started; the list cannot ask for Official (W10.1).
#[laravel::test(app = app_with_storage)]
async fn what_needs_approval_is_filed_as_a_draft(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let files = [("One.pdf", 900), ("Two.pdf", 901)];
    let wanted = asked(&office, &files).await?;
    let import = start(
        &app,
        &office,
        with(wanted.clone(), "details", "File,Status\nOne.pdf,Official\n"),
    )
    .await;
    send(&app, &office, (&import, 1), &pdf(900)).await?;
    assert_eq!(document(&import, 1).await?["state"], json!("official"));

    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    let approver = format!("person:{}", office.jose.id);
    app::approvals::set_steps(a, maria.id, invoice, &[approver]).await?;
    send(&app, &office, (&import, 2), &pdf(901)).await?;
    assert_eq!(document(&import, 2).await?["state"], json!("draft"));

    let check = async |status: &str| {
        let csv = format!("File,Status\nOne.pdf,{status}\n");
        let body = with(wanted.clone(), "details", csv);
        problems(&post(&app, &office, maria, "/imports/check", body).await)
    };
    assert_eq!(
        check("Official").await,
        [(
            Some(2),
            "Status".to_owned(),
            "“Invoice (purchase)” needs approval before it is Official. Write Draft, or leave the cell empty."
                .to_owned()
        )]
    );
    assert!(check("Draft").await.is_empty());
    assert!(check("").await.is_empty());
    let import = start(&app, &office, wanted).await;
    send(&app, &office, (&import, 1), &pdf(900)).await?;
    assert_eq!(document(&import, 1).await?["state"], json!("draft"));
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn what_cannot_be_filed_waits_or_is_refused_and_is_in_the_report(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let virus = test_virus();
    let files = [
        ("Bill.pdf", 700),
        ("Copy.pdf", 700),
        ("Moved/Gone.pdf", 701),
        ("Setup.exe", 64),
        ("Virus.pdf", virus.len()),
        ("Retyped.pdf", 702),
    ];
    let csv = "File,Document type\nRetyped.pdf,Contract / Agreement\n";
    let import = start(
        &app,
        &office,
        with(asked(&office, &files).await?, "details", csv),
    )
    .await;
    send(&app, &office, (&import, 1), &pdf(700)).await?;
    // The same file again: the person decides (W3.8).
    send(&app, &office, (&import, 2), &pdf(700)).await?;
    // The Folder it was for went meanwhile, or its type.
    let moved = folder_named(a, "Moved").await?.expect("the Folder");
    db::query!("DELETE FROM folders WHERE id = {moved}")
        .delete()
        .await?;
    send(&app, &office, (&import, 3), &pdf(701)).await?;
    let mut program = b"MZ".to_vec();
    program.resize(64, 0);
    send(&app, &office, (&import, 4), &program).await?;
    send(&app, &office, (&import, 5), &virus).await?;
    let contract = fixtures::preset_type(a, "contract").await?;
    db::query!("UPDATE document_types SET retired_at = now() WHERE id = {contract}")
        .update()
        .await?;
    send(&app, &office, (&import, 6), &pdf(702)).await?;

    let page = format!("/imports/{import}");
    let states: Vec<_> = prop(&app, &office, maria, &page, "files")
        .await
        .as_array()
        .expect("files")
        .iter()
        .map(|file| (file["number"].clone(), file["state"].clone()))
        .collect();
    let expected = [
        (2, "inbox"),
        (3, "inbox"),
        (4, "refused"),
        (5, "refused"),
        (6, "inbox"),
    ]
    .map(|(number, state)| (json!(number), json!(state)));
    assert_eq!(states, expected);
    let shown = prop(&app, &office, maria, &page, "import").await;
    assert_eq!(
        [&shown["filed"], &shown["inbox"], &shown["refused"]],
        [1, 3, 2]
    );
    // Those that wait are in the Inbox; those refused are in the report only,
    // where there may be thousands.
    let waits: Vec<_> = prop(&app, &office, maria, "/inbox", "items")
        .await
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["filename"].clone())
        .filter(|name| {
            files
                .iter()
                .any(|(path, _)| path.ends_with(name.as_str().unwrap_or("-")))
        })
        .collect();
    assert_eq!(waits, ["Copy.pdf", "Gone.pdf", "Retyped.pdf"]);

    // Used instead of the copy, the Document that was there is its result.
    let original = document(&import, 1).await?["id"].clone();
    let copy = document(&import, 2).await?["id"]
        .as_str()
        .expect("an id")
        .to_owned();
    db::query!(
        "UPDATE documents SET put_aside_at = now(), put_aside_by = {maria.id}, put_aside_for = 'same_file' WHERE id = {copy}"
    )
    .update()
    .await?;
    assert!(original.is_string());
    let report = get(&app, &office, maria, &format!("{page}/report")).await;
    let lines = report.text();
    let lines: Vec<_> = lines.lines().skip(1).collect();
    assert_eq!(lines.len(), 6);
    for (line, says) in lines.iter().zip([
        "\"Bill.pdf\",\"Filed\",\"\"",
        "\"Copy.pdf\",\"The Document that was there is used\",\"\"",
        "\"Moved/Gone.pdf\",\"Waits in the Inbox\",\"\"",
        "\"Setup.exe\",\"Refused\",\"",
        "\"Virus.pdf\",\"Refused\",\"",
        "\"Retyped.pdf\",\"Waits in the Inbox\",\"\"",
    ]) {
        assert!(line.starts_with(says), "{line}");
    }
    assert!(!lines[3].ends_with(",\"\""), "it says why: {}", lines[3]);
    Ok(())
}

/// The rights at the moment of filing decide, as for any file (W2.13).
#[laravel::test(app = app_with_storage)]
async fn someone_who_may_no_longer_file_there_finds_it_in_the_inbox(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let import = start(&app, &office, asked(&office, &[("Bill.pdf", 700)]).await?).await;
    let maria = office.pair.both.id;
    let uri = format!("/imports/{import}/files/1");
    let file = json!({ "filename": "x", "mime_type": "application/pdf", "size": 700 });
    let started = post(&app, &office, &office.pair.both, &uri, file).await;
    let id = started.json()["id"].as_str().expect("id").to_owned();
    db::query!(
        "UPDATE memberships SET role_id = (SELECT id FROM roles WHERE company_id = {a} AND name = 'Viewer')
         WHERE company_id = {a} AND user_id = {maria}"
    )
    .update()
    .await?;
    finish(&app, &office, &office.pair.both, &id, &pdf(700)).await?;
    let bill = document(&import, 1).await?;
    assert_eq!(
        [&bill["status"], &bill["folder"]],
        [&json!("inbox"), &Value::Null]
    );
    // And the import is no longer theirs to see.
    get(
        &app,
        &office,
        &office.pair.both,
        &format!("/imports/{import}"),
    )
    .await
    .assert_forbidden();
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn an_import_carries_on_where_it_stopped(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let files = [("One.pdf", 700), ("Two.pdf", 701), ("Three.pdf", 702)];
    let import = start(&app, &office, asked(&office, &files).await?).await;
    let left = async || {
        let uri = format!("/imports/{import}/files");
        let answer = get(&app, &office, maria, &uri).await.json();
        let numbers = answer.as_array().expect("files").iter();
        numbers
            .map(|file| file["number"].as_i64().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    let begin = async |number: i64, size: i64| {
        let file = json!({ "filename": "x", "mime_type": "application/pdf", "size": size });
        let uri = format!("/imports/{import}/files/{number}");
        post(&app, &office, maria, &uri, file).await
    };
    send(&app, &office, (&import, 1), &pdf(700)).await?;
    begin(1, 700)
        .await
        .assert_invalid_messages(&[("size", "This file was sent already.")]);
    // Begun and never finished: it is still to be sent, from any browser.
    let first = begin(2, 701).await.json()["id"].clone();
    assert_eq!(left().await, [2, 3]);
    let second = begin(2, 701).await.json()["id"].clone();
    assert_ne!(first, second);
    // Storage gave up on the first, and then the second is cancelled.
    let (first, second) = (first.as_str().expect("id"), second.as_str().expect("id"));
    db::query!("DELETE FROM uploads WHERE id = {first}")
        .delete()
        .await?;
    app.delete(format!("/uploads/{second}"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .await;
    let gone: Option<i64> = db::query!("SELECT count(*) FROM uploads WHERE id = {second}")
        .scalar()
        .await?;
    assert_eq!(gone, Some(0));
    assert_eq!(left().await, [2, 3]);
    begin(3, 999).await.assert_invalid_messages(&[(
        "size",
        "This file is not the one that was chosen when the import started.",
    )]);
    begin(9, 700).await.assert_not_found();
    // Nor one that was left out, should a file as large be taken by now.
    let id: Ulid = import.parse().map_err(|_| laravel::Error::msg("no id"))?;
    db::query!(
        "INSERT INTO import_files (company_id, import_id, number, path, size_bytes, left_out)
         VALUES ({a}, {id}, 9, 'Large.pdf', 700, 'too_large')"
    )
    .insert()
    .await?;
    begin(9, 700).await.assert_not_found();
    db::query!("DELETE FROM import_files WHERE number = 9")
        .delete()
        .await?;
    send(&app, &office, (&import, 2), &pdf(701)).await?;

    // Stopped, the rest stays out for good.
    let stop = format!("/imports/{import}/stop");
    for _ in 0..2 {
        post(&app, &office, maria, &stop, json!({}))
            .await
            .assert_redirect_to(format!("/imports/{import}"));
    }
    assert_eq!(
        logged(a, "import.stopped").await?,
        [(
            office.contracts,
            maria.id,
            json!({ "import_id": import, "not_sent": 1 })
        )]
    );
    assert_eq!(left().await, [0; 0]);
    begin(3, 702).await.assert_invalid_messages(&[(
        "size",
        "This import is over. Start another for what is missing.",
    )]);
    let shown = prop(
        &app,
        &office,
        maria,
        &format!("/imports/{import}"),
        "import",
    )
    .await;
    assert_eq!(
        [
            &shown["open"],
            &shown["filed"],
            &shown["to_send"],
            &shown["not_sent"]
        ],
        [&json!(false), &json!(2), &json!(0), &json!(1)]
    );
    // A Document deleted for good takes its line along, and no other.
    let gone = document(&import, 1).await?["id"]
        .as_str()
        .expect("id")
        .to_owned();
    db::query!("DELETE FROM uploads WHERE document_id = {gone}")
        .delete()
        .await?;
    assert_eq!(count("import_files").await?, 2);
    Ok(())
}

#[laravel::test]
async fn only_whoever_started_an_import_sees_it(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let ana = fixtures::user("Ana Sy", "ana@delacruz.test").await?;
    fixtures::member(a, ana.id, "Admin").await?;
    let import = start(&app, &office, asked(&office, &[("One.pdf", 1)]).await?).await;
    let listed = prop(&app, &office, &office.pair.both, "/imports", "imports").await;
    assert_eq!(listed.as_array().map(Vec::len), Some(1));
    assert_eq!(
        prop(&app, &office, &ana, "/imports", "imports").await,
        json!([])
    );
    for uri in ["", "/files", "/report"] {
        get(&app, &office, &ana, &format!("/imports/{import}{uri}"))
            .await
            .assert_not_found();
    }
    let file = json!({ "filename": "x", "mime_type": "application/pdf", "size": 1 });
    for uri in ["/files/1", "/stop"] {
        post(
            &app,
            &office,
            &ana,
            &format!("/imports/{import}{uri}"),
            file.clone(),
        )
        .await
        .assert_not_found();
    }
    let id: Ulid = import.parse().map_err(|_| laravel::Error::msg("no id"))?;
    for (user, sees) in [(ana.id, false), (office.pair.both.id, true)] {
        let found = tenancy::within(a, async |tx| imports::of(tx, user, id).await).await?;
        assert_eq!(found.is_some(), sees);
    }
    let open: Option<bool> = db::query!("SELECT ended_at IS NULL FROM imports")
        .scalar()
        .await?;
    assert_eq!(open, Some(true));
    Ok(())
}

/// The Folder of an import, and one that the page is opened for, by name and
/// only while the person can open it.
#[laravel::test]
async fn the_pages_name_only_folders_one_can_open(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let zinc = fixtures::folder(a, None, "Zinc", false).await?;
    let body = with(asked(&office, &[("One.pdf", 1)]).await?, "folder", zinc);
    let import = start(&app, &office, body).await;
    let named = async || {
        let listed = prop(&app, &office, maria, "/imports", "imports").await;
        let page = prop(
            &app,
            &office,
            maria,
            &format!("/imports/{import}"),
            "import",
        )
        .await;
        [
            listed[0]["folder_name"].clone(),
            page["folder_name"].clone(),
        ]
    };
    let into = async |folder: Ulid| {
        let uri = format!("/imports/new?folder={folder}");
        prop(&app, &office, maria, &uri, "into").await
    };
    assert_eq!(named().await, [json!("Zinc"), json!("Zinc")]);
    assert_eq!(into(zinc).await, json!(zinc.to_string()));

    // Confidential since, without a place in it for her.
    fixtures::grant_person(a, zinc, office.jose.id, "manage").await?;
    db::query!(
        "UPDATE folders SET restricted = true, marked_confidential = true WHERE id = {zinc}"
    )
    .update()
    .await?;
    assert_eq!(named().await, [Value::Null, Value::Null]);
    assert_eq!(into(zinc).await, Value::Null);
    assert_eq!(into(laravel::str::ulid()).await, Value::Null);
    Ok(())
}

/// Someone else made the Folder since the check: it is used.
#[laravel::test]
async fn a_folder_that_is_there_by_then_is_used(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let wanted = asked(&office, &[("2024/One.pdf", 1), ("2024/Q1/Two.pdf", 1)]).await?;
    let made = fixtures::folder(a, Some(office.contracts), "2024", false).await?;
    let import = start(&app, &office, wanted.clone()).await;
    let into: Option<Value> = db::query!(
        "SELECT json_agg(f.folder_id = {made} ORDER BY f.number) FROM import_files f WHERE f.import_id = {import}"
    )
    .scalar()
    .await?;
    assert_eq!(into, Some(json!([true, false])));
    let quarter = folder_named(a, "Q1").await?.expect("the new Folder");
    let above: Option<Ulid> = db::query!("SELECT parent_id FROM folders WHERE id = {quarter}")
        .scalar()
        .await?;
    assert_eq!(above, Some(made));
    // And again: nothing more is made.
    let before = count("folders").await?;
    start(&app, &office, wanted).await;
    assert_eq!(count("folders").await?, before);
    Ok(())
}

fn app_with_a_queue() -> Application {
    configure_with_storage()
        .with_env("QUEUE_CONNECTION", "database")
        .create()
}

/// Acceptance: new captures stay ahead of the import in the queue, for the
/// checks and for the reading of the text (D-203).
#[laravel::test(app = app_with_a_queue)]
async fn what_people_send_goes_before_an_import(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let maria = &office.pair.both;
    let files = [("One.pdf", 700), ("Two.pdf", 701), ("Three.pdf", 702)];
    let import = start(&app, &office, asked(&office, &files).await?).await;
    let mut imported = Vec::new();
    for (number, size) in [(1, 700), (2, 701), (3, 702)] {
        imported.push(send(&app, &office, (&import, number), &pdf(size)).await?);
    }
    let file = json!({ "filename": "Receipt.pdf", "mime_type": "application/pdf", "size": 800 });
    let own = post(&app, &office, &office.pia, "/uploads", file)
        .await
        .json()["id"]
        .clone();
    let own = own.as_str().expect("id");
    finish(&app, &office, &office.pia, own, &pdf(800)).await?;

    let statuses = async || -> laravel::Result<Vec<String>> {
        let mut all = Vec::new();
        for id in imported.iter().map(Ulid::to_string).chain([own.to_owned()]) {
            let status: Option<String> = db::query!("SELECT status FROM uploads WHERE id = {id}")
                .scalar()
                .await?;
            all.push(status.expect("the upload"));
        }
        Ok(all)
    };
    let waits = "quarantined";
    assert_eq!(statuses().await?, [waits; 4]);
    // As the worker empties them (scripts/worker.sh and the server's own).
    let work = include_str!("../infrastructure/server/worker/recordant-scan.service")
        .lines()
        .find_map(|line| line.split_once("recordant queue:work "))
        .map(|(_, how)| format!("queue:work {how}"))
        .expect("the worker's command");
    assert!(include_str!("../scripts/worker.sh").contains(&work));
    app.command(&format!("{work} --stop-when-empty --max-jobs=1"))
        .await
        .assert_successful();
    assert_eq!(statuses().await?, [waits, waits, waits, "clean"]);
    app.command(&format!("{work} --stop-when-empty"))
        .await
        .assert_successful();
    assert_eq!(statuses().await?, ["clean"; 4]);

    // Each says which way it came (W3.7).
    let first = imported[0];
    let ways: Option<Value> = db::query!(
        "SELECT json_agg(v.channel ORDER BY u.created_at, u.id) FROM uploads u JOIN versions v ON v.document_id = u.document_id
         WHERE u.id = {own} OR u.id = {first}"
    )
    .scalar()
    .await?;
    assert_eq!(ways, Some(json!(["import", "person"])));

    // Then their text, in the same order.
    let queues: Option<Value> =
        db::query!("SELECT json_agg(queue ORDER BY id) FROM jobs WHERE queue LIKE 'read%'")
            .scalar()
            .await?;
    assert_eq!(
        queues,
        Some(json!(["read", "read-later", "read-later", "read-later"]))
    );
    // And what is shown of them (W3.6).
    let queues: Option<Value> =
        db::query!("SELECT json_agg(queue ORDER BY id) FROM jobs WHERE queue LIKE 'pictures%'")
            .scalar()
            .await?;
    let behind = "pictures-later";
    assert_eq!(queues, Some(json!(["pictures", behind, behind, behind])));
    assert_eq!(
        prop(
            &app,
            &office,
            maria,
            &format!("/imports/{import}"),
            "import"
        )
        .await["filed"],
        json!(3)
    );
    Ok(())
}

/// An import of 10,000 files takes hours to check, which is no trouble (W3.3,
/// W7.6). One that waits for days is.
#[laravel::test]
async fn a_long_import_raises_no_alarm(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let import = start(&app, &office, asked(&office, &[("One.pdf", 1)]).await?).await;
    let upload = fixtures::upload(a, office.pair.both.id, "One.pdf", "quarantined", None).await?;
    db::query!("UPDATE import_files SET upload_id = {upload} WHERE import_id = {import}")
        .update()
        .await?;
    let waited = async |hours: i64| -> laravel::Result<bool> {
        db::query!("UPDATE uploads SET updated_at = now() - {hours} * interval '1 hour' WHERE id = {upload}")
            .update()
            .await?;
        db::query!("DELETE FROM alerts").delete().await?;
        alerts::look(&"ops@recordant.test".parse().expect("an address"), &[a]).await?;
        let told: Option<bool> =
            db::query!("SELECT EXISTS (SELECT 1 FROM alerts WHERE kind = 'files_wait')")
                .scalar()
                .await?;
        Ok(told == Some(true))
    };
    assert!(!waited(1).await?);
    assert!(!waited(47).await?);
    assert!(waited(49).await?);
    // One that someone sent by themselves is late after 15 minutes.
    db::query!("UPDATE import_files SET upload_id = NULL")
        .update()
        .await?;
    assert!(waited(1).await?);

    for (queue, trouble) in [(LATER, false), ("scan", true)] {
        db::query!("DELETE FROM jobs").delete().await?;
        db::query!(
            "INSERT INTO jobs (queue, payload, available_at, created_at)
             VALUES ({queue}, 'x', now() - interval '9 hours', now())"
        )
        .insert()
        .await?;
        assert_eq!(servers::trouble().await?.queue_waits, trouble, "{queue}");
    }
    Ok(())
}

/// A permanent delete takes the path of the file along: it may hold a name.
#[laravel::test(app = app_with_storage)]
async fn what_is_deleted_for_good_leaves_the_report(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let files = [("Letter of Juan.pdf", 700), ("Bill.pdf", 701)];
    let import = start(&app, &office, asked(&office, &files).await?).await;
    send(&app, &office, (&import, 1), &pdf(700)).await?;
    send(&app, &office, (&import, 2), &pdf(701)).await?;
    let id = document(&import, 1).await?["id"].clone();
    let id: Ulid =
        (id.as_str().expect("an id").parse()).map_err(|_| laravel::Error::msg("no id"))?;
    trash_document(a, id, maria).await?;
    let report = format!("/imports/{import}/report");
    let before = get(&app, &office, &office.pair.both, &report).await;
    assert!(before.text().contains("\"Letter of Juan.pdf\",\"Filed\""));
    let held = abilities::of(a, maria).await?;
    let why = (Category::CleanUp, "No longer needed");
    trash::delete_document(&reentered(), a, maria, held, id, why.0, why.1).await?;
    let after = get(&app, &office, &office.pair.both, &report).await;
    assert!(!after.text().contains("Juan"), "{}", after.text());
    assert!(after.text().contains("\"Bill.pdf\",\"Filed\""));
    Ok(())
}

/// Every night: what is over ends, and reports go after 90 days.
#[laravel::test(app = app_with_storage)]
async fn an_import_ends_and_its_report_goes(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let one = asked(&office, &[("One.pdf", 1), ("Empty.pdf", 0)]).await?;
    let mut all = Vec::new();
    for _ in 0..5 {
        all.push(start(&app, &office, one.clone()).await);
    }
    let [done, checking, open, forgotten, old] = &all[..] else {
        unreachable!()
    };
    for (import, status) in [(done, "clean"), (checking, "held")] {
        let document = fixtures::document(a, "One.pdf", maria).await?;
        let document = (status == "clean").then_some(document);
        let upload = fixtures::upload(a, maria, "One.pdf", status, document).await?;
        db::query!(
            "UPDATE import_files SET upload_id = {upload} WHERE import_id = {import} AND number = 1"
        )
        .update()
        .await?;
    }
    db::query!("UPDATE imports SET started_at = now() - interval '31 days' WHERE id = {forgotten}")
        .update()
        .await?;
    db::query!("UPDATE imports SET ended_at = now() - interval '89 days' WHERE id = {old}")
        .update()
        .await?;
    let clear = async || ClearQuarantine { company_id: a }.dispatch().await;
    let ended = async || -> laravel::Result<Vec<bool>> {
        let mut ended = Vec::new();
        for import in &all {
            let one: Option<bool> =
                db::query!("SELECT ended_at IS NOT NULL FROM imports WHERE id = {import}")
                    .scalar()
                    .await?;
            ended.extend(one);
        }
        Ok(ended)
    };
    clear().await?;
    assert_eq!(ended().await?, [true, false, false, true, true]);
    for (import, said) in [(open, "Still to be sent"), (forgotten, "Not sent")] {
        let uri = format!("/imports/{import}/report");
        let report = get(&app, &office, &office.pair.both, &uri).await.text();
        assert!(
            report.contains(&format!("\"One.pdf\",\"{said}\"")),
            "{report}"
        );
    }
    // The list, newest first, looks only at what is open.
    let listed = prop(&app, &office, &office.pair.both, "/imports", "imports").await;
    let state = |import: &String| {
        let listed = listed.as_array().expect("imports").iter();
        let one = listed.clone().find(|one| one["id"] == json!(import));
        let one = one.expect("it is listed");
        assert_eq!(one["files"], json!(2));
        assert_eq!(one["folder_name"], json!("Contracts"));
        (
            one["open"].clone(),
            one["to_send"].clone(),
            one["checking"].clone(),
        )
    };
    let is = |open: bool, to_send: i64| (json!(open), json!(to_send), json!(0));
    assert_eq!(state(done), is(false, 0));
    assert_eq!(state(checking), is(true, 0));
    assert_eq!(state(open), is(true, 1));
    assert_eq!(state(forgotten), is(false, 0));
    db::query!("UPDATE imports SET ended_at = now() - interval '91 days' WHERE id = {old}")
        .update()
        .await?;
    clear().await?;
    assert_eq!(ended().await?.len(), 4);
    assert_eq!(count("import_files").await?, 8);
    Ok(())
}

/// Acceptance: an import of 10,000 files, with details for each, is planned,
/// kept and reported file by file.
#[laravel::test]
async fn ten_thousand_files_have_a_report_of_each(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    let paths: Vec<String> = (1..=MOST_FILES)
        .map(|n| {
            format!(
                "Archive {}/Box {}/Invoice {n} of Peñafrancia Trading.pdf",
                n % 9,
                n % 90
            )
        })
        .collect();
    let files: Vec<_> = paths.iter().map(|path| (path.as_str(), 5_000)).collect();
    let mut csv = COLUMNS[..5].join(",");
    for (n, path) in paths.iter().enumerate() {
        csv += &format!("\n{path},Invoice {n},,,INV-{n}");
    }
    let wanted = with(asked(&office, &files).await?, "details", csv);
    let began = Instant::now();
    let check = post(&app, &office, maria, "/imports/check", wanted.clone()).await;
    assert_eq!(problems(&check), []);
    assert_eq!(
        [
            &check.json()["files"],
            &check.json()["new_folders"],
            &check.json()["without_details"]
        ],
        [10_000, 99, 0]
    );
    let import = start(&app, &office, wanted).await;
    let took = began.elapsed();
    assert!(took.as_secs() < 25, "{took:?}");

    // As the checks would leave them.
    db::query!(
        "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, reject_reason, held_for, sha256)
             SELECT f.company_id, '01KD' || lpad(f.number::text, 22, '0'), {maria.id}, 'x', 'application/pdf', 1, c.storage_folder || '/' || f.number, '',
                    CASE f.number % 4 WHEN 0 THEN 'quarantined' WHEN 1 THEN 'held' ELSE 'rejected' END,
                    CASE WHEN f.number % 4 > 1 THEN 'No.' END,
                    CASE WHEN f.number % 4 = 1 THEN 'password' END, repeat('a', 64)
             FROM import_files f JOIN companies c ON c.id = f.company_id WHERE f.import_id = {import} AND f.number % 5 > 0"
    )
    .insert()
    .await?;
    db::query!(
        "UPDATE import_files f SET upload_id = '01KD' || lpad(f.number::text, 22, '0')
         WHERE f.import_id = {import} AND f.number % 5 > 0"
    )
    .update()
    .await?;
    let report = get(&app, &office, maria, &format!("/imports/{import}/report")).await;
    let text = report.text();
    let lines: Vec<_> = text.lines().skip(1).collect();
    assert_eq!(lines.len(), MOST_FILES);
    let said = |what: &str| lines.iter().filter(|line| line.contains(what)).count();
    for (what, many) in [
        ("\"Still to be sent\"", 2_000),
        ("\"Being checked\"", 2_000),
        ("\"Waits for an admin\"", 2_000),
        ("\"Refused\",\"No.\"", 4_000),
    ] {
        assert_eq!(said(what), many, "{what}");
    }
    let page = format!("/imports/{import}");
    let listed = prop(&app, &office, maria, &page, "files").await;
    assert_eq!(listed.as_array().map(Vec::len), Some(200));
    let shown = prop(&app, &office, maria, &page, "import").await;
    assert_eq!(
        [
            &shown["files"],
            &shown["to_send"],
            &shown["held"],
            &shown["refused"]
        ],
        [10_000, 2_000, 2_000, 4_000]
    );
    assert_eq!(shown["checking"], json!(2_000));
    let listed = prop(&app, &office, maria, "/imports", "imports").await;
    assert_eq!(
        [
            &listed[0]["files"],
            &listed[0]["to_send"],
            &listed[0]["checking"]
        ],
        [10_000, 2_000, 2_000]
    );
    Ok(())
}

/// The jobs an import sends, by name, whatever the queue's own order.
#[laravel::test(app = app_with_storage)]
async fn only_the_files_of_an_import_are_sent_behind(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let import = start(&app, &office, asked(&office, &[("One.pdf", 700)]).await?).await;
    let sent = queue::fake();
    let upload = send(&app, &office, (&import, 1), &pdf(700)).await?;
    sent.assert_pushed_where::<ScanUpload>(|job| job.upload_id == upload && job.queue() == LATER);
    sent.assert_not_pushed::<ReadVersion>();
    Ok(())
}

/// Row-level security keeps B's imports from A, and the reverse.
#[laravel::test]
async fn a_company_sees_its_own_imports_alone(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    start(&app, &office, asked(&office, &[("One.pdf", 1)]).await?).await;
    filed(b, office.pair.b.folders[1], "One.pdf", office.pair.both.id).await?;
    for (company, rows) in [(a, 1), (b, 0)] {
        let seen = tenancy::within(company, async |tx| {
            db::query!(tx, "SET LOCAL ROLE recordant_app").statement().await?;
            let rows: Option<i64> = db::query!(
                tx,
                "SELECT (SELECT count(*) FROM imports) + (SELECT count(*) FROM import_files) + (SELECT count(*) FROM import_results)"
            )
            .scalar()
            .await?;
            db::query!(tx, "RESET ROLE").statement().await?;
            Ok(rows)
        })
        .await?;
        assert_eq!(seen, Some(rows * 3), "{company}");
    }
    Ok(())
}

//! W6.1 (D-163): Contacts from a CSV file. The file is checked first and
//! every problem is told by its row and column; an import adds everything in
//! it or nothing, and never changes a Contact there already is.

mod support;

use app::contact_import::{CHANGED, NOTHING_NEW};
use app::tin::NOT_A_TIN;
use laravel::db;
use laravel::http::client::Attachment;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office};

const HEADINGS: &str = "Name,Kind,Client,Supplier,TIN,Address,Email,Phone,Contact person,Position,Contact email,Contact phone";

async fn check(app: &Application, office: &Office, file: impl Into<Vec<u8>>) -> TestResponse {
    app.post("/contacts/import/check")
        .acting_as(&office.pair.both)
        .with_session(in_a(office))
        .header("Accept", "application/json")
        .attach("file", Attachment::from_data(file.into(), "contacts.csv"))
        .await
}

async fn import(
    app: &Application,
    office: &Office,
    file: impl Into<Vec<u8>>,
    already_there: Option<&str>,
) -> TestResponse {
    let request = app
        .post("/contacts/import")
        .acting_as(&office.pair.both)
        .with_session(in_a(office))
        .header("Accept", "application/json")
        .attach("file", Attachment::from_data(file.into(), "contacts.csv"));
    match already_there {
        Some(choice) => request.form([("already_there", choice)]).await,
        None => request.await,
    }
}

fn answer(response: &TestResponse) -> Value {
    response.assert_ok();
    serde_json::from_str(&response.text()).expect("JSON")
}

/// Why a file was refused as a whole.
fn error(response: &TestResponse) -> String {
    assert_eq!(response.status().as_u16(), 422, "{}", response.text());
    let body: Value = serde_json::from_str(&response.text()).expect("JSON");
    body["errors"]["file"][0]
        .as_str()
        .expect("an error on the file")
        .to_owned()
}

/// How many Contacts company A has, with the pair's own two.
async fn count(office: &Office) -> laravel::Result<i64> {
    let a = office.pair.a.company;
    let count: Option<i64> = db::query!("SELECT count(*) FROM contacts WHERE company_id = {a}")
        .scalar()
        .await?;
    Ok(count.unwrap_or_default())
}

/// `rows` Contacts, each with a TIN and a contact person of its own.
fn many(rows: usize) -> String {
    let mut file = format!("{HEADINGS}\r\n");
    for n in 1..=rows {
        file.push_str(&format!(
            "\"Shop {n}, Inc.\",Organisation,Yes,,{:09}-000,\"{n} Rizal St\nManila\",shop{n}@example.test,,Person {n},Owner,,\r\n",
            100_000_000 + n
        ));
    }
    file
}

/// The acceptance test: 1,000 Contacts, two of them wrong, then put right.
#[laravel::test]
async fn a_thousand_contacts_go_in_together_or_not_at_all(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let good = many(1000);
    let bad = good
        .replace("100000500-000", "12345")
        .replace("shop1000@example.test", "shop1000");
    let checked = answer(&check(&app, &office, bad.clone()).await);
    assert_eq!(checked["rows"], json!(1000));
    // Two lines to a row in the file, one in the spreadsheet: row 501 is the
    // 500th Contact.
    assert_eq!(
        checked["problems"],
        json!([
            { "row": 501, "column": "TIN", "message": NOT_A_TIN },
            { "row": 1001, "column": "Email", "message": "Enter an email address, such as ana@example.com." },
        ])
    );
    assert_eq!(
        error(&import(&app, &office, bad, Some("add")).await),
        CHANGED
    );
    assert_eq!(count(&office).await?, 2, "something was half-imported");
    assert_eq!(
        logged(office.pair.a.company, "contacts.imported").await?,
        []
    );

    let checked = answer(&check(&app, &office, good.clone()).await);
    assert_eq!(checked["problems"], json!([]));
    assert_eq!(checked["already_there"], json!([]));
    assert_eq!(checked["sample"].as_array().map(Vec::len), Some(20));
    let first = &checked["sample"][0];
    assert_eq!(first["name"], json!("Shop 1, Inc."));
    assert_eq!(first["tin"], json!("10000000100000"));
    assert_eq!(first["address"], json!("1 Rizal St\nManila"));
    assert_eq!(count(&office).await?, 2, "a check adds nothing");

    import(&app, &office, good, None)
        .await
        .assert_redirect_to("/contacts");
    assert_eq!(count(&office).await?, 1002);
    let a = office.pair.a.company;
    let entries = logged(a, "contacts.imported").await?;
    let [(batch, actor, payload)] = entries.as_slice() else {
        panic!("not one entry: {entries:?}");
    };
    assert_eq!(*actor, office.pair.both.id);
    assert_eq!(*payload, json!({ "contacts": 1000, "skipped": 0 }));
    let row = db::query!(
        "SELECT count(*) AS contacts, count(p.id) AS people, count(DISTINCT c.tin) AS tins
         FROM contacts c JOIN contact_people p ON p.company_id = c.company_id AND p.contact_id = c.id
         WHERE c.company_id = {a} AND c.import_batch = {batch} AND c.client AND NOT c.supplier
           AND p.job = 'Owner'"
    )
    .select()
    .await?;
    for column in ["contacts", "people", "tins"] {
        assert_eq!(row[0].try_get::<i64>(column)?, 1000, "{column}");
    }
    let page = app
        .get("/contacts?q=Shop%207,")
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .await;
    let panel = page.assert_inertia().prop("panel").cloned();
    assert_eq!(panel.expect("the list")["total"], json!(1));
    Ok(())
}

/// Every problem of a row is told, by the row the spreadsheet shows.
#[laravel::test]
async fn each_problem_names_its_row_and_column(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let file = format!(
        "{HEADINGS}\n\
         Good One,person,y,NO,,,,,,,,\n\
         ,,,,,,,,,,,\n\
         \n\
         ,Shop,maybe,,1.23457E+11,,x,,,Owner,ana@,\n\
         Extra,Person,,,,,,,,,,,more\n\
         Good Two,Government agency\n"
    );
    let checked = answer(&check(&app, &office, file).await);
    assert_eq!(checked["rows"], json!(4));
    let problems: Vec<(i64, &str)> = checked["problems"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|problem| Some((problem["row"].as_i64()?, problem["column"].as_str()?)))
        .collect();
    assert_eq!(
        problems,
        [
            (5, "Client"),
            (5, "Name"),
            (5, "Kind"),
            (5, "TIN"),
            (5, "Email"),
            (5, "Contact person"),
            (5, "Contact email"),
            (6, "Name"),
        ]
    );
    let names: Vec<(&Value, &Value)> = checked["sample"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|found| (&found["row"], &found["kind"]))
        .collect();
    assert_eq!(
        names,
        [(&json!(2), &json!("person")), (&json!(7), &json!("agency"))]
    );
    Ok(())
}

#[laravel::test]
async fn a_file_that_is_no_list_of_contacts_is_refused(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let too_many = format!("Name,Kind\n{}", "x,Person\n".repeat(5001));
    for (file, reason) in [
        ("", "“Name” and “Kind”"),
        ("Name\nAna", "“Name” and “Kind”"),
        (
            "Name,Kind,Notes\nAna,Person,x",
            "“Notes” in row 1 is not a heading",
        ),
        (
            "Name,Kind,\nAna,Person,x",
            "One of the headings in row 1 is empty",
        ),
        ("Name,Kind,name\nAna,Person,x", "“Name” is there twice"),
        ("Name,Kind\n\n , \n", "no Contacts under its headings"),
        (
            "Name,Kind\nAna,Person\n\"Ben,Person\n",
            "starts on row 3 is never closed",
        ),
        ("Name,Kind\nAna\0,Person", "not a CSV file"),
        (too_many.as_str(), "more than 5,000 Contacts"),
    ] {
        for response in [
            check(&app, &office, file).await,
            import(&app, &office, file, None).await,
        ] {
            let error = error(&response);
            assert!(error.contains(reason), "{reason}: {error}");
        }
    }
    let wrong = |file: Attachment| {
        app.post("/contacts/import/check")
            .acting_as(&office.pair.both)
            .with_session(in_a(&office))
            .header("Accept", "application/json")
            .attach("file", file)
    };
    error(
        &wrong(Attachment::from_data(
            "Name,Kind\nAna,Person",
            "contacts.xlsx",
        ))
        .await,
    );
    error(&wrong(Attachment::fake("contacts.csv", 2049)).await);
    assert_eq!(count(&office).await?, 2);
    Ok(())
}

/// Rows already there, or twice in the file, are skipped or added, as the
/// admin chose; the Contacts that were there stay as they are.
#[laravel::test]
async fn rows_already_there_are_the_admins_choice(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    app::testing::fixtures::contact(b, "New Shop", None, office.pair.both.id).await?;
    let file = "Name,Kind,TIN\n\
                SANTOS hardware,Person,\n\
                New Shop,Organisation,987-654-321\n\
                Old Supplier,Organisation,\n\
                Its Owner,Person,987654321000\n\
                Other,Person,123-456-789\n";
    let checked = answer(&check(&app, &office, file).await);
    assert_eq!(
        checked["already_there"],
        json!([
            { "row": 2, "name": "SANTOS hardware", "tin_of": null, "tin_row": null, "name_of": "Santos Hardware", "name_row": null },
            { "row": 5, "name": "Its Owner", "tin_of": null, "tin_row": 3, "name_of": null, "name_row": null },
            { "row": 6, "name": "Other", "tin_of": "Santos Hardware", "tin_row": null, "name_of": null, "name_row": null },
        ])
    );
    // Without a choice, as when they came to be there after the check.
    assert_eq!(error(&import(&app, &office, file, None).await), CHANGED);
    let odd = import(&app, &office, file, Some("replace")).await;
    assert_eq!(odd.status().as_u16(), 422);
    assert_eq!(count(&office).await?, 2);

    import(&app, &office, file, Some("skip"))
        .await
        .assert_redirect();
    assert_eq!(count(&office).await?, 4);
    assert_eq!(
        logged(a, "contacts.imported").await?[0].2,
        json!({ "contacts": 2, "skipped": 3 })
    );
    let all_there = "Name,Kind\nNew Shop,Person\n";
    let refused = import(&app, &office, all_there, Some("skip")).await;
    assert_eq!(error(&refused), NOTHING_NEW);
    import(&app, &office, all_there, Some("add"))
        .await
        .assert_redirect();
    assert_eq!(count(&office).await?, 5);
    let id = office.pair.a.contacts[0];
    let kept: Option<String> = db::query!(
        "SELECT name || kind || revision FROM contacts WHERE company_id = {a} AND id = {id}"
    )
    .scalar()
    .await?;
    assert_eq!(kept.as_deref(), Some("Santos Hardwareorganisation1"));
    Ok(())
}

/// Excel's own "CSV" is Windows-1252 on many computers here.
#[laravel::test]
async fn names_with_accents_survive_either_encoding(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let old: &[u8] = b"Name,Kind\r\nPe\xf1a Trading,Organisation\r\n";
    let new = "\u{feff}Name,Kind\r\nNiño Muñoz,Person\r\n".as_bytes();
    for (file, name) in [(old, "Peña Trading"), (new, "Niño Muñoz")] {
        let checked = answer(&check(&app, &office, file).await);
        assert_eq!(checked["sample"][0]["name"], json!(name));
        import(&app, &office, file, None).await.assert_redirect();
    }
    assert_eq!(count(&office).await?, 4);
    Ok(())
}

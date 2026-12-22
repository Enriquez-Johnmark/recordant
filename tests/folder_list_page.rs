//! W2.13 (D-158): the Folders page lists the chosen Folder's Documents by
//! the filters, order and page its address asks for, each row with where the
//! Document stands. Someone with View learns only whether it has an Official
//! Version, never that a Draft exists (D-053, D-056); Contribute and above
//! are told when a newer Draft waits. An address people kept keeps working:
//! what does not fit in it is dropped, and the page says what is applied.

mod support;

use app::document_list::PER_PAGE;
use app::models::User;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, office};
use support::trash::{lease, trash_version};

/// The list on the Folders page for `user`, with `query` after the Folder.
async fn list(app: &Application, office: &Office, user: &User, folder: Ulid, query: &str) -> Value {
    let page = app
        .get(format!("/folders?folder={folder}{query}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    let inertia = page.assert_inertia();
    inertia.component("folders/Index");
    inertia.equals("selected", folder.to_string());
    inertia.prop("documents").cloned().unwrap_or(Value::Null)
}

fn titles(list: &Value) -> Vec<&str> {
    list["documents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["title"].as_str())
        .collect()
}

/// Each row as (title, has an Official Version, the Draft that waits).
fn standing(list: &Value) -> Vec<(&str, bool, Option<i64>)> {
    list["documents"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            (
                row["title"].as_str().expect("a title"),
                row["official"].as_bool().expect("official"),
                row["waiting_draft"].as_i64(),
            )
        })
        .collect()
}

/// A filed Document whose Versions went through `states`, oldest first.
async fn with_versions(
    company: Ulid,
    folder: Ulid,
    by: i64,
    title: &str,
    states: &[&str],
) -> laravel::Result<Ulid> {
    let document = fixtures::document(company, title, by).await?;
    fixtures::file(company, document, folder).await?;
    for state in states {
        let version = fixtures::version(company, document, by).await?;
        match *state {
            "draft" => {}
            "trashed draft" => trash_version(company, version, by).await?,
            "withdrawn" => {
                fixtures::state(company, version, "official").await?;
                fixtures::state(company, version, "withdrawn").await?;
            }
            state => fixtures::state(company, version, state).await?,
        }
    }
    Ok(document)
}

#[laravel::test]
async fn contribute_sees_a_waiting_draft_and_view_never_does(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let maria = office.pair.both.id;
    let mut shelves = Vec::new();
    for side in [&office.pair.a, &office.pair.b] {
        let shelf = fixtures::folder(side.company, None, "Shelf", false).await?;
        for (title, states) in [
            ("1 Official", &["official"][..]),
            ("2 Newer Draft", &["official", "draft"]),
            ("3 Two Drafts", &["official", "draft", "draft"]),
            ("4 Older Draft", &["draft", "official"]),
            ("5 Trashed Draft", &["official", "trashed draft"]),
            ("6 Only a Draft", &["draft"]),
            ("7 Withdrawn", &["withdrawn"]),
            ("8 Withdrawn, Draft", &["withdrawn", "draft"]),
        ] {
            with_versions(side.company, shelf, maria, title, states).await?;
        }
        shelves.push(shelf);
    }
    let a = office.pair.a.company;
    fixtures::grant_person(a, shelves[0], office.pia.id, "contribute").await?;
    fixtures::grant_person(a, shelves[0], office.vera.id, "view").await?;

    let seen = list(&app, &office, &office.pia, shelves[0], "&sort=title").await;
    assert_eq!(
        standing(&seen),
        [
            ("1 Official", true, None),
            ("2 Newer Draft", true, Some(2)),
            ("3 Two Drafts", true, Some(3)),
            ("4 Older Draft", true, None),
            ("5 Trashed Draft", true, None),
            ("6 Only a Draft", false, Some(1)),
            ("7 Withdrawn", false, None),
            ("8 Withdrawn, Draft", false, Some(2)),
        ]
    );
    // View is told the same of each Document that has no Official Version,
    // and nothing of any Draft.
    let seen = list(&app, &office, &office.vera, shelves[0], "&sort=title").await;
    assert_eq!(
        standing(&seen),
        [
            ("1 Official", true, None),
            ("2 Newer Draft", true, None),
            ("3 Two Drafts", true, None),
            ("4 Older Draft", true, None),
            ("5 Trashed Draft", true, None),
            ("6 Only a Draft", false, None),
            ("7 Withdrawn", false, None),
            ("8 Withdrawn, Draft", false, None),
        ]
    );
    Ok(())
}

/// The whole list, not only its status, is the same for View before and
/// after someone adds a Draft; Contribute sees the difference.
#[laravel::test]
async fn a_new_draft_changes_nothing_that_view_receives(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let shelf = fixtures::folder(a, None, "Shelf", false).await?;
    let signed = with_versions(a, shelf, office.jose.id, "Signed", &["official"]).await?;
    let withdrawn = with_versions(a, shelf, office.jose.id, "Old", &["withdrawn"]).await?;
    fixtures::grant_person(a, shelf, office.pia.id, "contribute").await?;
    fixtures::grant_person(a, shelf, office.vera.id, "view").await?;

    let before = list(&app, &office, &office.vera, shelf, "").await;
    let told = list(&app, &office, &office.pia, shelf, "").await;
    assert_eq!(before["total"], json!(2));
    for document in [signed, withdrawn] {
        fixtures::version(a, document, office.jose.id).await?;
    }
    assert_eq!(list(&app, &office, &office.vera, shelf, "").await, before);
    assert_ne!(list(&app, &office, &office.pia, shelf, "").await, told);
    Ok(())
}

#[laravel::test]
async fn the_address_sets_the_filters_the_order_and_the_page(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    let vat = fixtures::preset_field(a, invoice, "vat").await?;
    let shelf = fixtures::folder(a, None, "Shelf", false).await?;
    for (title, reference, day, amount, currency) in [
        ("Alpha", "SI-1", "2026-01-31", "900.00", "PHP"),
        ("Bravo", "SI-2", "2026-02-15", "1000.50", "PHP"),
        ("Charlie", "OR-3", "2026-03-01", "5.00", "USD"),
    ] {
        let document = with_versions(a, shelf, maria.id, title, &["official"]).await?;
        let values = json!({ vat.to_string(): { "amount": amount, "currency": "PHP" } });
        db::query!(
            "UPDATE documents
             SET reference = {reference}, document_date = {day}::text::date, event_date = {day}::text::date,
                 expiry_date = {day}::text::date, amount = {amount}::text::numeric, currency = {currency},
                 document_type_id = {invoice}, type_details = {values}::jsonb,
                 sensitivity = CASE WHEN {title}::text = 'Alpha' THEN 'public' END,
                 paper_original = CASE WHEN {title}::text = 'Alpha' THEN 'none' END
             WHERE id = {document}"
        )
        .update()
        .await?;
    }
    app.travel_to("2026-02-20T04:00:00Z".parse::<laravel::time::Timestamp>()?);

    for (query, expected) in [
        // Newest document date first, unless another order is asked for;
        // each has the direction people expect of it.
        (String::new(), vec!["Charlie", "Bravo", "Alpha"]),
        ("&direction=asc".into(), vec!["Alpha", "Bravo", "Charlie"]),
        ("&sort=title".into(), vec!["Alpha", "Bravo", "Charlie"]),
        (
            "&sort=title&direction=desc".into(),
            vec!["Charlie", "Bravo", "Alpha"],
        ),
        ("&sort=reference".into(), vec!["Charlie", "Alpha", "Bravo"]),
        (
            "&sort=expiry_date".into(),
            vec!["Alpha", "Bravo", "Charlie"],
        ),
        ("&sort=event_date".into(), vec!["Charlie", "Bravo", "Alpha"]),
        ("&sort=amount".into(), vec!["Bravo", "Alpha", "Charlie"]),
        // Each filter, alone.
        (
            format!("&type={invoice}&dated_to=2026-01-31"),
            vec!["Alpha"],
        ),
        ("&dated_from=2026-02-16".into(), vec!["Charlie"]),
        ("&expires_to=2026-01-31".into(), vec!["Alpha"]),
        ("&expires_from=2026-02-16".into(), vec!["Charlie"]),
        ("&event_to=2026-01-31".into(), vec!["Alpha"]),
        ("&event_from=2026-02-16".into(), vec!["Charlie"]),
        ("&reference=si-".into(), vec!["Bravo", "Alpha"]),
        ("&amount_from=1,000".into(), vec!["Bravo"]),
        ("&amount_to=999.99".into(), vec!["Alpha"]),
        ("&currency=USD".into(), vec!["Charlie"]),
        ("&sensitivity=public".into(), vec!["Alpha"]),
        ("&sensitivity=unset".into(), vec!["Charlie", "Bravo"]),
        ("&paper=none".into(), vec!["Alpha"]),
        ("&paper=unset".into(), vec!["Charlie", "Bravo"]),
        ("&expired=yes".into(), vec!["Bravo", "Alpha"]),
        ("&expired=no".into(), vec!["Charlie"]),
        // Today and the days after it, in Manila (W2.12, D-160).
        ("&expires_within=9".into(), vec!["Charlie"]),
        ("&expires_within=8".into(), vec![]),
        ("&expires_within=3650".into(), vec!["Charlie"]),
        (
            "&official=yes&sort=title".into(),
            vec!["Alpha", "Bravo", "Charlie"],
        ),
        ("&official=no".into(), vec![]),
        (
            format!("&type={invoice}&field={vat}&value=1,000.5"),
            vec!["Bravo"],
        ),
        (
            format!("&type={invoice}&field={vat}&value=900&value_currency=USD"),
            vec![],
        ),
        // A range of a field's values (W9.7): VAT is 1,000.50 on Bravo.
        (
            format!("&type={invoice}&field={vat}&value_from=1,000&value_to=1,000.50"),
            vec!["Bravo"],
        ),
        (
            format!("&type={invoice}&field={vat}&value_from=1000.51"),
            vec![],
        ),
        (
            format!("&type={invoice}&field={vat}&value_to=2000&value_currency=USD"),
            vec![],
        ),
        // Together, and past the last page.
        (
            "&reference=SI&expired=yes&sort=title&page=7".into(),
            vec!["Alpha", "Bravo"],
        ),
    ] {
        let list = list(&app, &office, maria, shelf, &query).await;
        assert_eq!(titles(&list), expected, "{query}");
        assert_eq!(list["asked"]["page"], json!(1), "{query}");
    }

    // The page says what is applied, under the address's own names.
    let query = format!(
        "&type={invoice}&field={vat}&value=1,000.5&amount_from=1,000&dated_from=2026-02-01&sort=amount"
    );
    let list = list(&app, &office, maria, shelf, &query).await;
    let asked = &list["asked"];
    for (key, value) in [
        ("type", json!(invoice)),
        ("field", json!(vat)),
        ("value", json!("1,000.5")),
        ("amount_from", json!("1000")),
        ("currency", json!("PHP")),
        ("dated_from", json!("2026-02-01")),
        ("dated_to", Value::Null),
        ("sort", json!("amount")),
    ] {
        assert_eq!(asked[key], value, "{key}");
    }
    assert_eq!(list["order"], json!({ "by": "amount", "descending": true }));
    // A range is written one way, and an end that does not fit is dropped;
    // with one value asked for too, that is what counts.
    let shown = async |query: &str| {
        let query = format!("&type={invoice}&field={vat}{query}");
        let list = self::list(&app, &office, maria, shelf, &query).await;
        ["field", "value", "value_from", "value_to", "value_currency"]
            .map(|key| list["asked"][key].clone())
    };
    let (vat_id, none) = (json!(vat), Value::Null);
    assert_eq!(
        shown("&value_from=1,000.50&value_to=many&value_currency=USD").await,
        [
            vat_id.clone(),
            none.clone(),
            json!("1000.50"),
            none.clone(),
            json!("USD")
        ]
    );
    assert_eq!(
        shown("&value=1,000.5&value_from=3&value_to=4").await,
        [
            vat_id,
            json!("1,000.5"),
            none.clone(),
            none.clone(),
            none.clone()
        ]
    );
    assert_eq!(
        shown("&value_from=&value_to=1.234&value_currency=USD").await,
        [none.clone(), none.clone(), none.clone(), none.clone(), none]
    );
    // The chosen type's fields, and every type to choose from.
    assert!(
        list["fields"]
            .as_array()
            .is_some_and(|fields| fields.iter().any(|field| field["id"] == json!(vat)))
    );
    assert_eq!(list["types"].as_array().map(Vec::len), Some(23));
    Ok(())
}

#[laravel::test]
async fn what_does_not_fit_in_an_address_is_dropped(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    let vat = fixtures::preset_field(a, invoice, "vat").await?;
    let e_invoice = fixtures::preset_field(a, invoice, "e_invoice").await?;
    let tin = fixtures::preset_field(a, invoice, "supplier_tin").await?;
    let other = fixtures::preset_type(a, "sec_gis").await?;
    let theirs = fixtures::preset_type(b, "purchase_invoice").await?;
    let their_vat = fixtures::preset_field(b, theirs, "vat").await?;
    let nothing = list(&app, &office, &office.jose, office.contracts, "").await;
    assert_eq!(titles(&nothing), ["Lease contract"]);

    let long = "x".repeat(256);
    for query in [
        // Another company's type is dropped like one that never was.
        format!("&type={theirs}&field={their_vat}&value=1"),
        "&type=01ARZ3NDEKTSV4RRFFQ69G5FAV".into(),
        "&type=nonsense&sort=size&direction=up&page=zero".into(),
        "&page=0".into(),
        "&page=-4".into(),
        format!("&page={}", i64::MAX),
        "&page=99999999999999999999".into(),
        "&dated_from=yesterday&dated_to=2026-02-30".into(),
        "&dated_to=0206-01-01&expires_from=9999-01-01&expires_to=-4000-01-01&event_from=2101-01-01&event_to=1899-12-31".into(),
        "&amount_from=much&amount_to=1.234".into(),
        "&amount_from=99999&currency=XXX".into(),
        "&currency=P%00P".into(),
        format!("&reference={long}"),
        "&sensitivity=secret&paper=maybe&expired=soon".into(),
        "&expires_within=0&official=maybe".into(),
        "&expires_within=-5".into(),
        "&expires_within=3651".into(),
        "&expires_within=soon".into(),
        "&value=1".into(),
        format!("&field={vat}&value=1"),
    ] {
        let list = list(&app, &office, &office.jose, office.contracts, &query).await;
        assert_eq!(list, nothing, "{query}");
    }
    // A NUL is no text at all: it is read as if it were not there (Q4).
    let with = list(
        &app,
        &office,
        &office.jose,
        office.contracts,
        "&reference=a%00b",
    )
    .await;
    assert_eq!(with["asked"]["reference"], json!("ab"));
    let query = format!("&type={invoice}&field={tin}&value=a%00b");
    let with = list(&app, &office, &office.jose, office.contracts, &query).await;
    assert_eq!(with["asked"]["value"], json!("ab"));
    // A type that fits stays when the field beside it does not.
    let typed = list(
        &app,
        &office,
        &office.jose,
        office.contracts,
        &format!("&type={invoice}"),
    )
    .await;
    assert_eq!(typed["asked"]["type"], json!(invoice));
    for query in [
        format!("&field={vat}"),
        format!("&field={vat}&value=much"),
        format!("&field={e_invoice}&value=maybe"),
        // No range of yes and no, or of text (W9.7).
        format!("&field={e_invoice}&value_from=no&value_to=yes"),
        format!("&field={tin}&value_from=1&value_to=2"),
        format!("&field={their_vat}&value=1"),
    ] {
        let query = format!("&type={invoice}{query}");
        let list = list(&app, &office, &office.jose, office.contracts, &query).await;
        assert_eq!(list, typed, "{query}");
    }
    let query = format!("&type={other}&field={vat}&value=1");
    let list = list(&app, &office, &office.jose, office.contracts, &query).await;
    assert_eq!(list["asked"]["type"], json!(other));
    assert_eq!(list["asked"]["field"], Value::Null);
    // Of days, the end that is one is kept.
    let meeting = fixtures::preset_field(a, other, "annual_meeting_date").await?;
    let query =
        format!("&type={other}&field={meeting}&value_from=2026-02-30&value_to=%202026-04-15");
    let list = self::list(&app, &office, &office.jose, office.contracts, &query).await;
    assert_eq!(list["asked"]["value_from"], Value::Null);
    assert_eq!(list["asked"]["value_to"], json!("2026-04-15"));
    Ok(())
}

#[laravel::test]
async fn a_long_folder_comes_in_pages_and_only_with_what_it_holds(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let shelf = fixtures::folder(a, None, "Shelf", false).await?;
    for n in 0..=PER_PAGE {
        let document = fixtures::document(a, &format!("Bill {n:03}"), maria.id).await?;
        fixtures::file(a, document, shelf).await?;
    }
    let first = list(&app, &office, maria, shelf, "&sort=title").await;
    assert_eq!(first["total"], json!(PER_PAGE + 1));
    assert_eq!(first["per_page"], json!(PER_PAGE));
    assert_eq!(titles(&first).len(), 50);
    let second = list(&app, &office, maria, shelf, "&sort=title&page=2").await;
    assert_eq!(titles(&second), ["Bill 050"]);
    assert_eq!(second["asked"]["page"], json!(2));
    // Far past the end is the last page, and it says so.
    let last = list(&app, &office, maria, shelf, "&sort=title&page=400").await;
    assert_eq!(last, second);

    // Vera cannot open the shelf: the page shows her General, and nothing of
    // it. Someone who can open no Folder has no list at all.
    let page = app
        .get(format!("/folders?folder={shelf}"))
        .acting_as(&office.vera)
        .with_session(in_a(&office))
        .await;
    page.assert_ok();
    page.assert_dont_see("Bill 0");
    page.assert_inertia()
        .equals("selected", office.general.to_string())
        .equals("documents.total", 0);
    fixtures::role(a, "Clerk", &["use"]).await?;
    let nora = fixtures::user("Nora Cruz", "nora@delacruz.test").await?;
    fixtures::member(a, nora.id, "Clerk").await?;
    app.get("/folders")
        .acting_as(&nora)
        .with_session(in_a(&office))
        .await
        .assert_inertia()
        .equals("documents", Value::Null);
    // The lease in Contracts is where it was.
    let contracts = list(&app, &office, &office.jose, office.contracts, "").await;
    assert_eq!(contracts["documents"][0]["id"], json!(lease(&office).0));
    Ok(())
}

/// D-158: each tab has its own address, and its page carries only its own
/// part. Anything else asked for is the Documents tab.
#[laravel::test]
async fn each_tab_carries_only_its_own_part(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let page = async |query: &str| {
        let page = app
            .get(format!("/folders?folder={}{query}", office.payroll))
            .acting_as(&office.jose)
            .with_session(in_a(&office))
            .await;
        page.assert_ok();
        let inertia = page.assert_inertia();
        ["tab", "documents", "why", "access"]
            .map(|name| inertia.prop(name).cloned().unwrap_or(Value::Null))
    };
    for query in ["", "&tab=documents", "&tab=people"] {
        let [tab, documents, why, access] = page(query).await;
        assert_eq!(tab, json!("documents"), "{query:?}");
        assert_eq!(documents["total"], json!(0), "{query:?}");
        assert_eq!((why, access), (json!([]), Value::Null), "{query:?}");
    }
    let [tab, documents, why, access] = page("&tab=access").await;
    assert_eq!((tab, documents), (json!("access"), Value::Null));
    assert_eq!(why[0]["via"], json!("person"));
    assert_eq!(access["list_id"], json!(office.payroll));
    Ok(())
}

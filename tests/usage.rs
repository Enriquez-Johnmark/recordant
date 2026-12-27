//! W7.2 (D-097, D-207): what a company uses, for its admins and for our
//! staff, against the raw counts.

mod support;

use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use support::folders::{Office, in_a, office};
use support::trash::trash_document;

/// A filed Document whose Version is the file `name` in the company's part of
/// the storage.
async fn filed(office: &Office, folder: Ulid, name: &str, bytes: i64) -> laravel::Result<Ulid> {
    let (company, maria) = (office.pair.a.company, office.pair.both.id);
    let document = fixtures::document(company, "Lease", maria).await?;
    let version = laravel::str::ulid();
    db::query!(
        "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
         VALUES ({company}, {version}, (SELECT storage_folder || '/' || {name} FROM companies WHERE id = {company}), repeat('a', 64), {bytes}, 'image/png', 'lease.png')"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO versions (company_id, id, document_id, created_by) VALUES ({company}, {version}, {document}, {maria})"
    )
    .insert()
    .await?;
    fixtures::file(company, document, folder).await?;
    Ok(document)
}

async fn read(company: Ulid, month: &str, pages: i64) -> laravel::Result<()> {
    db::query!("INSERT INTO pages_read (company_id, month, pages) VALUES ({company}, {month}::text::date, {pages})")
        .insert()
        .await?;
    Ok(())
}

async fn usage(app: &Application, office: &Office) -> Value {
    let page = app
        .get("/usage")
        .acting_as(&office.pair.both)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    let inertia = page.assert_inertia();
    inertia.component("usage/Index");
    inertia.prop("usage").cloned().expect("the usage")
}

#[laravel::test]
async fn an_admin_sees_what_the_company_uses(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    // Still December in London, and January in Manila.
    app.travel_to("2026-12-31T16:30:00Z".parse::<Timestamp>()?);
    let this_month = json!([{ "month": "2027-01-01", "pages": 0 }]);
    assert_eq!(
        usage(&app, &office).await,
        json!({ "stored_bytes": 40, "waiting": 0, "months": this_month })
    );

    // One file in two Documents is stored once; two of one size are two.
    let trashed = filed(&office, office.contracts, "one", 1000).await?;
    filed(&office, office.personnel, "one", 1000).await?;
    filed(&office, office.payroll, "two", 1000).await?;
    // In Trash it still takes its space.
    trash_document(a, trashed, office.pair.both.id).await?;
    for (month, pages) in [("2025-12-01", 9), ("2026-02-01", 5), ("2027-01-01", 7)] {
        read(a, month, pages).await?;
    }
    read(b, "2027-01-01", 80).await?;
    let shown = usage(&app, &office).await;
    assert_eq!(shown["stored_bytes"], 2040);
    let months = shown["months"].as_array().expect("the months");
    // A year with this month, and nothing of the one before.
    assert_eq!(months.len(), 12);
    assert_eq!(months[0], json!({ "month": "2027-01-01", "pages": 7 }));
    assert_eq!(months[10], json!({ "month": "2026-03-01", "pages": 0 }));
    assert_eq!(months[11], json!({ "month": "2026-02-01", "pages": 5 }));

    for who in [&office.jose, &office.vera] {
        app.get("/usage")
            .acting_as(who)
            .with_session(in_a(&office))
            .await
            .assert_forbidden();
    }
    Ok(())
}

#[laravel::test]
async fn our_staff_see_the_same_numbers(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    app.travel_to("2026-12-31T16:30:00Z".parse::<Timestamp>()?);
    filed(&office, office.contracts, "one", 1000).await?;
    filed(&office, office.personnel, "one", 1000).await?;
    for (company, month, pages) in [
        (a, "2026-11-01", 9),
        (a, "2026-12-01", 5),
        (a, "2027-01-01", 7),
        (b, "2027-01-01", 80),
    ] {
        read(company, month, pages).await?;
    }
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let page = app.get("/console").acting_as(&sam).await;
    page.assert_ok();
    let companies = page.assert_inertia().prop("companies").cloned();
    let companies = companies.expect("the companies");
    let of = |company: Ulid| {
        let rows = companies.as_array().expect("a list");
        let row = rows.iter().find(|row| row["id"] == company.to_string());
        let row = row.expect("the company");
        ["stored_bytes", "pages_this_month", "pages_last_month"].map(|name| row[name].clone())
    };
    assert_eq!(of(a), [1040, 7, 5]);
    assert_eq!(of(b), [40, 80, 0]);
    Ok(())
}

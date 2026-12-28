//! Which Facts a Document type usually says (W14.13, D-224): an admin keeps
//! the list, the Document's page offers what is on it to whoever can record a
//! Fact there, and of what may be true several at once nothing is asked. It
//! changes no Fact.

mod support;

use app::models::User;
use app::testing::fixtures;
use app::usual_facts::{LIMIT, NAME_TAKEN};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office};
use support::trash::lease;

async fn send(
    app: &Application,
    office: &Office,
    user: &User,
    uri: &str,
    body: &Value,
) -> TestResponse {
    app.post(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .json(body)
        .await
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

/// What the page of `document` offers `user` to record.
async fn offered(app: &Application, office: &Office, user: &User, document: Ulid) -> Value {
    let facts = prop(
        app,
        office,
        user,
        &format!("/documents/{document}"),
        "facts",
    )
    .await;
    facts["usual"].clone()
}

/// The lease of company A with a type of its own.
async fn typed_lease(office: &Office) -> laravel::Result<(Ulid, Ulid)> {
    let (lease, ..) = lease(office);
    let (id, _) = fixtures::custom_type(office.pair.a.company, "Lease", "Unit").await?;
    db::query!(
        "UPDATE documents SET document_type_id = {id}, type_details = '{{}}' WHERE id = {lease}"
    )
    .update()
    .await?;
    Ok((lease, id))
}

#[laravel::test]
async fn an_admin_keeps_the_list(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (_, id) = typed_lease(&office).await?;
    let list = format!("/document-types/{id}/facts");
    let shown = async || {
        let all = prop(&app, &office, maria, "/document-types", "usual_facts").await;
        all[id.to_string()].clone()
    };
    let back = format!("/document-types?type={id}");

    assert_eq!(shown().await, Value::Null, "none beforehand");
    send(
        &app,
        &office,
        maria,
        &list,
        &json!({ "name": "  Monthly   rent ", "kind": "amount", "unit": "pesos" }),
    )
    .await
    .assert_redirect_to(&back);
    send(
        &app,
        &office,
        maria,
        &list,
        &json!({ "name": "Area", "kind": "number", "unit": "sq m", "several": true }),
    )
    .await
    .assert_redirect_to(&back);
    // In the order they were added: a test's clock stands still.
    let first = shown().await[0]["id"].as_str().expect("an id").to_owned();
    db::query!(
        "UPDATE document_type_facts SET created_at = now() - interval '1 day' WHERE id = {first}"
    )
    .update()
    .await?;
    let said = shown().await;
    let (rent, area) = (&said[0], &said[1]);
    assert_eq!(
        *rent,
        json!({ "id": rent["id"], "name": "Monthly rent", "kind": "amount", "unit": null, "several": false }),
        "only a number has a unit"
    );
    assert_eq!(
        *area,
        json!({ "id": area["id"], "name": "Area", "kind": "number", "unit": "sq m", "several": true })
    );

    // What does not fit is said, and nothing is kept of it.
    let refused = |field: &'static str, message: &'static str, body: Value| (field, message, body);
    for (field, message, body) in [
        refused(
            "name",
            "Enter what it is, such as Monthly rent.",
            json!({ "name": " ", "kind": "text" }),
        ),
        refused(
            "name",
            NAME_TAKEN,
            json!({ "name": "monthly RENT", "kind": "text" }),
        ),
        refused(
            "unit",
            "Use 30 characters or fewer.",
            json!({ "name": "Floors", "kind": "number", "unit": "u".repeat(31) }),
        ),
    ] {
        send(&app, &office, maria, &list, &body)
            .await
            .assert_invalid_messages(&[(field, message)]);
    }

    let one = format!("{list}/{}", area["id"].as_str().expect("an id"));
    let floor = json!({ "name": "Floor area", "kind": "number", "unit": "sq m", "several": false });
    send(&app, &office, maria, &one, &floor)
        .await
        .assert_redirect_to(&back);
    // The same again changes nothing and says nothing.
    send(&app, &office, maria, &one, &floor)
        .await
        .assert_redirect_to(&back);
    send(
        &app,
        &office,
        maria,
        &one,
        &json!({ "name": "MONTHLY rent", "kind": "text" }),
    )
    .await
    .assert_invalid_messages(&[("name", NAME_TAKEN)]);
    assert_eq!(shown().await[1]["name"], "Floor area");
    app.delete(&one)
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_redirect_to(&back);
    assert_eq!(shown().await.as_array().map(Vec::len), Some(1));

    let added = logged(a, "document_type.fact_added").await?;
    assert_eq!(added.len(), 2);
    assert_eq!((added[0].0, added[0].1), (id, maria.id));
    assert_eq!(
        added[1].2["new"],
        json!({ "name": "Area", "value_kind": "Number", "unit": "sq m", "several": true })
    );
    let changed = logged(a, "document_type.fact_changed").await?;
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].2["old"]["name"], "Area");
    assert_eq!(changed[0].2["new"]["several"], false);
    let removed = logged(a, "document_type.fact_removed").await?;
    assert_eq!(removed[0].2["name"], "Floor area");
    Ok(())
}

#[laravel::test]
async fn the_list_of_one_type_is_no_others(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (_, id) = typed_lease(&office).await?;
    // Of the Waybill, in this company.
    let [waybill, _, consignee] = office.pair.a.document_types[..] else {
        panic!("a type, a field and a usual Fact")
    };
    let wrong = format!("/document-types/{id}/facts/{consignee}");
    send(
        &app,
        &office,
        maria,
        &wrong,
        &json!({ "name": "Taken", "kind": "text" }),
    )
    .await
    .assert_not_found();
    app.delete(&wrong)
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_not_found();
    let name: Option<String> =
        db::query!("SELECT name FROM document_type_facts WHERE id = {consignee}")
            .scalar()
            .await?;
    assert_eq!(name.as_deref(), Some("Consignee"));

    // Two types may both say it, and it goes with its type.
    let list = format!("/document-types/{id}/facts");
    send(
        &app,
        &office,
        maria,
        &list,
        &json!({ "name": "Consignee", "kind": "text" }),
    )
    .await
    .assert_redirect_to(format!("/document-types?type={id}"));
    // Nobody is asked for one any more (W10.3).
    db::query!("DELETE FROM document_requests WHERE company_id = {a}")
        .delete()
        .await?;
    app.delete(format!("/document-types/{waybill}"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_redirect();
    let left: Option<i64> =
        db::query!("SELECT count(*) FROM document_type_facts WHERE company_id = {a}")
            .scalar()
            .await?;
    assert_eq!(left, Some(1));

    // At most 40, whoever adds the last.
    db::query!(
        "INSERT INTO document_type_facts (company_id, id, type_id, name, kind)
         SELECT {a}, new_ulid(), {id}, 'Usual ' || n, 'text' FROM generate_series(1, 38) n"
    )
    .insert()
    .await?;
    let more = |name: &str| json!({ "name": name, "kind": "text" });
    send(&app, &office, maria, &list, &more("The fortieth"))
        .await
        .assert_redirect();
    send(&app, &office, maria, &list, &more("One too many"))
        .await
        .assert_invalid_messages(&[("name", LIMIT)]);
    Ok(())
}

#[laravel::test]
async fn a_documents_page_offers_what_its_type_says(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let (lease, id) = typed_lease(&office).await?;
    fixtures::usual_fact(a, id, "Owner", false).await?;
    // Another type's, and the other company's by the same names, are not.
    let (theirs, _) = fixtures::custom_type(b, "Lease", "Unit").await?;
    fixtures::usual_fact(b, theirs, "Tenant", true).await?;

    let owner = json!([{ "name": "Owner", "kind": "text", "unit": null, "several": false }]);
    assert_eq!(offered(&app, &office, &office.jose, lease).await, owner);
    // Someone who can only look records nothing.
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    assert_eq!(offered(&app, &office, &office.vera, lease).await, json!([]));
    // Nor does anyone without an Official Version.
    db::query!("UPDATE version_states SET state = 'withdrawn', reason = 'Wrong scan' WHERE document_id = {lease} AND state = 'official'")
        .update()
        .await?;
    assert_eq!(offered(&app, &office, &office.jose, lease).await, json!([]));
    Ok(())
}

#[laravel::test]
async fn what_may_be_true_twice_is_asked_nothing(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let (lease, id) = typed_lease(&office).await?;
    let tenant = fixtures::usual_fact(a, id, "Tenant", true).await?;
    fixtures::usual_fact(a, id, "Owner", false).await?;
    let unit = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let to = format!("/documents/{lease}/facts");
    let says = |name: &str, value: &str| json!({ "to": "contact", "id": unit, "name": name, "kind": "text", "value": value, "from": "2026-01-01", "page": "1" });
    let recorded = async || {
        let rows = db::query!(
            "SELECT text_value, beside_others FROM facts WHERE company_id = {a} AND held_until IS NULL ORDER BY text_value"
        )
        .select_as::<(String, bool)>()
        .await;
        rows.expect("the Facts")
    };

    for (name, value) in [
        ("Tenant", "J. Cruz"),
        ("tenant", "L. Reyes"),
        ("Owner", "R. Ang"),
    ] {
        send(&app, &office, jose, &to, &says(name, value))
            .await
            .assert_redirect_to(format!("/documents/{lease}"));
    }
    let of = |value: &str, beside| (value.to_owned(), beside);
    assert_eq!(
        recorded().await,
        [
            of("J. Cruz", false),
            of("L. Reyes", true),
            of("R. Ang", false)
        ]
    );
    // One owner at a time, so what became of the first is asked; and an answer
    // that was given goes before the list.
    send(&app, &office, jose, &to, &says("Owner", "B. Lim"))
        .await
        .assert_invalid_messages(&[(
            "earlier",
            "It says already: R. Ang from Jan 1, 2026. Say what is right.",
        )]);
    let mut wrong = says("Tenant", "M. Diaz");
    wrong["earlier"] = json!("wrong");
    send(&app, &office, jose, &to, &wrong)
        .await
        .assert_invalid(&["earlier"]);

    // The list changed: nothing of what was recorded did, and from now on
    // it is asked.
    db::query!("UPDATE document_type_facts SET several = false WHERE id = {tenant}")
        .update()
        .await?;
    send(&app, &office, jose, &to, &says("Tenant", "M. Diaz"))
        .await
        .assert_invalid(&["earlier"]);
    assert_eq!(recorded().await.len(), 3);
    Ok(())
}

#[laravel::test]
async fn the_database_holds_the_list_to_its_company(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, &office.pair.b);
    let refused = async |sql: String| {
        let sql: &'static str = sql.leak();
        let done =
            app::tenancy::within(a, async |tx| tx.query(sql).unprepared().await.map(|_| ())).await;
        format!("{:#}", done.expect_err("refused"))
    };
    let add = |company: Ulid, of: Ulid, name: &str, kind: &str, unit: &str| {
        format!(
            "INSERT INTO document_type_facts (company_id, id, type_id, name, kind, unit)
             VALUES ('{company}', '{}', '{of}', '{name}', '{kind}', {unit})",
            str::ulid()
        )
    };
    let (own, theirs) = (office.pair.a.document_types[0], b.document_types[0]);
    for (sql, why) in [
        (
            add(b.company, theirs, "Rent", "text", "NULL"),
            "row-level security policy",
        ),
        (
            add(a, theirs, "Rent", "text", "NULL"),
            "document_type_facts_type",
        ),
        (
            add(a, own, " Rent", "text", "NULL"),
            "document_type_facts_name_is_tidy",
        ),
        (
            add(a, own, "CONSIGNEE", "text", "NULL"),
            "document_type_facts_one_name",
        ),
        (
            add(a, own, "Rent", "text", "'sq m'"),
            "document_type_facts_unit_is_of_a_number",
        ),
        (
            add(a, own, "Rent", "money", "NULL"),
            "document_type_facts_kind_check",
        ),
        (
            format!("UPDATE document_type_facts SET type_id = '{own}'"),
            "permission denied",
        ),
    ] {
        let said = refused(sql.clone()).await;
        assert!(said.contains(why), "{sql}: {said}");
    }
    // Nor does it see or touch the other company's.
    let touched = app::tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "DELETE FROM document_type_facts WHERE company_id <> {a}"
        )
        .delete()
        .await
    })
    .await?;
    assert_eq!(touched, 0);
    let kept: Option<i64> =
        db::query!("SELECT count(*) FROM document_type_facts WHERE company_id = {b.company}")
            .scalar()
            .await?;
    assert_eq!(kept, Some(1));
    Ok(())
}

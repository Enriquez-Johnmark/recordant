//! W2.3 (D-153): company admins manage their company's Document types: add,
//! rename and retire types, edit their aliases and default, and add, change,
//! reorder, retire and delete fields. Admins only (403 for anyone else); a
//! change in one company leaves the look-alike company alone; a type or
//! field in use is retired, never deleted; every change is in the Activity
//! log with its old and new values.

mod support;

use app::document_types::{
    FIELD_IN_USE, FIELD_LIMIT, LABEL_TAKEN, ORDER_STALE, PRESET_FIELD_KEPT, PRESET_KEPT,
    TYPE_IN_USE, TYPE_LIMIT,
};
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::logged;

/// A request a member sends: method, address and form.
type Change<'a> = (&'a str, String, Vec<(&'a str, &'a str)>);

/// Working in `company`.
fn working_in(company: Ulid) -> Value {
    json!({ "company_id": company.to_string() })
}

/// A type's name and aliases as stored.
async fn named(id: Ulid) -> laravel::Result<(String, Vec<String>, String)> {
    let row: Option<(String, Value, String)> = db::query!(
        "SELECT name, to_jsonb(aliases) AS aliases, default_file_as FROM document_types WHERE id = {id}"
    )
    .select()
    .await?
    .first()
    .map(|row| {
        Ok::<_, laravel::Error>((
            row.try_get("name")?,
            row.try_get("aliases")?,
            row.try_get("default_file_as")?,
        ))
    })
    .transpose()?;
    let (name, aliases, default) = row.ok_or_else(|| laravel::Error::msg("no such type"))?;
    let aliases =
        serde_json::from_value(aliases).map_err(|e| laravel::Error::msg(e.to_string()))?;
    Ok((name, aliases, default))
}

/// The labels of a type's fields, in order, with whether each is retired.
async fn fields_of(id: Ulid) -> laravel::Result<Vec<(String, bool)>> {
    let rows = db::query!(
        "SELECT label, retired_at IS NOT NULL AS retired FROM document_type_fields
         WHERE type_id = {id} ORDER BY position, id"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| Ok((row.try_get("label")?, row.try_get("retired")?)))
        .collect()
}

async fn type_named(company: Ulid, name: &str) -> laravel::Result<Option<Ulid>> {
    db::query!("SELECT id FROM document_types WHERE company_id = {company} AND name = {name}")
        .scalar()
        .await
}

async fn field_labelled(type_id: Ulid, label: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> = db::query!(
        "SELECT id FROM document_type_fields WHERE type_id = {type_id} AND label = {label}"
    )
    .scalar()
    .await?;
    id.ok_or_else(|| laravel::Error::msg("no such field"))
}

#[laravel::test]
async fn only_company_admins_see_and_change_types(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let jose = fixtures::user("Jose Cruz", "jose.cruz@delacruz.test").await?;
    fixtures::member(a, jose.id, "Staff").await?;
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;

    app.get("/document-types")
        .acting_as(&jose)
        .with_session(working_in(a))
        .await
        .assert_forbidden();
    app.post(format!("/document-types/{invoice}"))
        .acting_as(&jose)
        .with_session(working_in(a))
        .form([("name", "Bills"), ("default_file_as", "official")])
        .await
        .assert_forbidden();
    assert_eq!(named(invoice).await?.0, "Invoice (purchase)");
    // Every change answers 403 to a member who is not an admin.
    let field = fixtures::preset_field(a, invoice, "supplier_tin")
        .await?
        .to_string();
    let base = format!("/document-types/{invoice}");
    let changes: Vec<Change<'_>> = vec![
        (
            "POST",
            "/document-types".to_owned(),
            vec![("name", "Bills"), ("default_file_as", "official")],
        ),
        ("POST", format!("{base}/retired"), vec![("retired", "yes")]),
        ("DELETE", base.clone(), vec![]),
        (
            "POST",
            format!("{base}/fields"),
            vec![("label", "Due"), ("kind", "date")],
        ),
        (
            "POST",
            format!("{base}/field-order"),
            vec![("fields[]", field.as_str())],
        ),
        (
            "POST",
            format!("{base}/fields/{field}"),
            vec![("label", "TIN")],
        ),
        (
            "POST",
            format!("{base}/fields/{field}/retired"),
            vec![("retired", "yes")],
        ),
        ("DELETE", format!("{base}/fields/{field}"), vec![]),
    ];
    for (method, uri, form) in changes {
        let request = if method == "POST" {
            app.post(uri)
        } else {
            app.delete(uri)
        };
        request
            .acting_as(&jose)
            .with_session(working_in(a))
            .form(form)
            .await
            .assert_forbidden();
    }
    let entries: Option<i64> = db::query!(
        "SELECT count(*) FROM activity_log WHERE company_id = {a} AND subject_type = 'document_type'"
    )
    .scalar()
    .await?;
    assert_eq!(entries, Some(0));

    // An admin sees every type of the company, retired ones too, and
    // nothing of the look-alike company's.
    db::query!("UPDATE document_types SET retired_at = now() WHERE id = {invoice}")
        .update()
        .await?;
    let theirs = fixtures::preset_type(pair.b.company, "purchase_invoice").await?;
    app.get("/document-types")
        .acting_as(&pair.both)
        .with_session(working_in(a))
        .await
        .assert_ok()
        .assert_dont_see(&theirs.to_string())
        .assert_inertia()
        .satisfies("document_types", |types: Value| {
            let types = types.as_array().expect("a list");
            types.len() == 23
                && types
                    .iter()
                    .any(|t| t["id"] == invoice.to_string() && t["retired"] == true)
        });
    Ok(())
}

#[laravel::test]
async fn a_change_in_one_company_leaves_the_other_alone(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    let theirs = fixtures::preset_type(b, "purchase_invoice").await?;

    app.post(format!("/document-types/{invoice}"))
        .acting_as(&pair.both)
        .with_session(working_in(a))
        .form([
            ("name", "Supplier invoice"),
            ("aliases[]", "SI"),
            ("aliases[]", " Bill "),
            ("default_file_as", "draft"),
        ])
        .await
        .assert_redirect_to(format!("/document-types?type={invoice}"));
    assert_eq!(
        named(invoice).await?,
        (
            "Supplier invoice".to_owned(),
            vec!["SI".to_owned(), "Bill".to_owned()],
            "draft".to_owned()
        )
    );
    assert_eq!(named(theirs).await?.0, "Invoice (purchase)");
    // The preset key stays, whatever the name.
    let key: Option<String> =
        db::query!("SELECT preset_key FROM document_types WHERE id = {invoice}")
            .scalar()
            .await?;
    assert_eq!(key.as_deref(), Some("purchase_invoice"));

    let changed = logged(a, "document_type.changed").await?;
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].0, invoice);
    assert_eq!(changed[0].1, pair.both.id);
    assert_eq!(
        changed[0].2,
        json!({
            "old": { "name": "Invoice (purchase)", "aliases": [], "default_file_as": "official",
                     "default_sensitivity": "confidential", "issue_statuses": [],
                     "usually_on_paper": false, "usually_expires": false, "remind_days": [30] },
            "new": { "name": "Supplier invoice", "aliases": ["SI", "Bill"], "default_file_as": "draft",
                     "default_sensitivity": null, "issue_statuses": [],
                     "usually_on_paper": false, "usually_expires": false, "remind_days": [] },
        })
    );
    assert!(logged(b, "document_type.changed").await?.is_empty());

    // The same name in the other company is no clash.
    app.post("/document-types")
        .acting_as(&pair.both)
        .with_session(working_in(b))
        .form([
            ("name", "Supplier invoice"),
            ("default_file_as", "official"),
        ])
        .await
        .assert_redirect();
    assert!(type_named(b, "Supplier invoice").await?.is_some());
    // Saving the same again changes and logs nothing.
    app.post(format!("/document-types/{invoice}"))
        .acting_as(&pair.both)
        .with_session(working_in(a))
        .form([
            ("name", "Supplier invoice"),
            ("aliases[]", "SI"),
            ("aliases[]", "Bill"),
            ("default_file_as", "draft"),
        ])
        .await
        .assert_redirect();
    assert_eq!(logged(a, "document_type.changed").await?.len(), 1);
    Ok(())
}

#[laravel::test]
async fn names_and_aliases_are_checked_with_a_message(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let post = async |form: Vec<(&str, String)>| {
        app.post("/document-types")
            .acting_as(&pair.both)
            .with_session(working_in(a))
            .form(form)
            .await
    };
    let with = |name: &str, aliases: &[&str]| {
        let mut form = vec![
            ("name", name.to_owned()),
            ("default_file_as", "official".to_owned()),
        ];
        form.extend(
            aliases
                .iter()
                .map(|alias| ("aliases[]", (*alias).to_owned())),
        );
        form
    };

    post(with("contract / AGREEMENT", &[]))
        .await
        .assert_invalid_messages(&[(
            "name",
            "Another Document type is already called “contract / AGREEMENT”.",
        )]);
    post(with("Delivery note", &["or"]))
        .await
        .assert_invalid_messages(&[(
            "aliases",
            "“or” is already a name or alias of another Document type.",
        )]);
    post(with("Delivery note", &["DN", "dn"]))
        .await
        .assert_invalid_messages(&[("aliases", "“dn” is listed twice.")]);
    post(with("Delivery note", &["delivery NOTE"]))
        .await
        .assert_invalid_messages(&[("aliases", "“delivery NOTE” is already this type's name.")]);
    let many: Vec<String> = (1..=11).map(|n| format!("DN{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    post(with("Delivery note", &many))
        .await
        .assert_invalid_messages(&[("aliases", "Give at most 10 aliases.")]);
    let long = "x".repeat(101);
    post(with("Delivery note", &[&long]))
        .await
        .assert_invalid_messages(&[("aliases", "Keep each alias to 100 characters.")]);
    assert!(type_named(a, "Delivery note").await?.is_none());
    assert!(logged(a, "document_type.created").await?.is_empty());

    post(with(" Delivery note ", &["DN", "Packing list"]))
        .await
        .assert_redirect();
    let id = type_named(a, "Delivery note").await?.expect("the new type");
    assert_eq!(
        logged(a, "document_type.created").await?,
        vec![(
            id,
            pair.both.id,
            json!({ "name": "Delivery note", "aliases": ["DN", "Packing list"], "default_file_as": "official",
                    "default_sensitivity": null, "issue_statuses": [],
                    "usually_on_paper": false, "usually_expires": false, "remind_days": [] })
        )]
    );
    // A rename may not take another type's alias either.
    let receipt = fixtures::preset_type(a, "payment_receipt").await?;
    app.post(format!("/document-types/{receipt}"))
        .acting_as(&pair.both)
        .with_session(working_in(a))
        .form([("name", "packing list"), ("default_file_as", "official")])
        .await
        .assert_invalid_messages(&[(
            "name",
            "Another Document type is already called “packing list”.",
        )]);
    Ok(())
}

#[laravel::test]
async fn a_company_has_at_most_200_types(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    // 23 already (the presets and the look-alike's own type): add 177 more.
    db::query!(
        "INSERT INTO document_types (company_id, id, name, created_by)
         SELECT {a}, upper(substr(md5(n::text), 1, 26)) , 'Type ' || n, NULL
         FROM generate_series(1, 177) n"
    )
    .insert()
    .await?;
    app.post("/document-types")
        .acting_as(&pair.both)
        .with_session(working_in(a))
        .form([("name", "One too many"), ("default_file_as", "official")])
        .await
        .assert_invalid_messages(&[("name", TYPE_LIMIT)]);
    Ok(())
}

#[laravel::test]
async fn retired_types_are_not_offered_until_restored(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    let retire = async |retired: &str| {
        app.post(format!("/document-types/{invoice}/retired"))
            .acting_as(&pair.both)
            .with_session(working_in(a))
            .form([("retired", retired)])
            .await
    };
    let offered = async || -> laravel::Result<bool> {
        let mut offered = false;
        app.get("/inbox")
            .acting_as(&pair.both)
            .with_session(working_in(a))
            .await
            .assert_inertia()
            .satisfies("document_types", |types: Value| {
                offered = types
                    .as_array()
                    .expect("a list")
                    .iter()
                    .any(|t| t["id"] == invoice.to_string());
                true
            });
        Ok(offered)
    };

    retire("yes").await.assert_redirect();
    assert!(!offered().await?);
    retire("yes").await.assert_redirect();
    retire("no").await.assert_redirect();
    assert!(offered().await?);
    let entry = |action| {
        (
            invoice,
            pair.both.id,
            json!({ "name": "Invoice (purchase)" }),
            action,
        )
    };
    let mut seen = Vec::new();
    for action in ["document_type.retired", "document_type.restored"] {
        for (subject, actor, payload) in logged(a, action).await? {
            seen.push((subject, actor, payload, action));
        }
    }
    assert_eq!(
        seen,
        vec![
            entry("document_type.retired"),
            entry("document_type.restored")
        ]
    );
    Ok(())
}

#[laravel::test]
async fn fields_are_added_changed_reordered_and_retired(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let contract = fixtures::preset_type(a, "contract").await?;
    let session = working_in(a);
    let add = async |form: Vec<(&str, &str)>| {
        app.post(format!("/document-types/{contract}/fields"))
            .acting_as(&pair.both)
            .with_session(session.clone())
            .form(form)
            .await
    };

    add(vec![("label", "Renewal"), ("kind", "choice")])
        .await
        .assert_invalid_messages(&[("options", "Give the choices, one per line.")]);
    add(vec![
        ("label", "Renewal"),
        ("kind", "choice"),
        ("options[]", "Automatic"),
        ("options[]", "automatic"),
    ])
    .await
    .assert_invalid_messages(&[("options", "“automatic” is listed twice.")]);
    let many: Vec<String> = (1..=51).map(|n| format!("Choice {n}")).collect();
    let mut form = vec![("label", "Renewal"), ("kind", "choice")];
    form.extend(many.iter().map(|option| ("options[]", option.as_str())));
    add(form)
        .await
        .assert_invalid_messages(&[("options", "Give at most 50 choices.")]);
    let long = "x".repeat(101);
    add(vec![
        ("label", "Renewal"),
        ("kind", "choice"),
        ("options[]", long.as_str()),
    ])
    .await
    .assert_invalid_messages(&[("options", "Keep each choice to 100 characters.")]);
    add(vec![("label", "Renewal"), ("kind", "colour")])
        .await
        .assert_invalid(&["kind"]);
    // A label the type already has, whatever the capitals.
    add(vec![("label", "parties"), ("kind", "text")])
        .await
        .assert_invalid_messages(&[("label", LABEL_TAKEN)]);
    add(vec![
        ("label", "Renewal"),
        ("kind", "choice"),
        ("options[]", "Automatic"),
        ("options[]", " By notice "),
    ])
    .await
    .assert_redirect();
    // Options sent with any other kind are dropped.
    add(vec![
        ("label", "Notice days"),
        ("kind", "number"),
        ("options[]", "30"),
    ])
    .await
    .assert_redirect();
    let renewal = field_labelled(contract, "Renewal").await?;
    let notice = field_labelled(contract, "Notice days").await?;
    let options: Option<Value> =
        db::query!("SELECT to_jsonb(options) FROM document_type_fields WHERE id = {notice}")
            .scalar()
            .await?;
    assert_eq!(options, Some(json!([])));
    assert_eq!(
        logged(a, "document_type.field_added").await?[0].2,
        json!({ "field_id": renewal, "label": "Renewal", "kind": "choice", "options": ["Automatic", "By notice"] })
    );

    // A label and options change; the kind is not on the form at all.
    app.post(format!("/document-types/{contract}/fields/{renewal}"))
        .acting_as(&pair.both)
        .with_session(session.clone())
        .form([
            ("label", "Renews"),
            ("kind", "text"),
            ("options[]", "By notice"),
            ("options[]", "Never"),
        ])
        .await
        .assert_redirect();
    let kind: Option<String> =
        db::query!("SELECT kind FROM document_type_fields WHERE id = {renewal}")
            .scalar()
            .await?;
    assert_eq!(kind.as_deref(), Some("choice"));
    assert_eq!(
        logged(a, "document_type.field_changed").await?[0].2,
        json!({
            "field_id": renewal,
            "old": { "label": "Renewal", "options": ["Automatic", "By notice"] },
            "new": { "label": "Renews", "options": ["By notice", "Never"] },
        })
    );
    // Saving it unchanged changes and logs nothing.
    app.post(format!("/document-types/{contract}/fields/{renewal}"))
        .acting_as(&pair.both)
        .with_session(session.clone())
        .form([
            ("label", "Renews"),
            ("options[]", "By notice"),
            ("options[]", "Never"),
        ])
        .await
        .assert_redirect();
    assert_eq!(logged(a, "document_type.field_changed").await?.len(), 1);

    // Reordering names every field once, retired ones included.
    let mut order: Vec<String> = db::query!(
        "SELECT id FROM document_type_fields WHERE type_id = {contract} ORDER BY position, id"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get("id"))
    .collect::<Result<_, _>>()?;
    order.reverse();
    let reorder = async |ids: &[String]| {
        app.post(format!("/document-types/{contract}/field-order"))
            .acting_as(&pair.both)
            .with_session(session.clone())
            .form(
                ids.iter()
                    .map(|id| ("fields[]", id.clone()))
                    .collect::<Vec<_>>(),
            )
            .await
    };
    reorder(&order[1..])
        .await
        .assert_invalid_messages(&[("fields", ORDER_STALE)]);
    let mut stale = order.clone();
    stale[0] = str::ulid().to_string();
    reorder(&stale)
        .await
        .assert_invalid_messages(&[("fields", ORDER_STALE)]);
    stale[0] = "not-a-field".to_owned();
    reorder(&stale)
        .await
        .assert_invalid_messages(&[("fields", ORDER_STALE)]);
    reorder(&order).await.assert_redirect();
    // The same order again changes and logs nothing.
    reorder(&order).await.assert_redirect();
    let labels: Vec<String> = fields_of(contract)
        .await?
        .into_iter()
        .map(|f| f.0)
        .collect();
    assert_eq!(labels.first().map(String::as_str), Some("Notice days"));
    assert_eq!(labels.last().map(String::as_str), Some("Parties"));
    let reordered = logged(a, "document_type.fields_reordered").await?;
    assert_eq!(reordered.len(), 1);
    assert_eq!(reordered[0].2["new"][0], json!("Notice days"));

    app.post(format!(
        "/document-types/{contract}/fields/{renewal}/retired"
    ))
    .acting_as(&pair.both)
    .with_session(session.clone())
    .form([("retired", "yes")])
    .await
    .assert_redirect();
    assert!(
        fields_of(contract)
            .await?
            .contains(&("Renews".to_owned(), true))
    );
    assert_eq!(logged(a, "document_type.field_retired").await?.len(), 1);
    // Retiring it again logs nothing more.
    app.post(format!(
        "/document-types/{contract}/fields/{renewal}/retired"
    ))
    .acting_as(&pair.both)
    .with_session(session.clone())
    .form([("retired", "yes")])
    .await
    .assert_redirect();
    assert_eq!(logged(a, "document_type.field_retired").await?.len(), 1);
    app.post(format!(
        "/document-types/{contract}/fields/{renewal}/retired"
    ))
    .acting_as(&pair.both)
    .with_session(session.clone())
    .form([("retired", "no")])
    .await
    .assert_redirect();
    assert!(
        fields_of(contract)
            .await?
            .contains(&("Renews".to_owned(), false))
    );
    assert_eq!(
        logged(a, "document_type.field_restored").await?,
        vec![(
            contract,
            pair.both.id,
            json!({ "field_id": renewal, "label": "Renews" })
        )]
    );

    // A field of another type of the same company is not found here.
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    let tin = fixtures::preset_field(a, invoice, "supplier_tin").await?;
    app.post(format!("/document-types/{contract}/fields/{tin}"))
        .acting_as(&pair.both)
        .with_session(session.clone())
        .form([("label", "Taken")])
        .await
        .assert_not_found();
    app.delete(format!("/document-types/{contract}/fields/{tin}"))
        .acting_as(&pair.both)
        .with_session(session)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_type_has_at_most_40_fields(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    // The preset's five fields and 35 more make 40.
    let contract = fixtures::preset_type(a, "contract").await?;
    db::query!(
        "INSERT INTO document_type_fields (company_id, id, type_id, label, kind, position)
         SELECT {a}, upper(substr(md5(n::text), 1, 26)), {contract}, 'Field ' || n, 'text', 10 + n
         FROM generate_series(1, 35) n"
    )
    .insert()
    .await?;
    app.post(format!("/document-types/{contract}/fields"))
        .acting_as(&pair.both)
        .with_session(working_in(a))
        .form([("label", "One too many"), ("kind", "text")])
        .await
        .assert_invalid_messages(&[("label", FIELD_LIMIT)]);
    Ok(())
}

#[laravel::test]
async fn used_types_and_fields_are_retired_not_deleted(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let session = working_in(a);
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    let tin = fixtures::preset_field(a, invoice, "supplier_tin").await?;
    let delete = async |uri: String| {
        app.delete(uri)
            .acting_as(&pair.both)
            .with_session(session.clone())
            .await
    };

    delete(format!("/document-types/{invoice}"))
        .await
        .assert_invalid_messages(&[("document_type", PRESET_KEPT)]);
    delete(format!("/document-types/{invoice}/fields/{tin}"))
        .await
        .assert_invalid_messages(&[("field", PRESET_FIELD_KEPT)]);

    // The look-alike's own type: used by a filed Document, with a value for
    // its field.
    let (custom, driver) = (pair.a.document_types[0], pair.a.document_types[1]);
    let document = pair.a.documents[0];
    db::query!(
        "UPDATE documents SET document_type_id = {custom},
                type_details = jsonb_build_object({driver}::text, 'Ana')
         WHERE id = {document}"
    )
    .update()
    .await?;
    delete(format!("/document-types/{custom}/fields/{driver}"))
        .await
        .assert_invalid_messages(&[("field", FIELD_IN_USE)]);
    delete(format!("/document-types/{custom}"))
        .await
        .assert_invalid_messages(&[("document_type", TYPE_IN_USE)]);
    assert!(logged(a, "document_type.deleted").await?.is_empty());
    assert!(logged(a, "document_type.field_deleted").await?.is_empty());

    // Once nothing uses them, they go, with an entry each. Someone is still
    // asked for one (W10.3); a checklist only loses it.
    db::query!(
        "UPDATE documents SET document_type_id = NULL, type_details = '{{}}' WHERE id = {document}"
    )
    .update()
    .await?;
    delete(format!("/document-types/{custom}/fields/{driver}"))
        .await
        .assert_redirect();
    assert_eq!(
        logged(a, "document_type.field_deleted").await?,
        vec![(
            custom,
            pair.both.id,
            json!({ "field_id": driver, "label": "Driver" })
        )]
    );
    delete(format!("/document-types/{custom}"))
        .await
        .assert_invalid_messages(&[("document_type", TYPE_IN_USE)]);
    db::query!("DELETE FROM document_requests WHERE document_type_id = {custom}")
        .delete()
        .await?;
    delete(format!("/document-types/{custom}"))
        .await
        .assert_redirect_to("/document-types");
    assert!(type_named(a, "Waybill").await?.is_none());
    assert_eq!(
        logged(a, "document_type.deleted").await?,
        vec![(custom, pair.both.id, json!({ "name": "Waybill" }))]
    );
    // The look-alike company keeps its own.
    assert!(type_named(pair.b.company, "Waybill").await?.is_some());
    Ok(())
}

/// The entries are for company admins only (D-153): a member without Admin
/// reads none of them.
#[laravel::test]
async fn only_admins_read_the_entries(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    app.post(format!("/document-types/{invoice}/retired"))
        .acting_as(&pair.both)
        .with_session(working_in(a))
        .form([("retired", "yes")])
        .await
        .assert_redirect();
    let read = async |user: i64| -> laravel::Result<usize> {
        let abilities =
            app::tenancy::within(a, async |tx| app::abilities::in_company(tx, user).await).await?;
        Ok(app::activity::entries(a, user, abilities, 100)
            .await?
            .iter()
            .filter(|e| e.action == "document_type.retired")
            .count())
    };
    assert_eq!(read(pair.both.id).await?, 1);
    let jose: Option<i64> =
        db::query!("SELECT id FROM users WHERE email = {pair.a.colleague_email}")
            .scalar()
            .await?;
    assert_eq!(read(jose.expect("the colleague")).await?, 0);
    Ok(())
}

/// What a form sends is tidied before it is checked, whatever the framework
/// trimmed already: each alias and option trimmed, blank ones left out.
#[laravel::test]
async fn names_and_lists_are_tidied(_app: Application) -> laravel::Result<()> {
    let list = |items: &[&str]| {
        items
            .iter()
            .map(|item| (*item).to_owned())
            .collect::<Vec<_>>()
    };
    let settings = app::document_types::settings(&app::document_types::Settings {
        name: " Waybill ".to_owned(),
        aliases: list(&[" DN ", "", "  "]),
        default_file_as: "draft".to_owned(),
        default_sensitivity: Some(app::sensitivity::Sensitivity::Internal),
        issue_statuses: list(&[" For Approval", " ", "As-Built "]),
        usually_on_paper: true,
        usually_expires: false,
        remind_days: vec![30, 7],
    })
    .map_err(laravel::Error::from)?;
    assert_eq!(settings.name, "Waybill");
    assert_eq!(settings.aliases, vec!["DN".to_owned()]);
    assert_eq!(settings.issue_statuses, list(&["For Approval", "As-Built"]));
    // The rest is as it was typed.
    assert_eq!(settings.default_file_as, "draft");
    assert_eq!(
        settings.default_sensitivity,
        Some(app::sensitivity::Sensitivity::Internal)
    );
    assert!(settings.usually_on_paper && !settings.usually_expires);
    assert_eq!(settings.remind_days, [30, 7]);
    let field = app::document_types::field_settings(
        " Route ",
        app::document_types::Kind::Choice,
        &list(&[" North ", "", "South"]),
    )
    .map_err(laravel::Error::from)?;
    assert_eq!(field.label, "Route");
    assert_eq!(field.options, list(&["North", "South"]));
    Ok(())
}

/// W2.6 (D-157): a type's default sensitivity label, issue statuses and two
/// hints are set with its other settings, checked with a message, and logged
/// with them.
#[laravel::test]
async fn a_type_sets_its_label_issue_statuses_and_hints(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let waybill = pair.a.document_types[0];
    let save = async |uri: String, fields: Vec<(&'static str, String)>| {
        let mut form = vec![
            ("name", "Drawing".to_owned()),
            ("default_file_as", "official".to_owned()),
        ];
        form.extend(fields);
        app.post(uri)
            .acting_as(&pair.both)
            .with_session(working_in(a))
            .from("/document-types")
            .form(form)
            .await
    };
    let stored = async |id: Ulid| -> laravel::Result<Option<Value>> {
        db::query!(
            "SELECT jsonb_build_array(default_sensitivity, issue_statuses, usually_on_paper, usually_expires)
             FROM document_types WHERE id = {id}"
        )
        .scalar()
        .await
    };
    let to_type = |id: Ulid| format!("/document-types/{id}");
    // A type of the company's own starts with none of them.
    assert_eq!(
        stored(waybill).await?,
        Some(json!([null, [], false, false]))
    );

    save(
        to_type(waybill),
        vec![
            ("default_sensitivity", "internal".to_owned()),
            ("issue_statuses[]", " For Approval ".to_owned()),
            ("issue_statuses[]", "As-Built".to_owned()),
            ("usually_on_paper", "true".to_owned()),
            ("usually_expires", "true".to_owned()),
        ],
    )
    .await
    .assert_redirect_to(format!("/document-types?type={waybill}"));
    let set = json!(["internal", ["For Approval", "As-Built"], true, true]);
    assert_eq!(stored(waybill).await?, Some(set.clone()));
    let entries = logged(a, "document_type.changed").await?;
    assert_eq!(entries.len(), 1);
    let (old, new) = (&entries[0].2["old"], &entries[0].2["new"]);
    assert_eq!(old["default_sensitivity"], Value::Null);
    assert_eq!(new["default_sensitivity"], json!("internal"));
    assert_eq!(new["issue_statuses"], json!(["For Approval", "As-Built"]));
    assert_eq!(new["usually_on_paper"], json!(true));
    assert_eq!(new["usually_expires"], json!(true));

    // A new type takes them as well.
    save(
        "/document-types".to_owned(),
        vec![
            ("name", "Plan set".to_owned()),
            ("default_sensitivity", "sensitive_personal".to_owned()),
            ("issue_statuses[]", "For Information".to_owned()),
            ("usually_expires", "true".to_owned()),
        ],
    )
    .await
    .assert_redirect();
    let plan = type_named(a, "Plan set").await?;
    assert_eq!(
        stored(plan.expect("the new type")).await?,
        Some(json!([
            "sensitive_personal",
            ["For Information"],
            false,
            true
        ]))
    );

    // What does not fit is told, and nothing is saved.
    let status = |text: String| ("issue_statuses[]", text);
    let many = (0..21).map(|i| status(format!("Status {i}"))).collect();
    for (fields, key, message) in [
        (many, "issue_statuses", "Give at most 20 issue statuses."),
        (
            vec![status("s".repeat(101))],
            "issue_statuses",
            "Keep each issue status to 100 characters.",
        ),
        (
            vec![status("As-Built".into()), status("as-built".into())],
            "issue_statuses",
            "“as-built” is listed twice.",
        ),
    ] {
        save(to_type(waybill), fields)
            .await
            .assert_invalid_messages(&[(key, message)]);
    }
    save(
        to_type(waybill),
        vec![("default_sensitivity", "secret".to_owned())],
    )
    .await
    .assert_invalid(&["default_sensitivity"]);
    assert_eq!(stored(waybill).await?, Some(set));
    Ok(())
}

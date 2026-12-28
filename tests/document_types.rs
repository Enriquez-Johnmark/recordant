//! W2.3 (D-153, D-024, D-071): Document types in the database. Each company
//! has its own copy of the 22 presets, so renaming one changes nothing in
//! another company; names and aliases never repeat within a company; a
//! preset, a type in use or a field in use is never deleted; and a
//! Document's type details hold only its type's fields, each value fitting
//! its kind. Refusals are checked as the app's role (inside the company
//! guard), by reason, with look-alike companies.

use app::document_types::{self, DocumentType, Field, Kind};
use app::tenancy;
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    match result {
        Ok(value) => panic!("expected a refusal containing {reason:?}, got {value:?}"),
        Err(error) => assert!(
            format!("{error:#}").contains(reason),
            "expected a refusal containing {reason:?}, got: {error:#}"
        ),
    }
}

/// The name of `company`'s copy of the preset `key`.
async fn preset_name(company: Ulid, key: &str) -> laravel::Result<Option<String>> {
    db::query!(
        "SELECT name FROM document_types WHERE company_id = {company} AND preset_key = {key}"
    )
    .scalar()
    .await
}

/// Add a custom type named `name` to `company`, as the app.
async fn add_type(company: Ulid, name: &str, aliases: Value) -> laravel::Result<Ulid> {
    let id = str::ulid();
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "INSERT INTO document_types (company_id, id, name, aliases)
             VALUES ({company}, {id}, {name}, ARRAY(SELECT jsonb_array_elements_text({aliases}::jsonb)))"
        )
        .insert()
        .await
    })
    .await?;
    Ok(id)
}

/// Add a field to `type_id`, as the app.
async fn add_field(
    company: Ulid,
    type_id: Ulid,
    label: &str,
    kind: &str,
    options: Value,
) -> laravel::Result<Ulid> {
    let id = str::ulid();
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "INSERT INTO document_type_fields (company_id, id, type_id, label, kind, options)
             VALUES ({company}, {id}, {type_id}, {label}, {kind},
                     ARRAY(SELECT jsonb_array_elements_text({options}::jsonb)))"
        )
        .insert()
        .await
    })
    .await?;
    Ok(id)
}

/// File `document` as `type_id` with `details`, as the app.
async fn file_as(
    company: Ulid,
    document: Ulid,
    type_id: Ulid,
    details: Value,
) -> laravel::Result<u64> {
    let folder = fixtures::general(company).await?;
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE documents
             SET status = 'filed', folder_id = {folder}, document_type_id = {type_id},
                 type_details = {details}::jsonb
             WHERE id = {document}"
        )
        .update()
        .await
    })
    .await
}

#[laravel::test]
async fn every_company_has_its_own_presets(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);

    for company in [a, b] {
        let count: Option<i64> = db::query!(
            "SELECT count(*) FROM document_types WHERE company_id = {company} AND preset_key IS NOT NULL"
        )
        .scalar()
        .await?;
        assert_eq!(count, Some(22));
    }

    // Company A renames its Payment Receipt; company B's keeps its name,
    // and A's keeps its preset key.
    tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "UPDATE document_types SET name = 'Resibo' WHERE preset_key = 'payment_receipt'"
        )
        .update()
        .await
    })
    .await?;
    assert_eq!(
        preset_name(a, "payment_receipt").await?.as_deref(),
        Some("Resibo")
    );
    assert_eq!(
        preset_name(b, "payment_receipt").await?.as_deref(),
        Some("Payment Receipt (OR / CR / AR)")
    );

    // The app reads only its own company's types: the 22 presets and
    // the look-alike pair's Waybill, never company B's.
    let seen: Option<i64> = tenancy::within(a, async |tx| {
        db::query!(tx, "SELECT count(*) FROM document_types")
            .scalar()
            .await
    })
    .await?;
    assert_eq!(seen, Some(23));

    // It never sets a preset key, nor changes one.
    refused(
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE document_types SET preset_key = 'contract' WHERE preset_key = 'bir_2307'"
            )
            .update()
            .await
        })
        .await,
        "permission denied for table document_types",
    );
    Ok(())
}

#[laravel::test]
async fn names_and_aliases_never_repeat_within_a_company(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);

    // "OR" already finds Payment Receipt; "2307" is BIR 2307's alias.
    refused(
        add_type(a, "Collection slip", serde_json::json!(["or"])).await,
        "another Document type is already called OR",
    );
    refused(
        add_type(a, "2307", serde_json::json!([])).await,
        "another Document type is already called 2307",
    );
    refused(
        add_type(a, "bir 2307", serde_json::json!([])).await,
        "another Document type is already called BIR 2307",
    );
    refused(
        add_type(a, "Payslip", serde_json::json!(["payslip"])).await,
        "an alias repeats the Document type's name",
    );
    refused(
        add_type(a, "Payslip", serde_json::json!(["Pay", "pay"])).await,
        "document_types_aliases_check",
    );
    refused(
        add_type(a, " Payslip", serde_json::json!([])).await,
        "document_types_name_check",
    );

    // Another company's names are no hindrance.
    let custom = add_type(b, "Collection slip", serde_json::json!(["Slip"])).await?;
    // Renaming into a clash is refused too, but its own alias may stay.
    refused(
        tenancy::within(b, async |tx| {
            db::query!(
                tx,
                "UPDATE document_types SET aliases = '{{OR}}' WHERE id = {custom}"
            )
            .update()
            .await
        })
        .await,
        "another Document type is already called OR",
    );
    tenancy::within(b, async |tx| {
        db::query!(
            tx,
            "UPDATE document_types SET name = 'Collection slips' WHERE id = {custom}"
        )
        .update()
        .await
    })
    .await?;
    Ok(())
}

#[laravel::test]
async fn a_company_has_at_most_200_types_and_a_type_40_fields(
    _app: Application,
) -> laravel::Result<()> {
    let company = fixtures::company("Acme", "acme").await?;
    for i in 0..178 {
        add_type(company, &format!("Type {i}"), serde_json::json!([])).await?;
    }
    refused(
        add_type(company, "One too many", serde_json::json!([])).await,
        "a company has at most 200 Document types",
    );

    let custom: Option<Ulid> = db::query!(
        "SELECT id FROM document_types WHERE company_id = {company} AND name = 'Type 0'"
    )
    .scalar()
    .await?;
    let custom = custom.expect("Type 0");
    for i in 0..40 {
        add_field(
            company,
            custom,
            &format!("Field {i}"),
            "text",
            serde_json::json!([]),
        )
        .await?;
    }
    refused(
        add_field(
            company,
            custom,
            "One too many",
            "text",
            serde_json::json!([]),
        )
        .await,
        "a Document type has at most 40 fields",
    );
    Ok(())
}

#[laravel::test]
async fn fields_keep_their_kind_and_choices_have_options(_app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Acme", "acme").await?;
    let custom = add_type(company, "Delivery note", serde_json::json!([])).await?;

    refused(
        add_field(company, custom, "Truck", "choice", serde_json::json!([])).await,
        "document_type_fields_options_only_for_choices",
    );
    refused(
        add_field(company, custom, "Driver", "text", serde_json::json!(["A"])).await,
        "document_type_fields_options_only_for_choices",
    );
    refused(
        add_field(company, custom, "Driver", "colour", serde_json::json!([])).await,
        "document_type_fields_kind_check",
    );
    let driver = add_field(company, custom, "Driver", "text", serde_json::json!([])).await?;
    refused(
        add_field(company, custom, "driver", "date", serde_json::json!([])).await,
        "document_type_fields_one_label",
    );
    refused(
        tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "UPDATE document_type_fields SET label = 'Driver', kind = 'date' WHERE id = {driver}"
            )
            .update()
            .await
        })
        .await,
        "permission denied for table document_type_fields",
    );
    // Past the grants, as the tables' owner, the triggers still hold.
    let waybill = add_type(company, "Waybill", serde_json::json!([])).await?;
    for change in [
        db::query!("UPDATE document_type_fields SET kind = 'date' WHERE id = {driver}"),
        db::query!("UPDATE document_type_fields SET type_id = {waybill} WHERE id = {driver}"),
        db::query!("UPDATE document_type_fields SET id = {waybill} WHERE id = {driver}"),
    ] {
        refused(change.update().await, "a field keeps its type and kind");
    }
    for change in [
        db::query!("UPDATE document_types SET preset_key = 'contract' WHERE id = {custom}"),
        db::query!("UPDATE document_types SET id = {waybill}, name = 'Other' WHERE id = {custom}"),
    ] {
        refused(
            change.update().await,
            "a Document type keeps its id and preset",
        );
    }
    Ok(())
}

#[laravel::test]
async fn type_details_hold_only_the_types_fields_each_fitting_its_kind(
    _app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    let user = pair.both.id;
    let document = fixtures::document(a, "Meralco March", user).await?;
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    let tin = fixtures::preset_field(a, invoice, "supplier_tin").await?;
    let vat = fixtures::preset_field(a, invoice, "vat").await?;
    let class = fixtures::preset_field(a, invoice, "vat_class").await?;
    let e_invoice = fixtures::preset_field(a, invoice, "e_invoice").await?;
    let contract = fixtures::preset_type(a, "contract").await?;
    let start = fixtures::preset_field(a, contract, "start_date").await?;
    let other_tin = fixtures::preset_field(
        b,
        fixtures::preset_type(b, "purchase_invoice").await?,
        "supplier_tin",
    )
    .await?;

    for (details, reason) in [
        // A field of another type, of another company's type, or no field.
        (
            serde_json::json!({ start.to_string(): "2026-03-01" }),
            "no field",
        ),
        (
            serde_json::json!({ other_tin.to_string(): "123" }),
            "no field",
        ),
        (
            serde_json::json!({ "anything": "123" }),
            "no field anything",
        ),
        // Values that do not fit their kind.
        (
            serde_json::json!({ tin.to_string(): "" }),
            "does not fit a field of kind text",
        ),
        (
            serde_json::json!({ tin.to_string(): 123 }),
            "does not fit a field of kind text",
        ),
        (
            serde_json::json!({ vat.to_string(): "12.00" }),
            "does not fit a field of kind amount",
        ),
        (
            serde_json::json!({ vat.to_string(): { "amount": "12.005", "currency": "PHP" } }),
            "does not fit a field of kind amount",
        ),
        (
            serde_json::json!({ vat.to_string(): { "amount": 12.5, "currency": "PHP" } }),
            "does not fit a field of kind amount",
        ),
        (
            serde_json::json!({ vat.to_string(): { "amount": "12.50", "currency": "php" } }),
            "does not fit a field of kind amount",
        ),
        (
            serde_json::json!({ vat.to_string(): { "amount": "12.50" } }),
            "does not fit a field of kind amount",
        ),
        (
            serde_json::json!({ vat.to_string(): { "amount": "12.50", "currency": "PHP", "rate": "12" } }),
            "does not fit a field of kind amount",
        ),
        (
            serde_json::json!({ class.to_string(): "Taxable" }),
            "does not fit a field of kind choice",
        ),
        (
            serde_json::json!({ e_invoice.to_string(): "yes" }),
            "does not fit a field of kind yes_no",
        ),
    ] {
        refused(file_as(a, document, invoice, details).await, reason);
    }
    refused(
        file_as(a, document, invoice, serde_json::json!([])).await,
        "a Document's type details are a JSON object",
    );
    // Another company's type cannot be named at all.
    refused(
        file_as(
            a,
            document,
            fixtures::preset_type(b, "contract").await?,
            serde_json::json!({}),
        )
        .await,
        "documents_type_fkey",
    );
    // A Document without a type holds no type details.
    refused(
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE documents SET type_details = jsonb_build_object('note', 'x') WHERE id = {document}"
            )
            .update()
            .await
        })
        .await,
        "a Document without a type has no type details",
    );
    // Filed without a type is refused.
    let folder = fixtures::general(a).await?;
    refused(
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE documents SET status = 'filed', folder_id = {folder} WHERE id = {document}"
            )
            .update()
            .await
        })
        .await,
        "documents_filed_with_a_type",
    );

    let fitting = serde_json::json!({
        tin.to_string(): "123-456-789-000",
        vat.to_string(): { "amount": "-1234.50", "currency": "PHP" },
        class.to_string(): "VATable",
        e_invoice.to_string(): false,
    });
    assert_eq!(file_as(a, document, invoice, fitting.clone()).await?, 1);
    let kept: Option<Value> =
        db::query!("SELECT type_details FROM documents WHERE id = {document}")
            .scalar()
            .await?;
    assert_eq!(kept, Some(fitting));
    Ok(())
}

#[laravel::test]
async fn dates_and_numbers_must_be_real(_app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Acme", "acme").await?;
    let user = fixtures::user("Ana", "ana@acme.test").await?;
    fixtures::member(company, user.id, "Admin").await?;
    let document = fixtures::document(company, "GIS 2026", user.id).await?;
    let gis = fixtures::preset_type(company, "sec_gis").await?;
    let year = fixtures::preset_field(company, gis, "year").await?;
    let filed = fixtures::preset_field(company, gis, "date_filed").await?;

    for (details, reason) in [
        (
            serde_json::json!({ filed.to_string(): "2026-02-30" }),
            "does not fit a field of kind date",
        ),
        (
            serde_json::json!({ filed.to_string(): "15/03/2026" }),
            "does not fit a field of kind date",
        ),
        (
            serde_json::json!({ year.to_string(): "2026.1234567" }),
            "does not fit a field of kind number",
        ),
        (
            serde_json::json!({ year.to_string(): "1e3" }),
            "does not fit a field of kind number",
        ),
    ] {
        refused(file_as(company, document, gis, details).await, reason);
    }
    assert_eq!(
        file_as(
            company,
            document,
            gis,
            serde_json::json!({ year.to_string(): "2026", filed.to_string(): "2026-02-28" })
        )
        .await?,
        1
    );
    Ok(())
}

#[laravel::test]
async fn retired_and_in_use_types_and_fields_stay(_app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Acme", "acme").await?;
    let user = fixtures::user("Ana", "ana@acme.test").await?;
    fixtures::member(company, user.id, "Admin").await?;
    let custom = add_type(company, "Delivery note", serde_json::json!([])).await?;
    let truck = add_field(
        company,
        custom,
        "Truck",
        "choice",
        serde_json::json!(["Isuzu", "Fuso"]),
    )
    .await?;
    let driver = add_field(company, custom, "Driver", "text", serde_json::json!([])).await?;
    let unused = add_field(company, custom, "Seal", "text", serde_json::json!([])).await?;
    let document = fixtures::document(company, "DR 0001", user.id).await?;
    file_as(
        company,
        document,
        custom,
        serde_json::json!({ truck.to_string(): "Isuzu" }),
    )
    .await?;

    let delete_type = async |id: Ulid| {
        tenancy::within(company, async |tx| {
            db::query!(tx, "DELETE FROM document_types WHERE id = {id}")
                .delete()
                .await
        })
        .await
    };
    let delete_field = async |id: Ulid| {
        tenancy::within(company, async |tx| {
            db::query!(tx, "DELETE FROM document_type_fields WHERE id = {id}")
                .delete()
                .await
        })
        .await
    };
    refused(
        delete_type(fixtures::preset_type(company, "bir_2307").await?).await,
        "a preset is never deleted; retire it instead",
    );
    refused(
        delete_type(custom).await,
        "a Document type in use is never deleted; retire it instead",
    );
    let gis = fixtures::preset_type(company, "sec_gis").await?;
    refused(
        delete_field(fixtures::preset_field(company, gis, "year").await?).await,
        "a preset's field is never deleted; retire it instead",
    );
    refused(
        delete_field(truck).await,
        "a field in use is never deleted; retire it instead",
    );
    // A field never used goes, and so does a type never used.
    assert_eq!(delete_field(unused).await?, 1);
    let spare = add_type(company, "Spare", serde_json::json!([])).await?;
    assert_eq!(delete_type(spare).await?, 1);

    // Retired, the field takes no new value but keeps the one it has, even
    // with its option no longer offered.
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE document_type_fields SET retired_at = now(), options = '{{Fuso}}' WHERE id = {truck}"
        )
        .update()
        .await
    })
    .await?;
    let with_driver = serde_json::json!({ truck.to_string(): "Isuzu", driver.to_string(): "Jun" });
    assert_eq!(file_as(company, document, custom, with_driver).await?, 1);
    refused(
        file_as(
            company,
            document,
            custom,
            serde_json::json!({ truck.to_string(): "Fuso", driver.to_string(): "Jun" }),
        )
        .await,
        "the field Truck is retired",
    );

    // A retired type is not chosen for a Document anew.
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE document_types SET retired_at = now() WHERE id = {custom}"
        )
        .update()
        .await
    })
    .await?;
    let other = fixtures::document(company, "DR 0002", user.id).await?;
    refused(
        file_as(company, other, custom, serde_json::json!({})).await,
        "the Document type is retired",
    );
    Ok(())
}

#[test]
fn yes_and_no_are_kept_as_true_and_false() {
    let field = Field {
        id: str::ulid(),
        label: "E-invoice".to_owned(),
        kind: Kind::YesNo,
        options: vec![],
        retired: false,
        preset_key: None,
    };
    let key = field.id.to_string();
    let invoice = DocumentType {
        id: str::ulid(),
        name: "Invoice".to_owned(),
        aliases: vec![],
        default_file_as: "official".to_owned(),
        default_sensitivity: None,
        issue_statuses: vec![],
        usually_on_paper: false,
        usually_expires: false,
        remind_days: vec![],
        preset_key: None,
        retired: false,
        needs_approval: false,
        fields: vec![field],
    };
    for (answer, kept) in [("yes", true), ("no", false)] {
        let details = BTreeMap::from([(key.clone(), Some(answer.to_owned()))]);
        assert_eq!(
            document_types::values(&invoice, &details, &BTreeMap::new()).ok(),
            Some(json!({ key.clone(): kept })),
            "{answer}"
        );
    }
}

//! What was found on the pages of a file (W14.5), without a file.

use laravel::db;
use laravel::str::Ulid;
use serde_json::{Value, json};

/// Three lines of an invoice, of which the last does not multiply.
pub fn lines() -> Value {
    json!({
        "page": 1,
        "columns": ["Qty", "Particulars", "Unit Price", "Amount"],
        "amounts": 3,
        "rows": [
            ["2", "Rice, 25 kg", "1,350.00", "2,700.00"],
            ["6", "=Cooking oil", "95.50", "573.00"],
            ["1", "Delivery", "100.00", "150.00"],
        ],
        "off": [2],
        "total": ["Total", "3,423.00"],
        "adds_up": true,
        "more": false,
    })
}

/// Say that `reference` and `lines` were found on page 1 of `version`.
/// Returns which lines these are, as an answer names them.
pub async fn found(
    company: Ulid,
    version: Ulid,
    reference: Option<&str>,
    lines: Option<&Value>,
) -> laravel::Result<i64> {
    let page = reference.map(|_| 1);
    let square = reference.map(|_| true);
    let state = lines.map(|_| "proposed");
    let lines = lines.map(Value::to_string);
    let at: Option<i64> = db::query!(
        "INSERT INTO version_findings (company_id, version_id, text_of, reference, reference_page, reference_square, lines, lines_state)
         VALUES ({company}, {version}, '2026-12-01', {reference}, {page}, {square}, {lines}::text::jsonb, {state})
         RETURNING (extract(epoch FROM text_of) * 1000000)::bigint"
    )
    .scalar()
    .await?;
    Ok(at.expect("a row"))
}

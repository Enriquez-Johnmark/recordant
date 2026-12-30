//! The details AI proposes for an item in the Inbox (W14.2, D-262): the
//! document date, the amount, the reference number, and the supplier with
//! its TIN.
//!
//! - Someone who can file the item asks for it ([`ask`]), and the worker asks
//!   AI with the text of its pages ([`work`]).
//! - What AI says is data that whoever wrote the page may have made up. It
//!   gives the page and the words it reads each value from, and one is kept
//!   only when those words stand on that page and say that value.
//! - Nothing is saved: a person takes each one into the filing form, and the
//!   form is what files the Document. When the item leaves the Inbox, the
//!   database takes what was proposed away.
//! - The web app reads what was proposed, and no more of the text (D-211).

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::abilities::Abilities;
use crate::access;
use crate::ai::{self, Ai, Answer, Feature, Page, Question, Why, on_page};
use crate::contacts::{self, Choice};
use crate::details::Amount;
use crate::document_types::CURRENCIES;
use crate::jobs::ReadDetails;
use crate::tenancy;

/// What someone is told when nothing of an item can be sent.
pub const CANNOT_ASK: &str = "AI cannot read this file now.";

/// How much of the text is sent: the details stand on the first pages.
const MOST_TEXT: usize = 40_000;
/// Room for the answer, and for what the model thinks before it.
const MOST_TOKENS: u32 = 4_000;

const INSTRUCTIONS: &str = "\
Find these in the document, each at most once, and leave out what it does not say:
- document_date: the date the document itself has, such as the invoice date or the date a contract was signed. \
Not a due date, a delivery date or the date something was printed. `value` is that date as YYYY-MM-DD. \
Dates with numbers alone are usually month/day/year here, unless the document shows otherwise.
- amount: the total to pay or that was paid, or the amount the document is about. `value` is that number with a \
point for the decimals and no commas. `currency` is its code.
- reference: the document's own number, such as the invoice, receipt, permit or contract number, without words like \"No.\".
- supplier: the company or person who issued the document or sells under it. Its name only.
- tin: the TIN of that supplier, and of nobody else.
For each, `page` is the number of the page where it stands, and `words` are the exact words of that page that say it, \
copied letter by letter, with any reading mistakes, and as few as say it. For a reference, a supplier and a tin, \
`words` are that alone. `value` and `currency` are empty where they are not explained here.";

/// The shape of the answer.
fn schema() -> Value {
    let mut currencies = vec![""];
    currencies.extend(CURRENCIES);
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["found"],
        "properties": { "found": { "type": "array", "items": {
            "type": "object",
            "additionalProperties": false,
            "required": ["what", "page", "words", "value", "currency"],
            "properties": {
                "what": { "type": "string", "enum": ["document_date", "amount", "reference", "supplier", "tin"] },
                "page": { "type": "integer" },
                "words": { "type": "string" },
                "value": { "type": "string" },
                "currency": { "type": "string", "enum": currencies },
            },
        } } },
    })
}

#[derive(Deserialize)]
struct Said {
    found: Vec<One>,
}

#[derive(Deserialize)]
struct One {
    what: String,
    page: i32,
    words: String,
    value: String,
    currency: String,
}

/// Something that stands on a page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Read<T> {
    pub value: T,
    pub page: i32,
}

/// What is proposed for an item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposed {
    pub document_date: Option<Read<Date>>,
    pub amount: Option<Read<Amount>>,
    pub reference: Option<Read<String>>,
    pub supplier: Option<Read<String>>,
    /// The digits of the supplier's TIN.
    pub tin: Option<Read<String>>,
}

/// Of what AI said, what the pages say too. The first of each kind counts.
fn checked(said: Said, pages: &[Page]) -> Proposed {
    let mut proposed = Proposed::default();
    for one in said.found {
        let page = one.page;
        let Some(words) = on_page::words(pages, page, &one.words) else {
            continue;
        };
        let body = pages.iter().find(|there| there.page == page);
        let body = body.map_or("", |page| page.body.as_str());
        match one.what.as_str() {
            "document_date" => keep(&mut proposed.document_date, page, || {
                on_page::day(&words, &one.value)
            }),
            "amount" => keep(&mut proposed.amount, page, || {
                on_page::amount(&words, body, &one.value, &one.currency)
            }),
            "reference" => keep(&mut proposed.reference, page, || Some(words)),
            "supplier" => keep(&mut proposed.supplier, page, || Some(words)),
            "tin" => keep(&mut proposed.tin, page, || on_page::tax_number(&words)),
            _ => {}
        }
    }
    proposed
}

fn keep<T>(place: &mut Option<Read<T>>, page: i32, value: impl FnOnce() -> Option<T>) {
    if place.is_none() {
        *place = value().map(|value| Read { value, page });
    }
}

/// Ask for the details of the item `document` in the Inbox of `user`, who is
/// a `reviewer` or not. While that is under way, or once it gave something,
/// asking again does nothing.
///
/// # Errors
///
/// 404 when it does not wait in their Inbox or AI is off, a validation error
/// on `reading` when nothing of it can be sent, or the database's or the
/// queue's error.
pub async fn ask(
    company: Ulid,
    (user, reviewer): (i64, bool),
    document: Ulid,
) -> laravel::Result<()> {
    let version = tenancy::within(company, async |tx| {
        if !ai::is_on(tx).await?
            || !access::waits_in_inbox(tx, document, user, reviewer).await?
        {
            laravel::abort!(404)
        }
        let version: Option<Ulid> = db::query!(
            tx,
            "SELECT id FROM versions WHERE document_id = {document} AND number = 1"
        )
        .scalar()
        .await?;
        let Some(version) = version else {
            laravel::abort!(404)
        };
        if ai::why_not(tx, version, user).await?.is_some() {
            invalid!(reading => CANNOT_ASK);
        }
        let asked: Option<Ulid> = db::query!(
            tx,
            "INSERT INTO ai_readings AS r (company_id, version_id, feature, asked_by)
             VALUES ({company}, {version}, 'details', {user})
             ON CONFLICT (company_id, version_id, feature) DO UPDATE
             SET state = 'waiting', why = NULL, found = NULL, whole = NULL, asked_by = excluded.asked_by, asked_at = now()
             WHERE r.state = 'failed' OR (r.state = 'waiting' AND r.asked_at < now() - interval '15 minutes')
             RETURNING version_id"
        )
        .scalar()
        .await?;
        Ok(asked)
    })
    .await?;
    if let Some(version_id) = version {
        ReadDetails {
            company_id: company,
            version_id,
        }
        .dispatch()
        .await?;
    }
    Ok(())
}

/// Ask AI for the details of `version`, on the worker, in the name of whoever
/// asked, unless the item was filed since.
///
/// # Errors
///
/// When AI gives no reply, so that the job tries again, or the database's
/// error.
pub async fn work(ai: &Ai, (company, version): (Ulid, Ulid)) -> laravel::Result<()> {
    let asked_by: Option<i64> = tenancy::within_for_worker(company, async |tx| {
        db::query!(
            tx,
            "SELECT asked_by FROM ai_readings
             WHERE version_id = {version} AND feature = 'details' AND state = 'waiting'"
        )
        .scalar()
        .await
    })
    .await?;
    let Some(asked_by) = asked_by else {
        return Ok(());
    };
    let schema = schema();
    let question = Question {
        feature: Feature::Details,
        version,
        asked_by,
        instructions: INSTRUCTIONS,
        schema: &schema,
        most_tokens: MOST_TOKENS,
        most_text: MOST_TEXT,
    };
    let why = match ai::ask(ai, company, &question).await? {
        Answer::None(why) => why,
        Answer::Said { said, pages, whole } => match serde_json::from_value::<Said>(said) {
            Ok(said) => {
                let found = serde_json::to_string(&checked(said, &pages))?;
                return tenancy::within_for_worker(company, async |tx| {
                    db::query!(
                        tx,
                        "UPDATE ai_readings SET state = 'ready', found = {found}::text::jsonb, whole = {whole}
                         WHERE version_id = {version} AND feature = 'details' AND state = 'waiting'"
                    )
                    .update()
                    .await?;
                    Ok(())
                })
                .await;
            }
            // What serde says of it could hold what it said.
            Err(_) => Why::Unusable,
        },
    };
    fail((company, version), why.name()).await
}

/// Say that no reply came, when the job tried for the last time.
///
/// # Errors
///
/// Returns the database's error.
pub async fn give_up(of: (Ulid, Ulid)) -> laravel::Result<()> {
    fail(of, "no_reply").await
}

async fn fail((company, version): (Ulid, Ulid), why: &str) -> laravel::Result<()> {
    tenancy::within_for_worker(company, async |tx| {
        db::query!(
            tx,
            "UPDATE ai_readings SET state = 'failed', why = {why}
             WHERE version_id = {version} AND feature = 'details' AND state = 'waiting'"
        )
        .update()
        .await?;
        Ok(())
    })
    .await
}

/// What the filing form shows of it.
#[derive(Debug, Serialize)]
pub struct Reading {
    /// `can_ask`, `waiting`, `ready` or `failed`.
    pub state: String,
    /// Why there is nothing, when it failed: a name, for the page to say.
    pub why: Option<String>,
    pub found: Option<Proposed>,
    /// Whether the whole text was sent.
    pub whole: bool,
    /// The one Contact that has the supplier's TIN or its name.
    pub contact: Option<Choice>,
}

#[derive(db::FromRow)]
struct ReadingRow {
    state: String,
    why: Option<String>,
    found: Option<String>,
    whole: Option<bool>,
}

/// What is proposed for `version`, an item in the Inbox of `user`; none when
/// AI is off or nothing of it can be sent. Ask only for one they can see.
///
/// # Errors
///
/// Returns the database's error, or that what is kept cannot be read.
pub(crate) async fn of_item(
    tx: &mut Transaction<'_>,
    version: Ulid,
    (user, abilities): (i64, Abilities),
) -> laravel::Result<Option<Reading>> {
    if !ai::is_on(tx).await? {
        return Ok(None);
    }
    let row = db::query!(
        tx,
        "SELECT state, why, found::text AS found, whole FROM ai_readings
         WHERE version_id = {version} AND feature = 'details'"
    )
    .select_one_as::<ReadingRow>()
    .await?;
    let Some(row) = row else {
        let can_ask = ai::why_not(tx, version, user).await?.is_none();
        return Ok(can_ask.then(|| Reading {
            state: "can_ask".to_owned(),
            why: None,
            found: None,
            whole: true,
            contact: None,
        }));
    };
    let found: Option<Proposed> = row.found.as_deref().map(serde_json::from_str).transpose()?;
    let contact = match &found {
        Some(found) if found.supplier.is_some() || found.tin.is_some() => {
            let name = found.supplier.as_ref().map(|name| name.value.as_str());
            let tin = found.tin.as_ref().map(|tin| tin.value.as_str());
            let changes = contacts::may_change(tx, user, abilities).await?;
            contacts::named_on_paper(tx, (name, tin), changes).await?
        }
        _ => None,
    };
    Ok(Some(Reading {
        state: row.state,
        why: row.why,
        found,
        whole: row.whole.unwrap_or(true),
        contact,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(found: &Value) -> Said {
        serde_json::from_value(json!({ "found": found })).expect("the shape of an answer")
    }

    /// What no page says is left out, whatever else was right.
    #[test]
    fn only_what_a_page_says_is_kept() {
        let pages = [
            Page {
                page: 1,
                body:
                    "Santos Supply, Inc.\nTIN 123-456-789-000\nInvoice No. SI-0045\nMarch 5, 2026"
                        .to_owned(),
            },
            Page {
                page: 2,
                body: "Total Php 12,345.50".to_owned(),
            },
        ];
        let one = |what: &str, page: i32, words: &str, value: &str, currency: &str| json!({ "what": what, "page": page, "words": words, "value": value, "currency": currency });
        let right = checked(
            said(&json!([
                one("document_date", 1, "March 5, 2026", "2026-03-05", ""),
                one("amount", 2, "Php 12,345.50", "12345.50", "PHP"),
                one("reference", 1, "SI-0045", "", ""),
                one("supplier", 1, "Santos Supply, Inc.", "", ""),
                one("tin", 1, "TIN 123-456-789-000", "", ""),
                one("reference", 1, "Invoice", "", ""),
            ])),
            &pages,
        );
        let on = |value: &str, page| {
            Some(Read {
                value: value.to_owned(),
                page,
            })
        };
        assert_eq!(right.reference, on("SI-0045", 1), "the first of two");
        assert_eq!(right.supplier, on("Santos Supply, Inc.", 1));
        assert_eq!(right.tin, on("12345678900000", 1));
        assert_eq!(
            serde_json::to_value((&right.document_date, &right.amount)).expect("JSON"),
            json!([
                { "value": "2026-03-05", "page": 1 },
                { "value": { "amount": "12345.50", "currency": "PHP" }, "page": 2 },
            ])
        );

        let wrong = checked(
            said(&json!([
                one("document_date", 1, "March 5, 2026", "2026-03-06", ""),
                one("amount", 1, "Php 12,345.50", "12345.50", "PHP"),
                one("amount", 2, "Php 12,345.50", "99999.00", "PHP"),
                one("reference", 1, "SI-0046", "", ""),
                one("supplier", 3, "Santos Supply, Inc.", "", ""),
                one("tin", 1, "SI-0045", "", ""),
                one("password", 1, "SI-0045", "", ""),
            ])),
            &pages,
        );
        assert_eq!(wrong, Proposed::default());
    }
}

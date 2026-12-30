//! The Facts AI proposes from an Official Version, and what a person decides
//! of each (W14.14 to W14.16, D-263).
//!
//! - **When a Version becomes Official,** by hand or as its file is filed,
//!   AI looks for the Facts its Document type usually says (W14.13), and for
//!   no others. Someone who can record Facts there can ask for it too. The
//!   Versions of an import are left out: nobody looks at thousands at once.
//! - **What it says is held against the page** (`src/ai/on_page.rs`), its
//!   days too. None is a Fact yet: a person records it with
//!   [`crate::facts::record`], after changing what is not right, or refuses
//!   it. What a person decided is never proposed again from that Document,
//!   which the database holds.
//! - **What it would change** is worked out when someone looks, from the
//!   Facts they can read, and kept nowhere: a value in the way that they
//!   cannot open is never told of (D-222). An amendment is held against the
//!   Facts of what it amends.
//! - Whoever has View is told nothing of all this.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use crate::access::{self, Gate, Level, ToCheck, Whose};
use crate::activity::{self, Event};
use crate::ai::{self, Ai, Answer, Feature, Page, Question, Why, on_page};
use crate::document_types::CURRENCIES;
use crate::facts::{self, Fact, Kind, Said, Value};
use crate::jobs::ReadFacts;
use crate::links::{self, To};
use crate::reading;
use crate::tenancy;
use crate::usual_facts::Usual;

/// What someone is told when nothing of the Version can be sent.
pub const CANNOT_ASK: &str = "AI cannot read this file now.";
pub const DECIDED: &str = "Someone answered this already.";

/// How much of the text is sent: a contract says it all over.
const MOST_TEXT: usize = 200_000;
/// Room for the answer, and for what the model thinks before it.
const MOST_TOKENS: u32 = 12_000;
/// The most that is kept of one answer.
const MOST: usize = 100;
/// The most Documents the Requests page shows.
const SHOWN: i64 = 50;

const INSTRUCTIONS: &str = "\
Find what the document says of each thing in the list below, and of nothing else. Leave out what it does not say. \
When it says more than one value of the same thing for different days, such as a rent that goes up each year, \
give each value with its own days.
- `what` is the name from the list.
- `page` is the number of the page where the value stands, and `words` are the exact words of that page that say it, \
copied letter by letter, with any reading mistakes, and as few as say it. For a text, `words` are the value alone.
- `value`: of a date, that date as YYYY-MM-DD; of an amount or a number, the number with a point for the decimals and \
no commas; of a text, empty. `currency` is the code of an amount's currency, and otherwise empty. \
Dates with numbers alone are usually month/day/year here, unless the document shows otherwise.
- `from` and `until` are the first and the last day the value is true, when the document says that day: the start and \
the end of a contract for what holds as long as it does, or the day from which an amendment changes it. `day` is \
written YYYY-MM-DD, with the `page` and the exact `words` that say that day. Never work a day out from a number of \
months or years, and never use the day of signing unless the document says it begins then. All three are empty, with \
page 0, when it does not say.
The list, with the kind of value of each:";

fn instructions(usual: &[Usual]) -> String {
    let mut all = INSTRUCTIONS.to_owned();
    for one in usual {
        let kind = match one.kind {
            Kind::Text => "a text",
            Kind::Date => "a date",
            Kind::Amount => "an amount",
            Kind::Number => "a number",
        };
        let unit = one.unit.as_deref();
        let unit = unit.map_or_else(String::new, |unit| format!(" in {}", json!(unit)));
        all = format!("{all}\n- {}: {kind}{unit}", json!(one.name));
    }
    all
}

/// The shape of the answer: `what` is one of the list.
fn schema(usual: &[Usual]) -> Json {
    let mut currencies = vec![""];
    currencies.extend(CURRENCIES);
    let names: Vec<&str> = usual.iter().map(|one| one.name.as_str()).collect();
    let day = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["day", "page", "words"],
        "properties": {
            "day": { "type": "string" },
            "page": { "type": "integer" },
            "words": { "type": "string" },
        },
    });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["found"],
        "properties": { "found": { "type": "array", "items": {
            "type": "object",
            "additionalProperties": false,
            "required": ["what", "page", "words", "value", "currency", "from", "until"],
            "properties": {
                "what": { "type": "string", "enum": names },
                "page": { "type": "integer" },
                "words": { "type": "string" },
                "value": { "type": "string" },
                "currency": { "type": "string", "enum": currencies },
                "from": day,
                "until": day,
            },
        } } },
    })
}

#[derive(Deserialize)]
struct Answered {
    found: Vec<One>,
}

#[derive(Deserialize)]
struct One {
    what: String,
    page: i32,
    words: String,
    value: String,
    currency: String,
    from: Day,
    until: Day,
}

#[derive(Deserialize)]
struct Day {
    day: String,
    page: i32,
    words: String,
}

impl Day {
    /// The day, when that page says it.
    fn read(&self, pages: &[Page]) -> Option<Date> {
        let words = on_page::words(pages, self.page, &self.words)?;
        on_page::day(&words, &self.day)
    }
}

/// Of what AI said, what is on the list and stands on the pages, each with
/// its page.
fn checked(answered: Answered, usual: &[Usual], pages: &[Page]) -> Vec<(Said, i32)> {
    let mut kept: Vec<(Said, i32)> = Vec::new();
    for one in answered.found {
        let Some(listed) = usual.iter().find(|usual| usual.name == one.what) else {
            continue;
        };
        let Some(value) = value(&one, listed, pages) else {
            continue;
        };
        let (mut from, mut until) = (one.from.read(pages), one.until.read(pages));
        if from.zip(until).is_some_and(|(from, until)| until < from) {
            (from, until) = (None, None);
        }
        let said = Said {
            name: listed.name.clone(),
            value,
            from,
            until,
        };
        if kept.len() < MOST && !kept.iter().any(|(other, _)| *other == said) {
            kept.push((said, one.page));
        }
    }
    kept
}

fn value(one: &One, listed: &Usual, pages: &[Page]) -> Option<Value> {
    let words = on_page::words(pages, one.page, &one.words)?;
    Some(match listed.kind {
        Kind::Text => Value::Text { value: words },
        Kind::Date => Value::Date {
            value: on_page::day(&words, &one.value)?,
        },
        Kind::Amount => {
            let body = &pages.iter().find(|there| there.page == one.page)?.body;
            let amount = on_page::amount(&words, body, &one.value, &one.currency)?;
            Value::Amount {
                value: amount.amount,
                currency: amount.currency,
            }
        }
        Kind::Number => Value::Number {
            value: on_page::number(&words, &one.value)?,
            unit: listed.unit.clone(),
        },
    })
}

/// Have AI look for the Facts of `document`, whose Version just became
/// Official, in the name of `user`, who made it so. Does nothing where AI is
/// off, for a type without a list, or for a file nothing is sent of.
///
/// # Errors
///
/// Returns the database's or the queue's error; what was filed or marked
/// stays so.
pub async fn read_official(company: Ulid, user: i64, document: Ulid) -> laravel::Result<()> {
    if !ai::is_here() {
        return Ok(());
    }
    let version = tenancy::within(company, async |tx| {
        Ok(wait(tx, company, user, document).await?.ok().flatten())
    })
    .await?;
    send(company, version).await
}

/// The same from the scan job, for a file that is filed when its checks are
/// done.
///
/// # Errors
///
/// As [`read_official`].
pub async fn read_filed(company: Ulid, user: i64, document: Ulid) -> laravel::Result<()> {
    if !ai::is_here() {
        return Ok(());
    }
    let version = tenancy::within_for_worker(company, async |tx| {
        Ok(wait(tx, company, user, document).await?.ok().flatten())
    })
    .await?;
    send(company, version).await
}

/// Have AI look, because `user` asks on the Document's page. While that is
/// under way, or once it looked for all there is on the list, it does nothing.
///
/// # Errors
///
/// 404 when they cannot open the Document or AI is off, 403 with less than
/// Contribute, a validation error on `reading` when nothing of it can be
/// sent, or the database's or the queue's error.
pub async fn ask(company: Ulid, user: i64, document: Ulid) -> laravel::Result<()> {
    let version = access::within(company, user, async |tx, gate| {
        gate.document(tx, document, Level::Contribute).await?;
        if !ai::is_on(tx).await? {
            laravel::abort!(404)
        }
        let Ok(version) = wait(tx, company, user, document).await? else {
            invalid!(reading => CANNOT_ASK);
        };
        Ok(version)
    })
    .await?;
    send(company, version).await
}

async fn send(company: Ulid, version: Option<Ulid>) -> laravel::Result<()> {
    if let Some(version_id) = version {
        ReadFacts {
            company_id: company,
            version_id,
        }
        .dispatch()
        .await?;
    }
    Ok(())
}

/// Nothing of it can be sent.
struct Cannot;

/// Write down that the Official Version of `document` waits to be read, and
/// give it when it did not already.
async fn wait(
    tx: &mut Transaction<'_>,
    company: Ulid,
    user: i64,
    document: Ulid,
) -> laravel::Result<Result<Option<Ulid>, Cannot>> {
    if !ai::is_on(tx).await? {
        return Ok(Err(Cannot));
    }
    let Some(document_type) = access::type_of(tx, document).await? else {
        return Ok(Err(Cannot));
    };
    let listed: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM document_type_facts WHERE type_id = {document_type})"
    )
    .scalar()
    .await?;
    let Some(version) = official(tx, document).await? else {
        return Ok(Err(Cannot));
    };
    if listed != Some(true) {
        return Ok(Err(Cannot));
    }
    match ai::why_not(tx, version, user).await? {
        None => {}
        // Its text is on its way, and `ReadVersion` sends this once it is there.
        Some(Why::NoText) if reading::is_coming(tx, version).await? => {}
        Some(_) => return Ok(Err(Cannot)),
    }
    // What it looked for before is looked for again only when the list grew
    // or the Document got another type since.
    let version: Option<Ulid> = db::query!(
        tx,
        "INSERT INTO ai_readings AS r (company_id, version_id, feature, asked_by)
         VALUES ({company}, {version}, 'facts', {user})
         ON CONFLICT (company_id, version_id, feature) DO UPDATE
         SET state = 'waiting', why = NULL, found = NULL, whole = NULL, asked_by = excluded.asked_by, asked_at = now()
         WHERE r.state = 'failed' OR (r.state = 'waiting' AND r.asked_at < now() - interval '15 minutes')
            OR (r.state = 'ready' AND (r.found ->> 'type' IS DISTINCT FROM {document_type}::text
                OR EXISTS (SELECT 1 FROM document_type_facts f
                           WHERE f.type_id = {document_type} AND f.created_at > r.asked_at)))
         RETURNING version_id"
    )
    .scalar()
    .await?;
    Ok(Ok(version))
}

/// The text of `version` was read, or never will be: whatever waited for it
/// goes on. On the worker.
///
/// # Errors
///
/// Returns the database's or the queue's error.
pub(crate) async fn text_is_there(company: Ulid, version: Ulid) -> laravel::Result<()> {
    let waits: Option<Ulid> = tenancy::within_for_worker(company, async |tx| {
        db::query!(
            tx,
            "SELECT version_id FROM ai_readings
             WHERE version_id = {version} AND feature = 'facts' AND state = 'waiting'"
        )
        .scalar()
        .await
    })
    .await?;
    send(company, waits).await
}

/// Forget what is proposed from `version` and nobody decided yet: its file is
/// locked again (W14.7).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn forget(tx: &mut Transaction<'_>, version: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "DELETE FROM fact_proposals WHERE version_id = {version} AND state = 'waiting'"
    )
    .delete()
    .await?;
    db::query!(tx, "DELETE FROM ai_readings WHERE version_id = {version}")
        .delete()
        .await?;
    Ok(())
}

#[derive(db::FromRow)]
struct Waiting {
    asked_by: i64,
    document: Ulid,
}

#[derive(db::FromRow)]
struct ListedRow {
    name: String,
    kind: String,
    unit: Option<String>,
    several: bool,
}

/// Ask AI for the Facts of `version`, on the worker, in the name of whoever
/// made it Official or asked.
///
/// # Errors
///
/// When AI gives no reply, so that the job tries again, or the database's
/// error.
pub async fn work(ai: &Ai, (company, version): (Ulid, Ulid)) -> laravel::Result<()> {
    let found = tenancy::within_for_worker(company, async |tx| {
        let waiting = db::query!(
            tx,
            "SELECT r.asked_by, v.document_id AS document
             FROM ai_readings r
             JOIN versions v ON v.company_id = r.company_id AND v.id = r.version_id
             WHERE r.version_id = {version} AND r.feature = 'facts' AND r.state = 'waiting'"
        )
        .select_one_as::<Waiting>()
        .await?;
        let Some(waiting) = waiting else {
            return Ok(None);
        };
        // Until its text is there, whatever reads that sends this again.
        if reading::is_coming(tx, version).await? {
            return Ok(None);
        }
        let Some(document_type) = access::type_of(tx, waiting.document).await? else {
            return Ok(None);
        };
        let listed = db::query!(
            tx,
            "SELECT name, kind, unit, several FROM document_type_facts
             WHERE type_id = {document_type} ORDER BY created_at, id"
        )
        .select_as::<ListedRow>()
        .await?;
        Ok(Some((waiting.asked_by, document_type, listed)))
    })
    .await?;
    let Some((asked_by, document_type, listed)) = found else {
        return Ok(());
    };
    let usual: Vec<Usual> = listed
        .into_iter()
        .filter_map(|row| {
            Some(Usual {
                kind: Kind::from_name(&row.kind)?,
                name: row.name,
                unit: row.unit,
                several: row.several,
            })
        })
        .collect();
    let read = Read {
        company,
        version,
        document_type,
    };
    if usual.is_empty() {
        // The list was emptied meanwhile.
        return read.keep(&[], true).await;
    }
    let (instructions, schema) = (instructions(&usual), schema(&usual));
    let question = Question {
        feature: Feature::Facts,
        version,
        asked_by,
        instructions: &instructions,
        schema: &schema,
        most_tokens: MOST_TOKENS,
        most_text: MOST_TEXT,
    };
    match ai::ask(ai, company, &question).await? {
        Answer::None(why) => fail((company, version), why.name()).await,
        Answer::Said { said, pages, whole } => match serde_json::from_value::<Answered>(said) {
            Ok(answered) => read.keep(&checked(answered, &usual, &pages), whole).await,
            // What serde says of it could hold what it said.
            Err(_) => fail((company, version), Why::Unusable.name()).await,
        },
    }
}

/// A Version that was read, as of one type.
struct Read {
    company: Ulid,
    version: Ulid,
    document_type: Ulid,
}

impl Read {
    /// Keep what is proposed. The database leaves out what a person decided
    /// before.
    async fn keep(&self, found: &[(Said, i32)], whole: bool) -> laravel::Result<()> {
        let Self {
            company, version, ..
        } = *self;
        let looked = json!({ "type": self.document_type }).to_string();
        tenancy::within_for_worker(company, async |tx| {
            let still = db::query!(
                tx,
                "UPDATE ai_readings SET state = 'ready', found = {looked}::text::jsonb, whole = {whole}
                 WHERE version_id = {version} AND feature = 'facts' AND state = 'waiting'"
            )
            .update()
            .await?;
            if still == 0 {
                return Ok(());
            }
            for (said, page) in found {
                let (id, said) = (str::ulid(), serde_json::to_string(said)?);
                db::query!(
                    tx,
                    "INSERT INTO fact_proposals (company_id, id, version_id, page, said)
                     VALUES ({company}, {id}, {version}, {page}, {said}::text::jsonb)"
                )
                .insert()
                .await?;
            }
            Ok(())
        })
        .await
    }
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
             WHERE version_id = {version} AND feature = 'facts' AND state = 'waiting'"
        )
        .update()
        .await?;
        Ok(())
    })
    .await
}

/// The Contact or Project a proposal is most likely about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct About {
    pub to: To,
    pub id: Ulid,
    pub name: String,
}

/// What recording a proposal would do to what is held of `about`, as far as
/// the person can read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "does", rename_all = "snake_case")]
pub enum Effect {
    /// It says something new.
    New,
    /// The same is held already: this page becomes one more source.
    Restates,
    /// It follows what is held, which then ends on `last`.
    Follows { before: Vec<Said>, last: Date },
    /// Something else is held for some of the same days: the person says
    /// what is right.
    Differs { before: Vec<Said> },
}

/// One that waits for someone to look at it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Proposal {
    pub id: Ulid,
    #[serde(flatten)]
    pub said: Said,
    pub page: i32,
    pub about: Option<About>,
    pub effect: Effect,
}

/// What a Document's page shows of it, from Contribute.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OnDocument {
    pub proposals: Vec<Proposal>,
    /// `waiting`, `ready` or `failed`; none when AI did not look yet.
    pub state: Option<String>,
    /// Why there is nothing, when it failed: a name, for the page to say.
    pub why: Option<String>,
    /// Whether the whole text was sent.
    pub whole: bool,
    /// They can have AI look now.
    pub can_ask: bool,
}

#[derive(db::FromRow)]
struct ReadingRow {
    state: String,
    why: Option<String>,
    whole: Option<bool>,
    again: bool,
}

#[derive(db::FromRow)]
struct ProposalRow {
    id: Ulid,
    said: String,
    page: i32,
}

/// What is proposed from the Official Version of `document`, for `user`, who
/// has `level` there. None with View, and where there is nothing to say.
///
/// # Errors
///
/// Returns the database's error, or that what is kept cannot be read.
pub(crate) async fn of_document(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    (user, level): (i64, Level),
    document: Ulid,
    usual: &[Usual],
) -> laravel::Result<Option<OnDocument>> {
    if level < Level::Contribute {
        return Ok(None);
    }
    let rows = db::query!(
        tx,
        "SELECT id, said::text AS said, page FROM proposals_to_check
         WHERE document_id = {document} ORDER BY page, lower(said ->> 'name'), said ->> 'from' NULLS FIRST, id"
    )
    .select_as::<ProposalRow>()
    .await?;
    let document_type = gate.type_of(tx, document).await?;
    let row = db::query!(
        tx,
        "SELECT r.state, r.why, r.whole,
                CASE r.state WHEN 'failed' THEN true
                     WHEN 'waiting' THEN r.asked_at < now() - interval '15 minutes'
                     ELSE r.found ->> 'type' IS DISTINCT FROM {document_type}::text
                          OR EXISTS (SELECT 1 FROM document_type_facts f
                                     WHERE f.type_id = {document_type} AND f.created_at > r.asked_at) END AS again
         FROM ai_readings r
         JOIN version_states s ON s.company_id = r.company_id AND s.version_id = r.version_id
              AND s.state = 'official' AND s.trashed_at IS NULL
         WHERE s.document_id = {document} AND r.feature = 'facts'"
    )
    .select_one_as::<ReadingRow>()
    .await?;
    let can_ask = !usual.is_empty()
        && row.as_ref().is_none_or(|row| row.again)
        && ai::is_on(tx).await?
        && can_send(tx, user, document).await?;
    if rows.is_empty() && row.is_none() && !can_ask {
        return Ok(None);
    }
    let proposals = if rows.is_empty() {
        Vec::new()
    } else {
        with_effects(tx, gate, document, usual, rows).await?
    };
    let (state, why, whole) = row.map_or((None, None, true), |row| {
        (Some(row.state), row.why, row.whole.unwrap_or(true))
    });
    Ok(Some(OnDocument {
        proposals,
        state,
        why,
        whole,
        can_ask,
    }))
}

/// The Official Version of `document`.
async fn official(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<Option<Ulid>> {
    db::query!(
        tx,
        "SELECT version_id FROM version_states
         WHERE document_id = {document} AND state = 'official' AND trashed_at IS NULL"
    )
    .scalar()
    .await
}

async fn can_send(tx: &mut Transaction<'_>, user: i64, document: Ulid) -> laravel::Result<bool> {
    Ok(match official(tx, document).await? {
        Some(version) => ai::why_not(tx, version, user).await?.is_none(),
        None => false,
    })
}

/// Each proposal with what it is most likely about and what it would change:
/// of an amendment, what the Document it amends says that of; otherwise the
/// one Contact or Project the Document is linked to.
async fn with_effects(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    document: Ulid,
    usual: &[Usual],
    rows: Vec<ProposalRow>,
) -> laravel::Result<Vec<Proposal>> {
    let mut amended = Vec::new();
    for other in gate.related(tx, document).await? {
        if other.is_amended() {
            amended.extend(facts::these(tx, gate, Whose::Document(other.id)).await?);
        }
    }
    let linked = only_link(&links::of(tx, document).await?);
    let mut held: BTreeMap<Ulid, Vec<Fact>> = BTreeMap::new();
    let mut proposals = Vec::new();
    for row in rows {
        let said: Said = serde_json::from_str(&row.said)?;
        let about = subject(&amended, &said.name).or_else(|| linked.clone());
        let effect = match &about {
            None => Effect::New,
            Some(about) => {
                let held = match held.entry(about.id) {
                    Entry::Occupied(known) => known.into_mut(),
                    Entry::Vacant(place) => {
                        let whose = Whose::Record(about.to, about.id);
                        place.insert(facts::these(tx, gate, whose).await?)
                    }
                };
                let several = usual
                    .iter()
                    .any(|usual| usual.several && same_name(&usual.name, &said.name));
                effect(&said, several, held)?
            }
        };
        proposals.push(Proposal {
            id: row.id,
            said,
            page: row.page,
            about,
            effect,
        });
    }
    Ok(proposals)
}

fn same_name(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// What `facts` say `name` of, when that is one thing alone.
fn subject(facts: &[Fact], name: &str) -> Option<About> {
    let of_the_name = facts.iter().filter(|fact| same_name(&fact.said.name, name));
    let about: BTreeMap<Ulid, &facts::About> = of_the_name
        .map(|fact| (fact.about.id, &fact.about))
        .collect();
    let mut about = about.into_values();
    match (about.next(), about.next()) {
        (Some(one), None) if !one.deleted => Some(About {
            to: one.to,
            id: one.id,
            name: one.name.clone(),
        }),
        _ => None,
    }
}

fn only_link(links: &[links::Linked]) -> Option<About> {
    let there = links.iter().filter(|link| link.deleted_at.is_none());
    let one = there.clone().next()?;
    let alone = there
        .map(|link| link.record_id)
        .collect::<BTreeSet<_>>()
        .len()
        == 1;
    alone.then(|| About {
        to: if one.to == "contact" {
            To::Contact
        } else {
            To::Project
        },
        id: one.record_id,
        name: one.name.clone(),
    })
}

fn effect(said: &Said, several: bool, held: &[Fact]) -> laravel::Result<Effect> {
    let of_the_name = || {
        held.iter()
            .filter(|fact| same_name(&fact.said.name, &said.name))
    };
    if of_the_name().any(|fact| {
        fact.said.value == said.value
            && (fact.said.from, fact.said.until) == (said.from, said.until)
    }) {
        return Ok(Effect::Restates);
    }
    let earlier: Vec<&Fact> = of_the_name()
        .filter(|fact| fact.said.overlaps(said))
        .collect();
    if earlier.is_empty() || several {
        return Ok(Effect::New);
    }
    let before = earlier.iter().map(|fact| fact.said.clone()).collect();
    // As `Earlier::Changed` takes it: what is held begins before the new one.
    // The same value again is no change, and which days are right is asked.
    let begins_after = |first: Date| {
        earlier.iter().all(|fact| {
            fact.can_change
                && fact.said.value != said.value
                && fact.said.from.is_none_or(|from| from < first)
        })
    };
    Ok(match said.from.filter(|first| begins_after(*first)) {
        Some(first) => Effect::Follows {
            before,
            last: first.yesterday()?,
        },
        None => Effect::Differs { before },
    })
}

/// A proposal someone is deciding, held until they did.
#[derive(db::FromRow)]
pub(crate) struct Held {
    id: Ulid,
    name: String,
    page: i32,
    number: i32,
    state: String,
}

/// Hold the proposal `id` from `version` to decide it.
///
/// # Errors
///
/// 404 when it is none of that Version, a validation error on `proposal`
/// when someone decided it already, or the database's error.
pub(crate) async fn hold(
    tx: &mut Transaction<'_>,
    version: Ulid,
    id: &str,
) -> laravel::Result<Held> {
    let Ok(id) = id.trim().parse::<Ulid>() else {
        laravel::abort!(404)
    };
    let held = db::query!(
        tx,
        "SELECT p.id, p.said ->> 'name' AS name, p.page, v.number, p.state
         FROM fact_proposals p
         JOIN versions v ON v.company_id = p.company_id AND v.id = p.version_id
         WHERE p.id = {id} AND p.version_id = {version}
         FOR UPDATE OF p"
    )
    .select_one_as::<Held>()
    .await?;
    let Some(held) = held else {
        laravel::abort!(404)
    };
    if held.state != "waiting" {
        invalid!(proposal => DECIDED);
    }
    Ok(held)
}

impl Held {
    /// `actor` recorded it as `fact`.
    pub(crate) async fn recorded(
        self,
        tx: &mut Transaction<'_>,
        actor: i64,
        fact: Ulid,
    ) -> laravel::Result<()> {
        self.decide(tx, actor, "recorded", Some(fact)).await
    }

    async fn decide(
        &self,
        tx: &mut Transaction<'_>,
        actor: i64,
        state: &str,
        fact: Option<Ulid>,
    ) -> laravel::Result<()> {
        db::query!(
            tx,
            "UPDATE fact_proposals SET state = {state}, decided_by = {actor}, decided_at = now(), fact_id = {fact}
             WHERE id = {self.id}"
        )
        .update()
        .await?;
        Ok(())
    }
}

/// Refuse the proposal `id` from the Official Version of `document`: it is
/// not proposed again.
///
/// # Errors
///
/// 404 when they cannot open the Document or it is none of its Official
/// Version, 403 with less than Contribute, a validation error on `proposal`
/// when someone decided it already, or the database's error.
pub async fn refuse(company: Ulid, actor: i64, document: Ulid, id: Ulid) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        gate.document(tx, document, Level::Contribute).await?;
        let version: Option<Ulid> = db::query!(
            tx,
            "SELECT version_id FROM version_states
             WHERE document_id = {document} AND state = 'official' AND trashed_at IS NULL"
        )
        .scalar()
        .await?;
        let Some(version) = version else {
            laravel::abort!(404)
        };
        let held = hold(tx, version, &id.to_string()).await?;
        held.decide(tx, actor, "refused", None).await?;
        let event = Event::VersionFactRefused {
            version,
            number: held.number,
            name: &held.name,
            page: held.page,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// The Documents with Facts for `user` to look at, the longest waiting
/// first, for the Requests page.
///
/// # Errors
///
/// Returns the database's error.
pub async fn to_check(company: Ulid, user: i64) -> laravel::Result<Vec<ToCheck>> {
    tenancy::within(company, async |tx| {
        access::facts_to_check(tx, user, SHOWN).await
    })
    .await
}

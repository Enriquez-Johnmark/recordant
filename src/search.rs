//! Search (W4.4 to W4.6, D-204): the Documents a person may open whose
//! details, or the text of whose files, hold every word they typed.
//!
//! - **One way in.** [`find`] is what the page asks. The words are looked up
//!   by an [`Engine`]: PostgreSQL's today (`postgres`), and another later if
//!   ever needed (D-064, W16.1). `tests/search.rs` holds the contract every
//!   engine keeps, and runs it against each.
//! - **No hints (D-056).** The person's level on each Folder is joined inside
//!   the query, and the results, the total and the counts beside the filters
//!   come from that one query. View searches the details and the Official
//!   Version; Contribute and above also the Drafts (D-065). A word that is
//!   only in something closed gives exactly what a word that is nowhere
//!   gives, and as fast ([`rest_of_the_step`]).
//! - **What is typed is never kept (D-067).** It comes in the body of a
//!   request, never in an address, and goes into no log, table or cache.
//!   Only counts are (`watch`, W4.7).

mod meanings;
mod nearest;
mod postgres;
mod snippets;
pub mod watch;
mod words;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use laravel::db::{self, Transaction};
use laravel::numeric::Decimal;
use laravel::str::Ulid;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

pub use self::postgres::Postgres;
pub use self::snippets::{Around, Part, Snippet, around};
pub(crate) use self::words::terms_of;
pub use self::words::{Term, terms};
use crate::access::{self, Seen};
use crate::details::YEARS;
use crate::document_types::{self, CURRENCIES, DocumentType};
use crate::links::To;
use crate::merges;
use crate::versions::State;

/// How many Documents a page of results holds.
pub const PER_PAGE: i64 = 20;

/// An answer leaves only at whole steps of this long after the question.
const STEP: Duration = Duration::from_millis(250);

/// How long an answer that took `took` waits before it is given. The words
/// are looked up in the whole company, and what the person may not open is
/// left out after that; so without this, how fast an answer comes would say
/// whether many closed Documents hold a word (D-206).
#[must_use]
pub fn rest_of_the_step(took: Duration) -> Duration {
    let into = took.as_nanos() % STEP.as_nanos();
    STEP - Duration::from_nanos(u64::try_from(into).unwrap_or(0))
}

/// The fewest letters and digits that something is suggested for: fewer
/// begin too many words, and are looked for as a whole word only.
const SHORTEST: usize = 3;

/// The most words one search looks for; what follows is left out.
pub const MOST_WORDS: usize = 12;

/// The most of what someone typed that is read.
pub const LONGEST: usize = 200;

/// Where a Document stands, to narrow the results by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Official,
    /// It has no Official Version, whatever the reason (D-158).
    NoOfficial,
    /// A Draft newer than its Official Version waits. Only someone who
    /// contributes to the Folder is told of one, so View finds none by it.
    WaitingDraft,
    Expired,
}

impl Status {
    /// The one with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [
            Self::Official,
            Self::NoOfficial,
            Self::WaitingDraft,
            Self::Expired,
        ]
        .into_iter()
        .find(|one| one.name() == name)
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Official => "official",
            Self::NoOfficial => "no_official",
            Self::WaitingDraft => "waiting_draft",
            Self::Expired => "expired",
        }
    }
}

/// What comes first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    /// Every word in the title, then every word in the details, then the
    /// rest; the newest first in each.
    #[default]
    Best,
    Newest,
    Oldest,
    Title,
}

impl Sort {
    /// The one with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Best, Self::Newest, Self::Oldest, Self::Title]
            .into_iter()
            .find(|one| one.name() == name)
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Best => "best",
            Self::Newest => "newest",
            Self::Oldest => "oldest",
            Self::Title => "title",
        }
    }
}

/// A search. What does not fit is left out, not refused: a refused form would
/// keep what was typed in the session.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Asked {
    pub text: Option<String>,
    /// Look for the word itself where it is also another name of a Document
    /// type (D-023).
    pub as_typed: bool,
    /// Look in Superseded and Withdrawn Versions as well (W9.3, D-210), in
    /// Folders where the person contributes: only there are they told of one.
    pub history: bool,
    #[serde(rename = "type")]
    pub document_type: Option<Ulid>,
    /// A Folder, with those inside it.
    pub folder: Option<Ulid>,
    pub contact: Option<Ulid>,
    pub project: Option<Ulid>,
    pub dated_from: Option<Date>,
    pub dated_to: Option<Date>,
    pub currency: Option<String>,
    pub amount_from: Option<String>,
    pub amount_to: Option<String>,
    pub status: Option<Status>,
    pub sort: Option<Sort>,
    pub page: Option<i64>,
    /// The day the Facts found were true on (W14.18, D-246); today when none.
    pub true_on: Option<Date>,
}

impl Asked {
    /// What to look for among the Facts as well, which stand above the first
    /// page. A filter that only a Document has leaves none of them.
    #[must_use]
    pub fn of_facts(&self) -> Option<&str> {
        let of_a_document = self.document_type.is_some()
            || self.folder.is_some()
            || self.dated_from.is_some()
            || self.dated_to.is_some()
            || self.currency.is_some()
            || self.amount_from.is_some()
            || self.amount_to.is_some()
            || self.status.is_some()
            // A Fact is about one of them.
            || (self.contact.is_some() && self.project.is_some());
        let first = self.page.is_none_or(|page| page <= 1);
        self.text
            .as_deref()
            .filter(|text| first && !of_a_document && !text.trim().is_empty())
    }

    /// The day the Facts were true on, when it is one of ours.
    #[must_use]
    pub fn day_of_facts(&self) -> Option<Date> {
        self.true_on.filter(|day| YEARS.contains(&day.year()))
    }

    /// These without what does not fit, as `document_list::Asked` does.
    fn fitting(self) -> Self {
        let true_on = self.day_of_facts();
        let date = |date: Option<Date>| date.filter(|date| YEARS.contains(&date.year()));
        let number =
            |text: Option<String>| text.and_then(|text| document_types::decimal(text.trim(), 2));
        let (amount_from, amount_to) = (number(self.amount_from), number(self.amount_to));
        let currency = self
            .currency
            .filter(|currency| CURRENCIES.contains(&currency.as_str()))
            .or_else(|| {
                (amount_from.is_some() || amount_to.is_some()).then(|| CURRENCIES[0].to_owned())
            });
        Self {
            text: self
                .text
                .map(|text| text.chars().filter(|c| *c != '\0').take(LONGEST).collect()),
            dated_from: date(self.dated_from),
            dated_to: date(self.dated_to),
            currency,
            amount_from,
            amount_to,
            page: self.page.map(|page| page.max(1)),
            true_on,
            ..self
        }
    }

    /// Whether anything narrows the results besides the words.
    fn narrows(&self) -> bool {
        self.document_type.is_some()
            || self.folder.is_some()
            || self.contact.is_some()
            || self.project.is_some()
            || self.dated_from.is_some()
            || self.dated_to.is_some()
            || self.currency.is_some()
            || self.status.is_some()
    }
}

/// What an engine is asked for.
#[derive(Clone, Debug, Default)]
pub struct Wanted {
    pub terms: Vec<Term>,
    pub history: bool,
    pub document_type: Option<Ulid>,
    /// Only Documents directly in one of these.
    pub folders: Option<Vec<Ulid>>,
    /// A Contact, with those merged into it: their ids, with commas between.
    pub contact: Option<String>,
    pub project: Option<String>,
    pub dated_from: Option<Date>,
    pub dated_to: Option<Date>,
    pub currency: Option<String>,
    pub amount_from: Option<Decimal>,
    pub amount_to: Option<Decimal>,
    pub status: Option<Status>,
    pub sort: Sort,
    pub page: i64,
    /// How many Documents a page holds.
    pub per_page: i64,
}

/// A Document found.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Hit {
    pub id: Ulid,
    pub title: String,
    pub type_name: String,
    pub folder_id: Ulid,
    pub reference: Option<String>,
    pub document_date: Option<Date>,
    pub amount: Option<String>,
    pub currency: Option<String>,
    pub expired: bool,
    /// Whether it has an Official Version.
    pub official: bool,
    /// As in a Folder's list: only for someone who contributes (D-158).
    pub waiting_draft: Option<i32>,
    /// The Version whose text has the words that its details do not.
    pub version: Option<Found>,
}

/// The Version words were found in.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Found {
    pub id: Ulid,
    pub number: i32,
    pub state: State,
}

/// How many of the results one choice of a filter would leave.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Count {
    pub id: Ulid,
    pub documents: i64,
}

/// What an engine found, all from one query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Results {
    pub hits: Vec<Hit>,
    pub total: i64,
    /// Of each Document type, whatever type is chosen.
    pub types: Vec<Count>,
    /// Directly in each Folder, whatever Folder is chosen.
    pub folders: Vec<Count>,
}

/// The page of a Version with the most of the words.
#[derive(Clone, Debug, PartialEq, Eq, db::FromRow)]
pub struct Text {
    pub version_id: Ulid,
    pub page: i32,
    pub body: String,
}

/// The most Documents suggested while someone types.
pub const SUGGESTED: i64 = 6;

/// A Document suggested by its title (W14.8, D-216).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Suggested {
    pub id: Ulid,
    pub title: String,
    pub type_name: String,
    #[serde(skip)]
    pub folder_id: Ulid,
}

/// The same with its Folder, as the person can open it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    #[serde(flatten)]
    pub document: Suggested,
    pub folder: String,
}

/// Looks words up. Everything an engine gives back is for `user` alone.
pub trait Engine {
    /// The Documents of the company of the open transaction that `user` can
    /// open and that match.
    fn find(
        &self,
        tx: &mut Transaction<'_>,
        user: i64,
        wanted: &Wanted,
    ) -> impl Future<Output = laravel::Result<Results>> + Send;

    /// The words of between `lengths` letters in the details of the Documents
    /// `user` can open (W9.4, D-211), each once.
    fn words(
        &self,
        tx: &mut Transaction<'_>,
        user: i64,
        lengths: (i32, i32),
    ) -> impl Future<Output = laravel::Result<Vec<String>>> + Send;

    /// Up to [`SUGGESTED`] Documents `user` can open with every word in the
    /// title: first those whose title begins with `text`, then the newest.
    fn titled(
        &self,
        tx: &mut Transaction<'_>,
        user: i64,
        text: &str,
        terms: &[Term],
    ) -> impl Future<Output = laravel::Result<Vec<Suggested>>> + Send;

    /// What is in Trash and matches (W9.3, D-210), Documents and single
    /// Versions, in Folders `user` manages and no others.
    fn find_in_trash(
        &self,
        tx: &mut Transaction<'_>,
        user: i64,
        terms: &[Term],
    ) -> impl Future<Output = laravel::Result<HashSet<Ulid>>> + Send;

    /// Where in each of `versions` the words are. Ask only for Versions
    /// [`find`](Self::find) gave.
    fn texts(
        &self,
        tx: &mut Transaction<'_>,
        versions: &[Ulid],
        terms: &[Term],
    ) -> impl Future<Output = laravel::Result<Vec<Text>>> + Send;
}

/// One result, as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Shown {
    pub id: Ulid,
    pub title: String,
    pub type_name: String,
    /// Its Folder with those it is in, as far as the person can open them.
    pub folder: String,
    pub reference: Option<String>,
    pub document_date: Option<Date>,
    pub amount: Option<String>,
    pub currency: Option<String>,
    pub expired: bool,
    pub official: bool,
    pub waiting_draft: Option<i32>,
    pub snippet: Option<Snippet>,
}

/// One choice of a filter, with how many results it would leave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub id: Ulid,
    pub name: String,
    pub documents: i64,
}

/// A word that was read as a Document type (D-023).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReadAs {
    pub text: String,
    pub type_name: String,
}

/// A word, and what else did for it (W9.4, D-211).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Also {
    pub text: String,
    pub words: &'static [&'static str],
}

/// What a search found, as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Answer {
    /// What was really applied.
    pub asked: Asked,
    pub read_as: Option<ReadAs>,
    /// The words that were looked for in the other language too (W9.4).
    pub also: Vec<Also>,
    /// Nothing was found, and this, with fewer letters wrong, finds some.
    pub meant: Option<String>,
    pub documents: Vec<Shown>,
    pub total: i64,
    pub types: Vec<Choice>,
    pub folders: Vec<Choice>,
}

/// Search the company of the open transaction for `user`; none when nothing
/// was asked for. `types` are all of the company's, and `seen` the Folders
/// this same person can open, which name what was found.
///
/// # Errors
///
/// Returns the database's error.
pub async fn find(
    tx: &mut Transaction<'_>,
    engine: &impl Engine,
    user: i64,
    asked: Asked,
    types: &[DocumentType],
    seen: &[Seen],
) -> laravel::Result<Option<Answer>> {
    let mut asked = asked.fitting();
    let mut read_as = None;
    let mut text = asked.text.clone().unwrap_or_default();
    // Asked again with the type it was read as, it is the same search.
    if !asked.as_typed
        && let Some((alias, left)) = words::type_named(&text, types)
        && asked.document_type.is_none_or(|chosen| chosen == alias.id)
    {
        read_as = Some(ReadAs {
            text: alias.text,
            type_name: alias.type_name,
        });
        asked.document_type = Some(alias.id);
        text = left;
    }
    let terms = terms(&text);
    if terms.is_empty() && !asked.narrows() {
        return Ok(None);
    }

    let tree = Tree::of(seen);
    let number = |text: &Option<String>| text.as_ref().and_then(|text| text.parse().ok());
    let mut wanted = Wanted {
        history: asked.history,
        document_type: asked.document_type,
        folders: asked.folder.map(|folder| tree.inside(folder)),
        contact: match asked.contact {
            Some(id) => Some(merges::one_subject(tx, (To::Contact, id)).await?),
            None => None,
        },
        project: match asked.project {
            Some(id) => Some(merges::one_subject(tx, (To::Project, id)).await?),
            None => None,
        },
        dated_from: asked.dated_from,
        dated_to: asked.dated_to,
        currency: asked.currency.clone(),
        amount_from: number(&asked.amount_from),
        amount_to: number(&asked.amount_to),
        status: asked.status,
        sort: asked.sort.unwrap_or_default(),
        page: asked.page.unwrap_or(1),
        per_page: PER_PAGE,
        terms,
    };
    let mut results = engine.find(tx, user, &wanted).await?;
    // A page past the last one, after something was filed elsewhere.
    let last = ((results.total + PER_PAGE - 1) / PER_PAGE).max(1);
    if wanted.page > last {
        (asked.page, wanted.page) = (Some(last), last);
        results = engine.find(tx, user, &wanted).await?;
    }
    let meant = if results.total == 0 {
        meant(tx, engine, user, &asked, &wanted, &text).await?
    } else {
        None
    };

    let versions: Vec<Ulid> = results
        .hits
        .iter()
        .filter_map(|hit| hit.version.as_ref())
        .map(|version| version.id)
        .collect();
    let texts = if versions.is_empty() {
        Vec::new()
    } else {
        engine.texts(tx, &versions, &wanted.terms).await?
    };
    let documents = results
        .hits
        .into_iter()
        .map(|hit| shown(hit, seen, &texts, &wanted.terms))
        .collect();
    let mut by_type: Vec<Choice> = results
        .types
        .into_iter()
        .map(|count| Choice {
            name: types
                .iter()
                .find(|one| one.id == count.id)
                .map(|one| one.name.clone())
                .unwrap_or_default(),
            id: count.id,
            documents: count.documents,
        })
        .collect();
    // What is chosen is always there, to be seen and taken away.
    if let Some(chosen) = asked.document_type
        && !by_type.iter().any(|choice| choice.id == chosen)
        && let Some(one) = types.iter().find(|one| one.id == chosen)
    {
        by_type.push(Choice {
            id: one.id,
            name: one.name.clone(),
            documents: 0,
        });
    }
    by_type.sort_by_key(|choice| (-choice.documents, choice.name.to_lowercase()));
    Ok(Some(Answer {
        folders: tree.with_those_inside(&results.folders, asked.folder),
        also: wanted.terms.iter().filter_map(also).collect(),
        asked,
        read_as,
        meant,
        documents,
        total: results.total,
        types: by_type,
    }))
}

fn also(term: &Term) -> Option<Also> {
    (!term.also.is_empty()).then(|| Also {
        text: words::bare(&term.text).to_owned(),
        words: term.also,
    })
}

/// What was meant by a search that found nothing (W9.4, D-211), offered only
/// when it finds something. `text` is what was looked for, without a word
/// that was read as a Document type.
async fn meant(
    tx: &mut Transaction<'_>,
    engine: &impl Engine,
    user: i64,
    asked: &Asked,
    wanted: &Wanted,
    text: &str,
) -> laravel::Result<Option<String>> {
    let Some(lengths) = nearest::lengths(text) else {
        return Ok(None);
    };
    let known = engine.words(tx, user, lengths).await?;
    let better = nearest::meant(text, &known);
    if better.is_empty() {
        return Ok(None);
    }
    let wanted = Wanted {
        terms: terms(&nearest::with(text, &better)),
        ..wanted.clone()
    };
    let found = engine.find(tx, user, &wanted).await?.total > 0;
    // All of what was typed, with a word that was read as a type still in it.
    let typed = asked.text.as_deref().unwrap_or_default();
    Ok(found.then(|| nearest::with(typed, &better)))
}

/// What to suggest to `user` while they type `text` (W14.8, D-216): Documents
/// they can open, by the title. `seen` are the Folders this same person can
/// open. Too little to go by suggests nothing, and so does what is only in
/// something closed (D-056, D-067).
///
/// # Errors
///
/// Returns the database's error.
pub async fn suggestions(
    tx: &mut Transaction<'_>,
    engine: &impl Engine,
    user: i64,
    text: &str,
    seen: &[Seen],
) -> laravel::Result<Vec<Suggestion>> {
    let text: String = text.trim().chars().take(LONGEST).collect();
    let terms = terms(&text);
    if terms.is_empty() || text.chars().filter(|c| c.is_alphanumeric()).count() < SHORTEST {
        return Ok(Vec::new());
    }
    let found = engine.titled(tx, user, &text, &terms).await?;
    Ok(found
        .into_iter()
        .map(|document| Suggestion {
            folder: access::path_of(seen, document.folder_id),
            document,
        })
        .collect())
}

/// Every Document `user` can open that holds each word of `text`, in its
/// details or in any Version they may read, also a Superseded or Withdrawn
/// one: up to `most`, the latest first, and how many there are. For a report
/// on one person (W11.4, D-215), which leaves nothing out to be helpful.
///
/// # Errors
///
/// Returns the database's error.
pub async fn every(
    tx: &mut Transaction<'_>,
    engine: &impl Engine,
    user: i64,
    text: &str,
    most: i64,
) -> laravel::Result<(Vec<Hit>, i64)> {
    let terms = terms(text);
    if terms.is_empty() {
        return Ok((Vec::new(), 0));
    }
    let wanted = Wanted {
        terms,
        history: true,
        document_type: None,
        folders: None,
        contact: None,
        project: None,
        dated_from: None,
        dated_to: None,
        currency: None,
        amount_from: None,
        amount_to: None,
        status: None,
        sort: Sort::Newest,
        page: 1,
        per_page: most,
    };
    let results = engine.find(tx, user, &wanted).await?;
    Ok((results.hits, results.total))
}

/// What finds the same words in a name or a line of the Activity log: for
/// each of `texts` its words, all of which must be there. The database reads
/// it as a list of `tsquery`.
///
/// # Errors
///
/// Returns the database's error.
pub async fn naming(tx: &mut Transaction<'_>, texts: &[String]) -> laravel::Result<String> {
    postgres::naming(tx, texts).await
}

/// `terms` as the database's `search_for_any` reads each, for the search of
/// Facts (W14.18), whose query is elsewhere.
pub(crate) fn as_the_database_reads(terms: &[Term]) -> serde_json::Value {
    postgres::typed(terms)
}

/// What in Trash matches `text`, for someone who manages Folders, all of
/// what these words are in (W9.3, D-210); none when it holds no word. Only
/// `trash::search`, which refuses everyone else, asks this.
///
/// # Errors
///
/// Returns the database's error.
pub async fn in_trash(
    tx: &mut Transaction<'_>,
    engine: &impl Engine,
    user: i64,
    text: &str,
) -> laravel::Result<Option<HashSet<Ulid>>> {
    let text: String = text.chars().take(LONGEST).collect();
    let terms = terms(&text);
    if terms.is_empty() {
        return Ok(None);
    }
    engine.find_in_trash(tx, user, &terms).await.map(Some)
}

fn shown(hit: Hit, seen: &[Seen], texts: &[Text], terms: &[Term]) -> Shown {
    let snippet = hit.version.and_then(|version| {
        let text = texts.iter().find(|text| text.version_id == version.id)?;
        Some(snippets::cut(text, version.number, version.state, terms))
    });
    Shown {
        folder: access::path_of(seen, hit.folder_id),
        id: hit.id,
        title: hit.title,
        type_name: hit.type_name,
        reference: hit.reference,
        document_date: hit.document_date,
        amount: hit.amount,
        currency: hit.currency,
        expired: hit.expired,
        official: hit.official,
        waiting_draft: hit.waiting_draft,
        snippet,
    }
}

/// The Folders the person can open, and which is in which. A company may have
/// thousands, so each is looked up, never looked for.
struct Tree<'a> {
    seen: &'a [Seen],
    parents: HashMap<Ulid, Option<Ulid>>,
}

impl<'a> Tree<'a> {
    fn of(seen: &'a [Seen]) -> Self {
        let parents = seen.iter().map(|one| (one.id, one.parent_id)).collect();
        Self { seen, parents }
    }

    /// `folder`, the Folder it is in, and so on up, as far as the person sees.
    fn ways_up(&self, folder: Ulid) -> impl Iterator<Item = Ulid> {
        let known = Some(folder).filter(|one| self.parents.contains_key(one));
        std::iter::successors(known, |one| {
            self.parents[one].filter(|up| self.parents.contains_key(up))
        })
    }

    /// `folder` and every Folder inside it the person can open; none when
    /// they cannot open `folder` itself.
    fn inside(&self, folder: Ulid) -> Vec<Ulid> {
        self.seen
            .iter()
            .map(|one| one.id)
            .filter(|one| self.ways_up(*one).any(|up| up == folder))
            .collect()
    }

    /// The Folders with results, each counting those inside it, as choosing
    /// it would, and the one chosen. In the order of the Folders page.
    fn with_those_inside(&self, direct: &[Count], chosen: Option<Ulid>) -> Vec<Choice> {
        let mut counted: HashMap<Ulid, i64> = HashMap::new();
        for count in direct {
            for folder in self.ways_up(count.id) {
                *counted.entry(folder).or_default() += count.documents;
            }
        }
        self.seen
            .iter()
            .map(|folder| Choice {
                id: folder.id,
                name: folder.path.clone(),
                documents: counted.get(&folder.id).copied().unwrap_or_default(),
            })
            .filter(|choice| choice.documents > 0 || chosen == Some(choice.id))
            .collect()
    }
}

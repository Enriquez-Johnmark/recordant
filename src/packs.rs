//! Industry packs (W13.1, D-238): Document types with their fields, a Folder
//! template and a word for a Project, which a company's admin adds in one go.
//!
//! - **A pack is setup data.** Our staff write it on the console
//!   ([`builder`]); what they published has a number and never changes. No
//!   company is ever shown a draft.
//! - **What a company took is its own**, as if the admin had made it. The
//!   table `pack_parts` remembers which type or Folder came from which part,
//!   whatever it is called now, so that an update knows a renamed one.
//! - **Nothing here changes what is there** ([`take`]): it adds the parts the
//!   admin ticked, and what was renamed, changed or deleted stays so.
//! - A Folder or a type is named only as making one by hand would: that a name
//!   is taken is what the admin is told there too.

use std::collections::{BTreeMap, BTreeSet};

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::validation::{InvalidInput, invalid};
use serde::{Deserialize, Serialize};

use crate::access::{self, Level};
use crate::activity::{self, Event};
use crate::document_types::{self, DocumentType, FieldSettings, Kind, Settings};
use crate::projects::{self, Word};
use crate::retention::{self, Rule};
use crate::usual_facts::{self, Usual};
use crate::{folders, tenancy};

pub mod builder;

pub const STALE: &str =
    "This pack or your setup changed meanwhile. Reload the page and look again.";
pub const NOTHING_CHOSEN: &str = "Choose at least one thing to add.";
pub const PARENT_NEEDED: &str = "Choose the Folder it goes in too.";

/// What a pack holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Content {
    pub name: String,
    /// Whom it is for and what is in it, for the admin who chooses.
    pub about: String,
    /// What such a company calls a Project; none leaves the company's word.
    pub word: Option<Word>,
    pub types: Vec<PackType>,
    pub folders: Vec<PackFolder>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackType {
    /// Stays the same in every version, whatever the name becomes.
    pub key: String,
    #[serde(flatten)]
    pub settings: Settings,
    /// How long such Documents are kept, with what says so. Only suggested:
    /// a period is the company's own decision (D-236).
    pub keep: Option<Rule>,
    pub fields: Vec<PackField>,
    /// Which Facts it usually says (W14.13, D-224).
    #[serde(default)]
    pub facts: Vec<PackFact>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackFact {
    pub key: String,
    #[serde(flatten)]
    pub usual: Usual,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackField {
    pub key: String,
    pub kind: Kind,
    #[serde(flatten)]
    pub settings: FieldSettings,
}

/// A Folder at the top, with those in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackFolder {
    pub key: String,
    pub name: String,
    pub inside: Vec<PackSubfolder>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackSubfolder {
    pub key: String,
    pub name: String,
}

impl Content {
    fn document_type(&self, key: &str) -> Option<&PackType> {
        self.types.iter().find(|one| one.key == key)
    }

    /// Every Folder as its key, its name and the Folder it is in.
    fn all_folders(&self) -> impl Iterator<Item = (&str, &str, Option<&PackFolder>)> {
        self.folders.iter().flat_map(|top| {
            std::iter::once((top.key.as_str(), top.name.as_str(), None)).chain(
                top.inside
                    .iter()
                    .map(move |sub| (sub.key.as_str(), sub.name.as_str(), Some(top))),
            )
        })
    }
}

/// How a part of the pack stands in this company.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    /// Not shown to the company before.
    New,
    /// It was offered before, and is not there: never taken, or deleted.
    LeftOut,
    There,
    /// The company has another of this name.
    NameTaken,
    /// It goes in a Folder this admin does not manage.
    Closed,
}

impl Standing {
    const fn can_be_added(self) -> bool {
        matches!(self, Self::New | Self::LeftOut)
    }
}

/// A field, for reading.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OfferedField {
    pub label: String,
    pub kind: Kind,
}

#[derive(Clone, Debug, Serialize)]
pub struct OfferedType {
    pub key: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub standing: Standing,
    /// What the company calls it, when it is there.
    pub called: Option<String>,
    /// All of its fields.
    pub fields: Vec<OfferedField>,
    /// Those the company's has not been offered yet, when it is there.
    pub new_fields: Vec<OfferedField>,
    /// The names of the Facts it usually says, and the new ones likewise.
    pub facts: Vec<String>,
    pub new_facts: Vec<String>,
    /// The suggestion, unless the company's has a rule already.
    pub keep: Option<Rule>,
}

#[derive(Clone, Debug, Serialize)]
pub struct OfferedFolder {
    pub key: String,
    pub name: String,
    /// The key of the Folder it is in.
    pub parent: Option<String>,
    pub standing: Standing,
}

/// The pack's word for a Project, beside the company's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OfferedWord {
    pub word: Word,
    pub now: Word,
    /// Nobody chose the company's word, and the pack is not on yet.
    pub suggested: bool,
}

/// A pack as the list of them has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Listed {
    pub id: Ulid,
    pub name: String,
    pub about: String,
    pub on: bool,
    /// A newer version came out since the company looked.
    pub news: bool,
}

/// A pack as its page shows it, for this admin.
#[derive(Clone, Debug, Serialize)]
pub struct Offer {
    #[serde(flatten)]
    pub listed: Listed,
    pub number: i32,
    /// No longer offered: what the company has of it stays.
    pub withdrawn: bool,
    pub word: Option<OfferedWord>,
    pub types: Vec<OfferedType>,
    pub folders: Vec<OfferedFolder>,
}

/// What an admin ticked.
#[laravel::input]
#[validate(authenticated)]
pub struct Chosen {
    /// The version they were looking at.
    pub number: i32,
    #[serde(default)]
    pub word: bool,
    #[serde(default)]
    #[validate(max_items(200), each(max_length(60)))]
    pub types: Vec<String>,
    /// Types that are there, for their new fields and usual Facts.
    #[serde(default)]
    #[validate(max_items(200), each(max_length(60)))]
    pub fields: Vec<String>,
    /// Types whose retention suggestion is taken.
    #[serde(default)]
    #[validate(max_items(200), each(max_length(60)))]
    pub keep: Vec<String>,
    #[serde(default)]
    #[validate(max_items(200), each(max_length(60)))]
    pub folders: Vec<String>,
}

#[derive(db::FromRow)]
struct PackRow {
    id: Ulid,
    number: i32,
    content: String,
    withdrawn: bool,
    /// The version the company saw last, when it ever had the pack.
    had: Option<i32>,
    is_on: bool,
}

/// The packs this company can take or has, or `only` one of them.
async fn rows(tx: &mut Transaction<'_>, only: Option<Ulid>) -> laravel::Result<Vec<PackRow>> {
    db::query!(
        tx,
        "SELECT p.id, v.number, v.content::text AS content, p.withdrawn_at IS NOT NULL AS withdrawn,
                c.number AS had, c.pack_id IS NOT NULL AND c.off_at IS NULL AS is_on
         FROM packs p
         JOIN LATERAL (SELECT number, content FROM pack_versions v WHERE v.pack_id = p.id
                       ORDER BY number DESC LIMIT 1) v ON true
         LEFT JOIN company_packs c ON c.pack_id = p.id
         WHERE (p.withdrawn_at IS NULL OR (c.pack_id IS NOT NULL AND c.off_at IS NULL))
           AND ({only}::text IS NULL OR p.id = {only})
         ORDER BY lower(v.content ->> 'name'), p.id"
    )
    .select_as::<PackRow>()
    .await
}

impl PackRow {
    fn listed(&self, content: &Content) -> Listed {
        Listed {
            id: self.id,
            name: content.name.clone(),
            about: content.about.clone(),
            on: self.is_on,
            news: self.is_on && !self.withdrawn && self.had != Some(self.number),
        }
    }
}

/// The packs, for a company admin: the handler checks the ability.
///
/// # Errors
///
/// Returns the database's error.
pub async fn all(company: Ulid) -> laravel::Result<Vec<Listed>> {
    let rows = tenancy::within(company, async |tx| rows(tx, None).await).await?;
    rows.iter()
        .map(|row| Ok(row.listed(&serde_json::from_str(&row.content)?)))
        .collect()
}

/// What this company has of a pack.
#[derive(db::FromRow)]
struct PartRow {
    key: String,
    document_type_id: Option<Ulid>,
    folder_id: Option<Ulid>,
    number: i32,
}

/// A pack, and all that is needed to say how each part of it stands.
struct Found {
    row: PackRow,
    content: Content,
    /// What the company was shown last; none while the pack is off.
    seen: Option<Content>,
    versions: BTreeMap<i32, Content>,
    types: Vec<DocumentType>,
    parts: Vec<PartRow>,
    word: Word,
    rules: BTreeMap<Ulid, Rule>,
    facts: BTreeMap<Ulid, Vec<usual_facts::Listed>>,
    /// Folders this admin manages.
    managed: BTreeSet<Ulid>,
    folders: Vec<FolderRow>,
}

#[derive(db::FromRow)]
struct FolderRow {
    id: Ulid,
    parent_id: Option<Ulid>,
    name: String,
}

#[derive(db::FromRow)]
struct VersionRow {
    number: i32,
    content: String,
}

async fn find(tx: &mut Transaction<'_>, admin: i64, pack: Ulid) -> laravel::Result<Found> {
    let Some(row) = rows(tx, Some(pack)).await?.pop() else {
        laravel::abort!(404)
    };
    let versions = db::query!(
        tx,
        "SELECT number, content::text AS content FROM pack_versions WHERE pack_id = {pack}"
    )
    .select_as::<VersionRow>()
    .await?
    .into_iter()
    .map(|one| Ok((one.number, serde_json::from_str(&one.content)?)))
    .collect::<laravel::Result<BTreeMap<i32, Content>>>()?;
    let parts = db::query!(
        tx,
        "SELECT key, document_type_id, folder_id, number FROM pack_parts WHERE pack_id = {pack}"
    )
    .select_as::<PartRow>()
    .await?;
    let folders = db::query!(tx, "SELECT id, parent_id, name FROM folders")
        .select_as::<FolderRow>()
        .await?;
    let manage = Level::Manage.rank();
    let managed = db::query!(
        tx,
        "SELECT folder_id FROM folder_access({admin}) WHERE level_rank >= {manage}"
    )
    .select()
    .await?
    .iter()
    .map(|one| one.try_get("folder_id"))
    .collect::<Result<_, _>>()?;
    let content: Content = serde_json::from_str(&row.content)?;
    let seen = row
        .had
        .filter(|_| row.is_on)
        .and_then(|number| versions.get(&number).cloned());
    Ok(Found {
        content,
        seen,
        versions,
        types: document_types::all(tx).await?,
        parts,
        word: projects::word(tx).await?,
        rules: retention::rules(tx, None).await?,
        facts: usual_facts::all(tx).await?,
        managed,
        folders,
        row,
    })
}

/// Where a Folder of the pack goes in this company.
enum Place {
    Top,
    In(Ulid),
    /// In a Folder of the pack that is not there yet.
    InNew,
    Closed,
}

impl Found {
    /// The company's type that came from this one, and up to which version
    /// its fields were taken.
    fn type_there(&self, key: &str) -> Option<(&DocumentType, i32)> {
        let part = self
            .parts
            .iter()
            .find(|part| part.document_type_id.is_some() && part.key == key)?;
        let there = document_types::find(&self.types, part.document_type_id?)?;
        Some((there, part.number))
    }

    fn folder_part(&self, key: &str) -> Option<Ulid> {
        self.parts
            .iter()
            .find(|part| part.key == key && part.folder_id.is_some())?
            .folder_id
    }

    /// The Folder called `name` in `parent`, or at the top.
    fn folder_named(&self, parent: Option<Ulid>, name: &str) -> Option<Ulid> {
        self.folders
            .iter()
            .find(|one| one.parent_id == parent && one.name.to_lowercase() == name.to_lowercase())
            .map(|one| one.id)
    }

    /// Whether another type of the company is called `name`.
    fn name_taken(&self, name: &str) -> bool {
        self.types.iter().any(|one| {
            std::iter::once(&one.name)
                .chain(&one.aliases)
                .any(|taken| taken.to_lowercase() == name.to_lowercase())
        })
    }

    /// The settings the type gets here: without the aliases that another
    /// type has.
    fn settings(&self, one: &PackType) -> Settings {
        let mut settings = one.settings.clone();
        settings.aliases.retain(|alias| !self.name_taken(alias));
        settings
    }

    /// The type as every version up to `number` had it.
    fn up_to<'a>(&'a self, key: &'a str, number: i32) -> impl Iterator<Item = &'a PackType> {
        self.versions
            .range(..=number)
            .filter_map(move |(_, content)| content.document_type(key))
    }

    /// The usual Facts the company's type was not offered yet, as
    /// [`Self::new_fields`].
    fn new_facts<'a>(
        &self,
        one: &'a PackType,
        there: &DocumentType,
        number: i32,
    ) -> Vec<&'a PackFact> {
        let known: BTreeSet<&str> = self
            .up_to(&one.key, number)
            .flat_map(|then| then.facts.iter().map(|fact| fact.key.as_str()))
            .collect();
        let on_the_list = self.facts.get(&there.id).map_or(&[][..], Vec::as_slice);
        one.facts
            .iter()
            .filter(|fact| !known.contains(fact.key.as_str()))
            .filter(|fact| {
                let name = fact.usual.name.to_lowercase();
                on_the_list
                    .iter()
                    .all(|taken| taken.usual.name.to_lowercase() != name)
            })
            .collect()
    }

    /// The fields the company's type was not offered yet. One whose label is
    /// there already is left out.
    fn new_fields<'a>(
        &self,
        one: &'a PackType,
        there: &DocumentType,
        number: i32,
    ) -> Vec<&'a PackField> {
        let known: BTreeSet<&str> = self
            .up_to(&one.key, number)
            .flat_map(|then| then.fields.iter().map(|field| field.key.as_str()))
            .collect();
        one.fields
            .iter()
            .filter(|field| !known.contains(field.key.as_str()))
            .filter(|field| {
                let label = field.settings.label.to_lowercase();
                there
                    .fields
                    .iter()
                    .all(|taken| taken.label.to_lowercase() != label)
            })
            .collect()
    }

    fn offered_type(&self, one: &PackType) -> OfferedType {
        let there = self.type_there(&one.key);
        let standing = if there.is_some() {
            Standing::There
        } else if self.name_taken(&one.settings.name) {
            Standing::NameTaken
        } else if self
            .seen
            .as_ref()
            .is_some_and(|seen| seen.document_type(&one.key).is_some())
        {
            Standing::LeftOut
        } else {
            Standing::New
        };
        let has_rule = there.is_some_and(|(there, _)| self.rules.contains_key(&there.id));
        let keep = one
            .keep
            .clone()
            .filter(|_| standing != Standing::NameTaken && !has_rule);
        OfferedType {
            key: one.key.clone(),
            name: one.settings.name.clone(),
            aliases: self.settings(one).aliases,
            standing,
            called: there.map(|(there, _)| there.name.clone()),
            fields: one.fields.iter().map(PackField::offered).collect(),
            new_fields: there
                .map(|(there, number)| self.new_fields(one, there, number))
                .unwrap_or_default()
                .into_iter()
                .map(PackField::offered)
                .collect(),
            facts: one.facts.iter().map(PackFact::name).collect(),
            new_facts: there
                .map(|(there, number)| self.new_facts(one, there, number))
                .unwrap_or_default()
                .into_iter()
                .map(PackFact::name)
                .collect(),
            keep,
        }
    }

    /// Where a Folder in `top` goes, or one at the top.
    fn place(&self, top: Option<&PackFolder>) -> Place {
        let Some(top) = top else {
            return Place::Top;
        };
        match self
            .folder_part(&top.key)
            .or_else(|| self.folder_named(None, &top.name))
        {
            None => Place::InNew,
            Some(there) if self.managed.contains(&there) => Place::In(there),
            Some(_) => Place::Closed,
        }
    }

    fn folder_standing(&self, key: &str, name: &str, top: Option<&PackFolder>) -> Standing {
        let place = self.place(top);
        let taken = match place {
            // What is in a Folder they do not manage is not told, not even
            // that it is there.
            Place::Closed => return Standing::Closed,
            Place::Top => self.folder_named(None, name).is_some(),
            Place::In(parent) => self.folder_named(Some(parent), name).is_some(),
            Place::InNew => false,
        };
        // One that was moved into a Folder they do not manage is still there.
        if self.folder_part(key).is_some() {
            Standing::There
        } else if taken {
            Standing::NameTaken
        } else if self
            .seen
            .as_ref()
            .is_some_and(|seen| seen.all_folders().any(|(then, ..)| then == key))
        {
            Standing::LeftOut
        } else {
            Standing::New
        }
    }

    fn offer(&self) -> Offer {
        let word = self
            .content
            .word
            .clone()
            .filter(|word| *word != self.word)
            .map(|word| OfferedWord {
                word,
                now: self.word.clone(),
                suggested: self.seen.is_none() && self.word == Word::default(),
            });
        Offer {
            listed: self.row.listed(&self.content),
            number: self.row.number,
            withdrawn: self.row.withdrawn,
            word,
            types: self
                .content
                .types
                .iter()
                .map(|one| self.offered_type(one))
                .collect(),
            folders: self
                .content
                .all_folders()
                .map(|(key, name, top)| OfferedFolder {
                    key: key.to_owned(),
                    name: name.to_owned(),
                    parent: top.map(|top| top.key.clone()),
                    standing: self.folder_standing(key, name, top),
                })
                .collect(),
        }
    }
}

impl PackFact {
    fn name(&self) -> String {
        self.usual.name.clone()
    }
}

impl PackField {
    fn offered(&self) -> OfferedField {
        OfferedField {
            label: self.settings.label.clone(),
            kind: self.kind,
        }
    }
}

/// A pack and what it would add here, for a company admin: the handler
/// checks the ability.
///
/// # Errors
///
/// 404 for a pack that is not offered and that the company does not have; or
/// the database's error.
pub async fn offer(company: Ulid, admin: i64, pack: Ulid) -> laravel::Result<Offer> {
    let found = tenancy::within(company, async |tx| find(tx, admin, pack).await).await?;
    Ok(found.offer())
}

/// What [`take`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    pub name: String,
    /// It was off.
    pub switched_on: bool,
}

/// Switch a pack on, or take what a newer version adds: the parts that were
/// ticked, and nothing else. What the company was shown and did not tick is
/// offered again, but no longer as new.
///
/// # Errors
///
/// 404 for a pack that is not offered; a form error under `pack` when
/// something ticked cannot be added any more, or nothing was ticked when
/// switching it on, and under `folders` for one without the Folder it goes
/// in; or the database's error.
pub async fn take(
    company: Ulid,
    admin: i64,
    pack: Ulid,
    chosen: &Chosen,
) -> laravel::Result<Taken> {
    tenancy::within(company, async |tx| {
        take_turns(tx, company).await?;
        // Whoever makes a Folder by hand waits too, and is then seen here.
        folders::take_turns(tx, company).await?;
        let found = find(tx, admin, pack).await?;
        if found.row.withdrawn || found.row.number != chosen.number {
            invalid!(pack => STALE);
        }
        let on = found.row.is_on;
        let nothing = !chosen.word
            && [&chosen.types, &chosen.fields, &chosen.folders, &chosen.keep]
                .iter()
                .all(|ticked| ticked.is_empty());
        if nothing && !on {
            invalid!(pack => NOTHING_CHOSEN);
        }
        let number = found.row.number;
        db::query!(
            tx,
            "INSERT INTO company_packs (company_id, pack_id, number) VALUES ({company}, {pack}, {number})
             ON CONFLICT (company_id, pack_id) DO UPDATE SET number = EXCLUDED.number, off_at = NULL, updated_at = now()"
        )
        .insert()
        .await?;
        let name = found.content.name.clone();
        let event = if on {
            Event::PackUpdated {
                pack,
                name: &name,
                number,
            }
        } else {
            Event::PackSwitchedOn {
                pack,
                name: &name,
                number,
            }
        };
        if !(nothing && found.row.had == Some(number)) {
            activity::record(tx, company, Some(admin), &event).await?;
        }
        let mut adding = Adding {
            company,
            admin,
            pack,
            found,
        };
        if chosen.word {
            adding.word(tx).await?;
        }
        adding.types(tx, chosen).await?;
        adding.folders(tx, chosen).await?;
        Ok(Taken {
            name,
            switched_on: !on,
        })
    })
    .await
    .map_err(|error| under_pack(usual_facts::translate(document_types::translate(error))))
}

/// What a form for one type or field says under that field, such as that the
/// company has as many types as it can, said for the pack as a whole.
fn under_pack(error: laravel::Error) -> laravel::Error {
    let Some(form) = error.downcast_ref::<InvalidInput>() else {
        return error;
    };
    let known = ["pack", "folders"];
    let Some(message) = form
        .errors()
        .iter()
        .filter(|(field, _)| !known.contains(&field.as_str()))
        .find_map(|(_, messages)| messages.first())
    else {
        return error;
    };
    let mut errors = InvalidInput::new();
    errors.add("pack", message.clone());
    errors.into()
}

/// One at a time in a company, so that nothing is added twice.
async fn take_turns(tx: &mut Transaction<'_>, company: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "SELECT pg_advisory_xact_lock(hashtextextended('recordant.packs:' || {company}::text, 0))"
    )
    .select()
    .await?;
    Ok(())
}

struct Adding {
    company: Ulid,
    admin: i64,
    pack: Ulid,
    found: Found,
}

impl Adding {
    async fn word(&self, tx: &mut Transaction<'_>) -> laravel::Result<()> {
        match &self.found.content.word {
            Some(word) => projects::put_word(tx, self.company, self.admin, word).await,
            None => invalid!(pack => STALE),
        }
    }

    async fn types(&self, tx: &mut Transaction<'_>, chosen: &Chosen) -> laravel::Result<()> {
        let ticked: Vec<&String> = [&chosen.types, &chosen.fields, &chosen.keep]
            .into_iter()
            .flatten()
            .collect();
        if ticked
            .iter()
            .any(|key| self.found.content.document_type(key).is_none())
        {
            invalid!(pack => STALE);
        }
        for one in &self.found.content.types {
            let has = |list: &[String]| list.contains(&one.key);
            let offered = self.found.offered_type(one);
            let id = match self.found.type_there(&one.key) {
                None if has(&chosen.types) && offered.standing.can_be_added() => {
                    self.add_type(tx, one).await?
                }
                None if has(&chosen.types) || has(&chosen.fields) || has(&chosen.keep) => {
                    invalid!(pack => STALE)
                }
                None => continue,
                Some(_) if has(&chosen.types) => invalid!(pack => STALE),
                Some((there, number)) => {
                    if has(&chosen.fields) {
                        let new = self.found.new_fields(one, there, number);
                        let facts = self.found.new_facts(one, there, number);
                        if new.is_empty() && facts.is_empty() {
                            invalid!(pack => STALE);
                        }
                        self.add_fields(tx, there.id, new).await?;
                        self.add_facts(tx, there.id, facts).await?;
                        self.fields_taken(tx, one).await?;
                    }
                    there.id
                }
            };
            if has(&chosen.keep) {
                let Some(rule) = &offered.keep else {
                    invalid!(pack => STALE)
                };
                retention::put_rule(tx, self.company, self.admin, id, Some(rule)).await?;
            }
        }
        Ok(())
    }

    async fn add_type(&self, tx: &mut Transaction<'_>, one: &PackType) -> laravel::Result<Ulid> {
        let settings = self.found.settings(one);
        let id = document_types::insert(tx, self.company, self.admin, &settings).await?;
        self.add_fields(tx, id, one.fields.iter().collect()).await?;
        self.add_facts(tx, id, one.facts.iter().collect()).await?;
        self.keep_part(tx, "type", &one.key, Some(id), None).await?;
        Ok(id)
    }

    async fn add_fields(
        &self,
        tx: &mut Transaction<'_>,
        document_type: Ulid,
        fields: Vec<&PackField>,
    ) -> laravel::Result<()> {
        for field in fields {
            document_types::insert_field(
                tx,
                self.company,
                self.admin,
                document_type,
                field.kind,
                &field.settings,
            )
            .await?;
        }
        Ok(())
    }

    async fn add_facts(
        &self,
        tx: &mut Transaction<'_>,
        document_type: Ulid,
        facts: Vec<&PackFact>,
    ) -> laravel::Result<()> {
        for fact in facts {
            usual_facts::insert(tx, self.company, self.admin, document_type, &fact.usual).await?;
        }
        Ok(())
    }

    async fn fields_taken(&self, tx: &mut Transaction<'_>, one: &PackType) -> laravel::Result<()> {
        let (pack, number) = (self.pack, self.found.row.number);
        db::query!(
            tx,
            "UPDATE pack_parts SET number = {number}
             WHERE pack_id = {pack} AND kind = 'type' AND key = {one.key}"
        )
        .update()
        .await?;
        Ok(())
    }

    async fn folders(&mut self, tx: &mut Transaction<'_>, chosen: &Chosen) -> laravel::Result<()> {
        let mut left: BTreeSet<&str> = chosen.folders.iter().map(String::as_str).collect();
        let content = self.found.content.clone();
        for (key, name, top) in content.all_folders() {
            if !left.remove(key) {
                continue;
            }
            if !self.found.folder_standing(key, name, top).can_be_added() {
                invalid!(pack => STALE);
            }
            let parent = match self.found.place(top) {
                Place::Top => None,
                Place::In(parent) => {
                    access::keep_folder(tx, parent).await?;
                    Some(parent)
                }
                Place::InNew => invalid!(folders => PARENT_NEEDED),
                Place::Closed => invalid!(pack => STALE),
            };
            let id = folders::insert(tx, self.company, self.admin, parent, name).await?;
            self.keep_part(tx, "folder", key, None, Some(id)).await?;
            // The next one may go in it: an admin manages what they just made
            // at the top.
            self.found.managed.insert(id);
            self.found.folders.push(FolderRow {
                id,
                parent_id: parent,
                name: name.to_owned(),
            });
        }
        if !left.is_empty() {
            invalid!(pack => STALE);
        }
        Ok(())
    }

    async fn keep_part(
        &self,
        tx: &mut Transaction<'_>,
        kind: &str,
        key: &str,
        document_type: Option<Ulid>,
        folder: Option<Ulid>,
    ) -> laravel::Result<()> {
        let (company, pack, number) = (self.company, self.pack, self.found.row.number);
        db::query!(
            tx,
            "INSERT INTO pack_parts (company_id, pack_id, kind, key, document_type_id, folder_id, number)
             VALUES ({company}, {pack}, {kind}, {key}, {document_type}, {folder}, {number})"
        )
        .insert()
        .await?;
        Ok(())
    }
}

/// What [`switch_off`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitchedOff {
    pub name: String,
    pub deleted: usize,
    /// Document types that something uses, which stay.
    pub stayed: usize,
}

/// Switch a pack off: its Document types that nothing uses are deleted, and
/// everything else stays the company's own.
///
/// # Errors
///
/// 404 for a pack the company does not have on; or the database's error.
pub async fn switch_off(company: Ulid, admin: i64, pack: Ulid) -> laravel::Result<SwitchedOff> {
    tenancy::within(company, async |tx| {
        take_turns(tx, company).await?;
        let found = find(tx, admin, pack).await?;
        if !found.row.is_on {
            laravel::abort!(404)
        }
        let name = found.content.name.clone();
        let event = Event::PackSwitchedOff { pack, name: &name };
        activity::record(tx, company, Some(admin), &event).await?;
        db::query!(
            tx,
            "UPDATE company_packs SET off_at = now(), updated_at = now() WHERE pack_id = {pack}"
        )
        .update()
        .await?;
        let mine: Vec<Ulid> = found
            .parts
            .iter()
            .filter_map(|part| part.document_type_id)
            .collect();
        for id in &mine {
            // Held against a Document being given it meanwhile (D-176).
            document_types::one(tx, *id).await?;
        }
        let used = access::types_in_use(tx, &mine).await?;
        let mut deleted = 0;
        for id in mine.iter().filter(|id| !used.contains(id)) {
            if let Some(one) = document_types::find(&found.types, *id) {
                document_types::remove(tx, company, admin, *id, &one.name).await?;
                deleted += 1;
            }
        }
        Ok(SwitchedOff {
            name,
            deleted,
            stayed: used.len(),
        })
    })
    .await
}

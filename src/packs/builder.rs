//! The pack builder (W13.1, D-238): how our staff write an industry pack on
//! the console and publish it, without a change to the code.
//!
//! A pack is a draft until it is published, and a published version never
//! changes. Every type, field and Folder gets a key from its first name and
//! keeps it, so that the next version knows a renamed one; a key is never
//! given to something else.

use std::collections::BTreeSet;

use laravel::Enum;
use laravel::db;
use laravel::str::{self, Str, Ulid};
use laravel::time::Timestamp;
use laravel::validation::{InvalidInput, invalid};
use serde::{Deserialize, Serialize};

use super::{Content, PackFact, PackField, PackFolder, PackSubfolder, PackType};
use crate::document_types::{self, Kind, Settings};
use crate::forms::{blank, line, lines};
use crate::projects::Word;
use crate::reentry::Reentered;
use crate::retention::{CountFrom, TypedRule};
use crate::security::{self, Event};
use crate::sensitivity::Sensitivity;
use crate::usual_facts;

const NAME_NEEDED: &str = "Enter a name.";
const ABOUT_NEEDED: &str = "Say whom it is for and what it adds.";
pub const NAME_TAKEN: &str = "Another pack has this name.";
pub const TWICE: &str = "This pack has another of this name.";
pub const CHANGED: &str =
    "Someone saved this pack after you opened it. Reload the page and make your changes again.";
pub const KIND_KEPT: &str = "A field that was published keeps its kind. Remove it and add another.";
pub const EMPTY: &str = "Add a Document type, a Folder or a word first.";
pub const SAME: &str = "Nothing has changed since the last version.";
pub const PUBLISHED: &str = "A pack that was published is never deleted. Stop offering it instead.";

#[laravel::input]
pub struct TypedField {
    #[serde(default)]
    #[validate(max_length(60))]
    key: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    label: Option<String>,
    kind: Kind,
    #[serde(default)]
    #[validate(max_items(60), each(max_length(500)))]
    options: Vec<String>,
}

#[laravel::input]
pub struct TypedFact {
    #[serde(default)]
    #[validate(max_length(60))]
    key: Option<String>,
    #[serde(default)]
    #[validate(max_length(300))]
    name: Option<String>,
    kind: crate::facts::Kind,
    #[serde(default)]
    #[validate(max_length(100))]
    unit: Option<String>,
    #[serde(default)]
    several: bool,
}

#[laravel::input]
pub struct TypedType {
    #[serde(default)]
    #[validate(max_length(60))]
    key: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_items(30), each(max_length(500)))]
    aliases: Vec<String>,
    /// Filed as a Draft rather than Official.
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    sensitivity: Option<Sensitivity>,
    #[serde(default)]
    #[validate(max_items(50), each(max_length(500)))]
    issue_statuses: Vec<String>,
    #[serde(default)]
    on_paper: bool,
    #[serde(default)]
    expires: bool,
    #[serde(default)]
    #[validate(max_items(10), each(max_length(20)))]
    remind_days: Vec<String>,
    #[serde(default)]
    #[validate(max_length(20))]
    keep_years: Option<String>,
    #[serde(default)]
    keep_from: Option<CountFrom>,
    #[serde(default)]
    #[validate(max_length(2000))]
    keep_source: Option<String>,
    #[serde(default)]
    #[validate(max_items(40))]
    fields: Vec<TypedField>,
    #[serde(default)]
    #[validate(max_items(40))]
    facts: Vec<TypedFact>,
}

#[laravel::input]
pub struct TypedSubfolder {
    #[serde(default)]
    #[validate(max_length(60))]
    key: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
}

#[laravel::input]
pub struct TypedFolder {
    #[serde(default)]
    #[validate(max_length(60))]
    key: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_items(30))]
    inside: Vec<TypedSubfolder>,
}

/// A pack as typed in the builder.
#[laravel::input]
#[validate(authenticated)]
pub struct Typed {
    /// How often it was saved when the page was opened.
    #[serde(default)]
    edits: i32,
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(4000))]
    about: Option<String>,
    /// What a Project is called, one and many; both blank for none.
    #[serde(default)]
    #[validate(max_length(1000))]
    one: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    many: Option<String>,
    #[serde(default)]
    #[validate(max_items(60))]
    types: Vec<TypedType>,
    #[serde(default)]
    #[validate(max_items(30))]
    folders: Vec<TypedFolder>,
}

/// A new pack: its name, and which of ours it starts as.
#[laravel::input]
#[validate(authenticated)]
pub struct NewPack {
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default)]
    from: Option<Written>,
}

/// The packs we wrote (W13.2 to W13.16, D-242 to D-245), each from its research
/// in `docs/planning/research/`, R24 and R25. One is where a draft starts and
/// nothing more: our staff read it, change it and publish it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Written {
    Accounting,
    Law,
    Construction,
    Government,
    Clinics,
    Schools,
    RealEstate,
    Finance,
    Insurance,
    HumanResources,
    Logistics,
    Quality,
    Pharmacies,
    NonProfits,
    Travel,
}

/// One of them, for whoever starts a pack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Offered {
    pub from: Written,
    pub name: String,
}

impl Written {
    pub const ALL: [Self; 15] = [
        Self::Accounting,
        Self::Law,
        Self::Construction,
        Self::Government,
        Self::Clinics,
        Self::Schools,
        Self::RealEstate,
        Self::Finance,
        Self::Insurance,
        Self::HumanResources,
        Self::Logistics,
        Self::Quality,
        Self::Pharmacies,
        Self::NonProfits,
        Self::Travel,
    ];

    /// What it is written in: the builder's own form, so that the same rules
    /// hold for it.
    fn source(self) -> &'static str {
        match self {
            Self::Accounting => include_str!("../../database/packs/accounting.json"),
            Self::Law => include_str!("../../database/packs/law.json"),
            Self::Construction => include_str!("../../database/packs/construction.json"),
            Self::Government => include_str!("../../database/packs/government.json"),
            Self::Clinics => include_str!("../../database/packs/clinics.json"),
            Self::Schools => include_str!("../../database/packs/schools.json"),
            Self::Finance => include_str!("../../database/packs/finance.json"),
            Self::Insurance => include_str!("../../database/packs/insurance.json"),
            Self::Logistics => include_str!("../../database/packs/logistics.json"),
            Self::Pharmacies => include_str!("../../database/packs/pharmacies.json"),
            Self::Travel => include_str!("../../database/packs/travel.json"),
            Self::RealEstate => include_str!("../../database/packs/real_estate.json"),
            Self::HumanResources => include_str!("../../database/packs/human_resources.json"),
            Self::Quality => include_str!("../../database/packs/quality.json"),
            Self::NonProfits => include_str!("../../database/packs/non_profits.json"),
        }
    }

    /// The pack as it is written.
    ///
    /// # Errors
    ///
    /// When the file breaks a rule of the builder, which a test looks for.
    pub fn content(self) -> laravel::Result<Content> {
        let typed: Typed = serde_json::from_str(self.source())?;
        Ok(read(
            &typed,
            &Before {
                draft: Content::default(),
                versions: Vec::new(),
            },
        )?)
    }

    /// Every one of them, with its name.
    ///
    /// # Errors
    ///
    /// As [`Self::content`].
    pub fn offered() -> laravel::Result<Vec<Offered>> {
        Self::ALL
            .into_iter()
            .map(|from| {
                Ok(Offered {
                    from,
                    name: from.content()?.name,
                })
            })
            .collect()
    }
}

/// The keys that are, or ever were, in a pack.
#[derive(Default)]
struct Keys {
    /// Those of the draft: only these can be sent back.
    now: BTreeSet<String>,
    ever: BTreeSet<String>,
}

impl Keys {
    /// The key that was sent, when the draft has it, or one made of `name`.
    fn of(&mut self, sent: Option<&str>, name: &str) -> String {
        // Taken out, so that two rows never have the same.
        if let Some(sent) = sent
            && self.now.remove(sent)
        {
            return sent.to_owned();
        }
        let made = name.ascii().slug_with("_");
        let plain = |one: &char| one.is_ascii_alphanumeric() || *one == '_';
        let made: String = made.chars().filter(plain).take(50).collect();
        let made = if made.starts_with(|first: char| first.is_ascii_lowercase()) {
            made
        } else {
            format!("n_{made}")
        };
        let mut key = made.clone();
        let mut next = 2;
        while !self.ever.insert(key.clone()) {
            key = format!("{made}_{next}");
            next += 1;
        }
        key
    }
}

/// What a pack was: its draft and every version of it.
struct Before {
    draft: Content,
    versions: Vec<Content>,
}

impl Before {
    fn keys<'a>(&'a self, of: impl Fn(&'a Content) -> Vec<&'a str>) -> Keys {
        let owned = |content: &'a Content| of(content).into_iter().map(str::to_owned);
        let now: BTreeSet<String> = owned(&self.draft).collect();
        let mut ever = now.clone();
        for version in &self.versions {
            ever.extend(owned(version));
        }
        Keys { now, ever }
    }

    fn type_keys(&self) -> Keys {
        self.keys(|content| content.types.iter().map(|one| one.key.as_str()).collect())
    }

    fn folder_keys(&self) -> Keys {
        self.keys(|content| content.all_folders().map(|(key, ..)| key).collect())
    }

    fn field_keys(&self, document_type: &str) -> Keys {
        self.keys(|content| {
            content
                .document_type(document_type)
                .map(|one| one.fields.iter().map(|field| field.key.as_str()).collect())
                .unwrap_or_default()
        })
    }

    fn fact_keys(&self, document_type: &str) -> Keys {
        self.keys(|content| {
            content
                .document_type(document_type)
                .map(|one| one.facts.iter().map(|fact| fact.key.as_str()).collect())
                .unwrap_or_default()
        })
    }

    /// The kind a published field has.
    fn kind_of(&self, document_type: &str, field: &str) -> Option<Kind> {
        self.versions
            .iter()
            .filter_map(|content| content.document_type(document_type))
            .flat_map(|one| &one.fields)
            .find(|one| one.key == field)
            .map(|one| one.kind)
    }
}

/// Names used so far, whatever the capitals.
#[derive(Default)]
struct Names(BTreeSet<String>);

impl Names {
    fn is_new(&mut self, name: &str) -> bool {
        self.0.insert(name.to_lowercase())
    }
}

struct Reading {
    errors: InvalidInput,
}

impl Reading {
    fn wrong(&mut self, field: impl Into<String>, message: &str) {
        self.errors.add(field, message);
    }

    /// The messages of `inner`, under the names this form has for them.
    fn all_wrong(&mut self, inner: &InvalidInput, name: impl Fn(&str) -> String) {
        for (field, messages) in inner.errors() {
            for message in messages {
                self.errors.add(name(field), message.clone());
            }
        }
    }

    /// A name that has to be there, once among `names`.
    fn name(&mut self, field: &str, typed: Option<&str>, most: usize, names: &mut Names) -> String {
        if blank(typed) {
            self.wrong(field, NAME_NEEDED);
            return String::new();
        }
        let name = line(field, typed, most, &mut |field: &str, message: &str| {
            self.errors.add(field, message);
        })
        .unwrap_or_default();
        if !name.is_empty() && !names.is_new(&name) {
            self.wrong(field, TWICE);
        }
        name
    }

    fn document_type(
        &mut self,
        at: &str,
        typed: &TypedType,
        before: &Before,
        keys: &mut Keys,
        names: &mut Names,
    ) -> PackType {
        let name = self.name(&format!("{at}.name"), typed.name.as_deref(), 100, names);
        let settings = Settings {
            name,
            aliases: typed.aliases.clone(),
            default_file_as: if typed.draft { "draft" } else { "official" }.to_owned(),
            default_sensitivity: typed.sensitivity,
            issue_statuses: typed.issue_statuses.clone(),
            usually_on_paper: typed.on_paper,
            usually_expires: typed.expires,
            remind_days: match document_types::remind_days(&typed.remind_days) {
                Ok(days) => days,
                Err(errors) => {
                    self.all_wrong(&errors, |field| format!("{at}.{field}"));
                    Vec::new()
                }
            },
        };
        let settings = match document_types::settings(&settings) {
            Ok(settings) => settings,
            Err(errors) => {
                self.all_wrong(&errors, |field| format!("{at}.{field}"));
                settings
            }
        };
        if settings.aliases.iter().any(|alias| !names.is_new(alias)) {
            self.wrong(format!("{at}.aliases"), TWICE);
        }
        let key = keys.of(typed.key.as_deref(), &settings.name);
        let keep = if blank(typed.keep_years.as_deref())
            && typed.keep_from.is_none()
            && blank(typed.keep_source.as_deref())
        {
            None
        } else {
            let rule = TypedRule {
                years: typed.keep_years.clone(),
                from: typed.keep_from,
                source: typed.keep_source.clone(),
            };
            match rule.read() {
                Ok(rule) => Some(rule),
                Err(errors) => {
                    self.all_wrong(&errors, |field| format!("{at}.keep_{field}"));
                    None
                }
            }
        };
        let mut field_keys = before.field_keys(&key);
        let mut labels = Names::default();
        let fields = typed
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| {
                let at = format!("{at}.fields.{index}");
                let label = self.name(
                    &format!("{at}.label"),
                    field.label.as_deref(),
                    100,
                    &mut labels,
                );
                let field_key = field_keys.of(field.key.as_deref(), &label);
                if before
                    .kind_of(&key, &field_key)
                    .is_some_and(|kind| kind != field.kind)
                {
                    self.wrong(format!("{at}.kind"), KIND_KEPT);
                }
                let settings =
                    match document_types::field_settings(&label, field.kind, &field.options) {
                        Ok(settings) => settings,
                        Err(errors) => {
                            self.all_wrong(&errors, |field| format!("{at}.{field}"));
                            document_types::FieldSettings {
                                label,
                                options: Vec::new(),
                            }
                        }
                    };
                PackField {
                    key: field_key,
                    kind: field.kind,
                    settings,
                }
            })
            .collect();
        let facts = self.facts(at, &typed.facts, &mut before.fact_keys(&key));
        PackType {
            key,
            settings,
            keep,
            fields,
            facts,
        }
    }

    fn facts(&mut self, at: &str, typed: &[TypedFact], keys: &mut Keys) -> Vec<PackFact> {
        let mut names = Names::default();
        let mut facts = Vec::new();
        for (index, one) in typed.iter().enumerate() {
            let at = format!("{at}.facts.{index}");
            let typed = usual_facts::Typed {
                name: one.name.clone(),
                kind: one.kind,
                unit: one.unit.clone(),
                several: one.several,
            };
            match typed.read() {
                Ok(usual) => {
                    if !names.is_new(&usual.name) {
                        self.wrong(format!("{at}.name"), TWICE);
                    }
                    facts.push(PackFact {
                        key: keys.of(one.key.as_deref(), &usual.name),
                        usual,
                    });
                }
                Err(errors) => self.all_wrong(&errors, |field| format!("{at}.{field}")),
            }
        }
        facts
    }

    fn folders(&mut self, typed: &[TypedFolder], before: &Before) -> Vec<PackFolder> {
        let mut keys = before.folder_keys();
        let mut names = Names::default();
        typed
            .iter()
            .enumerate()
            .map(|(index, top)| {
                let at = format!("folders.{index}");
                let name = self.name(&format!("{at}.name"), top.name.as_deref(), 100, &mut names);
                let key = keys.of(top.key.as_deref(), &name);
                let mut inner = Names::default();
                let inside = top
                    .inside
                    .iter()
                    .enumerate()
                    .map(|(index, sub)| {
                        let name = self.name(
                            &format!("{at}.inside.{index}.name"),
                            sub.name.as_deref(),
                            100,
                            &mut inner,
                        );
                        PackSubfolder {
                            key: keys.of(sub.key.as_deref(), &name),
                            name,
                        }
                    })
                    .collect();
                PackFolder { key, name, inside }
            })
            .collect()
    }
}

/// The pack as typed, tidied, or what to put right.
fn read(typed: &Typed, before: &Before) -> Result<Content, InvalidInput> {
    let mut reading = Reading {
        errors: InvalidInput::new(),
    };
    let name = reading.name("name", typed.name.as_deref(), 80, &mut Names::default());
    if blank(typed.about.as_deref()) {
        reading.wrong("about", ABOUT_NEEDED);
    }
    let about = lines(
        "about",
        typed.about.as_deref(),
        1000,
        &mut |field: &str, message: &str| {
            reading.errors.add(field, message);
        },
    )
    .unwrap_or_default();
    let word = if blank(typed.one.as_deref()) && blank(typed.many.as_deref()) {
        None
    } else {
        match Word::typed(typed.one.as_deref(), typed.many.as_deref()) {
            Ok(word) => Some(word),
            Err(errors) => {
                reading.all_wrong(&errors, str::to_owned);
                None
            }
        }
    };
    let mut keys = before.type_keys();
    let mut names = Names::default();
    let types = typed
        .types
        .iter()
        .enumerate()
        .map(|(index, one)| {
            reading.document_type(
                &format!("types.{index}"),
                one,
                before,
                &mut keys,
                &mut names,
            )
        })
        .collect();
    let folders = reading.folders(&typed.folders, before);
    if reading.errors.is_empty() {
        Ok(Content {
            name,
            about,
            word,
            types,
            folders,
        })
    } else {
        Err(reading.errors)
    }
}

/// A pack in the console's list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Row {
    pub id: Ulid,
    pub name: String,
    /// The last version; none while it was never published.
    pub number: Option<i32>,
    pub published_at: Option<Timestamp>,
    pub withdrawn: bool,
    /// The draft is not what was published last.
    pub changed: bool,
}

/// A pack in the builder.
#[derive(Clone, Debug, Serialize)]
pub struct Pack {
    #[serde(flatten)]
    pub row: Row,
    pub edits: i32,
    pub draft: Content,
}

/// Every pack, by name.
///
/// # Errors
///
/// Returns the database's error.
pub async fn all() -> laravel::Result<Vec<Row>> {
    rows(None).await
}

async fn rows(only: Option<Ulid>) -> laravel::Result<Vec<Row>> {
    db::query!(
        "SELECT p.id, p.name, v.number, v.published_at, p.withdrawn_at IS NOT NULL AS withdrawn,
                p.draft IS DISTINCT FROM v.content AS changed
         FROM packs p
         LEFT JOIN LATERAL (SELECT number, content, published_at FROM pack_versions v WHERE v.pack_id = p.id
                            ORDER BY number DESC LIMIT 1) v ON true
         WHERE {only}::text IS NULL OR p.id = {only}
         ORDER BY lower(p.name), p.id"
    )
    .select_as::<Row>()
    .await
}

#[derive(db::FromRow)]
struct DraftRow {
    draft: String,
    edits: i32,
}

async fn draft(pack: Ulid) -> laravel::Result<(Content, i32)> {
    let row = db::query!("SELECT draft::text AS draft, edits FROM packs WHERE id = {pack}")
        .select_one_as::<DraftRow>()
        .await?;
    match row {
        Some(row) => Ok((serde_json::from_str(&row.draft)?, row.edits)),
        None => laravel::abort!(404),
    }
}

/// One pack, for its page in the builder.
///
/// # Errors
///
/// 404 when there is none; or the database's error.
pub async fn show(pack: Ulid) -> laravel::Result<Pack> {
    let (draft, edits) = draft(pack).await?;
    match rows(Some(pack)).await?.pop() {
        Some(row) => Ok(Pack { row, edits, draft }),
        None => laravel::abort!(404),
    }
}

/// Whether the database refused a second pack of one name.
fn name_clash(error: &laravel::Error) -> bool {
    format!("{error:#}").contains("packs_one_name")
}

/// Start a pack. Nothing of it is seen by a company before it is published.
///
/// # Errors
///
/// A form error under `name`; or the database's error.
pub async fn start(staff: i64, typed: &NewPack) -> laravel::Result<Ulid> {
    let mut content = match typed.from {
        Some(written) => written.content()?,
        None => Content::default(),
    };
    // One of ours has a name already.
    if typed.from.is_none() || !blank(typed.name.as_deref()) {
        let mut reading = Reading {
            errors: InvalidInput::new(),
        };
        content.name = reading.name("name", typed.name.as_deref(), 80, &mut Names::default());
        if !reading.errors.is_empty() {
            return Err(reading.errors.into());
        }
    }
    let id = str::ulid();
    let name = &content.name;
    let draft = serde_json::to_string(&content)?;
    let made = db::query!(
        "INSERT INTO packs (id, name, draft, created_by) VALUES ({id}, {name}, {draft}::jsonb, {staff})"
    )
    .insert()
    .await;
    match made {
        Ok(_) => Ok(id),
        Err(error) => {
            if name_clash(&error) {
                invalid!(name => NAME_TAKEN);
            }
            Err(error)
        }
    }
}

/// Save the draft.
///
/// # Errors
///
/// 404 when there is no such pack; form errors for what does not fit, under
/// `pack` when someone saved it meanwhile; or the database's error.
pub async fn save(pack: Ulid, typed: &Typed) -> laravel::Result<()> {
    let (draft, edits) = draft(pack).await?;
    if edits != typed.edits {
        invalid!(pack => CHANGED);
    }
    let versions = db::query!(
        "SELECT content::text AS content FROM pack_versions WHERE pack_id = {pack} ORDER BY number DESC"
    )
    .select()
    .await?
    .iter()
    .map(|one| Ok(serde_json::from_str(&one.try_get::<String>("content")?)?))
    .collect::<laravel::Result<Vec<Content>>>()?;
    let content = read(typed, &Before { draft, versions })?;
    let draft = serde_json::to_string(&content)?;
    let saved = db::query!(
        "UPDATE packs SET name = {content.name}, draft = {draft}::jsonb, edits = edits + 1, updated_at = now()
         WHERE id = {pack} AND edits = {edits}"
    )
    .update()
    .await;
    match saved {
        Ok(0) => invalid!(pack => CHANGED),
        Ok(_) => Ok(()),
        Err(error) => {
            if name_clash(&error) {
                invalid!(name => NAME_TAKEN);
            }
            Err(error)
        }
    }
}

/// Publish the draft as it was when `edits` saves had been made, and say
/// which version it is.
///
/// # Errors
///
/// 404 when there is no such pack; a form error under `pack` for one with
/// nothing in it, or nothing new, or that someone saved meanwhile; or the
/// database's error.
pub async fn publish(
    _reentered: &Reentered,
    staff: i64,
    pack: Ulid,
    edits: i32,
) -> laravel::Result<i32> {
    let found = show(pack).await?;
    if found.edits != edits {
        invalid!(pack => CHANGED);
    }
    if !found.row.changed {
        invalid!(pack => SAME);
    }
    let draft = &found.draft;
    if draft.types.is_empty() && draft.folders.is_empty() && draft.word.is_none() {
        invalid!(pack => EMPTY);
    }
    let number: Option<i32> = db::query!(
        "INSERT INTO pack_versions (pack_id, number, content, published_by)
         SELECT p.id, coalesce((SELECT max(v.number) FROM pack_versions v WHERE v.pack_id = p.id), 0) + 1, p.draft, {staff}
         FROM packs p WHERE p.id = {pack} AND p.edits = {edits}
         RETURNING number"
    )
    .scalar()
    .await?;
    let Some(number) = number else {
        invalid!(pack => CHANGED)
    };
    security::record(Event::PackPublished { staff }).await?;
    Ok(number)
}

/// Stop offering a pack to companies that do not have it, or offer it again.
/// Those that have it keep all they took.
///
/// # Errors
///
/// 404 when there is no such pack that was published; or the database's
/// error.
pub async fn withdraw(staff: i64, pack: Ulid, withdrawn: bool) -> laravel::Result<()> {
    let changed = db::query!(
        "UPDATE packs SET withdrawn_at = CASE WHEN {withdrawn} THEN now() END, updated_at = now()
         WHERE id = {pack} AND (withdrawn_at IS NOT NULL) <> {withdrawn}
           AND EXISTS (SELECT 1 FROM pack_versions v WHERE v.pack_id = packs.id)"
    )
    .update()
    .await?;
    if changed == 0 {
        // Someone else was first, or there is none.
        if show(pack).await?.row.number.is_none() {
            laravel::abort!(404)
        }
        return Ok(());
    }
    security::record(if withdrawn {
        Event::PackWithdrawn { staff }
    } else {
        Event::PackOffered { staff }
    })
    .await
}

/// Delete a pack that was never published, and say its name.
///
/// # Errors
///
/// 404 when there is no such pack; a form error under `pack` for one that
/// was published; or the database's error.
pub async fn delete(pack: Ulid) -> laravel::Result<String> {
    let found = show(pack).await?;
    if found.row.number.is_some() {
        invalid!(pack => PUBLISHED);
    }
    db::query!("DELETE FROM packs WHERE id = {pack}")
        .delete()
        .await?;
    Ok(found.row.name)
}

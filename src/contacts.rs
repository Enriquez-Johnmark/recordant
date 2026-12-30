//! Contacts (W6.1, D-120, D-163): the organisations, people and agencies a
//! company deals with.
//!
//! - Everyone who works in the company sees them. Whoever can file a
//!   Document somewhere may add and change them ([`may_change`]); deleting,
//!   restoring and importing are for admins.
//! - A person's TIN is sensitive personal information (RA 10173), so it is
//!   given only to those who may change Contacts. Others are told that one
//!   is on record, and a search by TIN does not find it for them.
//! - The same name or TIN as another Contact is a warning, never a refusal:
//!   an owner and their shop can share a TIN ([`Similar`]).
//! - Deleting marks a Contact (D-069). It is then a 404 everywhere but in
//!   the admins' list of deleted ones, from which it can be restored.
//!
//! [`checked`] is the one set of rules for what a Contact holds: the form
//! and the CSV import (`src/contact_import.rs`) both go through it.

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::{InvalidInput, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::abilities::{Abilities, Ability};
use crate::access::{self, Level};
use crate::activity::{self, Event, Who};
use crate::forms::{Change, blank, email, filled, line, lines};
use crate::ledger::{self, Item};
use crate::merges::{self, Merged};
use crate::trash::Category;
use crate::{security, tenancy, tin};

/// How many Contacts a page of the list holds.
pub const PER_PAGE: i64 = 50;
/// How many contact persons one Contact may have.
pub const MOST_PEOPLE: usize = 20;

/// A save from a page someone else's save has overtaken.
pub const STALE: &str = "Someone changed this Contact meanwhile. Reload the page and try again.";
/// Someone who may only see Contacts.
pub const NOT_YOURS: &str = "Only people who can file Documents can change Contacts.";

/// What a Contact is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Organisation,
    Person,
    Agency,
}

impl Kind {
    pub const ALL: [Self; 3] = [Self::Organisation, Self::Person, Self::Agency];

    /// The name the database stores.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Organisation => "organisation",
            Self::Person => "person",
            Self::Agency => "agency",
        }
    }

    /// What a person reads.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Organisation => "Organisation",
            Self::Person => "Person",
            Self::Agency => "Government agency",
        }
    }

    /// The kind a stored name stands for.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// Someone to ask for at a Contact.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactPerson {
    pub name: String,
    pub job: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
}

/// What a Contact holds, as kept: tidy, and its TIN in digits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub name: String,
    pub kind: Kind,
    pub client: bool,
    pub supplier: bool,
    pub tin: Option<String>,
    pub address: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub people: Vec<ContactPerson>,
}

/// A contact person as typed.
#[derive(Clone, Copy, Debug, Default)]
pub struct SentPerson<'a> {
    pub name: Option<&'a str>,
    pub job: Option<&'a str>,
    pub email: Option<&'a str>,
    pub phone: Option<&'a str>,
}

/// A Contact as typed.
#[derive(Clone, Debug, Default)]
pub struct Sent<'a> {
    pub name: Option<&'a str>,
    pub kind: Option<Kind>,
    pub client: bool,
    pub supplier: bool,
    pub tin: Option<&'a str>,
    pub address: Option<&'a str>,
    pub email: Option<&'a str>,
    pub phone: Option<&'a str>,
    pub people: Vec<SentPerson<'a>>,
}

/// The Contact `sent` describes, or none when something does not fit; each
/// `problem` gets the field's path (`tin`, `people.0.email`) and what to do.
pub fn checked(sent: &Sent<'_>, problem: &mut impl FnMut(&str, &str)) -> Option<Card> {
    let mut fits = true;
    let mut wrong = |field: &str, message: &str| {
        fits = false;
        problem(field, message);
    };
    let name = line("name", sent.name, 200, &mut wrong);
    if name.is_none() && blank(sent.name) {
        wrong("name", "Enter the name.");
    }
    if sent.kind.is_none() {
        wrong("kind", "Choose Organisation, Person or Government agency.");
    }
    let tin = filled(sent.tin).and_then(|typed| {
        let digits = tin::digits(typed);
        if digits.is_none() {
            wrong("tin", tin::NOT_A_TIN);
        }
        digits
    });
    let address = lines("address", sent.address, 500, &mut wrong);
    let mail = email("email", sent.email, &mut wrong);
    let phone = line("phone", sent.phone, 50, &mut wrong);

    let mut people = Vec::new();
    for (index, person) in sent.people.iter().enumerate() {
        let at = |field: &str| format!("people.{index}.{field}");
        if [person.name, person.job, person.email, person.phone]
            .into_iter()
            .all(blank)
        {
            continue;
        }
        let name = line(&at("name"), person.name, 200, &mut wrong);
        if name.is_none() && blank(person.name) {
            wrong(&at("name"), "Enter this contact person’s name.");
        }
        people.push(ContactPerson {
            name: name.unwrap_or_default(),
            job: line(&at("job"), person.job, 100, &mut wrong),
            email: email(&at("email"), person.email, &mut wrong),
            phone: line(&at("phone"), person.phone, 50, &mut wrong),
        });
    }
    if people.len() > MOST_PEOPLE {
        wrong("people", "A Contact can have up to 20 contact persons.");
    }

    let (Some(name), Some(kind), true) = (name, sent.kind, fits) else {
        return None;
    };
    Some(Card {
        name,
        kind,
        client: sent.client,
        supplier: sent.supplier,
        tin,
        address,
        email: mail,
        phone,
        people,
    })
}

/// Whether `user`, who has `abilities`, may add and change Contacts: an
/// admin, or anyone who can file a Document in at least one Folder.
///
/// # Errors
///
/// Returns the database's error.
pub async fn may_change(
    tx: &mut Transaction<'_>,
    user: i64,
    abilities: Abilities,
) -> laravel::Result<bool> {
    Ok(abilities.has(Ability::Admin) || access::can_file_somewhere(tx, user).await?)
}

/// What the list of Contacts is asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Asked {
    /// Part of a name, a contact person's name or a TIN.
    pub q: Option<String>,
    pub kind: Option<Kind>,
    /// Clients or suppliers only.
    pub role: Option<Role>,
}

/// What a Contact can be to the company.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Client,
    Supplier,
}

/// A Contact in the list.
#[derive(Debug, Serialize, db::FromRow)]
pub struct Listed {
    pub id: Ulid,
    pub name: String,
    pub kind: String,
    pub client: bool,
    pub supplier: bool,
    /// None too for a person's that the viewer is not given.
    pub tin: Option<String>,
    pub tin_recorded: bool,
    pub email: Option<String>,
    pub phone: Option<String>,
    #[serde(skip)]
    pub total: i64,
}

/// Page `page` (from 1) of the Contacts that match, by name, and how many
/// match in all. `changes`: whether the viewer may change them.
///
/// # Errors
///
/// Returns the database's error.
pub async fn list(
    tx: &mut Transaction<'_>,
    asked: &Asked,
    changes: bool,
    page: i64,
) -> laravel::Result<(Vec<Listed>, i64)> {
    let text = asked.q.as_deref();
    // A whole TIN finds it whichever way its branch is written; part of one
    // finds those that begin so.
    let digits = text.and_then(|text| {
        tin::digits(text).or_else(|| {
            let digits: String = text.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
            (digits.len() >= 3 && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
        })
    });
    let kind = asked.kind.map(Kind::name);
    let (clients, suppliers) = (
        asked.role == Some(Role::Client),
        asked.role == Some(Role::Supplier),
    );
    let skip = (page - 1) * PER_PAGE;
    let rows = db::query!(
        tx,
        "SELECT c.id, c.name, c.kind, c.client, c.supplier,
                CASE WHEN {changes} OR c.kind <> 'person' THEN c.tin END AS tin,
                c.tin IS NOT NULL AS tin_recorded, c.email, c.phone,
                count(*) OVER () AS total
         FROM contacts c
         WHERE c.deleted_at IS NULL
           AND ({kind}::text IS NULL OR c.kind = {kind})
           AND (NOT {clients} OR c.client) AND (NOT {suppliers} OR c.supplier)
           AND ({text}::text IS NULL
                OR strpos(lower(c.name), lower({text})) > 0
                OR EXISTS (SELECT 1 FROM contact_people p
                           WHERE p.contact_id = c.id AND strpos(lower(p.name), lower({text})) > 0)
                -- By the name of a duplicate that was merged into it (D-225).
                OR EXISTS (SELECT 1 FROM contacts m
                           WHERE m.merged_into = c.id AND m.erased_at IS NULL AND strpos(lower(m.name), lower({text})) > 0)
                -- A person's TIN is not to be found by trying numbers.
                OR (({changes} OR c.kind <> 'person') AND starts_with(rpad(c.tin, 14, '0'), {digits}::text)))
         ORDER BY lower(c.name), c.id
         LIMIT {PER_PAGE} OFFSET {skip}"
    )
    .select_as::<Listed>()
    .await?;
    let total = match rows.first() {
        Some(row) => row.total,
        None => 0,
    };
    Ok((rows, total))
}

/// A Contact to choose, by name.
#[derive(Debug, Serialize, db::FromRow)]
pub struct Choice {
    pub id: Ulid,
    pub name: String,
    pub kind: String,
}

/// The first Contacts whose name holds `text`, those that begin with it
/// first, for a form that asks for one (W6.2).
///
/// # Errors
///
/// Returns the database's error.
pub async fn choices(tx: &mut Transaction<'_>, text: &str) -> laravel::Result<Vec<Choice>> {
    db::query!(
        tx,
        "SELECT id, name, kind FROM contacts
         WHERE deleted_at IS NULL AND strpos(lower(name), lower({text})) > 0
         ORDER BY strpos(lower(name), lower({text})) > 1, lower(name), id
         LIMIT 10"
    )
    .select_as::<Choice>()
    .await
}

/// The Contact with the TIN or else the name that a paper gives, the digits
/// and the words as they stand there (W14.2, D-262). The TIN of a person is
/// compared only for someone who `changes` Contacts, as in the list.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn named_on_paper(
    tx: &mut Transaction<'_>,
    (name, digits): (Option<&str>, Option<&str>),
    changes: bool,
) -> laravel::Result<Option<Choice>> {
    db::query!(
        tx,
        "SELECT k.id, k.name, k.kind
         FROM (SELECT id, merged_into, name,
                      ({changes} OR kind <> 'person') AND rpad(tin, 14, '0') = rpad({digits}::text, 14, '0') AS same_tin
               FROM contacts) c
         JOIN contacts k ON k.id = coalesce(c.merged_into, c.id)
         WHERE k.deleted_at IS NULL AND (c.same_tin OR lower(c.name) = lower({name}::text))
         ORDER BY c.same_tin IS TRUE DESC, k.id
         LIMIT 1"
    )
    .select_one_as::<Choice>()
    .await
}

/// The name of the Contact `id`, a deleted one too, or of the one it was
/// merged into; none when the company has none.
///
/// # Errors
///
/// Returns the database's error.
pub async fn name_of(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<Option<String>> {
    db::query!(
        tx,
        "SELECT k.name FROM contacts c JOIN contacts k ON k.id = coalesce(c.merged_into, c.id) WHERE c.id = {id}"
    )
    .scalar()
    .await
}

/// One Contact, for its page.
#[derive(Debug, Serialize)]
pub struct Contact {
    pub id: Ulid,
    pub revision: i32,
    /// Its TIN is left out for someone who may not have it.
    #[serde(flatten)]
    pub card: Card,
    pub tin_recorded: bool,
    /// When it was added, in UTC, and by whom.
    pub added_at: String,
    pub added_by: Who,
    /// It came from a CSV file.
    pub imported: bool,
}

#[derive(db::FromRow)]
struct Row {
    revision: i32,
    name: String,
    kind: String,
    client: bool,
    supplier: bool,
    tin: Option<String>,
    address: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    #[db(json)]
    people: Vec<ContactPerson>,
    added_at: String,
    created_by: i64,
    adder: Option<String>,
    imported: bool,
}

/// The Contact `id`, unless it is deleted; its row is locked when it is
/// about to change.
async fn row(tx: &mut Transaction<'_>, id: Ulid, locked: bool) -> laravel::Result<Row> {
    if locked {
        db::query!(tx, "SELECT id FROM contacts WHERE id = {id} FOR UPDATE")
            .select()
            .await?;
    }
    let row = db::query!(
        tx,
        "SELECT c.revision, c.name, c.kind, c.client, c.supplier, c.tin, c.address, c.email, c.phone,
                coalesce((SELECT jsonb_agg(jsonb_build_object('name', p.name, 'job', p.job,
                                                              'email', p.email, 'phone', p.phone)
                                           ORDER BY p.place)
                          FROM contact_people p WHERE p.contact_id = c.id), '[]') AS people,
                to_char(c.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS added_at,
                c.created_by, u.name AS adder, c.import_batch IS NOT NULL AS imported
         FROM contacts c
         LEFT JOIN users u ON u.id = c.created_by
         WHERE c.id = {id} AND c.deleted_at IS NULL"
    )
    .select_as::<Row>()
    .await?
    .pop();
    match row {
        Some(row) => Ok(row),
        None => laravel::abort!(404),
    }
}

impl Row {
    fn card(self) -> laravel::Result<Card> {
        let kind = Kind::from_name(&self.kind)
            .ok_or_else(|| laravel::Error::msg(format!("unknown kind {}", self.kind)))?;
        Ok(Card {
            name: self.name,
            kind,
            client: self.client,
            supplier: self.supplier,
            tin: self.tin,
            address: self.address,
            email: self.email,
            phone: self.phone,
            people: self.people,
        })
    }
}

/// The Contact `id` for someone who works in the company; `changes`:
/// whether they may change it.
///
/// # Errors
///
/// Returns 404 for one that is deleted or not the company's, or the
/// database's error.
pub async fn find(tx: &mut Transaction<'_>, id: Ulid, changes: bool) -> laravel::Result<Contact> {
    let mut row = row(tx, id, false).await?;
    let (revision, imported) = (row.revision, row.imported);
    let added_at = std::mem::take(&mut row.added_at);
    let added_by = Who::new(Some(row.created_by), row.adder.take());
    let mut card = row.card()?;
    let tin_recorded = card.tin.is_some();
    if !changes && card.kind == Kind::Person {
        card.tin = None;
    }
    Ok(Contact {
        id,
        revision,
        card,
        tin_recorded,
        added_at,
        added_by,
        imported,
    })
}

#[derive(db::FromRow)]
struct MergedRow {
    id: Ulid,
    name: String,
    at: String,
    by: Option<String>,
    tin: Option<String>,
    address: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    people: Option<String>,
}

/// The duplicates merged into the Contact `id`, with what is recorded of
/// each, for its page (W14.13, D-225). `changes`: whether the reader may
/// change Contacts, and so be given a person's TIN.
///
/// # Errors
///
/// Returns the database's error.
pub async fn merged(
    tx: &mut Transaction<'_>,
    id: Ulid,
    changes: bool,
) -> laravel::Result<Vec<Merged>> {
    let rows = db::query!(
        tx,
        "SELECT c.id, c.name,
                to_char(c.deleted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
                u.name AS by,
                CASE WHEN {changes} OR c.kind <> 'person' THEN c.tin END AS tin, c.address, c.email, c.phone,
                (SELECT string_agg(concat_ws(', ', p.name, p.job, p.email, p.phone), '; ' ORDER BY p.place)
                 FROM contact_people p WHERE p.contact_id = c.id) AS people
         FROM contacts c
         LEFT JOIN users u ON u.id = c.deleted_by
         WHERE c.merged_into = {id} AND c.erased_at IS NULL
         ORDER BY lower(c.name), c.id"
    )
    .select_as::<MergedRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| Merged {
            id: row.id,
            name: row.name,
            at: row.at,
            by: row.by,
            details: merges::recorded([
                ("TIN", row.tin.as_deref().map(tin::formatted)),
                ("Address", row.address),
                ("Email", row.email),
                ("Phone", row.phone),
                ("Contact persons", row.people),
            ]),
        })
        .collect())
}

/// A name and TIN to look for among the Contacts, by a number of the
/// caller's own.
#[derive(Debug, Serialize)]
pub struct Wanted<'a> {
    pub row: i64,
    pub name: Option<&'a str>,
    pub tin: Option<&'a str>,
}

/// Where a name or TIN is already in use: by a Contact there is, or by an
/// earlier one among those asked about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Similar {
    pub row: i64,
    /// The Contact that has the same TIN, else the first earlier row.
    pub tin_of: Option<String>,
    pub tin_row: Option<i64>,
    pub name_of: Option<String>,
    pub name_row: Option<i64>,
}

/// Which of `wanted` share a name or TIN with a Contact other than
/// `except`, or with an earlier one of `wanted`. The head office is one TIN
/// whether its branch is written or not.
///
/// # Errors
///
/// Returns the database's error.
pub async fn similar(
    tx: &mut Transaction<'_>,
    wanted: &[Wanted<'_>],
    except: Option<Ulid>,
) -> laravel::Result<Vec<Similar>> {
    let wanted = serde_json::to_string(wanted)?;
    db::query!(
        tx,
        "WITH held AS MATERIALIZED (
             SELECT id, name, lower(name) AS by_name, rpad(tin, 14, '0') AS by_tin
             FROM contacts WHERE deleted_at IS NULL AND id IS DISTINCT FROM {except}
             UNION ALL
             -- What a duplicate was called or had is there under the one that
             -- was kept (D-225).
             SELECT k.id, k.name, lower(m.name), rpad(m.tin, 14, '0')
             FROM contacts m JOIN contacts k ON k.id = m.merged_into AND k.deleted_at IS NULL
             WHERE m.merged_into IS DISTINCT FROM {except} AND m.erased_at IS NULL
         ), names AS (SELECT DISTINCT ON (by_name) by_name, name FROM held ORDER BY by_name, id
         ), tins AS (
             SELECT DISTINCT ON (by_tin) by_tin, name FROM held WHERE by_tin IS NOT NULL ORDER BY by_tin, id
         ), sent AS (
             SELECT row, lower(name) AS by_name, rpad(tin, 14, '0') AS by_tin
             FROM jsonb_to_recordset({wanted}::jsonb) AS w(row bigint, name text, tin text)
         ), placed AS (
             SELECT row, by_name, by_tin,
                    CASE WHEN by_name IS NOT NULL THEN min(row) OVER (PARTITION BY by_name) END AS name_row,
                    CASE WHEN by_tin IS NOT NULL THEN min(row) OVER (PARTITION BY by_tin) END AS tin_row
             FROM sent
         )
         SELECT p.row, t.name AS tin_of, nullif(p.tin_row, p.row) AS tin_row,
                n.name AS name_of, nullif(p.name_row, p.row) AS name_row
         FROM placed p
         LEFT JOIN tins t ON t.by_tin = p.by_tin
         LEFT JOIN names n ON n.by_name = p.by_name
         WHERE t.name IS NOT NULL OR n.name IS NOT NULL OR p.tin_row < p.row OR p.name_row < p.row
         ORDER BY p.row"
    )
    .select_as::<Similar>()
    .await
}

/// Warn, under `already_there`, when a Contact other than `except` has this
/// name or TIN.
async fn warn_of_similar(
    tx: &mut Transaction<'_>,
    (name, tin): (Option<&str>, Option<&str>),
    except: Option<Ulid>,
) -> laravel::Result<()> {
    let wanted = [Wanted { row: 1, name, tin }];
    let Some(same) = similar(tx, &wanted, except).await?.pop() else {
        return Ok(());
    };
    let message = match (same.tin_of, same.name_of) {
        (Some(tin), Some(name)) if tin == name => {
            format!("There is already a Contact “{name}” with this name and TIN.")
        }
        (Some(tin), Some(name)) => {
            format!("There is already a Contact “{name}”, and “{tin}” has this TIN.")
        }
        (Some(tin), None) => format!("The Contact “{tin}” already has this TIN."),
        (None, Some(name)) => format!("There is already a Contact “{name}”."),
        (None, None) => return Ok(()),
    };
    invalid!(already_there => message);
}

/// Run `change` for someone who may change Contacts, and so Projects (W6.2).
/// Anyone else gets a 403 that says `refusal`, in the Security log once the
/// transaction has rolled back (D-148).
pub(crate) async fn changing<T>(
    company: Ulid,
    (actor, abilities): (i64, Abilities),
    refusal: &'static str,
    change: impl AsyncFnOnce(&mut Transaction<'_>) -> laravel::Result<T>,
) -> laravel::Result<T> {
    let mut refused = false;
    let changed = tenancy::within(company, async |tx| {
        if !may_change(tx, actor, abilities).await? {
            refused = true;
            laravel::abort!(403, refusal);
        }
        change(tx).await
    })
    .await;
    if refused {
        security::record_or_report(security::Event::AccessRefused {
            user: actor,
            company: Some(company),
            reason: security::Reason::FolderLevel(Level::Contribute),
        })
        .await;
    }
    changed
}

fn fitting(sent: &Sent<'_>) -> laravel::Result<Card> {
    let mut errors = InvalidInput::new();
    let card = checked(sent, &mut |field, message| {
        errors.add(field.to_owned(), message.to_owned());
    });
    card.ok_or_else(|| errors.into())
}

/// Add the Contact `sent` describes, done by `by`. Unless `anyway`, one
/// whose name or TIN another has gives a warning instead.
///
/// # Errors
///
/// 403 for someone who may not, a form error for what does not fit or is
/// already there, or the database's error.
pub async fn add(
    company: Ulid,
    by: (i64, Abilities),
    sent: &Sent<'_>,
    anyway: bool,
) -> laravel::Result<Ulid> {
    changing(company, by, NOT_YOURS, async |tx| {
        let card = fitting(sent)?;
        if !anyway {
            warn_of_similar(tx, (Some(&card.name), card.tin.as_deref()), None).await?;
        }
        let id = str::ulid();
        insert(tx, company, by.0, None, &[(id, &card)]).await?;
        let event = Event::ContactAdded {
            contact: id,
            card: &card,
        };
        activity::record(tx, company, Some(by.0), &event).await?;
        Ok(id)
    })
    .await
}

/// Write new Contacts, those of an import with its `batch`.
pub(crate) async fn insert(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    batch: Option<Ulid>,
    cards: &[(Ulid, &Card)],
) -> laravel::Result<()> {
    let rows = cards
        .iter()
        .map(|(id, card)| {
            let mut row = json!(card);
            row["id"] = json!(id);
            row
        })
        .collect::<Value>()
        .to_string();
    db::query!(
        tx,
        "INSERT INTO contacts (company_id, id, name, kind, client, supplier, tin, address, email, phone,
                               import_batch, created_by)
         SELECT {company}, c.id, c.name, c.kind, c.client, c.supplier, c.tin, c.address, c.email, c.phone,
                {batch}, {actor}
         FROM jsonb_to_recordset({rows}::jsonb)
              AS c(id text, name text, kind text, client boolean, supplier boolean, tin text,
                   address text, email text, phone text)"
    )
    .insert()
    .await?;
    let people: Vec<(Ulid, &[ContactPerson])> = cards
        .iter()
        .map(|(id, card)| (*id, card.people.as_slice()))
        .collect();
    insert_people(tx, company, &people).await
}

async fn insert_people(
    tx: &mut Transaction<'_>,
    company: Ulid,
    people: &[(Ulid, &[ContactPerson])],
) -> laravel::Result<()> {
    let rows = people
        .iter()
        .flat_map(|(contact, people)| {
            people.iter().enumerate().map(move |(index, person)| {
                let mut row = json!(person);
                row["id"] = json!(str::ulid());
                row["contact"] = json!(contact);
                row["place"] = json!(index + 1);
                row
            })
        })
        .collect::<Value>()
        .to_string();
    db::query!(
        tx,
        "INSERT INTO contact_people (company_id, id, contact_id, place, name, job, email, phone)
         SELECT {company}, p.id, p.contact, p.place, p.name, p.job, p.email, p.phone
         FROM jsonb_to_recordset({rows}::jsonb)
              AS p(id text, contact text, place smallint, name text, job text, email text, phone text)"
    )
    .insert()
    .await?;
    Ok(())
}

/// Change Contact `id` to what `sent` describes, from a page that showed
/// its `revision`. A save that changes nothing writes nothing.
///
/// # Errors
///
/// 403 for someone who may not, 404 for one that is deleted or not the
/// company's, a form error for what does not fit, is already there or comes
/// from an older page, or the database's error.
pub async fn change(
    company: Ulid,
    by: (i64, Abilities),
    id: Ulid,
    revision: i32,
    sent: &Sent<'_>,
    anyway: bool,
) -> laravel::Result<()> {
    changing(company, by, NOT_YOURS, async |tx| {
        let before = row(tx, id, true).await?;
        if before.revision != revision {
            invalid!(revision => STALE);
        }
        let (before, card) = (before.card()?, fitting(sent)?);
        let change = Change::between(&before, &card);
        if change.new.is_empty() {
            return Ok(());
        }
        if !anyway {
            // Only what is new can surprise them.
            let name = change.new.contains_key("name").then_some(card.name.as_str());
            let tin = card.tin.as_deref().filter(|_| change.new.contains_key("tin"));
            warn_of_similar(tx, (name, tin), Some(id)).await?;
        }
        let kind = card.kind.name();
        db::query!(
            tx,
            "UPDATE contacts
             SET name = {card.name}, kind = {kind}, client = {card.client}, supplier = {card.supplier},
                 tin = {card.tin}, address = {card.address}, email = {card.email}, phone = {card.phone},
                 revision = revision + 1, updated_at = now()
             WHERE id = {id}"
        )
        .update()
        .await?;
        if change.new.contains_key("people") {
            db::query!(tx, "DELETE FROM contact_people WHERE contact_id = {id}")
                .delete()
                .await?;
            insert_people(tx, company, &[(id, &card.people)]).await?;
        }
        let event = Event::ContactChanged {
            contact: id,
            change: &change,
        };
        activity::record(tx, company, Some(by.0), &event).await
    })
    .await
}

/// Take Contact `id` out of every list, or bring it back, done by the admin
/// `actor`. Gives its name.
///
/// # Errors
///
/// 404 for one that is not the company's, or is already deleted or not, or
/// the database's error.
pub async fn set_deleted(
    company: Ulid,
    actor: i64,
    id: Ulid,
    deleted: bool,
) -> laravel::Result<String> {
    tenancy::within(company, async |tx| {
        let name = db::query!(
            tx,
            "UPDATE contacts
             SET deleted_at = CASE WHEN {deleted} THEN now() END,
                 deleted_by = CASE WHEN {deleted} THEN {actor}::bigint END,
                 updated_at = now()
             WHERE id = {id} AND (deleted_at IS NULL) = {deleted} AND erased_at IS NULL AND merged_into IS NULL
             RETURNING name"
        )
        .select()
        .await?
        .pop();
        let Some(name) = name else {
            laravel::abort!(404)
        };
        let name: String = name.try_get("name")?;
        let event = Event::ContactDeleted {
            contact: id,
            name: &name,
            deleted,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(name)
    })
    .await
}

/// A deleted Contact, for the admins' list of them.
#[derive(Debug, Serialize, db::FromRow)]
pub struct Deleted {
    pub id: Ulid,
    pub name: String,
    pub kind: String,
    /// When, in UTC.
    pub at: String,
    /// None when they have left the company.
    pub by: Option<String>,
}

/// A Contact that names a person, for a report on them (W11.4, D-215).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Naming {
    pub id: Ulid,
    pub name: String,
    pub kind: String,
    pub deleted: bool,
    /// The person is among its contact persons, or in its own details.
    pub among_people: bool,
}

/// The Contacts, deleted ones too, that `naming` (`search::naming`) finds in
/// what they hold: for an admin, who may read all of it, a TIN too.
///
/// # Errors
///
/// Returns the database's error.
pub async fn naming(tx: &mut Transaction<'_>, naming: &str) -> laravel::Result<Vec<Naming>> {
    db::query!(
        tx,
        "WITH asked AS MATERIALIZED (
             SELECT word::tsquery AS word FROM jsonb_array_elements_text({naming}::jsonb) AS a (word)
         ), found AS (
             SELECT c.id, true AS own FROM contacts c WHERE EXISTS (SELECT 1 FROM asked a WHERE c.words @@ a.word)
             UNION ALL
             SELECT p.contact_id, false FROM contact_people p WHERE EXISTS (SELECT 1 FROM asked a WHERE p.words @@ a.word)
         ), one AS (
             -- The company said that these are one and the same (D-225).
             SELECT id, own FROM found
             UNION ALL
             SELECT o.id, true
             FROM (SELECT DISTINCT coalesce(c.merged_into, c.id) AS id FROM found f JOIN contacts c ON c.id = f.id WHERE f.own) k
             JOIN contacts o ON o.id = k.id OR o.merged_into = k.id
         )
         SELECT c.id, c.name, c.kind, c.deleted_at IS NOT NULL AS deleted, NOT f.own AS among_people
         FROM (SELECT id, bool_or(own) AS own FROM one GROUP BY id) f
         JOIN contacts c ON c.id = f.id AND c.erased_at IS NULL
         ORDER BY lower(c.name), c.id"
    )
    .select_as::<Naming>()
    .await
}

/// Erase deleted Contact `id` for good, on a person's request (W11.4,
/// D-215): nothing of who it was stays, here or in the Activity log. Links
/// and Projects that had it say "Erased Contact".
///
/// # Errors
///
/// 404 for one that is not in the list of deleted ones, or the database's
/// error.
pub(crate) async fn erase(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: Option<i64>,
    id: Ulid,
) -> laravel::Result<()> {
    let there = db::query!(
        tx,
        "SELECT id FROM contacts WHERE id = {id} AND deleted_at IS NOT NULL AND erased_at IS NULL FOR UPDATE"
    )
    .select()
    .await?;
    if there.is_empty() {
        laravel::abort!(404)
    }
    ledger::note(tx, company, Item::Contact(id), Category::Erasure).await?;
    db::query!(tx, "SELECT erase_contact({id})")
        .statement()
        .await?;
    activity::record(tx, company, actor, &Event::ContactErased { contact: id }).await?;
    Ok(())
}

/// Whether Contact `id` is there with who it is, after a restore from
/// backup; then it is marked as deleted, so that it can be erased again.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn delete_again(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<bool> {
    let there = db::query!(
        tx,
        "UPDATE contacts SET deleted_at = coalesce(deleted_at, now()), deleted_by = coalesce(deleted_by, created_by)
         WHERE id = {id} AND erased_at IS NULL
         RETURNING id"
    )
    .select()
    .await?;
    Ok(!there.is_empty())
}

/// The company's deleted Contacts, the latest first.
///
/// # Errors
///
/// Returns the database's error.
pub async fn deleted(tx: &mut Transaction<'_>) -> laravel::Result<Vec<Deleted>> {
    db::query!(
        tx,
        "SELECT c.id, c.name, c.kind,
                to_char(c.deleted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
                u.name AS by
         FROM contacts c
         LEFT JOIN users u ON u.id = c.deleted_by
         WHERE c.deleted_at IS NOT NULL AND c.erased_at IS NULL AND c.merged_into IS NULL
         ORDER BY c.deleted_at DESC, c.id DESC"
    )
    .select_as::<Deleted>()
    .await
}

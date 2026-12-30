//! What a company does when someone asks about their own personal data
//! (W11.4, D-215, RA 10173 s.16): a report of what it holds about them, and
//! erasing what may go.
//!
//! - **The report** ([`find`]) looks for a person's names, email, phone or
//!   TIN in every Document an admin can open, in Trash, Contacts, Projects,
//!   Folders, members and the Activity log, each by its own reader. What is
//!   in a Confidential folder closed to that admin is not in it, and nothing
//!   says whether there is any: the page always says who else to ask.
//! - **What was typed is kept nowhere** (D-067): it comes in the body of a
//!   request, and the log says only that a report was downloaded.
//! - **Erasing.** A Document goes from Trash, as before (D-155). A deleted
//!   Contact is erased with [`erase_contact`], and the details of chosen
//!   entries of the log with [`erase_details`]. The entry stays, with who did
//!   it and when, so the hash chain still verifies (D-061), and so does what
//!   it says of someone's rights. The ledger has each erasure, so that a
//!   restore from backup erases it again ([`erase_again`], D-199).
//!
//! What a company may refuse to erase, or must keep, is for the law and its
//! lawyer to say, never for this code.

use std::collections::{BTreeSet, HashMap, HashSet};

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde::Serialize;

use crate::access::{self, Gate, Level, Seen};
use crate::activity::{self, Event, Logged, Origin, Reader};
use crate::activity_list::{self, Item as Entry, in_manila};
use crate::holds::{self, Erased};
use crate::jobs::ClearExports;
use crate::ledger::{self, Item};
use crate::reentry::Reentered;
use crate::search::{self, Postgres};
use crate::trash::{self, Again, Category};
use crate::{
    comments, contacts, csv, exports, facts, portal, projects, requests, retention, scan_mail,
    sharing, tenancy, upload_links,
};

/// The most ways to write one person that a report looks for.
pub const MOST_NAMES: usize = 5;
/// The shortest and longest of them, in characters.
const LENGTH: std::ops::RangeInclusive<usize> = 3..=200;
/// The most Documents, and the most entries, one report holds.
pub const MOST: usize = 2000;
/// The most entries whose details are erased at once.
pub const MOST_AT_ONCE: usize = 200;

/// The names in `typed`, one on each line, each once.
///
/// # Errors
///
/// A validation error on `names`.
pub fn names(typed: &str) -> laravel::Result<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    for line in typed.lines() {
        let name = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    if names.is_empty() {
        invalid!(names => "Type the person's name.");
    }
    if names.len() > MOST_NAMES {
        invalid!(names => format!("Type at most {MOST_NAMES} lines."));
    }
    // Something to look for, not three dots.
    let fits = |name: &String| {
        LENGTH.contains(&name.chars().count())
            && name.chars().filter(|c| c.is_alphanumeric()).count() >= *LENGTH.start()
    };
    if !names.iter().all(fits) {
        invalid!(names => "Each line needs at least 3 letters or digits, and at most 200.");
    }
    Ok(names)
}

/// A Document that names the person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Document {
    pub id: Ulid,
    pub title: String,
    pub type_name: String,
    pub folder: String,
    /// When it was last opened and changed, in UTC: only for someone who
    /// manages its Folder, and none when it never was.
    pub opened_at: Option<String>,
    pub changed_at: Option<String>,
}

/// A person of the company who has the name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Member {
    pub id: i64,
    pub name: String,
    pub email: String,
}

/// A Folder with the name in its own, and where it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Folder {
    pub id: Ulid,
    pub path: String,
}

/// An entry of the Activity log, and whether its details can be erased.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Told {
    #[serde(flatten)]
    pub entry: Entry,
    pub erasable: bool,
}

/// What names the person, as far as the admin who asks may know.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Found {
    pub documents: Vec<Document>,
    pub trash: Vec<trash::Trashed>,
    pub contacts: Vec<contacts::Naming>,
    pub projects: Vec<projects::Naming>,
    pub folders: Vec<Folder>,
    pub members: Vec<Member>,
    /// Who has or had the client portal (W12.2, D-250).
    pub outside: Vec<portal::Naming>,
    /// What the Documents say of them, held or not (W14.12, D-222).
    pub facts: Vec<facts::Fact>,
    /// What people said of Documents (W10.6, D-230).
    pub comments: Vec<comments::Naming>,
    /// What someone is asked for in words, of requests still open (W10.3).
    pub requests: Vec<requests::Naming>,
    /// The legal holds whose name or reasons do (W11.2, D-235).
    pub holds: Vec<holds::Naming>,
    /// Why a Document is kept longer (W11.1, D-236).
    pub kept_longer: Vec<retention::Naming>,
    /// Whom a share link is for (W12.1, D-248).
    pub share_links: Vec<sharing::Naming>,
    /// Whom an upload link is for, or what it asks for (W12.3, D-254).
    pub upload_links: Vec<upload_links::Naming>,
    /// Addresses that send files by email (W10.4, D-256).
    pub mail_senders: Vec<scan_mail::Naming>,
    pub entries: Vec<Told>,
    /// There are more Documents, Facts, comments or entries than a report
    /// holds.
    pub more_documents: bool,
    pub more_facts: bool,
    pub more_comments: bool,
    pub more_entries: bool,
}

/// What the company holds that has one of `names` in it, for `reader`, an
/// admin.
///
/// # Errors
///
/// Returns the database's error.
pub async fn find(company: Ulid, reader: Reader, names: &[String]) -> laravel::Result<Found> {
    access::within(company, reader.user, async |tx, gate| {
        found(tx, gate, reader, names).await
    })
    .await
}

async fn found(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    reader: Reader,
    names: &[String],
) -> laravel::Result<Found> {
    let naming = search::naming(tx, names).await?;
    let seen = access::folders(tx, reader.user, Level::View).await?;
    let (documents, more_documents) = documents(tx, reader.user, names, &seen).await?;

    let mut in_trash = HashSet::new();
    for name in names {
        in_trash.extend(
            search::in_trash(tx, &Postgres, reader.user, name)
                .await?
                .unwrap_or_default(),
        );
    }
    let trash = trash::listed(tx, reader.user, reader.abilities, Some(&in_trash)).await?;

    let contacts = contacts::naming(tx, &naming).await?;
    let about: Vec<Ulid> = contacts.iter().map(|contact| contact.id).collect();
    let most = i64::try_from(MOST).unwrap_or(i64::MAX);
    let (facts, more_facts) =
        facts::naming(tx, gate, &naming, &activity::listed(&about), most).await?;
    let (comments, more_comments) = comments::naming(tx, reader.user, &naming, MOST).await?;
    let mut rows =
        activity::naming(tx, reader, &naming, &activity::listed(&about), MOST + 1).await?;
    let more_entries = rows.len() > MOST;
    rows.truncate(MOST);
    let erasable = erasable(tx, &rows).await?;
    let (known, _) = activity_list::names(tx, reader).await?;
    let entries = rows
        .into_iter()
        .map(|row| Told {
            erasable: erasable.contains(&row.id),
            entry: activity_list::item(row, &known, reader),
        })
        .collect();

    Ok(Found {
        documents,
        more_documents,
        trash: trash.items,
        contacts,
        projects: projects::naming(tx, &naming).await?,
        folders: folders(tx, &naming, seen).await?,
        members: members(tx, &naming).await?,
        outside: portal::naming(tx, &naming).await?,
        facts,
        more_facts,
        comments,
        more_comments,
        requests: requests::naming(tx, &naming, MOST).await?,
        holds: holds::naming(tx, &naming).await?,
        kept_longer: access::kept_longer_naming(tx, reader.user, &naming, most).await?,
        share_links: access::share_links_naming(tx, reader.user, &naming, most).await?,
        upload_links: upload_links::naming(tx, &naming, most).await?,
        mail_senders: scan_mail::naming(tx, &naming, most).await?,
        entries,
        more_entries,
    })
}

async fn documents(
    tx: &mut Transaction<'_>,
    user: i64,
    names: &[String],
    seen: &[Seen],
) -> laravel::Result<(Vec<Document>, bool)> {
    let paths: HashMap<Ulid, &str> = seen
        .iter()
        .map(|folder| (folder.id, folder.path.as_str()))
        .collect();
    let most = i64::try_from(MOST).unwrap_or(i64::MAX);
    let (mut documents, mut more): (Vec<Document>, bool) = (Vec::new(), false);
    let mut there = HashSet::new();
    for name in names {
        let (hits, total) = search::every(tx, &Postgres, user, name, most).await?;
        more |= total > most;
        for hit in hits.into_iter().filter(|hit| there.insert(hit.id)) {
            documents.push(Document {
                id: hit.id,
                title: hit.title,
                type_name: hit.type_name,
                folder: paths
                    .get(&hit.folder_id)
                    .copied()
                    .unwrap_or_default()
                    .to_owned(),
                opened_at: None,
                changed_at: None,
            });
        }
    }
    more |= documents.len() > MOST;
    documents.truncate(MOST);

    let ids: Vec<Ulid> = documents.iter().map(|document| document.id).collect();
    let mut times: HashMap<_, _> = activity::last_times(tx, user, &ids)
        .await?
        .into_iter()
        .map(|one| (one.document_id, (one.opened_at, one.changed_at)))
        .collect();
    for document in &mut documents {
        if let Some((opened, changed)) = times.remove(&document.id) {
            (document.opened_at, document.changed_at) = (opened, changed);
        }
    }
    documents.sort_by_cached_key(|document| (document.title.to_lowercase(), document.id));
    Ok((documents, more))
}

/// The Folders of `seen` that have the name themselves, not only one above.
async fn folders(
    tx: &mut Transaction<'_>,
    naming: &str,
    seen: Vec<Seen>,
) -> laravel::Result<Vec<Folder>> {
    let named = db::query!(
        tx,
        "SELECT f.id FROM folders f
         WHERE EXISTS (SELECT 1 FROM jsonb_array_elements_text({naming}::jsonb) AS a (word)
                       WHERE f.words @@ a.word::tsquery)"
    )
    .select_as::<(Ulid,)>()
    .await?;
    let named: HashSet<Ulid> = named.into_iter().map(|(id,)| id).collect();
    Ok(seen
        .into_iter()
        .filter(|folder| named.contains(&folder.id))
        .map(|folder| Folder {
            id: folder.id,
            path: folder.path,
        })
        .collect())
}

/// Who works in the company, or did and was deactivated.
async fn members(tx: &mut Transaction<'_>, naming: &str) -> laravel::Result<Vec<Member>> {
    db::query!(
        tx,
        "-- The words once for each member, and not for each name looked for.
         WITH w AS MATERIALIZED (
             SELECT u.id, u.name, u.email, words_of(concat_ws(' ', u.name, u.email)) AS words
             FROM memberships m /* deactivated_at: either */
             JOIN users u ON u.id = m.user_id
         )
         SELECT w.id, w.name, w.email FROM w
         WHERE EXISTS (SELECT 1 FROM jsonb_array_elements_text({naming}::jsonb) AS a (word)
                       WHERE w.words @@ a.word::tsquery)
         ORDER BY lower(w.name), w.id"
    )
    .select_as::<Member>()
    .await
}

/// Which of `rows` have details that can be erased. The database says of
/// which actions, and what a legal hold keeps (W11.2), and refuses the others.
async fn erasable(
    tx: &mut Transaction<'_>,
    rows: &[activity::Row],
) -> laravel::Result<HashSet<Ulid>> {
    let actions: BTreeSet<&str> = rows.iter().map(|row| row.action.as_str()).collect();
    let actions = serde_json::json!(actions);
    let can = db::query!(
        tx,
        "SELECT a.action FROM jsonb_array_elements_text({actions}::jsonb) AS a (action)
         WHERE details_can_be_erased(a.action)"
    )
    .select_as::<(String,)>()
    .await?;
    let can: HashSet<String> = can.into_iter().map(|(action,)| action).collect();
    let ids: Vec<Ulid> = rows.iter().map(|row| row.id).collect();
    let ids = activity::listed(&ids);
    let held = db::query!(
        tx,
        "SELECT e.id FROM unnest(string_to_array({ids}, ',')) AS e (id)
         WHERE EXISTS (SELECT 1 FROM holds WHERE released_at IS NULL)
           AND erasure_is_held('entry', ARRAY[e.id]::varchar[])"
    )
    .select_as::<(Ulid,)>()
    .await?;
    let held: HashSet<Ulid> = held.into_iter().map(|(id,)| id).collect();
    Ok(rows
        .iter()
        .filter(|row| row.payload.is_some() && can.contains(&row.action) && !held.contains(&row.id))
        .map(|row| row.id)
        .collect())
}

const COLUMNS: [&str; 6] = [
    "What",
    "Name",
    "Where",
    "Details",
    "Last changed, or when it happened (Asia/Manila)",
    "Last opened (Asia/Manila)",
];

/// The report as a CSV file to take away, once the log says that one was.
///
/// # Errors
///
/// A 503 when that cannot be written, or the database's error; then there is
/// no file.
pub async fn sheet(
    _reentered: &Reentered,
    company: Ulid,
    reader: Reader,
    names: &[String],
    origin: &Origin,
) -> laravel::Result<(String, Logged)> {
    let found = find(company, reader, names).await?;
    let word = tenancy::within(company, async |tx| projects::word(tx).await).await?;
    let logged = activity::record_personal_report(company, reader.user, origin).await?;
    Ok((written(found, &word.one), logged))
}

fn written(found: Found, project: &str) -> String {
    let mut lines: Vec<[String; 6]> = Vec::new();
    let mut add = |what: &str, name: String, place: String, details: String| {
        lines.push([
            what.to_owned(),
            name,
            place,
            details,
            String::new(),
            String::new(),
        ]);
    };
    let deleted = |deleted: bool| if deleted { "Deleted" } else { "" }.to_owned();
    for one in found.contacts {
        let mut details = deleted(one.deleted);
        if one.among_people {
            details += if details.is_empty() {
                "Among its people"
            } else {
                ", among its people"
            };
        }
        add("Contact", one.name, String::new(), details);
    }
    for one in found.projects {
        let name = one
            .code
            .map_or(one.name.clone(), |code| format!("{} ({code})", one.name));
        add(project, name, String::new(), deleted(one.deleted));
    }
    for one in found.folders {
        add("Folder", one.path, String::new(), String::new());
    }
    for one in found.members {
        add("Member", one.name, String::new(), one.email);
    }
    for one in found.outside {
        add("Outside the company", one.name, String::new(), one.email);
    }
    for one in found.facts {
        let source = one.sources.first();
        add(
            "Fact",
            format!("{}: {}", one.said.name, one.said.words()),
            source.map_or_else(String::new, |source| {
                format!(
                    "Page {} of v{} of {}",
                    source.page, source.number, source.title
                )
            }),
            one.closed_as.map_or_else(
                || format!("About {}", one.about.name),
                |_| format!("About {}, held no more", one.about.name),
            ),
        );
    }
    for one in found.comments {
        let said = format!("{}: {}", one.by, one.says);
        add("Comment", one.title, String::new(), said);
    }
    for one in found.requests {
        add("Request", one.name, String::new(), one.needed);
    }
    for one in found.holds {
        add("Legal hold", one.name, String::new(), one.reason);
    }
    for one in found.kept_longer {
        add("Kept longer", one.title, String::new(), one.reason);
    }
    for one in found.share_links {
        add(
            "Share link",
            one.title,
            String::new(),
            format!("For {}", one.for_whom),
        );
    }
    for one in found.upload_links {
        let name = one.for_whom.unwrap_or_default();
        let asked = one
            .needed
            .map_or(String::new(), |needed| format!("Asked for: {needed}"));
        add("Upload link", name, String::new(), asked);
    }
    for one in found.mail_senders {
        let approved = if one.approved {
            "Approved to send files. "
        } else {
            ""
        };
        let details = format!("{approved}Emails: {}", one.messages);
        add("Sender of files", one.email, String::new(), details);
    }
    for one in found.trash {
        let details = one
            .number
            .map_or(String::new(), |number| format!("v{number}"));
        add("In Trash", one.title, one.folder, details);
    }
    for one in found.documents {
        let time = |at: Option<String>| at.as_deref().map(in_manila).unwrap_or_default();
        lines.push([
            "Document".to_owned(),
            one.title,
            one.folder,
            one.type_name,
            time(one.changed_at),
            time(one.opened_at),
        ]);
    }
    for Told { entry, .. } in found.entries {
        let who = entry.told.who.unwrap_or_default();
        let mut details = vec![format!("{who} {}", entry.told.did).trim().to_owned()];
        details.extend(entry.told.changes.iter().map(activity_list::changed));
        details.extend(entry.told.notes);
        lines.push([
            "Activity log".to_owned(),
            entry.about.map_or_else(String::new, |about| about.name),
            String::new(),
            details.join("; "),
            in_manila(&entry.at),
            String::new(),
        ]);
    }
    let mut file = String::from(csv::MARK);
    file += &csv::line(COLUMNS.map(str::to_owned));
    for line in lines {
        file += &csv::line(line);
    }
    if found.more_documents || found.more_facts || found.more_entries {
        let more = format!(
            "There is more than one report holds ({MOST} of each). Look for less at a time."
        );
        file += &csv::line([more]);
    }
    file
}

/// Erase deleted Contact `id` for good, by the admin `actor`.
///
/// # Errors
///
/// 404 for one that is not deleted or not the company's, or the database's
/// error.
pub async fn erase_contact(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    id: Ulid,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        if holds::keeps(tx, Erased::Contact, id).await? {
            invalid!(contact => holds::ERASES_NOTHING);
        }
        contacts::erase(tx, company, Some(actor), id).await?;
        exports::withdraw(tx).await
    })
    .await?;
    clear_exports(company).await;
    Ok(())
}

/// What someone is told whose choice no longer fits what is there.
pub const CHANGED: &str = "Something changed meanwhile. Look for the person again.";

/// Erase the details of these entries, which `reader`, an admin, found.
///
/// # Errors
///
/// 404 when they may not see one of them; a validation error on `entries`
/// for none, too many, or one whose details stay; or the database's error.
pub async fn erase_details(
    _reentered: &Reentered,
    company: Ulid,
    reader: Reader,
    entries: &[Ulid],
) -> laravel::Result<usize> {
    let entries: Vec<Ulid> = entries
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if entries.is_empty() {
        invalid!(entries => "Choose at least one entry.");
    }
    if entries.len() > MOST_AT_ONCE {
        invalid!(entries => format!("Choose at most {MOST_AT_ONCE} entries at a time."));
    }
    tenancy::within(company, async |tx| {
        let rows = activity::these(tx, reader, &entries).await?;
        if rows.len() < entries.len() {
            laravel::abort!(404)
        }
        if erasable(tx, &rows).await?.len() < entries.len() {
            invalid!(entries => CHANGED);
        }
        blank(tx, company, &entries).await?;
        let event = Event::DetailsErased {
            entries: entries.len(),
        };
        activity::record(tx, company, Some(reader.user), &event).await?;
        exports::withdraw(tx).await
    })
    .await?;
    clear_exports(company).await;
    Ok(entries.len())
}

/// Erase the Fact `id`, which `reader`, an admin, found.
///
/// # Errors
///
/// 404 when they cannot read it, or the database's error.
pub async fn erase_fact(
    reentered: &Reentered,
    company: Ulid,
    reader: Reader,
    id: Ulid,
) -> laravel::Result<()> {
    facts::erase(reentered, company, reader, id).await?;
    clear_exports(company).await;
    Ok(())
}

async fn blank(tx: &mut Transaction<'_>, company: Ulid, entries: &[Ulid]) -> laravel::Result<()> {
    for entry in entries {
        ledger::note(tx, company, Item::Entry(*entry), Category::Erasure).await?;
    }
    let ids = activity::listed(entries);
    db::query!(
        tx,
        "SELECT erase_details(string_to_array({ids}, ',')::varchar[])"
    )
    .statement()
    .await?;
    Ok(())
}

/// The files of an export that was withdrawn go once this is sent; one that
/// cannot be sent is only reported, as the erasure is saved.
pub(crate) async fn clear_exports(company: Ulid) {
    let job = ClearExports {
        company_id: company,
    };
    if let Err(error) = job.dispatch().await {
        laravel::report(error);
    }
}

/// Erase what a restore from backup brought back (W7.4, D-199). For
/// `restore:finish` alone, before anyone signs in: nobody's rights are
/// asked.
///
/// # Errors
///
/// Returns the database's error.
pub async fn erase_again(company: Ulid, item: Item) -> laravel::Result<Again> {
    tenancy::within(company, async |tx| {
        tenancy::while_restoring(tx).await?;
        match item {
            Item::Contact(id) => {
                if !contacts::delete_again(tx, id).await? {
                    return Ok(Again::Gone);
                }
                contacts::erase(tx, company, None, id).await?;
            }
            Item::Entry(id) => {
                let there: Option<bool> = db::query!(
                    tx,
                    "SELECT EXISTS (SELECT 1 FROM activity_payloads
                                    WHERE entry_id = {id} AND redacted_at IS NULL)"
                )
                .scalar()
                .await?;
                if there != Some(true) {
                    return Ok(Again::Gone);
                }
                blank(tx, company, &[id]).await?;
                let event = Event::DetailsErased { entries: 1 };
                activity::record(tx, company, None, &event).await?;
            }
            Item::Fact(id) => {
                if !facts::erase_again(tx, company, id).await? {
                    return Ok(Again::Gone);
                }
            }
            Item::Comment(id) => {
                if !comments::delete_again(tx, company, id).await? {
                    return Ok(Again::Gone);
                }
            }
            _ => return Ok(Again::Stays),
        }
        Ok(Again::Deleted)
    })
    .await
}

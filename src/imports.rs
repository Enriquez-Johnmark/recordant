//! Importing many files at once (W15.4, D-220): a folder on an admin's
//! computer, or ZIP files, with a CSV file of details if they have one.
//!
//! - The browser reads the folder or the ZIP and sends each file as an
//!   ordinary upload, so our servers unpack nothing and every file gets every
//!   check. They are checked and read behind what people send themselves.
//! - What is asked for is planned as a whole first ([`check`]): everything
//!   wrong with the CSV file or the Folders is said before a file is sent.
//!   [`start`] plans it again, makes the Folders and keeps the plan.
//! - A file is filed directly once it passed ([`crate::attaching::file`]),
//!   and otherwise waits in the Inbox, is held or is refused, as any upload.
//! - An import that stopped halfway carries on with what was not sent.
//! - Only the admin who started it sees it and its report, whose paths may
//!   name Folders closed to others. It goes 90 days after its end ([`tidy`]).

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::{InvalidInput, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::access::{self, Level};
use crate::activity::{self, Event};
use crate::contact_import::cells;
use crate::csv;
use crate::details::{Sent, Standard};
use crate::document_types::{self, DocumentType, Field};
use crate::{attaching, folders, tenancy};

/// How many files one import may have.
pub const MOST_FILES: usize = 10_000;
/// How many Folders one import may make.
const MOST_FOLDERS: usize = 1_000;
/// The longest path of a file, and the longest name of a Folder.
const LONGEST_PATH: usize = 1_000;
const LONGEST_FOLDER: usize = 120;
/// How many problems are listed; the rest are counted.
const SHOWN: usize = 200;
/// The queue of the files of imports, which the worker empties after `scan`.
pub const LATER: &str = "scan-later";

/// The headings of the CSV file. A field of a Document type goes by its label.
pub const COLUMNS: [&str; 10] = [
    "File",
    "Title",
    "Document type",
    "Status",
    "Reference",
    "Document date",
    "Amount",
    "Currency",
    "Expiry date",
    "Event date",
];

/// Something changed between the check and the start.
pub const CHANGED: &str = "Something changed since these files were checked. Check them again.";
const NOT_OPEN: &str = "This import is over. Start another for what is missing.";
const SENT_ALREADY: &str = "This file was sent already.";
const OTHER_SIZE: &str = "This file is not the one that was chosen when the import started.";

/// What an admin wants to bring in.
pub struct Asked<'a> {
    pub folder: Option<Ulid>,
    /// For every file the CSV file gives none.
    pub document_type: Option<Ulid>,
    /// The path within what was chosen, and the size.
    pub files: Vec<(&'a str, i64)>,
    /// The text of the CSV file.
    pub details: Option<&'a str>,
    /// Dates with slashes start with the day, not the month.
    pub day_first: bool,
    /// The largest file we take.
    pub largest: i64,
}

/// Something that has to be put right before anything is imported.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// The row of the CSV file as a spreadsheet numbers it.
    pub row: Option<usize>,
    /// The column of it, or the file or folder it is about.
    pub place: String,
    pub message: String,
}

/// What an import will do, before it is started.
#[derive(Debug, Default, Serialize)]
pub struct Preview {
    /// The files that will be sent, and their size together.
    pub files: usize,
    pub bytes: i64,
    /// The Folders it makes, by their path inside the chosen one.
    pub folders: Vec<String>,
    pub new_folders: usize,
    /// The files that cannot be taken, with why.
    pub left_out: Vec<(String, &'static str)>,
    pub all_left_out: usize,
    /// How many files the CSV file says nothing about.
    pub without_details: usize,
    pub problems: Vec<Problem>,
    pub all_problems: usize,
}

/// The title and details of one file, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Typed {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    document_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    amount: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expiry_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    event_date: Option<String>,
    /// By the id of the type's field.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    details: BTreeMap<String, Option<String>>,
}

impl Typed {
    /// The details as a Document of `document_type` keeps them, or what is
    /// wrong with each, by its name.
    pub(crate) fn fitted(
        &self,
        document_type: &DocumentType,
    ) -> Result<(Standard, Value), InvalidInput> {
        let mut errors = InvalidInput::new();
        let sent = Sent {
            reference: Some(self.reference.as_deref()),
            document_date: Some(self.document_date.as_deref()),
            amount: Some(self.amount.as_deref()),
            currency: self.currency.as_deref(),
            expiry_date: Some(self.expiry_date.as_deref()),
            event_date: Some(self.event_date.as_deref()),
            // Set on the Document's page, once there is a reason to.
            review_date: None,
            sensitivity: Some(document_type.default_sensitivity),
            ..Sent::default()
        };
        let standard = Standard::default().with(sent, &mut errors);
        let details = document_types::revised(
            document_type,
            &serde_json::Map::new(),
            &self.details,
            &BTreeMap::new(),
            &mut errors,
        );
        if errors.is_empty() {
            Ok((standard, Value::Object(details)))
        } else {
            Err(errors)
        }
    }
}

/// The folders a file is in, from the top.
type Folders = Vec<String>;

/// The same whatever the capitals, as Folders side by side are told apart.
fn key(folders: &[String]) -> Folders {
    folders.iter().map(|name| name.to_lowercase()).collect()
}

struct File {
    path: String,
    size: i64,
    left_out: Option<&'static str>,
    folders: Folders,
    document_type: Ulid,
    file_as: String,
    typed: Typed,
}

#[derive(Default)]
struct Plan {
    files: Vec<File>,
    /// The Folders there already, and those to make, the higher ones first.
    there: HashMap<Folders, Ulid>,
    to_make: Vec<Folders>,
    without_details: usize,
    problems: Vec<Problem>,
}

impl Plan {
    fn problem(&mut self, row: Option<usize>, place: &str, message: impl Into<String>) {
        self.problems.push(Problem {
            row,
            place: place.to_owned(),
            message: message.into(),
        });
    }
}

/// The names in `path`, whichever way its separators lean. None when it is
/// no path inside a folder.
fn names(path: &str) -> Option<Folders> {
    let path = path.replace('\\', "/");
    let names: Folders = path
        .split('/')
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != ".")
        .map(str::to_owned)
        .collect();
    let fine = !names.is_empty() && !names.iter().any(|name| name == "..") && !path.contains('\0');
    fine.then_some(names)
}

/// Say what importing `asked` will do, and everything that is wrong with it.
/// Nothing is kept.
///
/// # Errors
///
/// 404 or 403 for a Folder the person does not manage; a form error under
/// `folder`, `document_type`, `files` or `details` for what cannot be planned
/// at all; or the database's error.
pub async fn check(company: Ulid, user: i64, asked: &Asked<'_>) -> laravel::Result<Preview> {
    let plan = access::within(company, user, async |tx, gate| {
        gate.folder(tx, chosen(asked)?, Level::Manage).await?;
        plan(tx, user, asked).await
    })
    .await?;
    let sent = || plan.files.iter().filter(|file| file.left_out.is_none());
    let left_out: Vec<(String, &'static str)> = plan
        .files
        .iter()
        .filter_map(|file| Some((file.path.clone(), file.left_out?)))
        .collect();
    Ok(Preview {
        files: sent().count(),
        bytes: sent().map(|file| file.size).sum(),
        folders: plan
            .to_make
            .iter()
            .take(SHOWN)
            .map(|folder| folder.join(" › "))
            .collect(),
        new_folders: plan.to_make.len(),
        all_left_out: left_out.len(),
        left_out: left_out.into_iter().take(SHOWN).collect(),
        without_details: plan.without_details,
        all_problems: plan.problems.len(),
        problems: plan.problems.into_iter().take(SHOWN).collect(),
    })
}

fn chosen(asked: &Asked<'_>) -> laravel::Result<Ulid> {
    match asked.folder {
        Some(folder) => Ok(folder),
        None => invalid!(folder => attaching::CHOOSE_FOLDER),
    }
}

async fn plan(tx: &mut Transaction<'_>, user: i64, asked: &Asked<'_>) -> laravel::Result<Plan> {
    if asked.files.is_empty() {
        invalid!(files => "There is no file in it.");
    }
    if asked.files.len() > MOST_FILES {
        invalid!(files => "That is more than 10,000 files. Import the folders in it one after another.");
    }
    let types = document_types::offered(tx).await?;
    let default = asked
        .document_type
        .and_then(|id| document_types::find(&types, id));
    let Some(default) = default else {
        invalid!(document_type => document_types::NOT_OFFERED);
    };

    let mut plan = Plan::default();
    let mut by_path: HashMap<String, usize> = HashMap::new();
    for &(path, size) in &asked.files {
        let shown: String = path.chars().take(200).collect();
        let Some(mut names) = names(path) else {
            plan.problem(
                None,
                &shown,
                "This is not the path of a file. Choose the folder again.",
            );
            continue;
        };
        let path = names.join("/");
        let name = names.pop().unwrap_or_default();
        if path.chars().count() > LONGEST_PATH || name.chars().count() > 255 {
            plan.problem(
                None,
                &shown,
                "The name of this file or its path is too long. Shorten it.",
            );
            continue;
        }
        if let Some(long) = names
            .iter()
            .find(|name| name.chars().count() > LONGEST_FOLDER)
        {
            plan.problem(
                None,
                long,
                "The name of a Folder can have 120 characters. Shorten it.",
            );
            continue;
        }
        // The first keeps the name, and what the CSV file says of it.
        let Entry::Vacant(free) = by_path.entry(path.to_lowercase()) else {
            plan.problem(
                None,
                &shown,
                "Two files have this name, but for the capitals. Rename one.",
            );
            continue;
        };
        free.insert(plan.files.len());
        plan.files.push(File {
            left_out: match size {
                ..=0 => Some("empty"),
                size if size > asked.largest => Some("too_large"),
                _ => None,
            },
            path,
            size,
            folders: names,
            document_type: default.id,
            file_as: default.files_as(&default.default_file_as).to_owned(),
            typed: Typed::default(),
        });
    }
    if let Some(text) = asked.details {
        with_details(
            &mut plan,
            (text, asked.day_first),
            (&types, default),
            &by_path,
        )?;
    }
    place(tx, user, asked, &mut plan).await?;
    Ok(plan)
}

/// What a heading of the CSV file stands for.
enum Column<'a> {
    /// One of [`COLUMNS`].
    Known(&'static str),
    /// The fields of that label, each of another type.
    Field(&'a str),
}

fn headings<'a>(row: &[String], types: &'a [DocumentType]) -> laravel::Result<Vec<Column<'a>>> {
    let mut found: Vec<Column<'a>> = Vec::new();
    let mut seen = BTreeSet::new();
    for heading in row {
        let heading = heading.split_whitespace().collect::<Vec<_>>().join(" ");
        let known = COLUMNS
            .into_iter()
            .find(|column| column.eq_ignore_ascii_case(&heading))
            .map(Column::Known);
        let field = || {
            fields(types)
                .find(|(_, field)| field.label.to_lowercase() == heading.to_lowercase())
                .map(|(_, field)| Column::Field(&field.label))
        };
        let Some(column) = known.or_else(field) else {
            let shown: String = heading.chars().take(60).collect();
            invalid!(details => if shown.is_empty() {
                "One of the headings in row 1 is empty. Name it, or remove the column.".to_owned()
            } else {
                format!("“{shown}” in row 1 is neither a heading from our list nor a field of a Document type. Rename or remove that column.")
            });
        };
        if !seen.insert(heading.to_lowercase()) {
            invalid!(details => format!("The heading “{heading}” is there twice."));
        }
        found.push(column);
    }
    if !found.iter().any(|one| matches!(one, Column::Known("File"))) {
        invalid!(details => "Row 1 must have the heading “File”, with the path of each file under it.");
    }
    Ok(found)
}

/// Of the types offered, whose retired fields are left out already.
fn fields(types: &[DocumentType]) -> impl Iterator<Item = (&DocumentType, &Field)> {
    types
        .iter()
        .flat_map(|one| one.fields.iter().map(move |field| (one, field)))
}

/// Give the files of `plan` what the CSV file says of them.
fn with_details(
    plan: &mut Plan,
    (text, day_first): (&str, bool),
    (types, default): (&[DocumentType], &DocumentType),
    by_path: &HashMap<String, usize>,
) -> laravel::Result<()> {
    let text = text.strip_prefix(csv::MARK).unwrap_or(text);
    let table = match cells(text) {
        Ok(table) => table,
        Err(row) => {
            invalid!(details => format!("A quotation mark that starts on row {row} is never closed."))
        }
    };
    let mut table = table.into_iter().enumerate();
    let first = table.next().map(|(_, row)| row).unwrap_or_default();
    let headings = headings(&first, types)?;
    let mut said: BTreeSet<usize> = BTreeSet::new();
    for (at, cells) in table {
        let row = Some(at + 1);
        if cells.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        if cells
            .iter()
            .skip(headings.len())
            .any(|cell| !cell.trim().is_empty())
        {
            plan.problem(row, "File", "This row has more cells than there are headings. Put text that has a comma in quotation marks.");
            continue;
        }
        let known = |column: &str| {
            headings
                .iter()
                .position(|one| matches!(one, Column::Known(name) if *name == column))
                .and_then(|at| cells.get(at))
                .map(|cell| cell.trim())
                .filter(|cell| !cell.is_empty())
        };
        let file = known("File")
            .and_then(names)
            .and_then(|names| by_path.get(&names.join("/").to_lowercase()));
        let Some(&file) = file else {
            plan.problem(row, "File", "There is no such file in what you chose. Write its path as in the list, such as 2024/Lease.pdf.");
            continue;
        };
        if !said.insert(file) {
            plan.problem(row, "File", "This file has a row above already.");
            continue;
        }
        let document_type = match known("Document type") {
            None => default,
            Some(name) => {
                let named = types
                    .iter()
                    .find(|one| one.name.to_lowercase() == name.to_lowercase());
                let Some(named) = named else {
                    plan.problem(row, "Document type", "There is no such Document type. Write its name as on the Document types page.");
                    continue;
                };
                named
            }
        };
        let file_as = match known("Status").map(str::to_lowercase).as_deref() {
            None => document_type.files_as(&document_type.default_file_as),
            Some("official") if document_type.needs_approval => {
                plan.problem(
                    row,
                    "Status",
                    format!(
                        "“{}” needs approval before it is Official. Write Draft, or leave the cell empty.",
                        document_type.name
                    ),
                );
                continue;
            }
            Some("official") => "official",
            Some("draft") => "draft",
            Some(_) => {
                plan.problem(row, "Status", "Write Official or Draft, or leave it empty.");
                continue;
            }
        };
        let text = |column| known(column).map(str::to_owned);
        let date = |column| known(column).map(|typed| iso(typed, day_first));
        let mut typed = Typed {
            title: text("Title"),
            reference: text("Reference"),
            document_date: date("Document date"),
            amount: text("Amount"),
            currency: known("Currency").map(str::to_uppercase),
            expiry_date: date("Expiry date"),
            event_date: date("Event date"),
            details: BTreeMap::new(),
        };
        for column in ["Title", "Reference"] {
            if known(column).is_some_and(|typed| typed.chars().count() > 255) {
                plan.problem(row, column, "Keep this to 255 characters.");
            }
        }
        for (heading, cell) in headings.iter().zip(&cells) {
            let (Column::Field(label), cell) = (heading, cell.trim()) else {
                continue;
            };
            if cell.is_empty() {
                continue;
            }
            let field = document_type
                .fields
                .iter()
                .find(|field| field.label.to_lowercase() == label.to_lowercase());
            let Some(field) = field else {
                plan.problem(
                    row,
                    label,
                    format!(
                        "“{}” has no such field. Leave the cell empty.",
                        document_type.name
                    ),
                );
                continue;
            };
            let value = match field.kind {
                document_types::Kind::Date => iso(cell, day_first),
                _ => cell.to_owned(),
            };
            typed.details.insert(field.id.to_string(), Some(value));
        }
        if let Err(errors) = typed.fitted(document_type) {
            for (name, message) in told(&errors) {
                let column = column_of(&name, document_type);
                // Of a date a form says only how we write it.
                let message = if message.contains("YYYY-MM-DD") {
                    not_a_date(day_first).to_owned()
                } else {
                    message
                };
                plan.problem(row, &column, message);
            }
        }
        let of = &mut plan.files[file];
        of.document_type = document_type.id;
        file_as.clone_into(&mut of.file_as);
        of.typed = typed;
    }
    plan.without_details = (plan.files.iter().enumerate())
        .filter(|(index, file)| file.left_out.is_none() && !said.contains(index))
        .count();
    Ok(())
}

/// Each message of `errors`, with the name it is under.
fn told(errors: &InvalidInput) -> Vec<(String, String)> {
    let all: BTreeMap<String, Vec<String>> = serde_json::to_value(errors)
        .and_then(serde_json::from_value)
        .unwrap_or_default();
    all.into_iter()
        .flat_map(|(name, messages)| messages.into_iter().map(move |one| (name.clone(), one)))
        .collect()
}

/// The heading of the column a detail is in.
fn column_of(name: &str, document_type: &DocumentType) -> String {
    let field = name.strip_prefix("details.").and_then(|id| {
        let mut fields = document_type.fields.iter();
        fields.find(|field| field.id.to_string() == id)
    });
    field.map_or_else(
        || {
            COLUMNS
                .into_iter()
                .find(|column| column.to_lowercase().replace(' ', "_") == name)
                .unwrap_or("File")
                .to_owned()
        },
        |field| field.label.clone(),
    )
}

/// What is said of a cell that is no date.
const fn not_a_date(day_first: bool) -> &'static str {
    if day_first {
        "Write the date as 31/12/2026 or 2026-12-31, from 1900 to 2100."
    } else {
        "Write the date as 12/31/2026 or 2026-12-31, from 1900 to 2100. If your dates start with the day, tick that under the CSV file."
    }
}

/// The title of a file whose row gives none: its name without the ending. An
/// ending has a letter, so that "Plan v1.2" stays whole.
pub(crate) fn title_of(filename: &str) -> &str {
    let is_ending = |ending: &str| {
        (1..=5).contains(&ending.len())
            && ending.bytes().all(|one| one.is_ascii_alphanumeric())
            && ending.bytes().any(|one| one.is_ascii_alphabetic())
    };
    match filename.rsplit_once('.') {
        Some((name, ending)) if !name.trim().is_empty() && is_ending(ending) => name.trim_end(),
        _ => filename,
    }
}

/// A date as a spreadsheet writes it, 12/31/2026, the way we do. Anything
/// else stays, for the check to refuse.
fn iso(typed: &str, day_first: bool) -> String {
    let parts: Vec<&str> = typed.split('/').map(str::trim).collect();
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|one| one.is_ascii_digit());
    match parts[..] {
        [a, b, year]
            if digits(a)
                && digits(b)
                && a.len() <= 2
                && b.len() <= 2
                && year.len() == 4
                && digits(year) =>
        {
            let (month, day) = if day_first { (b, a) } else { (a, b) };
            format!("{year}-{month:0>2}-{day:0>2}")
        }
        _ => typed.to_owned(),
    }
}

#[derive(db::FromRow)]
struct There {
    id: Ulid,
    parent_id: Option<Ulid>,
    name: String,
}

/// Find the Folders of the files of `plan` in the chosen one, and which have
/// to be made.
async fn place(
    tx: &mut Transaction<'_>,
    user: i64,
    asked: &Asked<'_>,
    plan: &mut Plan,
) -> laravel::Result<()> {
    let there = db::query!(tx, "SELECT id, parent_id, name FROM folders ORDER BY id")
        .select_as::<There>()
        .await?;
    let inside: HashMap<(Ulid, String), Ulid> = there
        .into_iter()
        .filter_map(|one| Some(((one.parent_id?, one.name.to_lowercase()), one.id)))
        .collect();
    let levels: HashMap<Ulid, Level> = access::folders(tx, user, Level::View)
        .await?
        .into_iter()
        .map(|seen| (seen.id, seen.level))
        .collect();
    let holds = |folder: &Ulid, needs| levels.get(folder).is_some_and(|level| *level >= needs);

    plan.there.insert(Vec::new(), chosen(asked)?);
    let mut wanted: BTreeMap<Folders, Folders> = BTreeMap::new();
    for file in &plan.files {
        for many in 1..=file.folders.len() {
            let folder = &file.folders[..many];
            wanted.entry(key(folder)).or_insert_with(|| folder.to_vec());
        }
    }
    // One above comes before those in it, as a shorter list sorts first.
    for (key, folder) in wanted {
        let shown = folder.join(" › ");
        let Some((name, above)) = key.split_last() else {
            continue;
        };
        let above = plan.there.get(above).copied();
        let found = above.and_then(|above| inside.get(&(above, name.clone())));
        match (found, above) {
            (Some(found), _) if holds(found, Level::Contribute) => {
                plan.there.insert(key, *found);
            }
            (Some(_), _) => {
                plan.problem(None, &shown, "A Folder of this name is there already, and you can't file in it. Rename yours.");
            }
            (None, Some(above)) if !holds(&above, Level::Manage) => {
                plan.problem(
                    None,
                    &shown,
                    "You can't make a Folder there. Ask someone who manages the Folder above it.",
                );
            }
            (None, _) => plan.to_make.push(folder),
        }
    }
    if plan.to_make.len() > MOST_FOLDERS {
        invalid!(files => "It would make more than 1,000 Folders. Import the folders in it one after another.");
    }
    Ok(())
}

/// Start importing `asked`: make its Folders and keep what goes where. The
/// browser then sends the files ([`to_send`]). Gives the import's id.
///
/// # Errors
///
/// As [`check`], and a form error under `files` when anything is wrong with
/// it: then nothing is made.
pub async fn start(company: Ulid, user: i64, asked: &Asked<'_>) -> laravel::Result<Ulid> {
    let import = str::ulid();
    access::within(company, user, async |tx, gate| {
        let top = chosen(asked)?;
        folders::take_turns(tx, company).await?;
        access::keep_folder(tx, top).await?;
        gate.folder(tx, top, Level::Manage).await?;
        let mut plan = plan(tx, user, asked).await?;
        if !plan.problems.is_empty() || plan.files.iter().all(|file| file.left_out.is_some()) {
            invalid!(files => CHANGED);
        }
        let made = plan.to_make.len();
        for folder in std::mem::take(&mut plan.to_make) {
            let above = key(&folder[..folder.len() - 1]);
            let (Some(above), Some(name)) = (plan.there.get(&above).copied(), folder.last()) else {
                continue;
            };
            let id = folders::insert(tx, company, user, Some(above), name).await?;
            plan.there.insert(key(&folder), id);
        }
        db::query!(
            tx,
            "INSERT INTO imports (company_id, id, started_by, folder_id) VALUES ({company}, {import}, {user}, {top})"
        )
        .insert()
        .await?;
        let rows: Vec<Value> = plan
            .files
            .iter()
            .enumerate()
            .map(|(at, file)| {
                json!({
                    "number": at + 1,
                    "path": file.path,
                    "size_bytes": file.size.max(0),
                    "left_out": file.left_out,
                    "folder_id": plan.there.get(&key(&file.folders)),
                    "document_type_id": file.document_type,
                    "file_as": file.file_as,
                    "typed": file.typed,
                })
            })
            .collect();
        let rows = Value::Array(rows);
        db::query!(
            tx,
            "INSERT INTO import_files (company_id, import_id, number, path, size_bytes, left_out, folder_id,
                                       document_type_id, file_as, typed)
             SELECT {company}, {import}, r.number, r.path, r.size_bytes, r.left_out, r.folder_id,
                    r.document_type_id, r.file_as, r.typed
             FROM jsonb_to_recordset({rows}::jsonb) AS r(number bigint, path text, size_bytes bigint, left_out text,
                  folder_id text, document_type_id text, file_as text, typed jsonb)"
        )
        .insert()
        .await?;
        let event = Event::ImportStarted {
            folder: top,
            import,
            files: plan.files.len(),
            folders: made,
        };
        activity::record(tx, company, Some(user), &event).await
    })
    .await?;
    Ok(import)
}

/// A file the browser still has to send.
#[derive(Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct ToSend {
    pub number: i64,
    pub path: String,
    pub size: i64,
}

/// The files of `import` that are not sent, for `user` who started it.
///
/// # Errors
///
/// 404 for an import that is not theirs, or the database's error.
pub async fn to_send(company: Ulid, user: i64, import: Ulid) -> laravel::Result<Vec<ToSend>> {
    tenancy::within(company, async |tx| {
        if ended(tx, user, import).await? {
            return Ok(Vec::new());
        }
        db::query!(
            tx,
            "SELECT f.number, f.path, f.size_bytes AS size FROM import_files f
             LEFT JOIN uploads u ON u.company_id = f.company_id AND u.id = f.upload_id
             WHERE f.import_id = {import} AND f.left_out IS NULL AND (u.id IS NULL OR u.status = 'uploading')
             ORDER BY f.number"
        )
        .select_as::<ToSend>()
        .await
    })
    .await
}

/// Whether `import` is over. 404 when it is not `user`'s.
async fn ended(tx: &mut Transaction<'_>, user: i64, import: Ulid) -> laravel::Result<bool> {
    let ended: Option<bool> = db::query!(
        tx,
        "SELECT ended_at IS NOT NULL FROM imports WHERE id = {import} AND started_by = {user}"
    )
    .scalar()
    .await?;
    match ended {
        Some(ended) => Ok(ended),
        None => laravel::abort!(404),
    }
}

/// What file `number` of `import` is called, for its upload of `size` bytes.
///
/// # Errors
///
/// 404 for an import that is not `user`'s or has no such file, a form error
/// under `size` when it is not to be sent, or the database's error.
pub async fn named(
    tx: &mut Transaction<'_>,
    user: i64,
    (import, number): (Ulid, i64),
    size: i64,
) -> laravel::Result<String> {
    if ended(tx, user, import).await? {
        invalid!(size => NOT_OPEN);
    }
    let file = db::query!(
        tx,
        "SELECT number, path, size_bytes AS size FROM import_files
         WHERE import_id = {import} AND number = {number} AND left_out IS NULL"
    )
    .select_one_as::<ToSend>()
    .await?;
    let Some(file) = file else {
        laravel::abort!(404)
    };
    if file.size != size {
        invalid!(size => OTHER_SIZE);
    }
    let name = file.path.rsplit('/').next().unwrap_or_default();
    Ok(name.to_owned())
}

/// `upload` is that of file `number` of `import`, which [`named`] gave.
///
/// # Errors
///
/// A form error under `size` when it was sent already, or the database's.
pub async fn keep(
    tx: &mut Transaction<'_>,
    company: Ulid,
    (import, number): (Ulid, i64),
    upload: Ulid,
) -> laravel::Result<()> {
    let kept = db::query!(
        tx,
        "UPDATE import_files f SET upload_id = {upload}
         WHERE f.import_id = {import} AND f.number = {number} AND NOT EXISTS (
             SELECT 1 FROM uploads u
             WHERE u.company_id = f.company_id AND u.id = f.upload_id AND u.status <> 'uploading')"
    )
    .update()
    .await?;
    if kept == 0 {
        invalid!(size => SENT_ALREADY);
    }
    // Whether it still fits is asked when it is filed: nothing stops an
    // import halfway.
    db::query!(
        tx,
        "INSERT INTO upload_attachments (company_id, upload_id, document_type_id, folder_id)
         SELECT {company}, {upload}, document_type_id, folder_id FROM import_files
         WHERE import_id = {import} AND number = {number}"
    )
    .insert()
    .await?;
    Ok(())
}

/// Whether `upload` is a file of an import: then it waits behind what people
/// send themselves.
///
/// # Errors
///
/// Returns the database's error.
pub async fn brings(tx: &mut Transaction<'_>, upload: Ulid) -> laravel::Result<bool> {
    let number: Option<i64> = db::query!(
        tx,
        "SELECT number FROM import_files WHERE upload_id = {upload}"
    )
    .scalar()
    .await?;
    Ok(number.is_some())
}

/// Stop `import`: what was not sent stays out.
///
/// # Errors
///
/// 404 for an import that is not `user`'s, or the database's error.
pub async fn stop(company: Ulid, user: i64, import: Ulid) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        if ended(tx, user, import).await? {
            return Ok(());
        }
        let not_sent: Option<i64> = db::query!(
            tx,
            "SELECT count(*) FROM import_results WHERE import_id = {import} AND state = 'to_send'"
        )
        .scalar()
        .await?;
        let folder: Option<Option<Ulid>> = db::query!(
            tx,
            "UPDATE imports SET ended_at = now() WHERE id = {import} RETURNING folder_id"
        )
        .scalar()
        .await?;
        let event = Event::ImportStopped {
            folder: folder.flatten(),
            import,
            not_sent: not_sent.unwrap_or(0),
        };
        activity::record(tx, company, Some(user), &event).await
    })
    .await
}

/// An import, as its page shows it.
#[derive(Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Import {
    pub id: Ulid,
    /// In UTC (`2026-12-28T09:00:00Z`).
    pub started_at: String,
    pub folder_id: Option<Ulid>,
    /// Someone may still send what is missing.
    pub open: bool,
    pub files: i64,
    pub to_send: i64,
    pub not_sent: i64,
    pub left_out: i64,
    pub checking: i64,
    pub held: i64,
    pub refused: i64,
    pub inbox: i64,
    pub filed: i64,
}

/// An import in the list of them: whether something is still to be done.
#[derive(Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Listed {
    pub id: Ulid,
    /// In UTC (`2026-12-28T09:00:00Z`).
    pub started_at: String,
    pub folder_id: Option<Ulid>,
    pub open: bool,
    pub files: i64,
    pub to_send: i64,
    pub checking: i64,
}

/// `user`'s newest imports. Someone who moves a whole archive has half a
/// million files here, so only those of an open import are looked at.
///
/// # Errors
///
/// Returns the database's error.
pub async fn list(tx: &mut Transaction<'_>, user: i64) -> laravel::Result<Vec<Listed>> {
    db::query!(
        tx,
        "SELECT i.id, to_char(i.started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS started_at,
                i.folder_id, i.ended_at IS NULL AS open,
                (SELECT count(*) FROM import_files f WHERE f.company_id = i.company_id AND f.import_id = i.id) AS files,
                coalesce(n.to_send, 0) AS to_send, coalesce(n.checking, 0) AS checking
         FROM (SELECT * FROM imports m
               WHERE m.started_by = {user}
                 AND EXISTS (SELECT 1 FROM import_files f WHERE f.company_id = m.company_id AND f.import_id = m.id)
               ORDER BY m.started_at DESC, m.id DESC LIMIT 50) i
         LEFT JOIN LATERAL (
             SELECT count(*) FILTER (WHERE f.left_out IS NULL AND (u.id IS NULL OR u.status = 'uploading')) AS to_send,
                    count(*) FILTER (WHERE u.status = 'quarantined') AS checking
             FROM import_files f
             LEFT JOIN uploads u ON u.company_id = f.company_id AND u.id = f.upload_id
             WHERE f.company_id = i.company_id AND f.import_id = i.id) n ON i.ended_at IS NULL
         ORDER BY i.started_at DESC, i.id DESC"
    )
    .select_as::<Listed>()
    .await
}

/// `user`'s import `one`, or none.
///
/// # Errors
///
/// Returns the database's error.
pub async fn of(tx: &mut Transaction<'_>, user: i64, one: Ulid) -> laravel::Result<Option<Import>> {
    Ok(db::query!(
        tx,
        "SELECT i.id, to_char(i.started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS started_at,
                i.folder_id, i.ended_at IS NULL AS open, count(*) AS files,
                count(*) FILTER (WHERE r.state = 'to_send') AS to_send,
                count(*) FILTER (WHERE r.state = 'not_sent') AS not_sent,
                count(*) FILTER (WHERE r.state = 'left_out') AS left_out,
                count(*) FILTER (WHERE r.state = 'checking') AS checking,
                count(*) FILTER (WHERE r.state = 'held') AS held,
                count(*) FILTER (WHERE r.state = 'refused') AS refused,
                count(*) FILTER (WHERE r.state = 'inbox') AS inbox,
                count(*) FILTER (WHERE r.state IN ('filed', 'put_aside')) AS filed
         FROM imports i
         JOIN import_results r ON r.company_id = i.company_id AND r.import_id = i.id
         WHERE i.started_by = {user} AND i.id = {one}
         GROUP BY i.company_id, i.id"
    )
    .select_as::<Import>()
    .await?
    .pop())
}

/// What became of one file.
#[derive(Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Became {
    pub number: i64,
    pub path: String,
    /// `to_send`, `not_sent`, `left_out`, `checking`, `held`, `refused`,
    /// `inbox`, `put_aside` or `filed`.
    pub state: String,
    /// Why it was refused, is held or was left out.
    pub reason: Option<String>,
    /// The Document it is.
    pub document: Option<Ulid>,
}

/// What became of the files of `import`: of all of them or, with `most`, of
/// those that are not filed and at most as many.
///
/// # Errors
///
/// 404 for an import that is not `user`'s, or the database's error.
pub async fn report(
    tx: &mut Transaction<'_>,
    user: i64,
    import: Ulid,
    most: Option<i64>,
) -> laravel::Result<Vec<Became>> {
    ended(tx, user, import).await?;
    db::query!(
        tx,
        "SELECT number, path, state, reason, document_id AS document FROM import_results
         WHERE import_id = {import}
           AND ({most}::bigint IS NULL OR state IN ('left_out', 'not_sent', 'held', 'refused', 'inbox'))
         ORDER BY number LIMIT {most}"
    )
    .select_as::<Became>()
    .await
}

/// The report as a CSV file.
#[must_use]
pub fn written(files: &[Became]) -> String {
    let mut text = csv::MARK.to_owned();
    text += &csv::line(["File", "Result", "Why"].map(str::to_owned));
    for file in files {
        let result = match file.state.as_str() {
            "filed" => "Filed",
            "inbox" => "Waits in the Inbox",
            "put_aside" => "The Document that was there is used",
            "held" => "Waits for an admin",
            "refused" => "Refused",
            "checking" => "Being checked",
            "left_out" => "Left out",
            "not_sent" => "Not sent",
            _ => "Still to be sent",
        };
        let why = match file.reason.as_deref() {
            Some("empty") => "The file is empty.",
            Some("too_large") => "The file is too large.",
            why => why.unwrap_or_default(),
        };
        text += &csv::line([file.path.clone(), result.to_owned(), why.to_owned()]);
    }
    text
}

/// Every night, on the worker: end the imports of `company` that are done or
/// that nobody carried on with for 30 days, and remove reports 90 days old.
///
/// # Errors
///
/// Returns the database's error.
pub async fn tidy(company: Ulid) -> laravel::Result<()> {
    tenancy::within_for_worker(company, async |tx| {
        db::query!(
            tx,
            "UPDATE imports i SET ended_at = now()
             WHERE i.ended_at IS NULL AND (i.started_at < now() - interval '30 days' OR NOT EXISTS (
                 SELECT 1 FROM import_files f
                 LEFT JOIN uploads u ON u.company_id = f.company_id AND u.id = f.upload_id
                 WHERE f.company_id = i.company_id AND f.import_id = i.id AND f.left_out IS NULL
                   AND (u.id IS NULL OR u.status IN ('uploading', 'quarantined', 'held'))))"
        )
        .update()
        .await?;
        db::query!(
            tx,
            "DELETE FROM imports WHERE ended_at < now() - interval '90 days'"
        )
        .delete()
        .await?;
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::{iso, names, title_of};

    #[test]
    fn a_title_is_the_name_without_its_ending() {
        for (name, title) in [
            ("Lease.pdf", "Lease"),
            ("Song.mp3", "Song"),
            ("Lease .PDF", "Lease"),
            ("Bill 2026.01.31.jpeg", "Bill 2026.01.31"),
            ("Plan v1.2", "Plan v1.2"),
            ("Minutes of Jan. 5", "Minutes of Jan. 5"),
            ("Letter to Mr. Santos", "Letter to Mr. Santos"),
            ("Notes.backup", "Notes.backup"),
            ("Notes.", "Notes."),
            (".pdf", ".pdf"),
            ("Lease", "Lease"),
        ] {
            assert_eq!(title_of(name), title);
        }
    }

    #[test]
    fn a_date_is_read_as_the_spreadsheet_wrote_it() {
        assert_eq!(iso("12/31/2026", false), "2026-12-31");
        assert_eq!(iso("31/12/2026", true), "2026-12-31");
        assert_eq!(iso("1/2/2026", false), "2026-01-02");
        assert_eq!(iso("1/2/2026", true), "2026-02-01");
        for other in ["2026-12-31", "12/31/26", "Dec 31", "1/2/3/2026", "a/2/2026"] {
            assert_eq!(iso(other, false), other);
        }
    }

    #[test]
    fn a_path_is_the_same_however_it_is_written() {
        let one = Some(vec!["2024".to_owned(), "Lease.pdf".to_owned()]);
        for path in [
            "2024/Lease.pdf",
            "2024\\Lease.pdf",
            "./2024/Lease.pdf",
            "/2024/ Lease.pdf",
        ] {
            assert_eq!(names(path), one, "{path}");
        }
        for path in ["", "/", "../Lease.pdf", "2024/../Lease.pdf", "a\0b"] {
            assert_eq!(names(path), None, "{path:?}");
        }
    }
}

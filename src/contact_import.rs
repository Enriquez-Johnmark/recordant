//! Importing Contacts from a CSV file (W6.1, D-163).
//!
//! The file is read twice and kept nowhere: once to say what is wrong with
//! it ([`check`]), and again when the admin imports it ([`import`]), which
//! repeats every check, because the Contacts may have changed meanwhile.
//! Everything goes in, in one transaction, or nothing does. An import only
//! adds: a row whose name or TIN is already there is skipped or added, as
//! the admin chose, and never changes the Contact that has it.
//!
//! Excel saves CSV files in UTF-8 or in Windows-1252, and does not say
//! which; what is not valid UTF-8 is read as the other, so "ñ" survives.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use laravel::db::Transaction;
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::Serialize;

use crate::activity::{self, Event};
use crate::contacts::{self, Card, Kind, Sent, SentPerson, Similar, Wanted};
use crate::tenancy;

/// How many Contacts one file may hold.
pub const MOST_ROWS: usize = 5_000;
/// How many of the Contacts found the preview shows.
const SAMPLE: usize = 20;

/// The file no longer passes, or something in it is now already there.
pub const CHANGED: &str = "Your Contacts changed since this file was checked. Check it again.";
/// Every row is already there, and those are to be skipped.
pub const NOTHING_NEW: &str = "Every Contact in this file is already there, so nothing was added.";

/// The columns a file may have, by their headings, in the template's order.
/// Only the first two must be there.
pub const COLUMNS: [&str; 12] = [
    "Name",
    "Kind",
    "Client",
    "Supplier",
    "TIN",
    "Address",
    "Email",
    "Phone",
    "Contact person",
    "Position",
    "Contact email",
    "Contact phone",
];

/// The column that holds a field of [`contacts::checked`].
fn column_of(field: &str) -> &'static str {
    match field {
        "kind" => "Kind",
        "tin" => "TIN",
        "address" => "Address",
        "email" => "Email",
        "phone" => "Phone",
        "people.0.name" => "Contact person",
        "people.0.job" => "Position",
        "people.0.email" => "Contact email",
        "people.0.phone" => "Contact phone",
        _ => "Name",
    }
}

/// Something in the file that has to be put right.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// The row as a spreadsheet numbers it; the headings are row 1.
    pub row: usize,
    pub column: &'static str,
    pub message: String,
}

/// A Contact found in the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Found {
    pub row: usize,
    #[serde(flatten)]
    pub card: Card,
}

/// A row whose name or TIN is already in use, by a Contact or by an earlier
/// row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AlreadyThere {
    pub name: String,
    #[serde(flatten)]
    pub same: Similar,
}

/// What a file holds, before anything is imported.
#[derive(Debug, Serialize)]
pub struct Preview {
    /// How many rows hold a Contact, good or not.
    pub rows: usize,
    pub problems: Vec<Problem>,
    pub already_there: Vec<AlreadyThere>,
    /// The first of the Contacts found.
    pub sample: Vec<Found>,
}

/// What to do with rows that are already there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Skip,
    AddAnyway,
}

/// Say what `file` holds and what is wrong with it, for someone working in
/// `company`. Nothing is kept.
///
/// # Errors
///
/// A form error under `file` when it cannot be read as Contacts at all, or
/// the database's error.
pub async fn check(company: Ulid, file: &[u8]) -> laravel::Result<Preview> {
    let read = read(file)?;
    let same = tenancy::within(company, async |tx| similar(tx, &read.found).await).await?;
    let names: HashMap<usize, &str> = read
        .found
        .iter()
        .map(|found| (found.row, found.card.name.as_str()))
        .collect();
    Ok(Preview {
        rows: read.rows,
        already_there: same
            .into_iter()
            .map(|same| AlreadyThere {
                name: usize::try_from(same.row)
                    .ok()
                    .and_then(|row| names.get(&row))
                    .map_or_else(String::new, |name| (*name).to_owned()),
                same,
            })
            .collect(),
        sample: read.found.iter().take(SAMPLE).cloned().collect(),
        problems: read.problems,
    })
}

/// Add every Contact in `file`, done by the admin `actor`; `choice` is for
/// the rows already there, and none was asked for when there were none.
/// Gives how many were added and how many skipped.
///
/// # Errors
///
/// A form error under `file` when anything in it is wrong, something is
/// already there and there is no `choice`, or nothing is left to add; or
/// the database's error. Nothing is added then.
pub async fn import(
    company: Ulid,
    actor: i64,
    file: &[u8],
    choice: Option<Choice>,
) -> laravel::Result<(usize, usize)> {
    let read = read(file)?;
    if !read.problems.is_empty() {
        invalid!(file => CHANGED);
    }
    tenancy::within(company, async |tx| {
        let same: HashSet<i64> = similar(tx, &read.found)
            .await?
            .into_iter()
            .map(|same| same.row)
            .collect();
        if !same.is_empty() && choice.is_none() {
            invalid!(file => CHANGED);
        }
        let skips = |found: &Found| {
            choice == Some(Choice::Skip)
                && i64::try_from(found.row).is_ok_and(|row| same.contains(&row))
        };
        let added: Vec<(Ulid, &Card)> = read
            .found
            .iter()
            .filter(|found| !skips(found))
            .map(|found| (str::ulid(), &found.card))
            .collect();
        if added.is_empty() {
            invalid!(file => NOTHING_NEW);
        }
        let batch = str::ulid();
        contacts::insert(tx, company, actor, Some(batch), &added).await?;
        let (contacts, skipped) = (added.len(), read.found.len() - added.len());
        let event = Event::ContactsImported {
            batch,
            contacts,
            skipped,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok((contacts, skipped))
    })
    .await
}

async fn similar(tx: &mut Transaction<'_>, found: &[Found]) -> laravel::Result<Vec<Similar>> {
    let wanted: Vec<Wanted<'_>> = found
        .iter()
        .map(|found| {
            Ok(Wanted {
                row: i64::try_from(found.row)?,
                name: Some(&found.card.name),
                tin: found.card.tin.as_deref(),
            })
        })
        .collect::<laravel::Result<_>>()?;
    contacts::similar(tx, &wanted, None).await
}

/// A file as it was read, before anything is looked up.
#[derive(Debug)]
pub struct Read {
    pub rows: usize,
    pub found: Vec<Found>,
    pub problems: Vec<Problem>,
}

/// The Contacts in `file` and what is wrong with the rest. It asks nothing
/// but the file, so it is also what is fuzzed (Q4, D-167).
///
/// # Errors
///
/// A form error under `file` when it cannot be read as Contacts at all.
pub fn read(file: &[u8]) -> laravel::Result<Read> {
    let text = decoded(file);
    if text.contains('\0') {
        invalid!(file => "This is not a CSV file. In Excel, use “Save as” and choose “CSV UTF-8”.");
    }
    let table = match cells(&text) {
        Ok(table) => table,
        Err(row) => {
            invalid!(file => format!("A quotation mark that starts on row {row} is never closed."))
        }
    };
    let mut table = table
        .into_iter()
        .enumerate()
        .map(|(index, row)| (index + 1, row));
    let headings = headings(table.next().map(|(_, row)| row).unwrap_or_default())?;

    let mut read = Read {
        rows: 0,
        found: Vec::new(),
        problems: Vec::new(),
    };
    for (row, cells) in table {
        // A row left empty in the spreadsheet is nobody.
        if cells.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        read.rows += 1;
        if read.rows > MOST_ROWS {
            invalid!(file => "The file has more than 5,000 Contacts. Split it, and import the parts one after another.");
        }
        let mut problem = |column: &'static str, message: &str| {
            read.problems.push(Problem {
                row,
                column,
                message: message.to_owned(),
            });
        };
        if cells
            .iter()
            .skip(headings.len())
            .any(|cell| !cell.trim().is_empty())
        {
            problem(
                "Name",
                "This row has more cells than there are headings. Put text that has a comma in quotation marks.",
            );
            continue;
        }
        let cell = |column: &str| {
            headings
                .iter()
                .position(|heading| *heading == column)
                .and_then(|index| cells.get(index))
                .map(|cell| cell.trim())
                .filter(|cell| !cell.is_empty())
        };
        let mut tick = |column: &'static str| match cell(column).map(str::to_lowercase).as_deref() {
            None | Some("no" | "n") => false,
            Some("yes" | "y") => true,
            Some(_) => {
                problem(column, "Write Yes or No, or leave it empty.");
                false
            }
        };
        let (client, supplier) = (tick("Client"), tick("Supplier"));
        let sent = Sent {
            name: cell("Name"),
            kind: cell("Kind").and_then(kind),
            client,
            supplier,
            tin: cell("TIN"),
            address: cell("Address"),
            email: cell("Email"),
            phone: cell("Phone"),
            people: vec![SentPerson {
                name: cell("Contact person"),
                job: cell("Position"),
                email: cell("Contact email"),
                phone: cell("Contact phone"),
            }],
        };
        let card = contacts::checked(&sent, &mut |field, message| {
            problem(column_of(field), message)
        });
        read.found.extend(card.map(|card| Found { row, card }));
    }
    if read.rows == 0 {
        invalid!(file => "The file has no Contacts under its headings.");
    }
    Ok(read)
}

/// The columns of the file, by its first row.
fn headings(row: Vec<String>) -> laravel::Result<Vec<&'static str>> {
    let mut known = Vec::new();
    for heading in row {
        let heading = heading.split_whitespace().collect::<Vec<_>>().join(" ");
        let Some(column) = COLUMNS
            .into_iter()
            .find(|column| column.eq_ignore_ascii_case(&heading))
        else {
            invalid!(file => if heading.is_empty() {
                "One of the headings in row 1 is empty. Name it as in the template, or remove the column.".to_owned()
            } else {
                format!("“{}” in row 1 is not a heading from the template. Rename or remove that column.", heading.chars().take(60).collect::<String>())
            });
        };
        if known.contains(&column) {
            invalid!(file => format!("The heading “{column}” is there twice."));
        }
        known.push(column);
    }
    if !known.contains(&"Name") || !known.contains(&"Kind") {
        invalid!(file => "Row 1 must have the headings “Name” and “Kind”, as in the template.");
    }
    Ok(known)
}

fn kind(text: &str) -> Option<Kind> {
    match text.to_lowercase().as_str() {
        "organisation" | "organization" => Some(Kind::Organisation),
        "person" => Some(Kind::Person),
        "government agency" | "agency" => Some(Kind::Agency),
        _ => None,
    }
}

fn decoded(file: &[u8]) -> Cow<'_, str> {
    let file = file.strip_prefix("\u{feff}".as_bytes()).unwrap_or(file);
    match std::str::from_utf8(file) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => {
            encoding_rs::WINDOWS_1252
                .decode_without_bom_handling(file)
                .0
        }
    }
}

/// The rows of a CSV text and their cells (RFC 4180), one for every row a
/// spreadsheet shows, so an empty line keeps its number. A quoted cell may
/// hold commas, line breaks and doubled quotation marks. When one is never
/// closed, the error is the row it starts on.
pub fn cells(text: &str) -> Result<Vec<Vec<String>>, usize> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted => {
                if chars.next_if_eq(&'"').is_some() {
                    cell.push('"');
                } else {
                    quoted = false;
                }
            }
            _ if quoted => cell.push(c),
            '"' if cell.is_empty() => quoted = true,
            ',' => row.push(std::mem::take(&mut cell)),
            '\r' | '\n' => {
                if c == '\r' {
                    chars.next_if_eq(&'\n');
                }
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            _ => cell.push(c),
        }
    }
    if quoted {
        return Err(rows.len() + 1);
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::{cells, decoded};

    #[test]
    fn cells_are_read_as_a_spreadsheet_shows_them() {
        let read = cells("a,\"b, c\",\"say \"\"hi\"\"\"\r\n\r\n,\"two\nlines\",\nlast");
        let rows = read.expect("closed quotes");
        assert_eq!(
            rows,
            [
                vec!["a", "b, c", "say \"hi\""],
                vec![""],
                vec!["", "two\nlines", ""],
                vec!["last"],
            ]
        );
        assert_eq!(cells("a\rb\r").map(|rows| rows.len()), Ok(2));
        assert_eq!(cells("a\nb,\"never\nclosed"), Err(2));
        assert_eq!(
            cells("5\" pipe,b"),
            Ok(vec![vec!["5\" pipe".to_owned(), "b".to_owned()]])
        );
    }

    #[test]
    fn both_encodings_excel_saves_are_read() {
        assert_eq!(decoded("Peña".as_bytes()), "Peña");
        assert_eq!(decoded("\u{feff}Peña".as_bytes()), "Peña");
        assert_eq!(decoded(b"Pe\xf1a \x96 \x93Co.\x94"), "Peña – “Co.”");
    }
}

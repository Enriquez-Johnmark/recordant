//! The evidence pack of one Version (W11.5, D-214): the Original file with
//! what helps to show where it came from and that it has not changed since,
//! as one ZIP file for a company's lawyer.
//!
//! - It is made while it is given and kept nowhere. The file is hashed as it
//!   goes out: one that is not what was stored breaks the pack off before its
//!   end, so that no program opens it.
//! - It holds the views and downloads of the Document, so whoever makes one
//!   manages its Folder, and their role downloads and exports (D-060). The
//!   handler asks the role; the rest is asked here, each time.
//! - What it says is in `src/evidence/`, for a lawyer to read as it is
//!   (CT-04). It never says that a court will admit anything (D-029).

use std::future::poll_fn;

use bytes::Bytes;
use laravel::db::{self, Transaction};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::stream::{Stream, stream};
use sha2::{Digest, Sha256};

use crate::access::{self, Gate, Level};
use crate::activity::{self, Access, DocumentEntry, Origin, Reader};
use crate::activity_list::{self, changed, in_manila};
use crate::activity_words::Who;
use crate::captures::Capture;
use crate::csv;
use crate::details::{self, Details, Paper, PaperOriginal};
use crate::export::safe_name;
use crate::reentry::Reentered;
use crate::serving::{self, NOT_AS_STORED, NOT_NOW};
use crate::splitting::Pages;
use crate::storage::Storage;
use crate::unlocking::{self, INFECTED};
use crate::zip::Zip;

/// The most entries of the Activity log in one, the newest. No Document has
/// anywhere near as many.
const MOST_ENTRIES: i64 = 100_000;

/// The session holds which Version its owner may fetch a pack of.
const OPENED: &str = "evidence_pack_opened";

/// What someone is told who did not type their password for it.
pub const ASK_FIRST: &str = "Make the evidence pack from the Document's page.";

/// Which Version, by its Document and number.
type Which = (Ulid, i32);

/// What is known of a Version and its file.
#[derive(db::FromRow)]
struct Facts {
    company: String,
    state: String,
    storage_key: String,
    sha256: String,
    filename: String,
    media_type: String,
    size_bytes: i64,
    digitally_signed: Option<bool>,
    signature_state: Option<String>,
    unchecked: Option<String>,
    added_by: Option<i64>,
    channel: Option<String>,
    sent_from: Option<String>,
    of_scan: Option<String>,
    scan_sha256: Option<String>,
    /// In UTC (`2026-12-22T09:00:00Z`).
    added_at: String,
    sound: bool,
    /// A copy without its password was checked for viruses (W14.7).
    unlocked: bool,
}

#[derive(db::FromRow)]
struct Check {
    at: String,
    outcome: String,
}

/// Let this session fetch the pack of `which`, now that its owner typed their
/// password: the browser cannot ask for one in the middle of a download.
///
/// # Errors
///
/// As [`give`].
pub async fn open(
    _reentered: &Reentered,
    session: &Session,
    (company, user): (Ulid, i64),
    which: Which,
) -> laravel::Result<()> {
    access::within(company, user, async |tx, gate| facts(tx, gate, which).await).await?;
    session.put(OPENED, named(which));
    Ok(())
}

fn named((document, number): Which) -> String {
    format!("{document}/{number}")
}

/// The pack of `which` for `reader`, and what it is called.
///
/// # Errors
///
/// As [`pack`], and 403 when they did not type their password for it in this
/// session.
pub async fn give(
    storage: &Storage,
    session: &Session,
    (company, reader): (Ulid, Reader),
    which: Which,
    origin: &Origin,
) -> laravel::Result<(
    String,
    impl Stream<Item = laravel::Result<Bytes>> + Send + use<>,
)> {
    access::within(company, reader.user, async |tx, gate| {
        facts(tx, gate, which).await
    })
    .await?;
    if session.get::<String>(OPENED) != Some(named(which)) {
        laravel::abort!(403, ASK_FIRST);
    }
    pack(storage, (company, reader), which, origin).await
}

/// The same for someone whose password was asked for, as [`give`] sees to.
///
/// # Errors
///
/// 404 when they cannot open the Document or it has no such Version, 403
/// when they do not manage its Folder; 503 when the file is not what was
/// stored (D-196), the log entry cannot be written or storage does not give
/// the file. A file that turns out different on its way is an error in the
/// stream, before the pack's end.
pub async fn pack(
    storage: &Storage,
    (company, reader): (Ulid, Reader),
    which: Which,
    origin: &Origin,
) -> laravel::Result<(
    String,
    impl Stream<Item = laravel::Result<Bytes>> + Send + use<>,
)> {
    let made_at = laravel::now().timestamp();
    let made = in_manila(&made_at.to_string());
    let (facts, title, texts) = access::within(company, reader.user, async |tx, gate| {
        let (facts, folder) = facts(tx, gate, which).await?;
        let details = details::read(tx, which.0, Level::Manage).await?;
        let texts = texts(tx, reader, which, (&facts, folder, &details), &made).await?;
        Ok((facts, details.title, texts))
    })
    .await?;
    let mut zip = Zip::new(made_at)?;
    let mut sums = String::new();
    for (name, text) in &texts {
        zip.start(name, true)?;
        zip.write(text.as_bytes())?;
        zip.end()?;
        sums += &format!("{}  {name}\n", hex::encode(Sha256::digest(text)));
    }
    let name = format!("original/{}", safe_name(&facts.filename));
    sums += &format!("{}  {name}\n", facts.sha256);
    zip.start(&name, false)?;

    // Opened first, so that a file storage cannot give leaves no entry that
    // says it was taken.
    let opened = match storage.open_original(&facts.storage_key).await {
        Ok(opened) => opened,
        Err(error) => {
            laravel::report(error);
            laravel::abort!(503, NOT_NOW);
        }
    };
    let logged = activity::record_access(
        company,
        reader.user,
        Access::EvidencePack,
        which.0,
        which.1,
        origin,
    )
    .await?;
    let pack = safe_name(&format!("{} v{} evidence pack.zip", title, which.1));
    Ok((pack, packed(zip, opened.give(logged), facts.sha256, sums)))
}

/// What is in `zip`, then the file it is open for, then the sums. Without an
/// end when the file is not the one with `sha256`.
fn packed(
    mut zip: Zip,
    file: impl Stream<Item = laravel::Result<Bytes>> + Send,
    sha256: String,
    sums: String,
) -> impl Stream<Item = laravel::Result<Bytes>> + Send {
    stream! {
        let mut file = std::pin::pin!(file);
        let mut hash = Sha256::new();
        let mut whole = true;
        while let Some(piece) = poll_fn(|cx| file.as_mut().poll_next(cx)).await {
            let added = piece.and_then(|piece| {
                hash.update(&piece);
                zip.write(&piece)?;
                Ok(Bytes::from(zip.take()))
            });
            whole = added.is_ok();
            yield added;
            if !whole {
                break;
            }
        }
        if whole {
            yield if hex::encode(hash.finalize()) == sha256 {
                end(&mut zip, &sums).map(Bytes::from)
            } else {
                Err(laravel::Error::msg("a file in an evidence pack is not what was stored"))
            };
        }
    }
}

fn end(zip: &mut Zip, sums: &str) -> laravel::Result<Vec<u8>> {
    zip.end()?;
    zip.start("SHA256SUMS", true)?;
    zip.write(sums.as_bytes())?;
    zip.end()?;
    zip.finish()?;
    Ok(zip.take())
}

/// What is known of `which`, for someone who manages its Folder, and that
/// Folder.
async fn facts(
    tx: &mut Transaction<'_>,
    gate: &mut Gate,
    (document, number): Which,
) -> laravel::Result<(Facts, Ulid)> {
    let folder = gate.document(tx, document, Level::Manage).await?;
    let facts = db::query!(
        tx,
        "SELECT c.name AS company, s.state,
                o.storage_key, o.sha256, o.filename, o.media_type, o.size_bytes, o.digitally_signed, o.signature_state, o.unchecked,
                v.created_by AS added_by, v.channel,
                CASE WHEN v.channel = 'portal'
                         THEN (SELECT w.name || ' (' || w.email || ')' FROM outside_people w
                               WHERE w.company_id = v.company_id AND w.id = v.sent_from)
                         WHEN v.channel = 'link'
                         THEN coalesce((SELECT k.for_whom FROM upload_links k
                                        WHERE k.company_id = v.company_id AND k.id = v.sent_from), 'someone')
                         WHEN v.channel = 'email'
                         THEN coalesce((SELECT w.from_email FROM mail_messages w
                                        WHERE w.company_id = v.company_id AND w.id = v.sent_from), 'an address that is not kept any more')
                         ELSE v.sent_from END AS sent_from, sp.pages AS of_scan, sp.scan_sha256,
                to_char(v.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS added_at,
                file_is_sound(v.company_id, v.id) AS sound,
                EXISTS (SELECT 1 FROM derived_files d
                        WHERE d.company_id = v.company_id AND d.version_id = v.id AND d.kind = 'unlocked') AS unlocked
         FROM versions v
         JOIN companies c ON c.id = v.company_id
         JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id
         JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         LEFT JOIN uploads pu ON pu.company_id = v.company_id AND pu.document_id = v.document_id
                 AND pu.for_document_id IS NULL AND v.number = 1
         LEFT JOIN scan_parts sp ON sp.company_id = pu.company_id AND sp.upload_id = pu.id
         WHERE v.document_id = {document} AND v.number = {number} AND s.trashed_at IS NULL"
    )
    .select_one_as::<Facts>()
    .await?;
    let Some(facts) = facts else {
        laravel::abort!(404);
    };
    if !facts.sound {
        laravel::abort!(503, NOT_AS_STORED);
    }
    let id = serving::may_open(tx, gate, (document, number)).await?;
    if unlocking::virus_in(tx, id).await?.is_some() {
        laravel::abort!(503, INFECTED);
    }
    Ok((facts, folder))
}

/// Everything in the pack but the file and the sums, each with its name.
async fn texts(
    tx: &mut Transaction<'_>,
    reader: Reader,
    (document, number): Which,
    (facts, folder, details): (&Facts, Ulid, &Details),
    made: &str,
) -> laravel::Result<Vec<(&'static str, String)>> {
    let (names, _) = activity_list::names(tx, reader).await?;
    let who = |id: Option<i64>| match id {
        None => Who::System.words(),
        Some(id) => names.people.get(&id).unwrap_or(&Who::Left).words(),
    };
    let checks = db::query!(
        tx,
        "SELECT to_char(f.checked_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at, f.outcome
         FROM fixity_checks f
         JOIN versions v ON v.company_id = f.company_id AND v.id = f.version_id
         WHERE v.document_id = {document} AND v.number = {number}
         ORDER BY f.checked_at"
    )
    .select_as::<Check>()
    .await?;
    let entries = activity::of_document(
        tx,
        reader.user,
        document,
        Level::Manage,
        &names,
        MOST_ENTRIES,
    )
    .await?
    .unwrap_or_default();

    let (company, title, file) = (&facts.company, &details.title, &facts.filename);
    let (size, sha256) = (facts.size_bytes, &facts.sha256);
    let (added, by) = (in_manila(&facts.added_at), who(facts.added_by));
    let about = format!(
        include_str!("evidence/about.txt"),
        company = company,
        title = title,
        kind = details.type_name,
        folder = names
            .folders
            .get(&folder)
            .map_or("not recorded", String::as_str),
        document = document,
        number = number,
        state = facts.state,
        file = file,
        media_type = facts.media_type,
        size = size,
        sha256 = sha256,
        added = added,
        by = by,
        arrived = Capture::from_stored(facts.channel.clone(), facts.sent_from.clone())
            .map_or_else(|| "not recorded".to_owned(), |capture| capture.said())
            + &of_scan(facts),
        signature = match facts.digitally_signed {
            Some(true) => match facts.signature_state.as_deref() {
                Some("intact") => {
                    "The file contains one, and is as it was when it was last signed. Who signed was not checked."
                }
                Some("added_to") => {
                    "The file contains one. What was signed is as it was, and something was added after it. Who signed was not checked."
                }
                Some("changed") => {
                    "The file contains one, and was changed after it was signed, before Recordant had it."
                }
                _ => "The file contains one. Whether it is intact is not known.",
            },
            Some(false) => "none found",
            None if facts.media_type == "application/pdf" => "not looked for",
            None => "looked for in PDF files only",
        },
        viruses = match facts.unchecked.as_deref() {
            None => "nothing found",
            Some("password") if facts.unlocked => {
                "nothing found, in a copy made with the file's password after an admin let it in"
            }
            Some("password") => "not possible, as the file has a password. An admin let it in.",
            Some(_) => "not finished. An admin let it in.",
        },
        paper = kept(&details.standard.paper),
        checked = in_short(&checks),
    );
    let affidavit = format!(
        include_str!("evidence/affidavit.txt"),
        company = company,
        title = title,
        number = number,
        file = file,
        size = size,
        added = added,
        by = by,
        sha256 = sha256,
        checks = in_words(&checks),
        made = made,
    );
    let read_me = format!(
        include_str!("evidence/README.txt"),
        title = title,
        number = number,
        company = company,
        made = made,
        by = who(Some(reader.user)),
    );
    Ok(vec![
        ("README.txt", read_me),
        ("about.txt", about),
        ("checks.csv", check_sheet(&checks)),
        ("activity.csv", activity_sheet(&entries)),
        (
            "how-files-are-kept.txt",
            include_str!("evidence/how-files-are-kept.txt").to_owned(),
        ),
        ("affidavit-draft.rtf", rtf(&affidavit)),
    ])
}

/// Where the paper is that a scan was made from, as far as anyone said.
fn kept(paper: &Paper) -> String {
    match paper.original {
        None => "not recorded".to_owned(),
        Some(PaperOriginal::None) => "none".to_owned(),
        Some(PaperOriginal::Kept) => {
            let mut said = "kept".to_owned();
            for (word, value) in [("at", &paper.location), ("by", &paper.keeper)] {
                if let Some(value) = value {
                    said += &format!(" {word} {value}");
                }
            }
            said
        }
    }
}

/// How often the file was looked at, how often it was not the same, and
/// when last.
fn counted(checks: &[Check]) -> Option<(usize, usize, String)> {
    let last = checks.last()?;
    let wrong = checks
        .iter()
        .filter(|check| check.outcome != "sound")
        .count();
    Some((checks.len(), wrong, in_manila(&last.at)))
}

fn times(count: usize) -> String {
    if count == 1 {
        "once".to_owned()
    } else {
        format!("{count} times")
    }
}

fn in_short(checks: &[Check]) -> String {
    match counted(checks) {
        None => "not yet".to_owned(),
        Some((all, 0, last)) => format!("{}, always the same. Last on {last}.", times(all)),
        Some((all, wrong, last)) => format!(
            "{}, of which {} not the same: see checks.csv. The same when last compared, on {last}.",
            times(all),
            times(wrong)
        ),
    }
}

/// The same as a sentence of the affidavit.
fn in_words(checks: &[Check]) -> String {
    match counted(checks) {
        None => "The system has not compared the stored file with this SHA-256 again since then."
            .to_owned(),
        Some((all, 0, last)) => format!(
            "The system compares the stored file with this SHA-256 from time to time. It has done so {}, last on {last}, and the file was the same each time.",
            times(all)
        ),
        Some((all, wrong, last)) => format!(
            "The system compares the stored file with this SHA-256 from time to time. It has done so {}. The file was not the same {}, because ______________________________. It was the same when last compared, on {last}.",
            times(all),
            times(wrong)
        ),
    }
}

fn check_sheet(checks: &[Check]) -> String {
    let mut sheet = String::from(csv::MARK);
    sheet += &csv::line(["Time (Asia/Manila)", "Result"].map(str::to_owned));
    for check in checks {
        let result = match check.outcome.as_str() {
            "sound" => "The same",
            "changed" => "Not the same",
            _ => "The file was not there",
        };
        sheet += &csv::line([in_manila(&check.at), result.to_owned()]);
    }
    sheet
}

/// The entries, given newest first, from the oldest on.
fn activity_sheet(entries: &[DocumentEntry]) -> String {
    let mut sheet = String::from(csv::MARK);
    sheet +=
        &csv::line(["Time (Asia/Manila)", "Who", "What happened", "Details"].map(str::to_owned));
    for entry in entries.iter().rev() {
        let details: Vec<_> = entry
            .told
            .changes
            .iter()
            .map(changed)
            .chain(entry.told.notes.iter().cloned())
            .collect();
        sheet += &csv::line([
            in_manila(&entry.at),
            entry.by.words(),
            entry.told.did.clone(),
            details.join("; "),
        ]);
    }
    sheet
}

/// `text` as a document a word processor opens: each line a paragraph, and
/// one that begins with "# " in the middle and bold.
fn rtf(text: &str) -> String {
    let mut out = String::from(
        "{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0\\froman Times New Roman;}}\\paperw12240\\paperh18720\\margl1440\\margr1440\\margt1440\\margb1440\\uc1\\f0\\fs24\n",
    );
    for line in text.lines() {
        let (style, line) = match line.strip_prefix("# ") {
            Some(title) => ("\\pard\\qc\\b ", title),
            None => ("\\pard\\sa120\\b0 ", line),
        };
        out += style;
        for letter in line.chars() {
            match letter {
                '\\' | '{' | '}' => {
                    out.push('\\');
                    out.push(letter);
                }
                ' '..='~' => out.push(letter),
                letter if letter.is_control() => {}
                letter => {
                    // Counted as RTF does: in UTF-16, and with a sign.
                    for unit in letter.encode_utf16(&mut [0; 2]) {
                        out += &format!("\\u{}?", unit.cast_signed());
                    }
                }
            }
        }
        out += "\\par\n";
    }
    out.push('}');
    out
}

/// Which pages of which scan the file is, when it was split off one (W14.4,
/// D-249).
fn of_scan(facts: &Facts) -> String {
    let pages = facts.of_scan.as_deref().and_then(Pages::read);
    pages
        .zip(facts.scan_sha256.as_deref())
        .map_or_else(String::new, |(pages, sha256)| {
            format!(
                ",\n                    in a scan that Recordant split: this file is a copy of\n                    {} of it. SHA-256 of the scan:\n                    {sha256}",
                pages.said()
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checks(outcomes: &[&str]) -> Vec<Check> {
        outcomes
            .iter()
            .map(|outcome| Check {
                at: "2026-12-22T09:00:00Z".to_owned(),
                outcome: (*outcome).to_owned(),
            })
            .collect()
    }

    #[test]
    fn what_was_typed_stays_text_in_the_draft() {
        let made = rtf("# TITLE\n1. \"{\\b x}\"\tPeña 😀");
        assert!(made.contains("\\pard\\qc\\b TITLE\\par\n"));
        assert!(made.contains(
            "\\pard\\sa120\\b0 1. \"\\{\\\\b x\\}\"Pe\\u241?a \\u-10179?\\u-8704?\\par\n}"
        ));
        assert!(made.is_ascii());
    }

    #[test]
    fn a_check_that_failed_is_never_left_out() {
        assert_eq!(in_short(&[]), "not yet");
        assert!(in_words(&[]).contains("has not compared"));
        let last = "2026-12-22 17:00:00 +08:00";
        assert_eq!(
            in_short(&checks(&["sound"])),
            format!("once, always the same. Last on {last}.")
        );
        assert!(in_words(&checks(&["sound", "sound"])).contains("2 times, last on"));
        let mixed = checks(&["sound", "changed", "sound"]);
        assert!(in_short(&mixed).starts_with("3 times, of which once not the same"));
        assert!(in_words(&mixed).contains("was not the same once, because ____"));
    }
}

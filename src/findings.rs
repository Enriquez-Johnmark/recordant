//! What stands on the pages of a file besides its text (W14.5, D-218): the
//! reference number in a QR code or barcode, and line items. They are found
//! on the worker once the text was read, and are proposals: the filing form
//! starts with the number, and someone who can change the Document confirms
//! the lines or refuses them.
//!
//! What a file says is for whoever may open its Version: ask that first.

pub mod codes;
pub mod lines;

use std::collections::HashMap;

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::json;

use crate::access::{self, Level};
use crate::activity::{self, Access, Event, Logged, Origin};
use crate::csv;
use crate::reading::{self, How, OnPage};
use crate::storage::Storage;
use crate::tools::Tools;
use crate::{serving, splitting, tenancy};
use lines::Lines;

/// How many pages of a file are looked at, from the first: a receipt, an
/// invoice or a statement has fewer.
pub const PAGES: u32 = 10;

/// What someone is told when the lines they answered for are not those that
/// are there now.
pub const CHANGED: &str = "These lines were found again since. Look at them once more.";

/// Look at the pages of `version`, on the worker, unless that was done since
/// its text was read. What cannot be looked at has nothing.
///
/// # Errors
///
/// Returns the storage, disk or database error, or that no container can be
/// started here: the job tries again.
pub async fn look(
    storage: &Storage,
    tools: &Tools,
    (company, version): (Ulid, Ulid),
) -> laravel::Result<()> {
    let work = tenancy::within_for_worker(company, async |tx| {
        reading::to_look_at(tx, Some(version)).await
    });
    let Some(work) = work.await?.pop() else {
        return Ok(());
    };
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("file");
    if !reading::fetch_readable(storage, work.file(), &file).await? {
        // The regular checks tell whoever must know (W5.3).
        return Ok(());
    }
    let there = u32::try_from(work.pages_done)?;
    let many = there.min(PAGES);
    let of = (company, version);
    let pages = reading::on_pages(tools, of, work.how(), &file, folder.path(), many).await?;
    let more = i64::from(work.pages) > i64::from(many);
    let mut found = tokio::task::spawn_blocking(move || found(pages, more)).await?;
    // Whether a scan in the Inbox holds several papers (W14.4).
    let all = u32::try_from(work.pages)?;
    let splits = tenancy::within_for_worker(company, async |tx| {
        access::may_hold_several(tx, version).await
    })
    .await?;
    if splits && (2..=splitting::MOST_PAGES).contains(&all) {
        found.papers = splitting::look(tools, &file, folder.path(), all).await?;
    }
    keep(of, work.read_at, &found).await
}

/// What was found on the pages of a file.
#[derive(Default)]
struct Found {
    reference: Option<Reference>,
    lines: Option<Lines>,
    /// What `splitting::look` says of its pages.
    papers: Option<String>,
}

fn found(pages: Vec<OnPage>, more: bool) -> Found {
    let reference = (1..).zip(&pages).find_map(|(page, on)| {
        let (number, square) = codes::reference(&on.codes)?;
        Some(Reference {
            number,
            page,
            square,
        })
    });
    let places: Vec<_> = pages.into_iter().map(|on| on.places).collect();
    Found {
        reference,
        lines: lines::find(&places, more),
        papers: None,
    }
}

/// Keep what was found in the text that was read at `read_at`. Lines someone
/// confirmed stay, and so does any answer about lines that are the same.
async fn keep(
    (company, version): (Ulid, Ulid),
    read_at: i64,
    found: &Found,
) -> laravel::Result<()> {
    let reference = found.reference.as_ref();
    let number = reference.map(|found| found.number.as_str());
    let page = reference.map(|found| found.page);
    let square = reference.map(|found| found.square);
    let papers = found.papers.as_deref();
    let lines = found.lines.as_ref().map(serde_json::to_string);
    // PostgreSQL has no place for a NUL character.
    let lines = lines.transpose()?.map(|lines| lines.replace("\\u0000", ""));
    tenancy::within_for_worker(company, async |tx| {
        db::query!(
            tx,
            "INSERT INTO version_findings AS f (company_id, version_id, text_of, reference, reference_page, reference_square, papers, lines, lines_state)
             SELECT company_id, id, 'epoch'::timestamptz + {read_at} * interval '1 microsecond', {number}, {page}, {square}, {papers},
                    {lines}::text::jsonb, CASE WHEN {lines}::text IS NOT NULL THEN 'proposed' END
             FROM versions WHERE id = {version}
             ON CONFLICT (company_id, version_id) DO UPDATE
             SET text_of = excluded.text_of, reference = excluded.reference,
                 reference_page = excluded.reference_page, reference_square = excluded.reference_square,
                 papers = excluded.papers,
                 (lines, lines_state, decided_by, decided_at) = (
                     SELECT CASE WHEN stays THEN f.lines ELSE excluded.lines END,
                            CASE WHEN stays THEN f.lines_state ELSE excluded.lines_state END,
                            CASE WHEN stays THEN f.decided_by END, CASE WHEN stays THEN f.decided_at END
                     FROM (SELECT f.lines_state IS NOT DISTINCT FROM 'confirmed' OR coalesce(f.lines = excluded.lines, false)) AS s (stays))"
        )
        .insert()
        .await
    })
    .await?;
    Ok(())
}

/// The number a code holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reference {
    pub number: String,
    pub page: i32,
    /// In a QR code, or one like it; else in a barcode.
    pub square: bool,
}

/// What the filing form of an item in the Inbox starts with.
#[derive(Debug, Default, Serialize)]
pub(crate) struct ForFiling {
    pub reference: Option<Reference>,
    /// It is still to be looked at, in a moment.
    pub coming: bool,
    /// The papers it looks like it holds, each as `1-4`; none for one paper
    /// (W14.4).
    pub papers: Vec<String>,
}

#[derive(db::FromRow)]
struct ForFilingRow {
    version_id: Ulid,
    media_type: String,
    reference: Option<String>,
    reference_page: Option<i32>,
    reference_square: Option<bool>,
    papers: Option<String>,
    waits: bool,
}

/// What was found of each of `versions`, for items of the Inbox. Ask only
/// for ones the person can see.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn of_items(
    tx: &mut Transaction<'_>,
    versions: &[Ulid],
) -> laravel::Result<HashMap<Ulid, ForFiling>> {
    let versions = json!(versions);
    let rows = db::query!(
        tx,
        "SELECT v.id AS version_id, o.media_type, f.reference, f.reference_page, f.reference_square, f.papers,
                f.version_id IS NULL AND o.unchecked IS NULL AND v.created_at > now() - interval '10 minutes' AS waits
         FROM versions v
         JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         LEFT JOIN version_findings f ON f.company_id = v.company_id AND f.version_id = v.id
         WHERE v.id = ANY (ARRAY(SELECT jsonb_array_elements_text({versions}::jsonb)))"
    )
    .select_as::<ForFilingRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let reference = reference(row.reference, row.reference_page, row.reference_square);
            let coming = row.waits && looked_at(&row.media_type).is_some();
            let papers = splitting::proposed(row.papers.as_deref().unwrap_or_default());
            let papers = papers.iter().map(splitting::Pages::written).collect();
            let found = ForFiling {
                reference,
                coming,
                papers,
            };
            (row.version_id, found)
        })
        .collect())
}

/// How a file of this kind is looked at; none when it is not.
pub(crate) fn looked_at(media_type: &str) -> Option<How> {
    reading::how(media_type).filter(|how| matches!(how, How::Pdf | How::Photo))
}

fn reference(number: Option<String>, page: Option<i32>, square: Option<bool>) -> Option<Reference> {
    Some(Reference {
        number: number?,
        page: page?,
        square: square?,
    })
}

/// What the page of a Document shows of its Official Version, or of its
/// newest when none is Official.
#[derive(Debug, Serialize)]
pub struct OnDocument {
    /// The number in a code, for someone who can put it in the details.
    pub reference: Option<Reference>,
    pub lines: Option<Shown>,
}

/// Line items as a page shows them.
#[derive(Debug, Serialize)]
pub struct Shown {
    /// The number of the Version.
    pub version: i32,
    /// `proposed`, `confirmed` or `refused`.
    pub state: String,
    /// Who confirmed or refused them.
    pub by: Option<String>,
    /// Which lines these are, to be sent with the answer.
    pub found_in: i64,
    pub lines: Lines,
}

#[derive(db::FromRow)]
struct OnDocumentRow {
    number: i32,
    reference: Option<String>,
    reference_page: Option<i32>,
    reference_square: Option<bool>,
    lines: Option<String>,
    lines_state: Option<String>,
    by_name: Option<String>,
    found_in: i64,
}

/// What was found of `document`, for someone who holds `level` on its
/// Folder: with View the lines of the Official Version that someone
/// confirmed, and nothing that is only proposed.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn of_document(
    tx: &mut Transaction<'_>,
    document: Ulid,
    level: Level,
) -> laravel::Result<OnDocument> {
    let contributes = level >= Level::Contribute;
    let row = db::query!(
        tx,
        "SELECT v.number, f.reference, f.reference_page, f.reference_square, f.lines::text AS lines, f.lines_state,
                u.name AS by_name, (extract(epoch FROM f.text_of) * 1000000)::bigint AS found_in
         FROM (SELECT s.company_id, s.version_id, v.number FROM version_states s
               JOIN versions v ON v.company_id = s.company_id AND v.id = s.version_id
               WHERE s.document_id = {document} AND s.trashed_at IS NULL AND (s.state = 'official' OR {contributes})
               ORDER BY s.state = 'official' DESC, v.number DESC LIMIT 1) v
         JOIN version_findings f ON f.company_id = v.company_id AND f.version_id = v.version_id
         LEFT JOIN users u ON u.id = f.decided_by"
    )
    .select_one_as::<OnDocumentRow>()
    .await?;
    let Some(row) = row else {
        return Ok(OnDocument {
            reference: None,
            lines: None,
        });
    };
    let lines = match (row.lines, row.lines_state) {
        (Some(lines), Some(state)) if contributes || state == "confirmed" => Some(Shown {
            version: row.number,
            state,
            by: row.by_name,
            found_in: row.found_in,
            lines: serde_json::from_str(&lines)?,
        }),
        _ => None,
    };
    Ok(OnDocument {
        reference: reference(row.reference, row.reference_page, row.reference_square)
            .filter(|_| contributes),
        lines,
    })
}

/// What someone says of the lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Confirmed,
    Refused,
}

impl Answer {
    /// The answer called `name`.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "confirmed" => Some(Self::Confirmed),
            "refused" => Some(Self::Refused),
            _ => None,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Refused => "refused",
        }
    }
}

/// Confirm or refuse the lines of `version`, a Document and a number, which
/// `actor` saw as `found_in`. An answer can be changed.
///
/// # Errors
///
/// 404 when the person cannot open the Document, 403 without Contribute on
/// its Folder, a validation error on `lines` when there are others now or
/// none, or the database's error.
pub async fn answer(
    company: Ulid,
    actor: i64,
    version: (Ulid, i32),
    found_in: i64,
    answer: Answer,
) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        gate.document(tx, version.0, Level::Contribute).await?;
        let id = serving::may_open(tx, gate, version).await?;
        let state = answer.name();
        let before: Option<String> = db::query!(
            tx,
            "SELECT lines_state FROM version_findings
             WHERE version_id = {id} AND lines IS NOT NULL
               AND (extract(epoch FROM text_of) * 1000000)::bigint = {found_in}
             FOR UPDATE"
        )
        .scalar()
        .await?;
        match before {
            None => invalid!(lines => CHANGED),
            Some(before) if before == state => return Ok(()),
            Some(_) => {}
        }
        db::query!(
            tx,
            "UPDATE version_findings SET lines_state = {state}, decided_by = {actor}, decided_at = now()
             WHERE version_id = {id}"
        )
        .update()
        .await?;
        let event = Event::VersionLinesAnswered {
            version: id,
            number: version.1,
            confirmed: answer == Answer::Confirmed,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// The confirmed lines of `version` as a CSV file, with its name, for `user`,
/// who holds the `download` ability: the handler has checked it.
///
/// # Errors
///
/// 404 when the person cannot open the Version or nobody confirmed its
/// lines, 503 when the download cannot be logged, or the database's error.
pub async fn file(
    company: Ulid,
    user: i64,
    version: (Ulid, i32),
    origin: &Origin,
) -> laravel::Result<(String, String, Logged)> {
    let (name, lines) = access::within(company, user, async |tx, gate| {
        let id = serving::may_open(tx, gate, version).await?;
        let row = db::query!(
            tx,
            "SELECT o.filename, f.lines::text AS lines FROM version_findings f
             JOIN original_files o ON o.company_id = f.company_id AND o.version_id = f.version_id
             WHERE f.version_id = {id} AND f.lines_state = 'confirmed'"
        )
        .select_one()
        .await?;
        let Some(row) = row else { laravel::abort!(404) };
        let lines: String = row.try_get("lines")?;
        let lines: Lines = serde_json::from_str(&lines)?;
        Ok((row.try_get::<String>("filename")?, lines))
    })
    .await?;
    let mut file = String::from(csv::MARK);
    file += &csv::line(lines.columns);
    for row in lines.rows {
        file += &csv::line(row);
    }
    let access = Access::LinesDownloaded;
    let logged =
        activity::record_access(company, user, access, version.0, version.1, origin).await?;
    let stem = name
        .rsplit_once('.')
        .map_or(name.as_str(), |(stem, _)| stem);
    Ok((format!("{stem} (line items).csv"), file, logged))
}

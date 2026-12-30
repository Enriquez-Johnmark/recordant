//! What a file looks like on our pages (W3.6, D-192): a picture of each page,
//! or its text where it is one. A browser never opens the file itself.
//!
//! The worker makes them once a file is accepted (`src/jobs/make_pictures.rs`)
//! and stores them as Derived files, which can be made again. Until then, and
//! where a file cannot be shown, it can still be downloaded.

use std::collections::HashMap;

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use serde::Serialize;
use serde_json::json;

use crate::formats::{self, Format, Kept, Treatment};
use crate::tools::Ending;

/// The most pages of one file that are shown. The table holds to it too.
pub const MOST_PAGES: u32 = 200;
/// The most lines of a text that are shown.
pub const MOST_LINES: usize = 1000;
/// And how much of it is read for them, in bytes: one line can be endless.
pub const MOST_TEXT: usize = 1024 * 1024;

/// The largest page that is kept. One of ours is a tenth of it at most, but
/// what a tool hands back is not trusted, and a page is held in memory: 16 MB.
pub const MOST_OF_A_PAGE: usize = 16_777_216;

/// Why a file, or the rest of it, is not shown. `resources/js/lib/preview.ts`
/// has the words for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// We show no files of this kind.
    Kind,
    Macros,
    Password,
    Unreadable,
    TooLarge,
    TookTooLong,
}

impl Problem {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Kind => "kind",
            Self::Macros => "macros",
            Self::Password => "password",
            Self::Unreadable => "unreadable",
            Self::TooLarge => "too_large",
            Self::TookTooLong => "took_too_long",
        }
    }

    /// Why a tool made nothing. One that says it made something, but not what
    /// was asked, has not read the file either.
    #[must_use]
    pub const fn of(ending: Ending) -> Self {
        match ending {
            Ending::NeedsPassword => Self::Password,
            Ending::TooLarge => Self::TooLarge,
            Ending::TookTooLong => Self::TookTooLong,
            Ending::Unreadable | Ending::Made(_) => Self::Unreadable,
        }
    }
}

/// How a file is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Pdf,
    /// Made a PDF first. The ending is what LibreOffice knows the kind by.
    Office(&'static str),
    /// A TIFF: a photo of each page, as scanners save them.
    Photos,
    Photo,
    /// An SVG, as a picture of it.
    Drawing,
    Text,
    Email,
}

/// How a file that is `format` is shown, or why it is not.
///
/// # Errors
///
/// Returns why it cannot be shown.
pub fn how(format: Format) -> Result<Shown, Problem> {
    match format.treatment {
        Treatment::KeptOnly(Kept::Kind) => return Err(Problem::Kind),
        Treatment::KeptOnly(Kept::Macros) => return Err(Problem::Macros),
        Treatment::KeptOnly(Kept::Password) => return Err(Problem::Password),
        Treatment::Full => {}
    }
    Ok(match format.media_type {
        "application/pdf" => Shown::Pdf,
        "application/msword" => Shown::Office("doc"),
        "application/vnd.ms-excel" => Shown::Office("xls"),
        "application/vnd.ms-powerpoint" => Shown::Office("ppt"),
        "application/rtf" => Shown::Office("rtf"),
        formats::DOCX => Shown::Office("docx"),
        formats::XLSX => Shown::Office("xlsx"),
        formats::PPTX => Shown::Office("pptx"),
        "image/tiff" => Shown::Photos,
        "image/jpeg" | "image/png" | "image/webp" | "image/heif" => Shown::Photo,
        "image/svg+xml" => Shown::Drawing,
        "text/plain" | "text/csv" => Shown::Text,
        "message/rfc822" => Shown::Email,
        // Visio and draw.io: searched, not shown (D-186).
        _ => return Err(Problem::Kind),
    })
}

/// Whether what is shown of a file that is `media_type` is its text.
#[must_use]
pub fn is_text(media_type: &str) -> bool {
    matches!(media_type, "text/plain" | "text/csv" | "message/rfc822")
}

/// The first lines of a text that starts with `start` and may go on, and
/// whether it has more. `None` when it is no text after all.
#[must_use]
pub fn first_lines(start: &[u8], goes_on: bool) -> Option<(String, bool)> {
    Some(first(&formats::as_text(start, goes_on)?, goes_on))
}

/// The same of a text that was read already.
#[must_use]
pub fn first(text: &str, goes_on: bool) -> (String, bool) {
    let mut lines = text.lines();
    let shown: Vec<String> = lines.by_ref().take(MOST_LINES).map(tidy).collect();
    let mut shown = shown.join("\n");
    let most = shown.floor_char_boundary(MOST_TEXT);
    let cut = goes_on || lines.next().is_some() || most < shown.len();
    shown.truncate(most);
    (shown, cut)
}

/// What is typed stays; what only a printer or an old system reads goes.
fn tidy(line: &str) -> String {
    line.chars()
        .filter(|c| !c.is_control() || *c == '\t')
        .collect()
}

/// How far the server is with showing a Version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Preview {
    /// How many pages the file has, and how many there are to see, from the
    /// first.
    pub pages: i32,
    pub ready: i32,
    /// The file has more than is ever shown.
    pub cut: bool,
    /// [`Problem::name`]: why the rest is not shown.
    pub problem: Option<String>,
    /// Nothing more comes.
    pub done: bool,
    /// Its text is shown, not pictures.
    pub text: bool,
}

#[derive(db::FromRow)]
struct Row {
    version_id: Ulid,
    pages: i32,
    ready: i32,
    cut: bool,
    problem: Option<String>,
    media_type: String,
}

/// How far each of `versions` is; none for one whose turn has not come. Ask
/// only for ones the person may open.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn of(
    tx: &mut Transaction<'_>,
    versions: &[Ulid],
) -> laravel::Result<HashMap<Ulid, Preview>> {
    let versions = json!(versions);
    let rows = db::query!(
        tx,
        "SELECT p.version_id, p.pages, p.ready, p.cut, p.problem, o.media_type FROM previews p
         JOIN original_files o ON o.company_id = p.company_id AND o.version_id = p.version_id
         WHERE p.version_id = ANY (ARRAY(SELECT jsonb_array_elements_text({versions}::jsonb)))"
    )
    .select_as::<Row>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let preview = Preview {
                done: row.problem.is_some() || row.ready >= row.pages.min(MOST_PAGES.cast_signed()),
                text: is_text(&row.media_type),
                pages: row.pages,
                ready: row.ready,
                cut: row.cut,
                problem: row.problem,
            };
            (row.version_id, preview)
        })
        .collect())
}

/// A page of a Version as it is stored.
#[derive(db::FromRow)]
pub struct Page {
    pub storage_key: String,
    pub media_type: String,
}

/// Page `page` of `version`, which the person may open: the caller has
/// checked it. `None` when it is not there.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn page(
    tx: &mut Transaction<'_>,
    version: Ulid,
    page: i32,
) -> laravel::Result<Option<Page>> {
    db::query!(
        tx,
        "SELECT storage_key, media_type FROM derived_files
         WHERE version_id = {version} AND kind = 'preview' AND page = {page}
           AND NOT EXISTS (SELECT FROM unlockings u WHERE u.version_id = {version} AND u.state = 'removing')"
    )
    .select_one_as::<Page>()
    .await
}

/// Begin again with `version`, which was unlocked or is locked again
/// (W14.7), on the worker. Its pages go with the copy they were made of.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn forget(tx: &mut Transaction<'_>, version: Ulid) -> laravel::Result<()> {
    db::query!(tx, "DELETE FROM previews WHERE version_id = {version}")
        .delete()
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[laravel::test]
    fn every_format_is_shown_its_own_way_or_says_why_not() {
        let how = |media_type, treatment| {
            how(Format {
                media_type,
                treatment,
            })
        };
        for (media_type, shown) in [
            ("application/pdf", Shown::Pdf),
            ("application/msword", Shown::Office("doc")),
            ("application/vnd.ms-excel", Shown::Office("xls")),
            ("application/vnd.ms-powerpoint", Shown::Office("ppt")),
            ("application/rtf", Shown::Office("rtf")),
            (formats::DOCX, Shown::Office("docx")),
            (formats::XLSX, Shown::Office("xlsx")),
            (formats::PPTX, Shown::Office("pptx")),
            ("image/tiff", Shown::Photos),
            ("image/heif", Shown::Photo),
            ("image/svg+xml", Shown::Drawing),
            ("text/csv", Shown::Text),
            ("message/rfc822", Shown::Email),
        ] {
            assert_eq!(
                is_text(media_type),
                matches!(shown, Shown::Text | Shown::Email),
                "{media_type}"
            );
            assert_eq!(how(media_type, Treatment::Full), Ok(shown));
        }
        for (kept, name) in [
            (Kept::Kind, "kind"),
            (Kept::Macros, "macros"),
            (Kept::Password, "password"),
        ] {
            let why = how("application/msword", Treatment::KeptOnly(kept));
            assert_eq!(why.map_err(Problem::name), Err(name));
        }
    }

    #[laravel::test]
    fn a_text_is_shown_as_it_was_typed() {
        let shown = |file: &[u8]| first_lines(file, false);
        assert_eq!(
            shown(b"\xEF\xBB\xBFOne\r\n\tTwo\x0C\n\nPe\xC3\xB1a\n"),
            Some(("One\n\tTwo\n\nPeña".to_owned(), false))
        );
        // As Excel on Windows saves it, and Notepad.
        assert_eq!(shown(b"Pe\xF1a,1"), Some(("Peña,1".to_owned(), false)));
        assert_eq!(
            shown(b"\xFF\xFEP\0e\0\xF1\0a\0"),
            Some(("Peña".to_owned(), false))
        );
        assert_eq!(shown(b"PK\x03\x04\0\0"), None);
        assert_eq!(shown(b""), Some((String::new(), false)));
    }

    #[laravel::test]
    fn a_long_text_is_cut_and_says_so() {
        let lines = |count: usize| "a line\n".repeat(count);
        let (text, cut) = first_lines(lines(MOST_LINES).as_bytes(), false).expect("text");
        assert_eq!((text.lines().count(), cut), (MOST_LINES, false));
        let (text, cut) = first_lines(lines(MOST_LINES + 1).as_bytes(), false).expect("text");
        assert_eq!((text.lines().count(), cut), (MOST_LINES, true));
        // One line that went on where we stopped reading.
        let endless = first_lines(b"a, b, c", true);
        assert_eq!(endless, Some(("a, b, c".to_owned(), true)));
        // One line can be all of it, and no letter is cut in two.
        let (text, cut) = first(&format!("a{}", "ñ".repeat(MOST_TEXT)), false);
        assert_eq!((text.len(), cut), (MOST_TEXT - 1, true));
        assert!(text.ends_with('ñ'));
    }

    #[laravel::test]
    fn every_reason_has_a_name_of_its_own() {
        let endings = [
            (Ending::NeedsPassword, "password"),
            (Ending::TooLarge, "too_large"),
            (Ending::TookTooLong, "took_too_long"),
            (Ending::Unreadable, "unreadable"),
            (Ending::Made(2), "unreadable"),
        ];
        for (ending, name) in endings {
            assert_eq!(Problem::of(ending).name(), name);
        }
    }
}

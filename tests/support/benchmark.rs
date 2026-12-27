//! The OCR benchmark (W4.8, D-050): a folder of pages with what each says
//! and what someone would search for to find it, and the scores of reading
//! and finding them.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The kind of search that says how far typing mistakes are forgiven. It is
/// scored apart: we do not promise it yet (W9.4).
pub const MISTAKE: &str = "Typing mistake";

/// A file of the benchmark.
pub struct Sample {
    pub set: String,
    pub name: String,
    pub path: PathBuf,
    /// What it says, as people typed it; none for a file that is only to be
    /// found.
    pub text: Option<String>,
    pub searches: Vec<Search>,
}

pub struct Search {
    pub kind: String,
    pub words: String,
}

/// The files that `pages.csv` and `searches.csv` in `folder` name.
///
/// # Panics
///
/// When a file is missing or one of the lists does not fit: the message says
/// which line.
#[must_use]
pub fn samples(folder: &Path) -> Vec<Sample> {
    let mut samples: Vec<Sample> = rows(folder, "pages.csv", ["set", "file", "text"])
        .into_iter()
        .map(|[set, name, text]| {
            let path = folder.join(&name);
            assert!(path.is_file(), "pages.csv names {name}, which is not there");
            let text = (!text.is_empty()).then(|| {
                std::fs::read_to_string(folder.join(&text))
                    .unwrap_or_else(|why| panic!("pages.csv names {text}: {why}"))
            });
            Sample {
                set,
                name,
                path,
                text,
                searches: Vec::new(),
            }
        })
        .collect();
    for [name, kind, words] in rows(folder, "searches.csv", ["file", "kind", "words"]) {
        samples
            .iter_mut()
            .find(|sample| sample.name == name)
            .unwrap_or_else(|| panic!("searches.csv names {name}, which pages.csv does not"))
            .searches
            .push(Search { kind, words });
    }
    samples
}

fn rows<const N: usize>(folder: &Path, name: &str, columns: [&str; N]) -> Vec<[String; N]> {
    let text = std::fs::read_to_string(folder.join(name))
        .unwrap_or_else(|why| panic!("{name} in {}: {why}", folder.display()));
    // As a spreadsheet saves it.
    let text = text.trim_start_matches('\u{feff}');
    let rows = app::contact_import::cells(text)
        .unwrap_or_else(|line| panic!("{name}, line {line}: a quote is never closed"));
    let mut rows = rows.into_iter().enumerate().filter_map(|(at, cells)| {
        let cells: Vec<String> = cells.iter().map(|cell| cell.trim().to_owned()).collect();
        if cells.iter().all(String::is_empty) {
            return None;
        }
        Some(<[String; N]>::try_from(cells).unwrap_or_else(|cells| {
            panic!("{name}, row {}: {} cells and not {N}", at + 1, cells.len())
        }))
    });
    let head = rows.next().unwrap_or_else(|| panic!("{name} is empty"));
    assert_eq!(head, columns, "the first row of {name}");
    rows.collect()
}

/// How well one file was read and found.
pub struct Score {
    pub set: String,
    pub name: String,
    pub pages: usize,
    pub took: Duration,
    pub text: Option<TextScore>,
    /// Each search, with its place among the results, counted from 1.
    pub searches: Vec<(Search, Option<usize>)>,
}

/// How the text that was read differs from what the page says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextScore {
    pub letters: usize,
    pub wrong_letters: usize,
    pub words: usize,
    pub wrong_words: usize,
    /// The different words Search would keep, and how many of them it has.
    pub to_find: usize,
    pub kept: usize,
    /// Letters read beyond those there are, as from noise.
    pub extra: usize,
}

impl TextScore {
    /// `kept` of `to_find` comes from the database, which cuts words up the
    /// way Search does.
    #[must_use]
    pub fn of(says: &str, read: &str, (to_find, kept): (usize, usize)) -> Self {
        let (says, read) = (normal(says), normal(read));
        let letters = |text: &str| text.chars().collect::<Vec<char>>();
        let words = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<String>>();
        let (says_letters, read_letters) = (letters(&says), letters(&read));
        Self {
            letters: says_letters.len(),
            wrong_letters: changes(&says_letters, &read_letters),
            words: words(&says).len(),
            wrong_words: changes(&words(&says), &words(&read)),
            to_find,
            kept,
            extra: read_letters.len().saturating_sub(says_letters.len()),
        }
    }

    const fn add(&mut self, other: Self) {
        self.letters += other.letters;
        self.wrong_letters += other.wrong_letters;
        self.words += other.words;
        self.wrong_words += other.wrong_words;
        self.to_find += other.to_find;
        self.kept += other.kept;
        self.extra += other.extra;
    }
}

/// One way of writing for what looks the same: spaces, quotes, dashes and
/// the peso sign.
fn normal(text: &str) -> String {
    let text: String = text
        .chars()
        .map(|letter| match letter {
            '\u{2018}' | '\u{2019}' => '\'',
            '\u{201c}' | '\u{201d}' => '"',
            '\u{2010}'..='\u{2015}' => '-',
            other => other,
        })
        .collect();
    let text = text.replace("PHP", "₱").replace("₱ ", "₱");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The fewest of them to change, add or take away to make one the other.
fn changes<T: PartialEq>(one: &[T], other: &[T]) -> usize {
    let mut before: Vec<usize> = (0..=other.len()).collect();
    for (row, a) in one.iter().enumerate() {
        let mut now = vec![row + 1];
        for (column, b) in other.iter().enumerate() {
            let changed = before[column] + usize::from(a != b);
            now.push(changed.min(before[column + 1] + 1).min(now[column] + 1));
        }
        before = now;
    }
    before[other.len()]
}

/// Hundredths, with one decimal; a dash when there is nothing to count.
fn percent(part: usize, all: usize) -> String {
    if all == 0 {
        return "–".to_owned();
    }
    let tenths = (part * 1000 + all / 2) / all;
    format!("{}.{}%", tenths / 10, tenths % 10)
}

#[derive(Default)]
struct Sum {
    files: usize,
    pages: usize,
    took: Duration,
    text: TextScore,
    searches: usize,
    found: usize,
}

/// The scores as a page to read, by set, by kind of search, and every search
/// that did not find its file.
#[must_use]
pub fn report(scores: &[Score]) -> String {
    let mut sets: BTreeMap<&str, Sum> = BTreeMap::new();
    let mut kinds: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut missed = String::new();
    for score in scores {
        let sum = sets.entry(&score.set).or_default();
        sum.files += 1;
        sum.pages += score.pages;
        sum.took += score.took;
        if let Some(text) = score.text {
            sum.text.add(text);
        }
        for (search, place) in &score.searches {
            let found = usize::from(place.is_some());
            let kind = kinds.entry(&search.kind).or_default();
            *kind = (kind.0 + 1, kind.1 + found);
            if search.kind != MISTAKE {
                sum.searches += 1;
                sum.found += found;
            }
            if place.is_none() {
                let _ = writeln!(
                    missed,
                    "| {} | {} | {} |",
                    score.name, search.kind, search.words
                );
            }
        }
    }
    let mut page = String::from(
        "# OCR benchmark\n\n\
         | Set | Files | Pages | Searches that found it | Words kept | Wrong letters | Wrong words | Extra text | Seconds a page |\n\
         |---|---:|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    for (set, sum) in sets {
        let text = sum.text;
        let _ = writeln!(
            page,
            "| {set} | {} | {} | {} of {} ({}) | {} | {} | {} | {} | {:.1} |",
            sum.files,
            sum.pages,
            sum.found,
            sum.searches,
            percent(sum.found, sum.searches),
            percent(text.kept, text.to_find),
            percent(text.wrong_letters, text.letters),
            percent(text.wrong_words, text.words),
            percent(text.extra, text.letters),
            sum.took.as_secs_f64() / f64::from(u32::try_from(sum.pages.max(1)).unwrap_or(1)),
        );
    }
    page.push_str("\n| Kind of search | Found its file |\n|---|---:|\n");
    for (kind, (all, found)) in kinds {
        let _ = writeln!(
            page,
            "| {kind} | {found} of {all} ({}) |",
            percent(found, all)
        );
    }
    if missed.is_empty() {
        page.push_str("\nEvery search found its file.\n");
    } else {
        let _ = write!(
            page,
            "\nDid not find their file:\n\n| File | Kind | Searched for |\n|---|---|---|\n{missed}"
        );
    }
    page
}

/// What our storage calls a file with this ending.
///
/// # Panics
///
/// For an ending the benchmark has no use for.
#[must_use]
pub fn media_type(path: &Path) -> &'static str {
    let ending = path.extension().and_then(|ending| ending.to_str());
    match ending.map(str::to_lowercase).as_deref() {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("tif" | "tiff") => "image/tiff",
        Some("webp") => "image/webp",
        Some("heic" | "heif") => "image/heif",
        Some("pdf") => "application/pdf",
        Some("txt") => "text/plain",
        _ => panic!("{} is no picture, PDF or text file", path.display()),
    }
}

//! The table of line items on a page (W14.5, D-218), from where its words
//! stand. The row of column headings is known by its words, in English and
//! Filipino; what stands under each is its column, and the rows go on until
//! one that says it is a total. The cells stay as the page has them. Only the
//! amounts are read as numbers, to say whether they add up.

use std::ops::Range;

use serde::{Deserialize, Serialize};

/// The most lines kept of one table.
pub const MOST: usize = 200;

/// The most columns: a row with more headings is not such a table.
const WIDEST: usize = 12;

/// The most letters of one cell.
const LONGEST: usize = 500;

/// A piece of a line of text, as `containers/reader/read.py` says it: the
/// words, where they begin at their foot, which way they run, how long and
/// how high they are, in ten-thousandths of the page's width.
pub type Place = (String, f64, f64, f64, f64, f64);

/// Line items as they stand on the pages.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lines {
    /// The page they begin on.
    pub page: u32,
    /// The headings, as they are written.
    pub columns: Vec<String>,
    /// Which column has the amounts.
    pub amounts: usize,
    /// The cells of each line, as many as there are columns.
    pub rows: Vec<Vec<String>>,
    /// The lines whose quantity times price is not their amount, or cannot
    /// be read as numbers.
    pub off: Vec<usize>,
    /// The total written below them, with what it is called; the one the
    /// amounts add up to where there are several.
    pub total: Option<(String, String)>,
    pub adds_up: bool,
    /// There may be more lines than these: the table goes on where we do not
    /// look, or has more than are kept.
    pub more: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Quantity,
    Price,
    Amount,
    /// Another column of numbers, such as a balance.
    Number,
    /// What the line is about, in as much room as there is.
    Words,
    /// A short word or number, such as a unit or a date.
    Short,
}

/// Headings as they are written, without signs and in small letters; the
/// longest first.
const HEADINGS: [(&str, Kind); 71] = [
    ("no of units", Kind::Quantity),
    ("item description", Kind::Words),
    ("description of goods", Kind::Words),
    ("description of services", Kind::Words),
    ("nature of service", Kind::Words),
    ("nature of services", Kind::Words),
    ("goods description", Kind::Words),
    ("product description", Kind::Words),
    ("unit of measure", Kind::Short),
    ("amount in php", Kind::Amount),
    ("amount php", Kind::Amount),
    ("total amount", Kind::Amount),
    ("line total", Kind::Amount),
    ("total price", Kind::Amount),
    ("total cost", Kind::Amount),
    ("net amount", Kind::Amount),
    ("ext amount", Kind::Amount),
    ("extended amount", Kind::Amount),
    ("extended price", Kind::Amount),
    ("unit price", Kind::Price),
    ("unit cost", Kind::Price),
    ("price per unit", Kind::Price),
    ("price unit", Kind::Price),
    ("selling price", Kind::Price),
    ("item no", Kind::Short),
    ("item code", Kind::Short),
    ("product code", Kind::Short),
    ("stock no", Kind::Short),
    ("reference no", Kind::Short),
    ("ref no", Kind::Short),
    ("invoice no", Kind::Short),
    ("invoice date", Kind::Short),
    ("document no", Kind::Short),
    ("doc no", Kind::Short),
    ("due date", Kind::Short),
    ("description", Kind::Words),
    ("descriptions", Kind::Words),
    ("particulars", Kind::Words),
    ("particular", Kind::Words),
    ("articles", Kind::Words),
    ("article", Kind::Words),
    ("details", Kind::Words),
    ("items", Kind::Words),
    ("item", Kind::Words),
    ("services", Kind::Words),
    ("service", Kind::Words),
    ("product", Kind::Words),
    ("paglalarawan", Kind::Words),
    ("quantity", Kind::Quantity),
    ("qty", Kind::Quantity),
    ("bilang", Kind::Quantity),
    ("dami", Kind::Quantity),
    ("price", Kind::Price),
    ("rate", Kind::Price),
    ("presyo", Kind::Price),
    ("amount", Kind::Amount),
    ("amt", Kind::Amount),
    ("total", Kind::Amount),
    ("halaga", Kind::Amount),
    ("balance", Kind::Number),
    ("debit", Kind::Number),
    ("credit", Kind::Number),
    ("discount", Kind::Number),
    ("vat", Kind::Number),
    ("unit", Kind::Short),
    ("uom", Kind::Short),
    ("code", Kind::Short),
    ("date", Kind::Short),
    ("petsa", Kind::Short),
    ("reference", Kind::Short),
    ("no", Kind::Short),
];

/// How a row begins that is no line but says something of all of them.
const ENDS: [&str; 21] = [
    "total",
    "subtotal",
    "sub total",
    "sub-total",
    "grand total",
    "amount due",
    "amount net",
    "net of vat",
    "net amount",
    "net total",
    "less",
    "add",
    "vat",
    "vatable",
    "vatexempt",
    "zero rated",
    "zerorated",
    "withholding",
    "kabuuan",
    "balance due",
    "please pay",
];

/// What the row with a total calls it.
const TOTALS: [&str; 5] = ["total", "subtotal", "amount due", "kabuuan", "please pay"];

/// A word, and where it stands once the page lies straight.
#[derive(Clone, Debug)]
struct Word {
    text: String,
    x: Range<f64>,
}

impl Word {
    fn middle(&self) -> f64 {
        f64::midpoint(self.x.start, self.x.end)
    }
}

/// The words on one line of the page, from left to right.
struct Row {
    y: f64,
    height: f64,
    words: Vec<Word>,
}

struct Column {
    title: String,
    kind: Kind,
    x: Range<f64>,
}

/// The line items on `pages`, the first of them page 1, with whether the
/// file has `others` after them. None when no page has a table of them that
/// can be told apart.
#[must_use]
pub fn find(pages: &[Vec<Place>], others: bool) -> Option<Lines> {
    let mut found: Option<Lines> = None;
    for (page, places) in (1..).zip(pages) {
        let rows = rows(places);
        let Some((after, columns)) = table(&rows) else {
            if found.is_some() {
                break;
            }
            continue;
        };
        let titles: Vec<String> = columns.iter().map(|column| column.title.clone()).collect();
        let lines = found.get_or_insert_with(|| Lines {
            page,
            amounts: columns
                .iter()
                .rposition(|column| column.kind == Kind::Amount)
                .unwrap_or_default(),
            columns: titles.clone(),
            ..Lines::default()
        });
        // Another table, or the same one going on.
        if lines.columns != titles {
            break;
        }
        let ended = read(&rows[after..], &columns, lines);
        let full = lines.rows.len() == MOST;
        lines.more = !ended && (full || others || (page as usize) < pages.len());
        if lines.rows.is_empty() {
            found = None;
        } else if ended || full {
            break;
        }
    }
    found
}

/// The rows of a page, however askew it lies.
fn rows(places: &[Place]) -> Vec<Row> {
    let way = way(places).to_radians();
    let (cos, sin) = (way.cos(), way.sin());
    let mut pieces: Vec<(f64, f64, Vec<Word>)> = places
        .iter()
        .filter(|(text, .., height)| !text.trim().is_empty() && *height > 0.0)
        .map(|(text, x, y, _, length, height)| {
            let along = x * cos + y * sin;
            (y * cos - x * sin, *height, words(text, along, *length))
        })
        .collect();
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut rows: Vec<Row> = Vec::new();
    for (y, height, mut words) in pieces {
        match rows.last_mut() {
            Some(row) if y - row.y < row.height.min(height) / 2.0 => row.words.append(&mut words),
            _ => rows.push(Row { y, height, words }),
        }
    }
    for row in &mut rows {
        row.words.sort_by(|a, b| a.x.start.total_cmp(&b.x.start));
        with_their_signs(&mut row.words);
    }
    rows
}

/// The sign of the peso that stands before an amount is a part of it.
fn with_their_signs(words: &mut Vec<Word>) {
    let mut at = 1;
    while at < words.len() {
        let sign = SIGNS.contains(&words[at - 1].text.as_str());
        if sign && looks_like_money(&words[at].text) {
            let before = words.remove(at - 1);
            let amount = &mut words[at - 1];
            amount.text = format!("{} {}", before.text, amount.text);
            amount.x.start = before.x.start;
        } else {
            at += 1;
        }
    }
}

/// Which way most letters of the page run, in degrees.
fn way(places: &[Place]) -> f64 {
    let mut ways: Vec<(f64, usize)> = places
        .iter()
        .map(|(text, _, _, angle, ..)| (*angle, text.chars().count()))
        .collect();
    ways.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut left = ways.iter().map(|(_, letters)| letters).sum::<usize>() / 2;
    for (angle, letters) in ways {
        if left < letters {
            return angle;
        }
        left -= letters;
    }
    0.0
}

/// The words of a piece, each where its letters stand if all are as wide.
/// Two amounts that were read as one are parted.
fn words(text: &str, x: f64, length: f64) -> Vec<Word> {
    let all = text.chars().count().max(1);
    #[expect(clippy::cast_precision_loss, reason = "a piece has few letters")]
    let part = |letters: usize| x + length * letters as f64 / all as f64;
    let mut words = Vec::new();
    let mut now = String::new();
    let mut from = 0;
    // The letters after the dot of an amount.
    let mut cents: Option<usize> = None;
    for (at, letter) in text.chars().chain([' ']).enumerate() {
        // Another amount follows when it has a dot of its own; without one it
        // is a quantity or a price with more than two places.
        let parted = cents == Some(2)
            && letter.is_ascii_digit()
            && text
                .chars()
                .skip(at)
                .take_while(|letter| !letter.is_whitespace())
                .any(|letter| letter == '.');
        if (letter.is_whitespace() || parted) && !now.is_empty() {
            words.push(Word {
                text: std::mem::take(&mut now),
                x: part(from)..part(at),
            });
        }
        if letter.is_whitespace() {
            cents = None;
            continue;
        }
        if now.is_empty() {
            from = at;
            cents = None;
        }
        cents = match (letter, cents) {
            ('.', _) if now.ends_with(|c: char| c.is_ascii_digit()) => Some(0),
            ('0'..='9', Some(cents)) => Some(cents + 1),
            _ => None,
        };
        now.push(letter);
    }
    words
}

/// Small letters and digits, with one space where anything else stands.
fn simple(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Where the first table of the page begins, after its headings, and its
/// columns. Headings may stand in up to three lines, such as "Unit" above
/// "Price": where that says more, they are read together.
fn table(rows: &[Row]) -> Option<(usize, Vec<Column>)> {
    let near = |a: usize, b: usize| {
        let far = rows[b].y - rows[a].y;
        far < rows[a].height.max(rows[b].height) * 1.5
    };
    let at_row = |at: usize| {
        let alone = headings(&rows[at].words).map(|columns| (at + 1, columns));
        let first = if at > 0 && near(at - 1, at) {
            at - 1
        } else {
            at
        };
        let last = if at + 1 < rows.len() && near(at, at + 1) {
            at + 1
        } else {
            at
        };
        let together = headings(&stacked(&rows[first..=last])).map(|columns| (last + 1, columns));
        most(alone, together)
    };
    let first = (0..rows.len()).find(|at| at_row(*at).is_some())?;
    let next = (first + 1 < rows.len())
        .then(|| at_row(first + 1))
        .flatten();
    most(at_row(first), next)
}

/// The one that says more, `a` when they say as much: with more columns, or
/// with more of them known by more than a short word.
fn most<T>(a: Option<(T, Vec<Column>)>, b: Option<(T, Vec<Column>)>) -> Option<(T, Vec<Column>)> {
    let says = |columns: &[Column]| {
        let known = columns.iter().filter(|column| column.kind != Kind::Short);
        (columns.len(), known.count())
    };
    match (a, b) {
        (Some(a), Some(b)) if says(&b.1) > says(&a.1) => Some(b),
        (a, b) => a.or(b),
    }
}

/// The words of a few lines as one: those above each other are read down.
fn stacked(rows: &[Row]) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    for word in rows.iter().flat_map(|row| &row.words) {
        let above = words
            .iter_mut()
            .find(|above| above.x.start < word.x.end && word.x.start < above.x.end);
        match above {
            Some(above) => {
                above.text = format!("{} {}", above.text, word.text);
                above.x = above.x.start.min(word.x.start)..above.x.end.max(word.x.end);
            }
            None => words.push(word.clone()),
        }
    }
    words.sort_by(|a, b| a.x.start.total_cmp(&b.x.start));
    words
}

/// The columns of the table, when `words` are their headings: one for the
/// amounts, one more that such a table has, and few other words.
fn headings(words: &[Word]) -> Option<Vec<Column>> {
    let mut columns: Vec<Column> = Vec::new();
    let (mut at, mut others) = (0, 0);
    while at < words.len() {
        let known = (1..=4.min(words.len() - at)).rev().find_map(|many| {
            let text: Vec<&str> = words[at..at + many]
                .iter()
                .map(|word| word.text.as_str())
                .collect();
            let title = text.join(" ");
            let name = simple(&title);
            let (_, kind) = HEADINGS.iter().find(|(heading, _)| *heading == name)?;
            Some((many, title, *kind))
        });
        let Some((many, title, kind)) = known else {
            others += 1;
            at += 1;
            continue;
        };
        columns.push(Column {
            title,
            kind,
            x: words[at].x.start..words[at + many - 1].x.end,
        });
        at += many;
    }
    let has = |kinds: &[Kind]| columns.iter().any(|column| kinds.contains(&column.kind));
    let fits = columns.len() <= WIDEST
        && has(&[Kind::Amount])
        && has(&[Kind::Quantity, Kind::Price, Kind::Words])
        && columns.len() > others;
    fits.then_some(columns)
}

/// Add the lines in `rows`, which come after the headings, to `lines`. Says
/// whether they came to an end on this page.
fn read(rows: &[Row], columns: &[Column], lines: &mut Lines) -> bool {
    // A row without an amount goes on with the line it stands nearest to.
    let mut loose: Vec<(f64, Vec<String>)> = Vec::new();
    let mut at: Vec<f64> = Vec::new();
    let first = lines.rows.len();
    let (mut ended, mut totals) = (false, Vec::new());
    for row in rows {
        let text = row.words.iter().map(|word| word.text.as_str());
        let said = simple(&text.collect::<Vec<_>>().join(" "));
        if ended || begins(&said, &ENDS) {
            ended = true;
            if TOTALS.iter().any(|total| said.contains(total))
                && let Some(amount) = last_amount(row)
            {
                totals.push((called(row), amount.0, amount.1));
            }
            continue;
        }
        let cells = cells(&row.words, columns);
        if amount(&cells[lines.amounts]).is_some() {
            at.push(row.y);
            lines.rows.push(cells);
        } else if cells[lines.amounts].is_empty() {
            loose.push((row.y, cells));
        }
        if lines.rows.len() > MOST {
            lines.rows.truncate(MOST);
            break;
        }
    }
    for (y, cells) in loose {
        let near = at
            .iter()
            .enumerate()
            .map(|(line, there)| (line, (y - there).abs()))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        // Three lines of text away at most: what is further is not of it.
        let height = rows.first().map_or(0.0, |row| row.height);
        if let Some((line, far)) = near
            && far <= height * 4.0
        {
            join(&mut lines.rows[first + line], &cells, y < at[line]);
        }
    }
    for row in &mut lines.rows[first..] {
        for cell in row {
            if let Some((end, _)) = cell.char_indices().nth(LONGEST) {
                cell.truncate(end);
            }
        }
    }
    count(lines, columns, &totals);
    ended
}

/// Whether what a row says begins with one of `words`, as whole words.
fn begins(said: &str, words: &[&str]) -> bool {
    words.iter().any(|word| {
        said.strip_prefix(word)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    })
}

/// The last amount in a row, as it is written and in hundredths.
fn last_amount(row: &Row) -> Option<(String, i64)> {
    row.words
        .iter()
        .rev()
        .find_map(|word| Some((word.text.clone(), amount(&word.text)?)))
}

/// What a row calls its total: its words before the first number.
fn called(row: &Row) -> String {
    let words = row.words.iter().map(|word| word.text.as_str());
    let words: Vec<&str> = words.take_while(|word| amount(word).is_none()).collect();
    let words = words.join(" ");
    words
        .trim_end_matches(|c: char| !c.is_alphanumeric() && c != ')')
        .chars()
        .take(100)
        .collect()
}

/// Put what `more` says in the cells of `row`, before what they say or after.
fn join(row: &mut [String], more: &[String], before: bool) {
    for (cell, more) in row.iter_mut().zip(more) {
        if more.is_empty() {
            continue;
        }
        *cell = match (cell.is_empty(), before) {
            (true, _) => more.clone(),
            (false, true) => format!("{more} {cell}"),
            (false, false) => format!("{cell} {more}"),
        };
    }
}

/// Each word of a row in its column: the way that puts them nearest to
/// their headings, in the order they stand in.
fn cells(words: &[Word], columns: &[Column]) -> Vec<String> {
    let many = columns.len();
    // The least it costs with the words so far, the last in each column, and
    // the column the word before is in then.
    let mut least = vec![0.0; many];
    let mut before: Vec<Vec<usize>> = Vec::with_capacity(words.len());
    for word in words {
        let mut from = Vec::with_capacity(many);
        let mut next = Vec::with_capacity(many);
        let mut best = 0;
        for column in 0..many {
            if least[column] < least[best] {
                best = column;
            }
            from.push(best);
            next.push(least[best] + far(word, columns, column));
        }
        before.push(from);
        least = next;
    }
    let mut column = (0..many)
        .min_by(|a, b| least[*a].total_cmp(&least[*b]))
        .unwrap_or_default();
    let mut cells = vec![String::new(); many];
    for (word, from) in words.iter().zip(&before).rev() {
        let cell = &mut cells[column];
        *cell = if cell.is_empty() {
            word.text.clone()
        } else {
            format!("{} {cell}", word.text)
        };
        column = from[column];
    }
    cells
}

/// What it costs to put a word where words of its kind do not belong, as if
/// it stood so much further away: a tenth of the page.
const ILL: f64 = 1000.0;

/// The signs of money.
const SIGNS: [&str; 5] = ["PHP", "Php", "P", "₱", "$"];

/// Whether it can only be an amount, though it may have been read wrong:
/// figures alone, with a comma or two places after a dot.
fn looks_like_money(text: &str) -> bool {
    let sign = SIGNS.iter().find_map(|sign| text.strip_prefix(sign));
    let figures = sign.unwrap_or(text).trim_matches(['(', ')', '-', ' ']);
    let places = figures
        .rsplit_once('.')
        .is_some_and(|(_, places)| places.len() == 2);
    figures.contains(|c: char| c.is_ascii_digit())
        && figures
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, ',' | '.'))
        && (places || figures.contains(','))
}

/// How ill `word` stands in a column.
fn far(word: &Word, columns: &[Column], at: usize) -> f64 {
    let column = &columns[at];
    let middle = word.middle();
    let beside = |x: &Range<f64>| (x.start - middle).max(middle - x.end).max(0.0);
    let money = looks_like_money(&word.text);
    let number = money || exact(&word.text).is_some();
    match column.kind {
        // All the room between its neighbours.
        Kind::Words => {
            let start = at.checked_sub(1).map_or(0.0, |left| columns[left].x.end);
            let end = columns.get(at + 1).map_or(f64::MAX, |right| right.x.start);
            beside(&(start..end)) + if money { ILL } else { 0.0 }
        }
        Kind::Short => beside(&column.x) + if money { ILL } else { 0.0 },
        Kind::Quantity | Kind::Price | Kind::Amount | Kind::Number => {
            beside(&column.x) + if number { 0.0 } else { ILL }
        }
    }
}

/// Which lines do not multiply, and which total they add up to.
fn count(lines: &mut Lines, columns: &[Column], totals: &[(String, String, i64)]) {
    let only = |kind: Kind| {
        let mut of = (0..columns.len()).filter(|at| columns[*at].kind == kind);
        of.next().filter(|_| of.next().is_none())
    };
    let amounts = lines.amounts;
    if let (Some(quantity), Some(price)) = (only(Kind::Quantity), only(Kind::Price)) {
        lines.off = (0..lines.rows.len())
            .filter(|at| {
                let row = &lines.rows[*at];
                // A quantity may have its unit with it, such as "10 bags".
                let quantity = row[quantity].split_whitespace().next();
                let (Some(quantity), price) = (quantity, &row[price]) else {
                    return false;
                };
                if price.is_empty() {
                    return false;
                }
                let read = (exact(quantity), exact(price), amount(&row[amounts]));
                let (Some(quantity), Some(price), Some(amount)) = read else {
                    return true;
                };
                // In ten-thousandths each, so the product is in hundred
                // millionths, and an amount in hundredths.
                let product = i128::from(quantity) * i128::from(price);
                (product - i128::from(amount) * 1_000_000).abs() > 1_000_000
            })
            .collect();
    }
    let sum: Option<i64> = lines
        .rows
        .iter()
        .map(|row| amount(&row[amounts]))
        .try_fold(0_i64, |sum, amount| sum.checked_add(amount?));
    let same = totals.iter().find(|(.., total)| Some(*total) == sum);
    lines.adds_up = same.is_some();
    lines.total = same
        .or(totals.first())
        .map(|(called, written, _)| (called.clone(), written.clone()));
}

/// An amount in hundredths, as it is written on an invoice: "1,234.50",
/// "₱ 1,234.50", "PHP 50" or "(25.00)".
fn amount(text: &str) -> Option<i64> {
    let exact = exact(text)?;
    (exact % 100 == 0).then_some(exact / 100)
}

/// The same with four places, as a quantity may have.
fn exact(text: &str) -> Option<i64> {
    let text = text.trim();
    let (text, less) = match text
        .strip_prefix('(')
        .and_then(|text| text.strip_suffix(')'))
    {
        Some(inside) => (inside, true),
        None => (text, false),
    };
    let (text, less) = text
        .strip_prefix('-')
        .map_or((text, less), |rest| (rest, !less));
    let text = SIGNS
        .iter()
        .find_map(|sign| text.strip_prefix(sign))
        .unwrap_or(text)
        .trim_start();
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let mut groups = whole.split(',');
    let first = groups.next()?;
    let rest: Vec<&str> = groups.collect();
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let grouped = rest.iter().all(|group| group.len() == 3 && digits(group));
    if !digits(first) || !grouped || (!rest.is_empty() && first.len() > 3) {
        return None;
    }
    if part.len() > 4 || !part.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let whole: i64 = [first, &rest.concat()].concat().parse().ok()?;
    let part: i64 = format!("{part:0<4}").parse().ok()?;
    let exact = whole.checked_mul(10_000)?.checked_add(part)?;
    Some(if less { -exact } else { exact })
}

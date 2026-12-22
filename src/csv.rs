//! One line of a CSV file, as every file we give people writes it.

/// `cells` in quotes, as RFC 4180 has them.
///
/// A spreadsheet runs a cell that starts like a formula, and people choose
/// titles and names: an apostrophe makes it text.
#[must_use]
pub fn line(cells: impl IntoIterator<Item = String>) -> String {
    let cells: Vec<_> = cells
        .into_iter()
        .map(|cell| {
            let guard = if cell.starts_with(['=', '+', '-', '@', '\t', '\r']) {
                "'"
            } else {
                ""
            };
            format!("\"{guard}{}\"", cell.replace('"', "\"\""))
        })
        .collect();
    cells.join(",") + "\r\n"
}

/// What has Excel read the file as UTF-8, or ñ would be garbled.
pub const MARK: &str = "\u{feff}";

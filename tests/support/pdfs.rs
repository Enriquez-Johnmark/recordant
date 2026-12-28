//! What other programs say of a PDF we made (W9.5, D-213), each in its own
//! container: veraPDF of the PDF Association, which no server of ours has,
//! whether it is PDF/A, and Poppler which words are in it.

use std::io::Write;
use std::process::{Command, Output, Stdio};

/// Kept in step with `scripts/tools-image.sh`.
pub const VERAPDF: &str =
    "verapdf/cli@sha256:63368707c56282f201d51c04b6697e0f25ba80fae48a855955cecb31512f2d88";

/// Run `script` in a container of `image` with `pdf` as what it reads.
fn ask(image: &str, script: &str, pdf: &[u8]) -> Output {
    let mut container = Command::new("docker")
        .args(["run", "--rm", "--interactive", "--network", "none"])
        .args(["--pull", "never", "--entrypoint", "sh", image, "-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("docker");
    let mut file = container.stdin.take().expect("a pipe");
    file.write_all(pdf).expect("the container takes the file");
    drop(file);
    container.wait_with_output().expect("an answer")
}

/// Fails with the rules it breaks unless `pdf` is PDF/A-2u.
pub fn assert_pdf_a(pdf: &[u8]) {
    let script = "cat > /tmp/file.pdf && /opt/verapdf/verapdf --flavour 2u --format text --verbose /tmp/file.pdf";
    let ended = ask(VERAPDF, script, pdf);
    let said = String::from_utf8_lossy(&ended.stdout);
    assert!(
        said.starts_with("PASS ") && ended.status.success(),
        "{said}\n{}",
        String::from_utf8_lossy(&ended.stderr)
    );
}

/// The words Poppler finds in `pdf`, or with `-bbox` where they stand. Fails
/// when it has anything to complain about.
pub fn found(pdf: &[u8], options: &str) -> String {
    let ended = ask("recordant-tools", &format!("pdftotext {options} - -"), pdf);
    assert!(
        ended.status.success() && ended.stderr.is_empty(),
        "{ended:?}"
    );
    String::from_utf8(ended.stdout).expect("text")
}

/// What LibreOffice reads in `file`, a document with the ending `ending`.
pub fn text_of(file: &[u8], ending: &str) -> String {
    let script = format!(
        "export HOME=/tmp && cat > /tmp/file.{ending} && soffice --headless --norestore --convert-to 'txt:Text (encoded):UTF8' --outdir /tmp/out /tmp/file.{ending} >&2 && cat /tmp/out/file.txt"
    );
    let ended = ask("recordant-tools", &script, file);
    assert!(ended.status.success(), "{ended:?}");
    String::from_utf8(ended.stdout).expect("text")
}

/// The same, page by page.
pub fn words(pdf: &[u8]) -> Vec<String> {
    let said = found(pdf, "-layout");
    let mut pages: Vec<String> = said.split('\u{c}').map(ToOwned::to_owned).collect();
    pages.pop();
    pages
}

/// Where Poppler finds the first `word` of a page: its left, top, right and
/// bottom edge in points, from the upper left.
pub fn place(pdf: &[u8], page: u32, word: &str) -> Vec<f64> {
    let places = found(pdf, &format!("-bbox -f {page} -l {page}"));
    let line = places
        .lines()
        .find(|line| line.contains(&format!(">{word}<")))
        .unwrap_or_else(|| panic!("{word} in {places}"));
    line.split('"')
        .skip(1)
        .step_by(2)
        .map(|number| number.parse().expect("a number"))
        .collect()
}

/// How high each page is for its width.
pub fn shapes(pdf: &[u8]) -> Vec<f64> {
    found(pdf, "-bbox")
        .lines()
        .filter_map(|line| line.trim().strip_prefix("<page "))
        .map(|page| {
            let sides: Vec<f64> = page
                .split('"')
                .skip(1)
                .step_by(2)
                .map(|number| number.parse().expect("a number"))
                .collect();
            sides[1] / sides[0]
        })
        .collect()
}

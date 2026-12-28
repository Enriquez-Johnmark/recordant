//! W9.5 (D-213): the PDF/A file we write of page pictures and their words:
//! veraPDF finds nothing wrong with it, and another program finds the words
//! where they stand.

mod support;

use app::pdfa::{PdfA, Piece, WIDE};
use laravel::time::Timestamp;
use support::pdfs::{assert_pdf_a, found, place};
use support::tools::tools_ready;

fn piece(text: &str, x: f64, y: f64, angle: f64, length: f64, height: f64) -> Piece {
    Piece {
        text: text.to_owned(),
        x,
        y,
        angle,
        length,
        height,
    }
}

fn picture(name: &str) -> Vec<u8> {
    std::fs::read(format!("tests/files/reading/{name}")).expect("a picture")
}

fn begun(title: &str) -> PdfA {
    let at: Timestamp = "2026-12-28T01:02:03Z".parse().expect("a moment");
    PdfA::new(title, at)
}

#[test]
fn it_is_pdf_a_and_its_words_are_found() {
    if !tools_ready() {
        return;
    }
    let mut pdf = begun("Resibo & <lease> – Peña\u{0}");
    pdf.page(
        &picture("scan.jpg"),
        Some(595.0),
        &[
            piece("Señor Peña ₱1,500.00", 1000.0, 2000.0, 0.0, 4000.0, 250.0),
            piece("below", 1000.0, 3000.0, 0.0, 1000.0, 250.0),
            piece("\u{0}\u{feff}", 0.0, 0.0, 0.0, 1.0, 1.0),
            piece("lost", f64::NAN, 0.0, 0.0, 1.0, 1.0),
        ],
    )
    .expect("a page");
    // More letters than one font has, and one that takes two parts in UTF-16.
    let many: String = (0x4E00..0x4E00 + 300).filter_map(char::from_u32).collect();
    pdf.page(
        &picture("invoice-upside-down.jpg"),
        Some(842.0),
        &[
            piece(&format!("{many}𝒳"), 100.0, 5000.0, 0.0, 9000.0, 40.0),
            piece("turned", 9000.0, 1000.0, 180.0, 2000.0, 300.0),
            piece("downwards", 2000.0, 7000.0, 90.0, 2000.0, 300.0),
        ],
    )
    .expect("a page");
    // One in colour.
    let photo = std::fs::read("tests/files/formats/photo.jpg").expect("a photo");
    pdf.page(&photo, Some(300.0), &[]).expect("a page");
    pdf.finish().expect("the end");
    let pdf = pdf.take();

    let words = found(&pdf, "");
    assert!(words.contains("Señor Peña ₱1,500.00\n"), "{words}");
    assert!(words.contains("below"), "{words}");
    assert!(!words.contains("lost"), "{words}");
    let title = "<rdf:li xml:lang=\"x-default\">Resibo &amp; &lt;lease&gt; – Peña</rdf:li>";
    assert!(String::from_utf8_lossy(&pdf).contains(title));
    let compact: String = words.split_whitespace().collect();
    assert!(compact.contains(&format!("{many}𝒳")), "{words}");
    assert_pdf_a(&pdf);

    // Each where it stands: in points, from the upper left.
    let near = |found: Vec<f64>, expected: [f64; 4]| {
        for (found, expected) in found.iter().zip(expected) {
            // Part of a letter may hang below its foot.
            assert!((found - expected).abs() < 10.0, "{found} is not {expected}");
        }
    };
    let point = 595.0 / WIDE;
    near(
        place(&pdf, 1, "below"),
        [
            1000.0 * point,
            2750.0 * point,
            2000.0 * point,
            3000.0 * point,
        ],
    );
    let point = 842.0 / WIDE;
    near(
        place(&pdf, 2, "turned"),
        [
            7000.0 * point,
            1000.0 * point,
            9000.0 * point,
            1300.0 * point,
        ],
    );
    near(
        place(&pdf, 2, "downwards"),
        [
            2000.0 * point,
            7000.0 * point,
            2300.0 * point,
            9000.0 * point,
        ],
    );
}

#[test]
fn a_page_is_no_larger_than_a_pdf_may_have_it() {
    let mut pdf = begun("Plan");
    for wide in [0.0, 1.0, 1e9] {
        pdf.page(&picture("scan.jpg"), Some(wide), &[])
            .expect("a page");
    }
    let upright = "invoice-straight.jpg";
    pdf.page(&picture(upright), Some(1e9), &[]).expect("a page");
    // One that does not say how large it is: as on A4, upright or lying.
    for name in [
        "scan.jpg",
        "invoice-straight.jpg",
        "../findings/receipt.jpg",
    ] {
        pdf.page(&picture(name), None, &[]).expect("a page");
    }
    pdf.finish().expect("the end");
    let pdf = pdf.take();
    let said = String::from_utf8_lossy(&pdf);
    let pages: Vec<_> = said
        .split("/MediaBox [0 0 ")
        .skip(1)
        .map(|page| page.split_once(']').expect("a size").0)
        .collect();
    assert_eq!(
        pages,
        [
            "5.000 3.000",
            "5.000 3.000",
            "14400.000 8640.000",
            "10185.600 14400.000",
            "841.890 505.134",
            "595.280 841.583",
            "763.398 595.280"
        ]
    );
    assert!(!said.contains("NaN"));
    if tools_ready() {
        assert_pdf_a(&pdf);
    }
}

#[test]
fn what_is_no_jpeg_is_refused() {
    let scan = picture("scan.jpg");
    let mut pdf = begun("x");
    for wrong in [
        &b""[..],
        b"%PDF-1.7",
        b"\xFF\xD8",
        b"\xFF\xD8\xFF\xE0\x00\x00",
        b"\xFF\xD8\xFF\xDA\x00\x02",
        // No width, no height, and four colours.
        b"\xFF\xD8\xFF\xC0\x00\x0B\x08\x00\x10\x00\x00\x03\x00\x00\x00",
        b"\xFF\xD8\xFF\xC0\x00\x0B\x08\x00\x00\x00\x10\x03\x00\x00\x00",
        b"\xFF\xD8\xFF\xC0\x00\x0B\x08\x00\x10\x00\x10\x04\x00\x00\x00",
        &scan[..20],
    ] {
        assert!(pdf.page(wrong, None, &[]).is_err(), "{wrong:?}");
    }
    assert!(pdf.finish().is_err(), "it has no page");
}

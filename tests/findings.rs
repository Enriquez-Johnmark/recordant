//! W14.5 (D-218): the reference number in a QR code or barcode, and line
//! items, found on the pages of a file whose text was read. They are
//! proposals: the filing form starts with the number, and someone who can
//! change the Document confirms the lines or refuses them.

mod support;

use app::activity::DOWNLOAD_NOT_LOGGED;
use app::findings::codes::reference;
use app::findings::lines::{Lines, MOST, Place, find};
use app::findings::{self, CHANGED};
use app::jobs::{LookAtPages, ReadMissing, ReadVersion};
use app::models::User;
use app::storage::Marks;
use app::testing::fixtures;
use laravel::db;
use laravel::queue::{self, QueueFake};
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::findings::{found, lines};
use support::folders::{Office, in_a, logged, office};
use support::reading::{progress, read, sample, storage, tools, version_of};
use support::storage::{app_with_storage, storage_running};
use support::tools::tools_ready;
use support::trash::lease;

const PDF: &str = "application/pdf";

/// What the codes of a page say, each `"square"` or `"bars"`.
fn says(codes: &[(&str, &str)]) -> Option<(String, bool)> {
    let codes: Vec<_> = codes
        .iter()
        .map(|(kind, text)| ((*kind).to_owned(), (*text).to_owned()))
        .collect();
    reference(&codes)
}

#[test]
fn a_code_is_a_reference_only_when_it_says_so() {
    for (text, number) in [
        ("OR-2026-0042", Some("OR-2026-0042")),
        ("  000123 ", Some("000123")),
        ("SI 0042", Some("SI 0042")),
        // By a name for it, whatever else is there.
        ("Invoice No.: SI/0042\nTotal: 50.00", Some("SI/0042")),
        ("TIN=123456789|OR No=77-1|Date=2026-12-01", Some("77-1")),
        (
            "https://pay.example/r?tin=123&or_no=OR%2D77+A#top",
            Some("OR-77 A"),
        ),
        (r#"{"seller": 5, "invoiceNo": 4200017}"#, Some("4200017")),
        (r#"{"ref_no": "R-1"}"#, Some("R-1")),
        // A payment code, and anyone's text.
        ("00020101021128590011ph.ppmi.p2m0111", None),
        ("0002010102115802PH5910SARISARI01", None),
        ("https://shop.example/menu", None),
        ("https://shop.example/menu?table=12", None),
        ("https://shop.example/r?or_no=%ZZ1", None),
        (r#"{"or_no": {"a": 1}}"#, None),
        (r#"{"total": "50.00"}"#, None),
        ("Thank you", None),
        ("Buy 1 and take 1 on all days", None),
        ("50.00", None),
        ("12", None),
        ("Invoice No.: <b>1</b>", None),
        ("", None),
    ] {
        let read = says(&[("square", text)]);
        assert_eq!(
            read,
            number.map(|number| (number.to_owned(), true)),
            "{text}"
        );
    }
    let long = "1".repeat(101);
    assert_eq!(says(&[("square", &long)]), None);
    assert!(says(&[("square", &long[1..])]).is_some());
}

#[test]
fn a_square_code_comes_before_bars_and_two_that_differ_say_nothing() {
    let one = |number: &str, square| Some((number.to_owned(), square));
    let (square, bars) = ("square", "bars");
    assert_eq!(says(&[(bars, "P-9"), (square, "OR-1")]), one("OR-1", true));
    assert_eq!(says(&[(bars, "P-9"), (square, "Hello")]), one("P-9", false));
    assert_eq!(
        says(&[(square, "OR-1"), (square, "OR-1")]),
        one("OR-1", true)
    );
    assert_eq!(says(&[(square, "OR-1"), (square, "OR-2")]), None);
    // Which of the two is meant, no other code decides.
    let three = [(square, "OR-1"), (square, "OR-2"), (bars, "OR-1")];
    assert_eq!(says(&three), None);
    assert_eq!(says(&[]), None);
}

/// Words at a place, 100 for each letter and 200 high.
fn at(text: &str, x: f64, y: f64) -> Place {
    #[expect(clippy::cast_precision_loss, reason = "short words")]
    let long = text.chars().count() as f64 * 100.0;
    (text.to_owned(), x, y, 0.0, long, 200.0)
}

/// A page of rows 300 apart, each with its words and where they begin.
fn page(rows: &[&[(&str, f64)]]) -> Vec<Place> {
    (1..)
        .zip(rows)
        .flat_map(|(row, words)| {
            words
                .iter()
                .map(move |(text, x)| at(text, *x, f64::from(row) * 300.0))
        })
        .collect()
}

/// A page of rows, each as far down as it says.
fn placed(rows: &[(f64, &[(&str, f64)])]) -> Vec<Place> {
    let words = |(y, words): &(f64, &[(&str, f64)])| -> Vec<Place> {
        words.iter().map(|(text, x)| at(text, *x, *y)).collect()
    };
    rows.iter().flat_map(words).collect()
}

const HEAD: &[(&str, f64)] = &[
    ("Qty", 0.0),
    ("Description", 1000.0),
    ("Unit Price", 5000.0),
    ("Amount", 8000.0),
];

fn table(rows: &[&[(&str, f64)]]) -> Option<Lines> {
    let mut all: Vec<&[(&str, f64)]> = vec![&[("SALES INVOICE No. 42", 0.0)], HEAD];
    all.extend(rows);
    find(&[page(&all)], false)
}

fn cells(lines: &Lines) -> Vec<Vec<&str>> {
    lines
        .rows
        .iter()
        .map(|row| row.iter().map(String::as_str).collect())
        .collect()
}

#[test]
fn the_lines_of_a_table_are_found_and_added_up() {
    let lines = table(&[
        &[
            ("2", 0.0),
            ("Rice, 25 kg", 1000.0),
            ("1,350.00", 5000.0),
            ("2,700.00", 7900.0),
        ],
        // What it says goes on below, without an amount.
        &[("in two sacks", 1000.0)],
        &[
            ("6", 0.0),
            ("Oil", 1000.0),
            ("95.50", 5200.0),
            ("P 573.00", 7900.0),
        ],
        &[("Total Sales", 5000.0), ("3,273.00", 7900.0)],
        &[("Less: VAT", 5000.0), ("350.68", 7900.0)],
        &[("Received in good order, 1 January 2027", 0.0)],
    ])
    .expect("a table");
    assert_eq!(
        lines.columns,
        ["Qty", "Description", "Unit Price", "Amount"]
    );
    assert_eq!((lines.page, lines.amounts), (1, 3));
    assert_eq!(
        cells(&lines),
        [
            ["2", "Rice, 25 kg in two sacks", "1,350.00", "2,700.00"],
            ["6", "Oil", "95.50", "P 573.00"],
        ]
    );
    let total = Some(("Total Sales".to_owned(), "3,273.00".to_owned()));
    assert_eq!((&lines.total, lines.adds_up), (&total, true));
    assert_eq!((lines.off.len(), lines.more), (0, false));
}

#[test]
fn it_says_what_does_not_add_up() {
    let line = |quantity: &'static str, price: &'static str, amount: &'static str| {
        [
            (quantity, 0.0),
            ("Thing", 1000.0),
            (price, 5000.0),
            (amount, 8000.0),
        ]
    };
    let rows = [
        line("2", "10.00", "20.00"),
        line("3", "10.00", "20.00"),
        // Read wrong, so that nobody can tell.
        line("1", "1,3502", "13.50"),
        line("2.5 kg", "10.10", "25.25"),
        line("3", "3.33", "10.00"),
        line("-1", "5.00", "(5.00)"),
        line("1", "Free", "0.00"),
    ];
    let mut all: Vec<&[(&str, f64)]> = rows.iter().map(|row| &row[..]).collect();
    all.push(&[("Amount Due", 5000.0), ("83.76", 8000.0)]);
    let lines = table(&all).expect("a table");
    // A centavo is lost where a price was rounded: 3 times 3.33. What has no
    // price is not multiplied.
    assert_eq!(lines.off, [1, 2]);
    assert_eq!(
        lines.total,
        Some(("Amount Due".to_owned(), "83.76".to_owned()))
    );
    assert!(!lines.adds_up, "{lines:?}");
    // The one they do add up to is told, when there are several.
    all.push(&[("TOTAL", 5000.0), ("83.75", 8000.0)]);
    let lines = table(&all).expect("a table");
    assert_eq!(lines.total, Some(("TOTAL".to_owned(), "83.75".to_owned())));
    assert!(lines.adds_up);
    // None is there.
    all.truncate(rows.len());
    let lines = table(&all).expect("a table");
    assert_eq!((lines.total, lines.adds_up), (None, false));
}

#[test]
fn a_page_askew_and_in_pieces_is_read_too() {
    let turn = |places: Vec<Place>, way: f64| -> Vec<Place> {
        let (sin, cos) = way.to_radians().sin_cos();
        places
            .into_iter()
            .map(|(text, x, y, _, long, high)| {
                (text, x * cos - y * sin, x * sin + y * cos, way, long, high)
            })
            .collect()
    };
    let straight = page(&[
        HEAD,
        // Two columns read as one piece.
        &[
            ("10", 0.0),
            ("Cement, 40 kg 245.00", 3600.0),
            ("2,450.00", 8000.0),
        ],
        &[("Total", 5000.0), ("2,450.00", 8000.0)],
    ]);
    for way in [0.0, 4.0, -6.0, 90.0, 180.0] {
        let lines = find(&[turn(straight.clone(), way)], false).expect("a table");
        let cement = ["10", "Cement, 40 kg", "245.00", "2,450.00"];
        assert_eq!(cells(&lines), [cement], "{way}");
        assert!(lines.adds_up, "{way}");
    }
}

#[test]
fn amounts_have_their_signs_and_stand_alone() {
    // The sign of the peso stands apart from the price it belongs to.
    let signs: &[(&str, f64)] = &[
        ("6", 0.0),
        ("Oil", 1000.0),
        ("P", 4600.0),
        ("95.50", 5200.0),
        ("P", 7600.0),
        ("573.00", 7900.0),
    ];
    let lines = table(&[signs]).expect("a table");
    assert_eq!(cells(&lines), [["6", "Oil", "P 95.50", "P 573.00"]]);
    // A price a little to the left of its heading is no word of the thing.
    let left: &[(&str, f64)] = &[
        ("6", 0.0),
        ("Oil", 1000.0),
        ("95.50", 4200.0),
        ("573.00", 7900.0),
    ];
    let lines = table(&[left]).expect("a table");
    assert_eq!(cells(&lines), [["6", "Oil", "95.50", "573.00"]]);
    // Two amounts that were read as one word.
    let mut places = page(&[HEAD, &[("10", 0.0), ("Cement", 1000.0)]]);
    places.push((
        "245.002,450.00".to_owned(),
        5000.0,
        600.0,
        0.0,
        3800.0,
        200.0,
    ));
    let lines = find(&[places], false).expect("a table");
    assert_eq!(cells(&lines), [["10", "Cement", "245.00", "2,450.00"]]);
}

#[test]
fn what_stands_far_below_is_not_of_a_line() {
    let line: &[(&str, f64)] = &[("2", 0.0), ("Rice", 1000.0), ("10.00", 8000.0)];
    let thanks: &[(&str, f64)] = &[("Salamat po", 1000.0)];
    let near = table(&[line, &[], thanks]).expect("a table");
    assert_eq!(cells(&near), [["2", "Rice Salamat po", "", "10.00"]]);
    let far = table(&[line, &[], &[], thanks]).expect("a table");
    assert_eq!(cells(&far), [["2", "Rice", "", "10.00"]]);
    // What goes on and on is cut.
    let mut places = page(&[HEAD, &[("2", 0.0), ("10.00", 8000.0)]]);
    places.push(("very ".repeat(150), 1000.0, 900.0, 0.0, 3500.0, 200.0));
    let long = find(&[places], false).expect("a table");
    assert_eq!(long.rows[0][1].chars().count(), 500);
    // Neither is a row whose amount is no number.
    let free: &[(&str, f64)] = &[("1", 0.0), ("Pen", 1000.0), ("Free", 8000.0)];
    let free = table(&[line, free]).expect("a table");
    assert_eq!(cells(&free), [["2", "Rice", "", "10.00"]]);
}

#[test]
fn lines_half_a_letter_apart_are_two_lines() {
    let mut places = page(&[HEAD]);
    // The letters are 200 high.
    for (y, words) in [
        (600.0, ["2", "Rice", "10.00"]),
        (700.0, ["3", "Eggs", "30.00"]),
    ] {
        for (word, x) in words.into_iter().zip([0.0, 1000.0, 8000.0]) {
            places.push(at(word, x, y));
        }
    }
    let lines = find(&[places], false).expect("a table");
    assert_eq!(
        cells(&lines),
        [["2", "Rice", "", "10.00"], ["3", "Eggs", "", "30.00"]]
    );
}

#[test]
fn what_has_no_height_is_not_read() {
    let line: &[(&str, f64)] = &[("2", 0.0), ("Rice", 1000.0), ("10.00", 8000.0)];
    let mut places = page(&[HEAD, line, line]);
    // It would end the table between its two lines.
    places.push(("Total".to_owned(), 0.0, 750.0, 0.0, 500.0, 0.0));
    let lines = find(&[places], false).expect("a table");
    assert_eq!(cells(&lines), [["2", "Rice", "", "10.00"]; 2]);
}

#[test]
fn a_table_that_ended_does_not_go_on_over_the_page() {
    let line: &[(&str, f64)] = &[("2", 0.0), ("Rice", 1000.0), ("10.00", 8000.0)];
    let total: &[(&str, f64)] = &[("Total", 5000.0), ("10.00", 8000.0)];
    let pages = [page(&[HEAD, line, total]), page(&[HEAD, line, total])];
    let lines = find(&pages, false).expect("a table");
    assert_eq!(cells(&lines), [["2", "Rice", "", "10.00"]]);
    assert!(!lines.more);
}

#[test]
fn headings_may_stand_above_each_other_and_in_filipino() {
    let mut places = vec![
        at("Unit", 5000.0, 180.0),
        at("Qty", 0.0, 300.0),
        at("Particulars", 1000.0, 300.0),
        at("Amount", 8000.0, 300.0),
        at("Price", 5000.0, 420.0),
    ];
    places.extend([at("2", 0.0, 800.0), at("Rice", 1000.0, 800.0)]);
    places.extend([at("5.00", 5000.0, 800.0), at("10.00", 8000.0, 800.0)]);
    let lines = find(&[places], false).expect("a table");
    assert_eq!(
        lines.columns,
        ["Qty", "Particulars", "Unit Price", "Amount"]
    );
    assert_eq!(cells(&lines), [["2", "Rice", "5.00", "10.00"]]);

    let resibo: &[&[(&str, f64)]] = &[
        &[
            ("Bilang", 0.0),
            ("Paglalarawan", 1000.0),
            ("Presyo", 5000.0),
            ("Halaga", 8000.0),
        ],
        &[
            ("2", 0.0),
            ("Bigas", 1000.0),
            ("50", 5000.0),
            ("100", 8000.0),
        ],
        &[("Kabuuan:", 5000.0), ("₱100.00", 8000.0)],
    ];
    let lines = find(&[page(resibo)], false).expect("a table");
    assert_eq!(
        lines.total,
        Some(("Kabuuan".to_owned(), "₱100.00".to_owned()))
    );
    assert!(lines.adds_up);
}

const LINE: &[(&str, f64)] = &[("2", 0.0), ("Rice", 1000.0), ("10.00", 8000.0)];

#[test]
fn headings_are_read_together_when_they_are_near_and_say_more() {
    let three: &[(&str, f64)] = &[("Qty", 0.0), ("Description", 1000.0), ("Amount", 8000.0)];
    let columns = |further: f64, below: (&str, f64)| {
        let page = placed(&[(300.0, three), (300.0 + further, &[below]), (1500.0, LINE)]);
        let lines = find(&[page], false).expect("a table");
        assert_eq!(lines.rows.len(), 1, "{further}");
        lines.columns
    };
    // From one line and a half on, a word is not of the headings.
    let four = ["Qty", "Description", "UOM", "Amount"];
    assert_eq!(columns(250.0, ("UOM", 5000.0)), four);
    assert_eq!(
        columns(300.0, ("UOM", 5000.0)),
        ["Qty", "Description", "Amount"]
    );
    let above = placed(&[(300.0, &[("UOM", 5000.0)]), (600.0, three), (1500.0, LINE)]);
    let lines = find(&[above], false).expect("a table");
    assert_eq!(lines.columns, ["Qty", "Description", "Amount"]);
    // They say as much without it.
    let same = columns(250.0, ("in PHP", 8000.0));
    assert_eq!(same, ["Qty", "Description", "Amount"]);
}

#[test]
fn headings_above_each_other_are_read_down_and_those_beside_are_not() {
    let read = |above: &[(&str, f64)], below: &[(&str, f64)]| {
        let page = placed(&[(300.0, above), (420.0, below), (1500.0, LINE)]);
        find(&[page], false).expect("a table").columns
    };
    let above: &[(&str, f64)] = &[
        ("Qty", 0.0),
        ("Description", 1000.0),
        ("Unit", 5200.0),
        ("Amount", 8000.0),
    ];
    let below: &[(&str, f64)] = &[("Price", 5000.0)];
    let four = ["Qty", "Description", "Unit Price", "Amount"];
    assert_eq!(read(above, below), four);
    // Each ends where the one in the other line begins.
    let above: &[(&str, f64)] = &[("Qty", 400.0), ("Description", 2000.0), ("Amount", 8000.0)];
    let below: &[(&str, f64)] = &[("UOM", 100.0), ("Code", 700.0)];
    let five = ["UOM", "Qty", "Code", "Description", "Amount"];
    assert_eq!(read(above, below), five);
}

#[test]
fn headings_may_have_fewer_unknown_ones_among_them() {
    let mut head = vec![
        ("Qty", 0.0),
        ("Description", 1000.0),
        ("Grade", 5000.0),
        ("Make", 6000.0),
        ("Amount", 8000.0),
    ];
    let lines = find(&[page(&[&head, LINE])], false).expect("a table");
    assert_eq!(lines.columns, ["Qty", "Description", "Amount"]);
    head.insert(3, ("Lot", 5600.0));
    assert_eq!(find(&[page(&[&head, LINE])], false), None);
}

#[test]
fn headings_that_begin_with_a_total_do_not_end_their_table() {
    let head: &[(&str, f64)] = &[("Total", 0.0), ("Particulars", 1000.0)];
    let line: &[(&str, f64)] = &[("10.00", 0.0), ("Rice", 1000.0)];
    let lines = find(&[page(&[head, line])], false).expect("a table");
    assert_eq!(cells(&lines), [["10.00", "Rice"]]);
}

#[test]
fn a_stamp_across_the_page_does_not_turn_it() {
    let mut places = page(&[HEAD, LINE]);
    let letters: usize = places.iter().map(|place| place.0.chars().count()).sum();
    // Two pieces that together have as many letters as the page.
    for half in [letters / 2, letters - letters / 2] {
        places.push(("X".repeat(half), 3000.0, 4000.0, -30.0, 900.0, 200.0));
    }
    let lines = find(&[places], false).expect("a table");
    assert_eq!(cells(&lines), [["2", "Rice", "", "10.00"]]);
}

#[test]
fn a_word_between_two_columns_is_in_the_nearer_one() {
    let head: &[(&str, f64)] = &[("Qty", 0.0), ("Unit Price", 5000.0), ("Amount", 8000.0)];
    let line: &[(&str, f64)] = &[("7", 950.0), ("5.00", 5000.0), ("35.00", 8000.0)];
    let lines = find(&[page(&[head, line])], false).expect("a table");
    assert_eq!(cells(&lines), [["7", "5.00", "35.00"]]);
    // A sum in what the thing is called is not its unit.
    let head: &[(&str, f64)] = &[
        ("Qty", 0.0),
        ("Unit", 600.0),
        ("Description", 2000.0),
        ("Amount", 8000.0),
    ];
    let load: &[(&str, f64)] = &[("2", 0.0), ("1,000 pesos load", 1100.0), ("50.00", 8000.0)];
    let rice: &[(&str, f64)] = &[("2", 0.0), ("Rice", 2000.0), ("50.00", 8000.0)];
    let lines = find(&[page(&[head, load, rice])], false).expect("a table");
    assert_eq!(
        cells(&lines),
        [
            ["2", "", "1,000 pesos load", "50.00"],
            ["2", "", "Rice", "50.00"]
        ]
    );
}

#[test]
fn what_goes_on_above_or_below_is_of_the_line_it_is_nearest_to() {
    let other: &[(&str, f64)] = &[("3", 0.0), ("Eggs", 1000.0), ("30.00", 8000.0)];
    let above: &[(&str, f64)] = &[("From Cebu,", 1000.0)];
    let below: &[(&str, f64)] = &[("one tray", 1000.0)];
    let pages = [
        page(&[HEAD, LINE, other]),
        page(&[HEAD, LINE, &[], above, other, below]),
    ];
    let lines = find(&pages, false).expect("a table");
    let said: Vec<&str> = cells(&lines).iter().map(|row| row[1]).collect();
    assert_eq!(said, ["Rice", "Eggs", "Rice", "From Cebu, Eggs one tray"]);
}

#[test]
fn as_many_lines_as_are_kept_are_all_there_are() {
    let mut rows = vec![LINE; MOST];
    let total = format!("{}.00", MOST * 10);
    let total = [("Total", 5000.0), (total.as_str(), 8000.0)];
    rows.push(&total);
    let lines = table(&rows).expect("a table");
    assert_eq!(
        (lines.rows.len(), lines.more, lines.adds_up),
        (MOST, false, true)
    );
}

#[test]
fn a_quantity_and_a_price_may_have_four_places() {
    let kilos: &[(&str, f64)] = &[
        ("2.125", 0.0),
        ("Rice", 1000.0),
        ("80.00", 5000.0),
        ("170.00", 8000.0),
    ];
    let litres: &[(&str, f64)] = &[
        ("100", 0.0),
        ("Diesel", 1000.0),
        ("1.2345", 5000.0),
        ("123.45", 8000.0),
    ];
    let lines = table(&[kilos, litres]).expect("a table");
    assert_eq!(
        cells(&lines),
        [
            ["2.125", "Rice", "80.00", "170.00"],
            ["100", "Diesel", "1.2345", "123.45"]
        ]
    );
    assert_eq!(lines.off, [0; 0]);
}

#[test]
fn what_is_written_as_an_amount_is_one() {
    for (text, is_one) in [
        ("5", true),
        ("1234", true),
        ("123,456", true),
        ("1,234,567.50", true),
        ("1.5000", true),
        ("(1,234.50)", true),
        ("1.50000", false),
        ("1.2345", false),
        ("1.5a", false),
        ("1,23", false),
        ("1234,567", false),
        (",123", false),
        (".50", false),
        ("-", false),
    ] {
        let lines = table(&[LINE, &[("1", 0.0), ("Pen", 1000.0), (text, 8000.0)]]);
        let rows = lines.expect("a table").rows.len();
        assert_eq!(rows == 2, is_one, "{text}");
    }
}

#[test]
fn a_word_stands_in_the_column_it_belongs_to() {
    let steel: &[(&str, f64)] = &[
        ("10", 0.0),
        ("Steel bar", 1000.0),
        // Near the prices, and with a number in it, but no amount.
        ("12mm", 4000.0),
        ("245.00", 5000.0),
        ("2,450.00", 8000.0),
    ];
    // As near to the thing as to the quantity.
    let between: &[(&str, f64)] = &[("5", 250.0), ("Rice", 1000.0), ("10.00", 8000.0)];
    let lines = table(&[steel, between]).expect("a table");
    assert_eq!(
        cells(&lines),
        [
            ["10", "Steel bar 12mm", "245.00", "2,450.00"],
            ["5", "Rice", "", "10.00"]
        ]
    );
}

#[test]
fn a_sign_alone_and_a_number_after_a_dot_are_words() {
    let numbered: &[(&str, f64)] = &[("2", 0.0), ("Rice No.1234.5", 1000.0), ("10.00", 8000.0)];
    let lines = table(&[numbered, &[("P", 8000.0)], LINE]).expect("a table");
    assert_eq!(
        cells(&lines),
        [
            ["2", "Rice No.1234.5", "", "10.00"],
            ["2", "Rice", "", "10.00"]
        ]
    );
}

#[test]
fn a_table_may_go_on_over_pages_and_is_not_guessed_at() {
    let one: &[(&str, f64)] = &[
        ("1", 0.0),
        ("A", 1000.0),
        ("5.00", 5000.0),
        ("5.00", 8000.0),
    ];
    let total: &[(&str, f64)] = &[("Total", 5000.0), ("10.00", 8000.0)];
    let letter = page(&[&[("Dear Sir, the amount is due", 0.0)]]);
    let (first, last) = (page(&[HEAD, one]), page(&[HEAD, one, total]));
    let find = |pages: &[Vec<Place>], others| find(pages, others).expect("a table");
    let both = find(&[letter.clone(), first.clone(), last.clone()], false);
    assert_eq!((both.page, both.rows.len()), (2, 2));
    assert!(both.adds_up && !both.more);
    // It goes on where nobody looked, or without its headings.
    assert!(find(std::slice::from_ref(&first), true).more);
    assert!(!find(std::slice::from_ref(&first), false).more);
    let torn = find(&[first.clone(), page(&[one, total]), last.clone()], false);
    assert_eq!((torn.rows.len(), torn.adds_up, torn.more), (1, false, true));
    // Another table is another table.
    let other = page(&[
        &[("Particulars", 1000.0), ("Amount", 8000.0)],
        &[("Fee", 1000.0), ("5.00", 8000.0)],
    ]);
    assert_eq!(find(&[first, other], false).rows.len(), 1);
    // Very many are kept in part.
    let mut long: Vec<&[(&str, f64)]> = vec![HEAD];
    long.resize(MOST + 2, one);
    let long = find(&[page(&long), last], false);
    assert_eq!((long.rows.len(), long.more), (MOST, true));
}

#[test]
fn what_is_no_table_of_amounts_has_no_lines() {
    let rows: [&[&[(&str, f64)]]; 6] = [
        &[],
        // Numbers and dates with an amount, and nothing it is for.
        &[
            &[("Invoice No.", 0.0), ("Amount", 8000.0)],
            &[("SI-7", 0.0), ("5.00", 8000.0)],
        ],
        &[&[("Dear Sir,", 0.0)], &[("The amount is 5.00.", 0.0)]],
        // Headings, and nothing under them.
        &[HEAD, &[("Total", 5000.0), ("0.00", 8000.0)]],
        // No amounts.
        &[
            &[("Qty", 0.0), ("Description", 1000.0)],
            &[("1", 0.0), ("Pen", 1000.0)],
        ],
        // A sentence with words like headings in it.
        &[
            &[(
                "The total amount and the date of each item in this unit",
                0.0,
            )],
            &[("1.00", 1000.0)],
        ],
    ];
    for rows in rows {
        assert_eq!(find(&[page(rows)], false), None, "{rows:?}");
    }
    assert_eq!(find(&[], false), None);
    // What a container that was taken over may hand back (D-201).
    let odd = |x: f64, long: f64, high: f64| {
        let places: Vec<Place> = page(&[HEAD, HEAD])
            .into_iter()
            .map(|(text, _, y, ..)| (text, x, y, x, long, high))
            .collect();
        find(&[places], false)
    };
    for (x, long, high) in [
        (0.0, 0.0, 0.0),
        (f64::MAX, f64::MAX, f64::MAX),
        (-1.0, -5.0, -1.0),
    ] {
        let _ = odd(x, long, high);
    }
}

/// Change what never changes in the app.
async fn by_hand(change: &str) -> laravel::Result<()> {
    let change = format!(
        "SET LOCAL session_replication_role = replica; {change}; SET LOCAL session_replication_role = origin"
    );
    db::transaction(async |tx| {
        tx.query(db::AssertSqlSafe(change)).unprepared().await?;
        Ok(())
    })
    .await
}

async fn number_of(version: Ulid) -> laravel::Result<i32> {
    let number: Option<i32> = db::query!("SELECT number FROM versions WHERE id = {version}")
        .scalar()
        .await?;
    Ok(number.expect("a number"))
}

async fn page_of(app: &Application, office: &Office, user: &User, path: &str) -> TestResponse {
    app.get(path)
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

/// What the Document page of the lease says was found.
async fn shown(app: &Application, office: &Office, user: &User) -> Value {
    let (document, ..) = lease(office);
    let page = page_of(app, office, user, &format!("/documents/{document}")).await;
    page.assert_ok();
    page.assert_inertia()
        .prop("found")
        .cloned()
        .expect("what was found")
}

async fn answer(
    app: &Application,
    office: &Office,
    user: &User,
    (number, found_in): (i32, i64),
    answer: &str,
) -> TestResponse {
    let (document, ..) = lease(office);
    app.post(format!(
        "/documents/{document}/versions/{number}/line-items"
    ))
    .acting_as(user)
    .with_session(in_a(office))
    .form(json!({ "answer": answer, "found_in": found_in }))
    .await
}

async fn fetch(app: &Application, office: &Office, user: &User, number: i32) -> TestResponse {
    let (document, ..) = lease(office);
    let path = format!("/documents/{document}/versions/{number}/line-items/download");
    page_of(app, office, user, &path).await
}

/// Only the first pages are looked at, and it says that there may be more.
#[laravel::test(app = app_with_storage)]
async fn a_long_file_is_looked_at_in_part(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let file = sample("findings/statement.pdf");
    let version = version_of(&office.pair, &file, PDF, Marks::clean(Some(false))).await?;
    read(&office.pair, version).await?;
    app.job(LookAtPages {
        company_id: office.pair.a.company,
        version_id: version,
    })
    .await
    .assert_succeeded();
    fixtures::state(office.pair.a.company, version, "official").await?;
    let found = shown(&app, &office, &office.pair.both).await;
    let lines = &found["lines"]["lines"];
    assert_eq!(lines["page"], json!(findings::PAGES));
    assert_eq!(lines["rows"], json!([["2", "Rice", "10.00", "20.00"]]));
    assert_eq!(lines["more"], json!(true));
    Ok(())
}

/// A file whose pages were all looked at has no more, and one that is filed is
/// not looked through for papers to split.
#[laravel::test(app = app_with_storage)]
async fn a_file_of_ten_pages_is_looked_at_whole(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    // The statement without its last two pages, as long as it was.
    let whole = String::from_utf8(sample("findings/statement.pdf")).expect("plain text");
    let ten = whole
        .replace("/Count 12", "/Count 10")
        .replace("25 0 R 27 0 R]", "             ]");
    assert_eq!(ten.len(), whole.len());
    let version = version_of(&office.pair, ten.as_bytes(), PDF, Marks::clean(Some(false))).await?;
    read(&office.pair, version).await?;
    app.job(LookAtPages {
        company_id: a,
        version_id: version,
    })
    .await
    .assert_succeeded();
    fixtures::state(a, version, "official").await?;
    let found = shown(&app, &office, &office.pair.both).await;
    let lines = &found["lines"]["lines"];
    assert_eq!(lines["page"], json!(findings::PAGES));
    assert_eq!(lines["more"], json!(false));
    let none: Option<bool> =
        db::query!("SELECT papers IS NULL FROM version_findings WHERE version_id = {version}")
            .scalar()
            .await?;
    assert_eq!(none, Some(true));
    Ok(())
}

/// The two acceptance criteria, with the reader itself: a photo of a receipt
/// lying askew, and the PDF of an invoice whose headings stand in two lines.
#[laravel::test(app = app_with_storage)]
async fn what_a_receipt_and_an_invoice_say_is_found(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let mut seen = Vec::new();
    for (file, kind, marks) in [
        ("findings/receipt.jpg", "image/jpeg", Marks::clean(None)),
        ("findings/invoice.pdf", PDF, Marks::clean(Some(false))),
    ] {
        let version = version_of(&office.pair, &sample(file), kind, marks).await?;
        read(&office.pair, version).await?;
        app.job(LookAtPages {
            company_id: a,
            version_id: version,
        })
        .await
        .assert_succeeded();
        fixtures::state(a, version, "official").await?;
        seen.push(shown(&app, &office, maria).await);
    }
    assert_eq!(
        seen[0]["reference"],
        json!({ "number": "OR-2026-0042", "page": 1, "square": true })
    );
    let receipt = &seen[0]["lines"]["lines"];
    assert_eq!(
        receipt["rows"],
        json!([
            ["2", "Bigas, 25 kilo", "1,350", "2,700"],
            ["6", "Mantika, 1 litro", "95.50", "573"],
        ])
    );
    assert_eq!(receipt["total"], json!(["Kabuuan", "3,273.00"]));
    assert_eq!(receipt["adds_up"], json!(true));

    assert_eq!(seen[1]["reference"]["number"], json!("SI-2026-0042"));
    let invoice = &seen[1]["lines"];
    assert_eq!(invoice["state"], json!("proposed"));
    assert_eq!(
        invoice["lines"]["columns"],
        json!(["Qty", "Unit", "Description", "Unit Price", "Amount"])
    );
    let steel =
        "Deformed steel bar 12 mm x 6 m, grade 40, with mill certificate and delivery to site";
    assert_eq!(
        invoice["lines"]["rows"],
        json!([
            ["10", "bags", "Portland cement, 40 kg", "245.00", "2,450.00"],
            ["25", "pcs", steel, "312.50", "7,812.50"],
            ["4", "cu.m", "Washed sand", "1,150.00", "4,600.00"],
        ])
    );
    let total = json!(["Total Sales (VAT Inclusive)", "14,862.50"]);
    assert_eq!(invoice["lines"]["total"], total);
    assert_eq!(invoice["lines"]["adds_up"], json!(true));
    assert_eq!(invoice["lines"]["off"], json!([]));
    Ok(())
}

/// Each page of a scan is looked at, and not the first one each time: the only
/// code of this one is on its second page.
#[laravel::test(app = app_with_storage)]
async fn a_code_on_a_later_page_of_a_scan_is_found_there(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (a, content) = (office.pair.a.company, sample("findings/two-pages.tiff"));
    let version = version_of(&office.pair, &content, "image/tiff", Marks::clean(None)).await?;
    read(&office.pair, version).await?;
    app.job(LookAtPages {
        company_id: a,
        version_id: version,
    })
    .await
    .assert_succeeded();
    fixtures::state(a, version, "official").await?;
    assert_eq!(
        shown(&app, &office, &office.pair.both).await["reference"],
        json!({ "number": "OR-2026-0042", "page": 2, "square": true })
    );
    Ok(())
}

/// Lines nobody confirmed are for those who can, and the number in a code for
/// those who can record it.
#[laravel::test]
async fn only_what_was_confirmed_is_shown_to_everyone(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, vera) = (office.pair.a.company, &office.jose, &office.vera);
    let (document, _, version) = lease(&office);
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;
    fixtures::state(a, version, "official").await?;
    let number = number_of(version).await?;
    let nothing = json!({ "reference": null, "lines": null });
    assert_eq!(shown(&app, &office, jose).await, nothing);
    let lines = lines();
    let found_in = found(a, version, Some("OR-1"), Some(&lines)).await?;

    let to_jose = shown(&app, &office, jose).await;
    assert_eq!(
        to_jose,
        json!({
            "reference": { "number": "OR-1", "page": 1, "square": true },
            "lines": { "version": number, "state": "proposed", "by": null, "found_in": found_in, "lines": lines },
        })
    );
    assert_eq!(shown(&app, &office, vera).await, nothing);
    answer(&app, &office, vera, (number, found_in), "confirmed")
        .await
        .assert_forbidden();
    fetch(&app, &office, jose, number).await.assert_not_found();

    answer(&app, &office, jose, (number, found_in), "confirmed")
        .await
        .assert_redirect_to(format!("/documents/{document}"));
    let to_vera = shown(&app, &office, vera).await;
    assert_eq!(to_vera["reference"], Value::Null);
    assert_eq!(to_vera["lines"]["state"], json!("confirmed"));
    assert_eq!(to_vera["lines"]["by"], json!(jose.name));
    assert_eq!(to_vera["lines"]["lines"], lines);
    assert_eq!(
        logged(a, "version.lines_confirmed").await?,
        [(version, jose.id, json!({ "number": number }))]
    );

    // A newer Draft with lines is nothing to someone with View, and the
    // Official Version stays the one that is shown.
    let draft = fixtures::version(a, document, jose.id).await?;
    let found_in = found(a, draft, None, Some(&lines)).await?;
    let next = number_of(draft).await?;
    answer(&app, &office, jose, (next, found_in), "confirmed")
        .await
        .assert_redirect();
    for who in [jose, vera] {
        assert_eq!(
            shown(&app, &office, who).await["lines"]["version"],
            json!(number)
        );
    }
    let downloads = fixtures::role(a, "Reader", &["use", "download"]).await?;
    db::query!("UPDATE memberships SET role_id = {downloads} WHERE company_id = {a} AND user_id = {vera.id}")
        .update()
        .await?;
    fetch(&app, &office, vera, number).await.assert_ok();
    fetch(&app, &office, vera, next).await.assert_not_found();
    fixtures::state(a, version, "withdrawn").await?;
    assert_eq!(
        shown(&app, &office, jose).await["lines"]["version"],
        json!(next)
    );
    assert_eq!(shown(&app, &office, vera).await, nothing);
    support::trash::trash_version(a, draft, jose.id).await?;
    assert_eq!(
        shown(&app, &office, jose).await["lines"]["version"],
        json!(number)
    );
    Ok(())
}

#[laravel::test]
async fn an_answer_is_for_the_lines_someone_saw(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let (_, _, version) = lease(&office);
    fixtures::state(office.pair.a.company, version, "official").await?;
    let number = number_of(version).await?;
    let gone = [("lines", CHANGED)];
    let say = async |found_in: i64, said: &str| {
        answer(&app, &office, jose, (number, found_in), said).await
    };
    say(0, "confirmed").await.assert_invalid_messages(&gone);
    // A code alone has no lines to answer for.
    let found_in = found(a, version, Some("OR-1"), None).await?;
    say(found_in, "confirmed")
        .await
        .assert_invalid_messages(&gone);
    db::query!("DELETE FROM version_findings").delete().await?;

    let found_in = found(a, version, None, Some(&lines())).await?;
    say(i64::MIN, "refused")
        .await
        .assert_invalid_messages(&gone);
    say(found_in + 1, "refused")
        .await
        .assert_invalid_messages(&gone);
    say(found_in, "maybe")
        .await
        .assert_invalid_messages(&[("answer", "Confirm these lines or refuse them.")]);
    // It can be changed, and said twice it is said once.
    for said in ["refused", "refused", "confirmed", "confirmed", "refused"] {
        say(found_in, said).await.assert_redirect();
        assert_eq!(
            shown(&app, &office, jose).await["lines"]["state"],
            json!(said)
        );
    }
    assert_eq!(logged(a, "version.lines_refused").await?.len(), 2);
    assert_eq!(logged(a, "version.lines_confirmed").await?.len(), 1);
    fetch(&app, &office, jose, number).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn confirmed_lines_are_downloaded_and_logged(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, vera) = (office.pair.a.company, &office.jose, &office.vera);
    let (document, _, version) = lease(&office);
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;
    fixtures::state(a, version, "official").await?;
    let number = number_of(version).await?;
    let found_in = found(a, version, None, Some(&lines())).await?;
    answer(&app, &office, jose, (number, found_in), "confirmed")
        .await
        .assert_redirect();
    // A Viewer's role does not download.
    fetch(&app, &office, vera, number).await.assert_forbidden();
    let file = fetch(&app, &office, jose, number).await;
    file.assert_ok();
    file.assert_header("content-type", "text/csv");
    // No cell is a formula.
    assert_eq!(
        file.text(),
        "\u{feff}\"Qty\",\"Particulars\",\"Unit Price\",\"Amount\"\r\n\
         \"2\",\"Rice, 25 kg\",\"1,350.00\",\"2,700.00\"\r\n\
         \"6\",\"'=Cooking oil\",\"95.50\",\"573.00\"\r\n\
         \"1\",\"Delivery\",\"100.00\",\"150.00\"\r\n"
    );
    let entry: Option<Value> = db::query!(
        "SELECT json_build_array(action, actor_id, subject_id, version) FROM activity_log
         WHERE company_id = {a} AND action = 'document.lines_downloaded'"
    )
    .scalar()
    .await?;
    let expected = json!(["document.lines_downloaded", jose.id, document, number]);
    assert_eq!(entry, Some(expected));

    // Nothing is given out that cannot be logged.
    db::query!("REVOKE INSERT ON activity_log FROM recordant_app")
        .statement()
        .await?;
    let refused = fetch(&app, &office, jose, number).await;
    refused.assert_status(503).assert_see(DOWNLOAD_NOT_LOGGED);
    assert!(!refused.text().contains("Cooking"));
    Ok(())
}

/// Read again, a file is looked at again: what someone confirmed stays, and
/// so does what they said of lines that are the same.
#[laravel::test(app = app_with_storage)]
async fn what_is_found_again_keeps_an_answer(_app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let invoice = sample("findings/invoice.pdf");
    let version = version_of(&office.pair, &invoice, PDF, Marks::clean(Some(false))).await?;
    read(&office.pair, version).await?;
    let look = async || findings::look(&storage(), &tools(), (a, version)).await;
    let now = async || -> laravel::Result<Value> {
        let row: Option<Value> = db::query!(
            "SELECT json_build_array(reference, lines_state, lines -> 'rows' -> 0 ->> 0, decided_by) FROM version_findings"
        )
        .scalar()
        .await?;
        Ok(row.expect("one"))
    };
    look().await?;
    let new = json!(["SI-2026-0042", "proposed", "10", null]);
    assert_eq!(now().await?, new);
    // Once is enough: nothing is read again.
    db::query!("UPDATE version_findings SET reference = 'Mine'")
        .update()
        .await?;
    look().await?;
    assert_eq!(now().await?[0], json!("Mine"));

    for (state, first, after) in [
        (
            "refused",
            "10",
            json!(["SI-2026-0042", "refused", "10", jose.id]),
        ),
        ("refused", "9", new.clone()),
        (
            "confirmed",
            "9",
            json!(["SI-2026-0042", "confirmed", "9", jose.id]),
        ),
    ] {
        db::query!(
            "UPDATE version_findings SET lines_state = {state}, decided_by = {jose.id}, decided_at = now(),
                    lines = jsonb_set(lines, '{{rows,0,0}}', to_jsonb({first}::text))"
        )
        .update()
        .await?;
        db::query!("UPDATE version_texts SET updated_at = updated_at + interval '1 hour'")
            .update()
            .await?;
        look().await?;
        assert_eq!(now().await?, after, "{state} {first}");
    }
    Ok(())
}

/// The worker looks once the text was read, and every night at what was
/// missed; never at a file nobody could check or that is damaged.
#[laravel::test(app = app_with_storage)]
async fn what_was_missed_is_looked_at_at_night(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let kinds = [
        ("application/pdf", ""),
        ("image/tiff", ""),
        ("text/plain", ""),
        ("application/pdf", "unchecked = 'password'"),
        ("application/pdf", ""),
        ("application/pdf", ""),
        ("application/pdf", ""),
        ("application/pdf", ""),
    ];
    let mut versions = Vec::new();
    for (kind, change) in kinds {
        let version = version_of(&office.pair, b"x", kind, Marks::clean(None)).await?;
        db::query!(
            "INSERT INTO version_texts (company_id, version_id, state, pages, pages_done) VALUES ({a}, {version}, 'read', 1, 1)"
        )
        .insert()
        .await?;
        if !change.is_empty() {
            let change =
                format!("UPDATE original_files SET {change} WHERE version_id = '{version}'");
            by_hand(&change).await?;
        }
        versions.push(version);
    }
    let [pdf, tiff, _, _, damaged, waits, again, done] = versions[..] else {
        unreachable!()
    };
    db::query!("INSERT INTO fixity_checks (company_id, version_id, checked_at, outcome) VALUES ({a}, {damaged}, now(), 'changed')")
        .insert()
        .await?;
    db::query!("UPDATE version_texts SET state = 'reading', pages = 3 WHERE version_id = {waits}")
        .update()
        .await?;
    // Its text is to be read once more first.
    db::query!("UPDATE version_texts SET asked_at = now() WHERE version_id = {again}")
        .update()
        .await?;
    found(a, done, None, None).await?;
    db::query!("UPDATE version_findings SET text_of = (SELECT updated_at FROM version_texts WHERE version_id = {done})")
        .update()
        .await?;

    let sent: QueueFake = queue::fake();
    app.job(ReadMissing {
        company_id: a,
        again: false,
    })
    .await
    .assert_succeeded();
    sent.assert_pushed_times::<LookAtPages>(2);
    for version in [pdf, tiff] {
        sent.assert_pushed_where::<LookAtPages>(|job| {
            (job.company_id, job.version_id) == (a, version) && job.queue() == "read-later"
        });
    }
    // The file that was asked about is not the one that was stored: nothing.
    findings::look(&storage(), &tools(), (a, damaged)).await?;
    let rows: Option<i64> = db::query!("SELECT count(*) FROM version_findings")
        .scalar()
        .await?;
    assert_eq!(rows, Some(1));

    // And as soon as a file was read.
    let note = version_of(&office.pair, b"note", "text/plain", Marks::clean(None)).await?;
    app.job(ReadVersion {
        company_id: a,
        version_id: note,
        later: false,
    })
    .await
    .assert_succeeded();
    assert!(progress(note).await?.is_some());
    sent.assert_pushed_where::<LookAtPages>(|job| job.version_id == note && job.queue() == "read");
    Ok(())
}

/// The filing form of an item starts with the number, and waits a moment for
/// one that is still to be looked at.
#[laravel::test]
async fn the_inbox_has_the_number_of_each_item(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let (document, version, _) = lease(&office);
    db::query!("UPDATE documents SET status = 'inbox', folder_id = NULL, document_type_id = NULL, filed_by = NULL, filed_at = NULL WHERE id = {document}")
        .update()
        .await?;
    db::query!("UPDATE uploads SET document_id = {document}, status = 'clean' WHERE company_id = {a} AND user_id = {jose.id}")
        .update()
        .await?;
    let item = async || {
        let page = page_of(&app, &office, jose, "/inbox").await;
        page.assert_ok();
        let items = page
            .assert_inertia()
            .prop("items")
            .and_then(Value::as_array)
            .cloned();
        let id = json!(document);
        let mut items = items.unwrap_or_default().into_iter();
        items
            .find(|item| item["document_id"] == id)
            .expect("the item")["found"]
            .clone()
    };
    assert_eq!(
        item().await,
        json!({ "reference": null, "coming": true, "papers": [] })
    );
    // Nobody looks at one that opens only with a password.
    let opens = async |with: &str| {
        by_hand(&format!(
            "UPDATE original_files SET unchecked = {with} WHERE version_id = '{version}'"
        ))
        .await
    };
    opens("'password'").await?;
    assert_eq!(
        item().await,
        json!({ "reference": null, "coming": false, "papers": [] })
    );
    opens("NULL").await?;
    // One that nobody looked at in all this time is not waited for.
    by_hand(&format!(
        "UPDATE versions SET created_at = now() - interval '11 minutes' WHERE id = '{version}'"
    ))
    .await?;
    assert_eq!(
        item().await,
        json!({ "reference": null, "coming": false, "papers": [] })
    );
    found(a, version, Some("OR-1"), Some(&lines())).await?;
    let number = json!({ "number": "OR-1", "page": 1, "square": true });
    assert_eq!(
        item().await,
        json!({ "reference": number, "coming": false, "papers": [] })
    );
    Ok(())
}

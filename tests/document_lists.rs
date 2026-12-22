//! W2.5 (D-156, D-071): a Folder's list of Documents. Filtered by type, by
//! a range of each standard date, by amounts in one currency, by reference
//! and by the exact value of a type's field; sorted by any standard detail,
//! blanks last; for someone who can View the Folder, with only the Documents
//! directly in it, and never another company's.

mod support;

use app::access;
use app::details::PaperOriginal;
use app::document_list::{
    self, Amounts, Dates, FieldIs, FieldWithin, Filter, Order, PER_PAGE, Page, Recorded, Sort,
};
use app::sensitivity::Sensitivity;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;
use serde_json::{Value, json};
use support::folders::{Office, office};

fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    match result {
        Ok(value) => panic!("expected a refusal containing {reason:?}, got {value:?}"),
        Err(error) => assert!(
            format!("{error:#} {error:?}").contains(reason),
            "expected a refusal containing {reason:?}, got: {error:#}"
        ),
    }
}

async fn list(
    office: &Office,
    user: i64,
    folder: Ulid,
    filter: &Filter,
    order: Order,
    page: i64,
) -> laravel::Result<Page> {
    access::within(office.pair.a.company, user, async |tx, gate| {
        document_list::page(tx, gate, folder, filter, order, page).await
    })
    .await
}

/// The titles Maria sees in General.
async fn titles(office: &Office, filter: &Filter, order: Order) -> laravel::Result<Vec<String>> {
    let page = list(
        office,
        office.pair.both.id,
        office.general,
        filter,
        order,
        1,
    )
    .await?;
    assert_eq!(page.total, i64::try_from(page.documents.len()).unwrap_or(0));
    Ok(page.documents.into_iter().map(|d| d.title).collect())
}

/// File a Document titled `title` in `folder` of `company`, with `details`
/// (reference, dates, amount and currency by column name).
async fn file(
    company: Ulid,
    folder: Ulid,
    by: i64,
    title: &str,
    details: Value,
) -> laravel::Result<Ulid> {
    let document = fixtures::document(company, title, by).await?;
    fixtures::file(company, document, folder).await?;
    db::query!(
        "UPDATE documents d
         SET reference = j.reference, document_date = j.document_date, expiry_date = j.expiry_date,
             event_date = j.event_date, amount = j.amount, currency = j.currency
         FROM jsonb_to_record({details}::jsonb)
              AS j(reference text, document_date date, expiry_date date, event_date date, amount numeric, currency text)
         WHERE d.id = {document}"
    )
    .update()
    .await?;
    Ok(document)
}

/// Five Documents in General of each company, alike in both.
async fn shelves(office: &Office) -> laravel::Result<()> {
    for company in [office.pair.a.company, office.pair.b.company] {
        let general = fixtures::general(company).await?;
        for (title, details) in [
            (
                "Alpha",
                json!({ "reference": "SI-0009", "document_date": "2026-01-31", "amount": "900", "currency": "PHP",
                        "expiry_date": "2027-01-31", "event_date": "2026-03-01" }),
            ),
            (
                "bravo",
                json!({ "reference": "si-0010", "document_date": "2026-02-01", "amount": "1000.50", "currency": "PHP",
                        "expiry_date": "2027-02-01", "event_date": "2026-02-01" }),
            ),
            (
                "Charlie",
                json!({ "reference": "50%_off", "document_date": "2026-02-28", "amount": "-20", "currency": "PHP",
                        "expiry_date": "2027-03-01", "event_date": "2026-01-01" }),
            ),
            (
                "Delta",
                json!({ "document_date": "2026-03-01", "amount": "5", "currency": "USD" }),
            ),
            ("Echo", json!({ "amount": "7", "currency": "AUD" })),
            ("Foxtrot", json!({})),
        ] {
            file(company, general, office.pair.both.id, title, details).await?;
        }
    }
    Ok(())
}

fn day(text: &str) -> Option<Date> {
    text.parse().ok()
}

fn by(by: Sort, descending: bool) -> Order {
    Order { by, descending }
}

#[laravel::test]
async fn a_list_is_filtered_by_date_range_and_sorted_by_amount(
    _app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    shelves(&office).await?;

    // Both ends of a range are included, and either may be open. A Document
    // without the date is in no range.
    let range = |from: &str, to: &str| Dates {
        from: day(from),
        to: day(to),
    };
    for (filter, expected) in [
        (range("2026-02-01", "2026-02-28"), vec!["Charlie", "bravo"]),
        (range("2026-02-01", ""), vec!["Delta", "Charlie", "bravo"]),
        (range("", "2026-01-31"), vec!["Alpha"]),
        (range("2026-02-02", "2026-02-27"), vec![]),
    ] {
        let filter = Filter {
            document_date: filter,
            ..Filter::default()
        };
        assert_eq!(
            titles(&office, &filter, Order::default()).await?,
            expected,
            "{filter:?}"
        );
    }
    let expiring = Filter {
        expiry_date: range("2027-02-01", "2027-03-01"),
        ..Filter::default()
    };
    assert_eq!(
        titles(&office, &expiring, by(Sort::ExpiryDate, false)).await?,
        ["bravo", "Charlie"]
    );
    let happening = Filter {
        event_date: range("2026-01-01", "2026-02-01"),
        ..Filter::default()
    };
    assert_eq!(
        titles(&office, &happening, by(Sort::EventDate, false)).await?,
        ["Charlie", "bravo"]
    );

    // By amount as numbers, not as text, PHP first and then by currency,
    // never converted; a Document without one is last either way.
    let all = Filter::default();
    assert_eq!(
        titles(&office, &all, by(Sort::Amount, false)).await?,
        ["Charlie", "Alpha", "bravo", "Echo", "Delta", "Foxtrot"]
    );
    assert_eq!(
        titles(&office, &all, by(Sort::Amount, true)).await?,
        ["bravo", "Alpha", "Charlie", "Echo", "Delta", "Foxtrot"]
    );
    // A range of amounts stays within its currency.
    let amounts = |currency: &str, from: &str, to: &str| Filter {
        amount: Some(Amounts {
            currency: currency.to_owned(),
            from: from.parse().ok(),
            to: to.parse().ok(),
        }),
        ..Filter::default()
    };
    for (filter, expected) in [
        (amounts("PHP", "900", "1000.50"), vec!["Alpha", "bravo"]),
        (amounts("PHP", "", "899.99"), vec!["Charlie"]),
        (amounts("PHP", "900.01", ""), vec!["bravo"]),
        (amounts("USD", "", ""), vec!["Delta"]),
    ] {
        assert_eq!(
            titles(&office, &filter, by(Sort::Amount, false)).await?,
            expected,
            "{filter:?}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn a_list_is_sorted_by_each_detail_with_blanks_last(
    _app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    shelves(&office).await?;
    let all = Filter::default();
    for (order, expected) in [
        // Newest document date first, unless another order is asked for.
        (
            Order::default(),
            ["Delta", "Charlie", "bravo", "Alpha", "Echo", "Foxtrot"],
        ),
        (
            by(Sort::DocumentDate, false),
            ["Alpha", "bravo", "Charlie", "Delta", "Echo", "Foxtrot"],
        ),
        (
            by(Sort::ExpiryDate, true),
            ["Charlie", "bravo", "Alpha", "Delta", "Echo", "Foxtrot"],
        ),
        (
            by(Sort::EventDate, true),
            ["Alpha", "bravo", "Charlie", "Delta", "Echo", "Foxtrot"],
        ),
        // Whatever the capitals.
        (
            by(Sort::Title, false),
            ["Alpha", "bravo", "Charlie", "Delta", "Echo", "Foxtrot"],
        ),
        (
            by(Sort::Title, true),
            ["Foxtrot", "Echo", "Delta", "Charlie", "bravo", "Alpha"],
        ),
    ] {
        assert_eq!(titles(&office, &all, order).await?, expected, "{order:?}");
    }
    let references = titles(&office, &all, by(Sort::Reference, false)).await?;
    let alpha = references.iter().position(|t| t == "Alpha");
    let bravo = references.iter().position(|t| t == "bravo");
    assert!(alpha < bravo, "{references:?}");
    assert_eq!(references[3..], ["Delta", "Echo", "Foxtrot"]);
    let references = titles(&office, &all, by(Sort::Reference, true)).await?;
    assert_eq!(references[3..], ["Delta", "Echo", "Foxtrot"]);

    // By the text a reference contains, whatever its capitals; % and _ are
    // only characters.
    for (text, expected) in [
        ("SI-00", vec!["bravo", "Alpha"]),
        ("%_", vec!["Charlie"]),
        ("%", vec!["Charlie"]),
        ("0011", vec![]),
    ] {
        let filter = Filter {
            reference: Some(text.to_owned()),
            ..Filter::default()
        };
        assert_eq!(
            titles(&office, &filter, Order::default()).await?,
            expected,
            "{text}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn a_list_is_filtered_by_type_and_the_values_of_its_field(
    _app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    shelves(&office).await?;
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    let gis = fixtures::preset_type(a, "sec_gis").await?;
    let field = async |of: Ulid, key: &str| fixtures::preset_field(a, of, key).await;
    let (tin, vat, class, e_invoice) = (
        field(invoice, "supplier_tin").await?,
        field(invoice, "vat").await?,
        field(invoice, "vat_class").await?,
        field(invoice, "e_invoice").await?,
    );
    let (year, meeting, filed_on) = (
        field(gis, "year").await?,
        field(gis, "annual_meeting_date").await?,
        field(gis, "date_filed").await?,
    );
    for (title, of, values) in [
        (
            "Alpha",
            invoice,
            json!({ tin.to_string(): "123-ABC", vat.to_string(): { "amount": "1234.5", "currency": "PHP" },
                    class.to_string(): "VATable", e_invoice.to_string(): true }),
        ),
        (
            "bravo",
            invoice,
            json!({ tin.to_string(): "123-ABC-000", vat.to_string(): { "amount": "1234.50", "currency": "USD" },
                    e_invoice.to_string(): false }),
        ),
        (
            "Charlie",
            gis,
            json!({ year.to_string(): "2026", meeting.to_string(): "2026-04-15" }),
        ),
    ] {
        db::query!(
            "UPDATE documents SET document_type_id = {of}, type_details = {values}::jsonb
             WHERE company_id = {a} AND title = {title}"
        )
        .update()
        .await?;
    }

    let of_type = |document_type: Ulid| Filter {
        document_type: Some(document_type),
        ..Filter::default()
    };
    assert_eq!(
        titles(&office, &of_type(invoice), Order::default()).await?,
        ["bravo", "Alpha"]
    );
    let with = |document_type: Ulid, field: Ulid, value: &str, currency: Option<&str>| Filter {
        field: Some(FieldIs {
            field,
            value: value.to_owned(),
            currency: currency.map(str::to_owned),
        }),
        ..of_type(document_type)
    };
    for (filter, expected) in [
        // The whole value, whatever its capitals, never a part of it.
        (with(invoice, tin, " 123-abc ", None), vec!["Alpha"]),
        (with(invoice, tin, "123", None), vec![]),
        // Amounts and numbers as numbers, an amount in its currency.
        (with(invoice, vat, "1,234.50", None), vec!["Alpha"]),
        (with(invoice, vat, "1234.5", Some("USD")), vec!["bravo"]),
        (with(gis, year, "2026.0", None), vec!["Charlie"]),
        (with(invoice, class, "VATable", None), vec!["Alpha"]),
        (with(invoice, e_invoice, "yes", None), vec!["Alpha"]),
        (with(invoice, e_invoice, "no", None), vec!["bravo"]),
        (with(gis, meeting, "2026-04-15", None), vec!["Charlie"]),
    ] {
        assert_eq!(
            titles(&office, &filter, Order::default()).await?,
            expected,
            "{filter:?}"
        );
    }

    // From one value to another, both included, either end open (W9.7).
    let within = |of: Ulid, field: Ulid, from: &str, to: &str, currency: Option<&str>| Filter {
        within: Some(FieldWithin {
            field,
            from: Some(from.to_owned()).filter(|text| !text.is_empty()),
            to: Some(to.to_owned()).filter(|text| !text.is_empty()),
            currency: currency.map(str::to_owned),
        }),
        ..of_type(of)
    };
    for (filter, expected) in [
        (
            within(invoice, vat, "1,234.50", "1234.5", None),
            vec!["Alpha"],
        ),
        (within(invoice, vat, "1234.51", "", None), vec![]),
        (within(invoice, vat, "", "1234.49", None), vec![]),
        // As numbers, not as text; amounts in one currency alone.
        (
            within(invoice, vat, "900", "2,000", Some("PHP")),
            vec!["Alpha"],
        ),
        (within(invoice, vat, "900", "", Some("USD")), vec!["bravo"]),
        (within(invoice, vat, "-5", "", None), vec!["Alpha"]),
        (
            within(gis, year, "2025.999999", "2026", None),
            vec!["Charlie"],
        ),
        (within(gis, year, "", "2025.999999", None), vec![]),
        (
            within(gis, meeting, "2026-04-15", "2026-04-15", None),
            vec!["Charlie"],
        ),
        (within(gis, meeting, "2026-04-16", "", None), vec![]),
        (within(gis, meeting, "", "2026-04-14", None), vec![]),
        (
            within(gis, meeting, "2026-01-01", "", None),
            vec!["Charlie"],
        ),
        // The wrong way round holds nothing.
        (within(gis, year, "2027", "2025", None), vec![]),
        // A Document without that detail is in no range.
        (
            within(gis, filed_on, "1900-01-01", "2100-12-31", None),
            vec![],
        ),
        // Neither end is no filter.
        (within(gis, meeting, "", "", None), vec!["Charlie"]),
    ] {
        assert_eq!(
            titles(&office, &filter, Order::default()).await?,
            expected,
            "{filter:?}"
        );
    }
    for (filter, message) in [
        (
            within(invoice, vat, "much", "", None),
            "Enter VAT as a number, such as 1,234.50.",
        ),
        (
            within(gis, meeting, "", "2026-02-30", None),
            "Enter Annual meeting date as a date from 1900 to 2100.",
        ),
        (
            within(gis, meeting, "1899-12-31", "", None),
            "Enter Annual meeting date as a date from 1900 to 2100.",
        ),
        (
            within(invoice, tin, "1", "2", None),
            "Supplier TIN has no range: look for one value.",
        ),
        (
            within(gis, vat, "1", "2", None),
            "Choose a field of the chosen type.",
        ),
        (
            Filter {
                field: with(invoice, vat, "1", None).field,
                ..within(invoice, vat, "1", "2", None)
            },
            "Look for one value of a field or for a range of them, not both.",
        ),
    ] {
        refused(titles(&office, &filter, Order::default()).await, message);
    }

    // A field needs its own type chosen, of the same company.
    let b = office.pair.b.company;
    let their_invoice = fixtures::preset_type(b, "purchase_invoice").await?;
    let their_tin = fixtures::preset_field(b, their_invoice, "supplier_tin").await?;
    let untyped = Filter {
        document_type: None,
        ..with(invoice, tin, "123-ABC", None)
    };
    for filter in [
        untyped,
        with(gis, tin, "123-ABC", None),
        with(their_invoice, their_tin, "123-ABC", None),
    ] {
        refused(
            titles(&office, &filter, Order::default()).await,
            "Choose a field of the chosen type.",
        );
    }
    refused(
        titles(&office, &with(invoice, vat, "much", None), Order::default()).await,
        "Enter VAT as a number, such as 1,234.50.",
    );
    assert_eq!(
        titles(&office, &of_type(their_invoice), Order::default()).await?,
        Vec::<String>::new()
    );
    Ok(())
}

#[laravel::test]
async fn a_list_shows_only_the_folders_own_documents_to_who_can_view_it(
    _app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let (contracts, payroll) = (office.contracts, office.payroll);
    file(a, payroll, maria, "Payslip", json!({})).await?;
    let secret = office.personnel;
    file(a, secret, office.jose.id, "Warning letter", json!({})).await?;
    let open = async |user: i64, folder: Ulid| {
        list(
            &office,
            user,
            folder,
            &Filter::default(),
            Order::default(),
            1,
        )
        .await
    };

    // Contracts holds the Lease; what is in Payroll, inside it, is not
    // counted or named, as in the Folder's own count (D-154).
    let page = open(office.jose.id, contracts).await?;
    assert_eq!((page.total, page.page), (1, 1));
    assert_eq!(page.documents[0].id, office.pair.a.documents[2]);
    assert_eq!(page.documents[0].type_name, "Supporting Document");
    // Vera cannot open Contracts: a 404, the same as for a Folder of the
    // other company or one that does not exist. View is enough.
    refused(open(office.vera.id, contracts).await, "Not Found");
    fixtures::grant_person(a, contracts, office.vera.id, "view").await?;
    assert_eq!(open(office.vera.id, contracts).await?.total, 1);
    // Maria is an admin in both companies, working in A: B's Folders are a
    // 404, and so is a Confidential one she has no grant on (D-152).
    for folder in office.pair.b.folders.iter().chain([&secret]) {
        refused(open(maria, *folder).await, "Not Found");
    }
    // An empty Folder is an empty first page.
    let empty = fixtures::folder(a, None, "Empty", false).await?;
    let page = open(maria, empty).await?;
    assert_eq!((page.total, page.page, page.documents.len()), (0, 1, 0));
    Ok(())
}

#[laravel::test]
async fn a_long_list_comes_in_pages_with_its_total(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let general = office.general;
    for n in 0..=PER_PAGE {
        file(a, general, maria, &format!("Bill {n:03}"), json!({})).await?;
    }
    let titled = by(Sort::Title, false);
    let open =
        async |page: i64| list(&office, maria, general, &Filter::default(), titled, page).await;
    let first = open(1).await?;
    assert_eq!((first.total, first.documents.len()), (51, 50));
    assert_eq!(first.documents[0].title, "Bill 000");
    let second = open(2).await?;
    assert_eq!((second.total, second.page), (51, 2));
    assert_eq!(second.documents.len(), 1);
    assert_eq!(second.documents[0].title, "Bill 050");
    // Past the end is the last page, and before the start the first.
    assert_eq!(open(9).await?, second);
    assert_eq!(open(-3).await?, first);
    // The last page of a list that fits on one is the first.
    let few = Filter {
        reference: Some("none".to_owned()),
        ..Filter::default()
    };
    let page = list(&office, maria, general, &few, titled, 4).await?;
    assert_eq!((page.total, page.page), (0, 1));
    Ok(())
}

/// W2.6 (D-157): a list is filtered by sensitivity label and by paper
/// original, each also by "not recorded", and by whether the expiry date has
/// passed in Manila, which each row says too.
#[laravel::test]
async fn a_list_is_filtered_by_label_paper_and_expiry(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    shelves(&office).await?;
    for (title, sensitivity, paper) in [
        ("Alpha", "internal", "kept"),
        ("bravo", "confidential", "kept"),
        ("Charlie", "confidential", "none"),
    ] {
        db::query!(
            "UPDATE documents SET sensitivity = {sensitivity}, paper_original = {paper} WHERE title = {title}"
        )
        .update()
        .await?;
    }
    // 1 February 2027 in Manila, still 31 January in UTC: Alpha expired
    // yesterday, bravo expires today.
    app.travel_to("2027-01-31T16:00:00Z".parse::<laravel::time::Timestamp>()?);
    let labelled = |label| Filter {
        sensitivity: Some(label),
        ..Filter::default()
    };
    let paper = |answer| Filter {
        paper_original: Some(answer),
        ..Filter::default()
    };
    let expired = |expired| Filter {
        expired: Some(expired),
        ..Filter::default()
    };
    let rest = vec!["Delta", "Echo", "Foxtrot"];
    for (filter, expected) in [
        (
            labelled(Recorded::Is(Sensitivity::Confidential)),
            vec!["bravo", "Charlie"],
        ),
        (labelled(Recorded::Is(Sensitivity::Public)), vec![]),
        (labelled(Recorded::Nothing), rest.clone()),
        (
            paper(Recorded::Is(PaperOriginal::Kept)),
            vec!["Alpha", "bravo"],
        ),
        (paper(Recorded::Is(PaperOriginal::None)), vec!["Charlie"]),
        (paper(Recorded::Nothing), rest),
        (expired(true), vec!["Alpha"]),
        // A Document without an expiry date has not expired.
        (
            expired(false),
            vec!["bravo", "Charlie", "Delta", "Echo", "Foxtrot"],
        ),
    ] {
        assert_eq!(
            titles(&office, &filter, by(Sort::Title, false)).await?,
            expected,
            "{filter:?}"
        );
    }

    let page = list(
        &office,
        office.pair.both.id,
        office.general,
        &Filter::default(),
        by(Sort::Title, false),
        1,
    )
    .await?;
    let rows = json!(page.documents);
    let row = |index: usize| {
        let row = &rows[index];
        json!([row["sensitivity"], row["paper_original"], row["expired"]])
    };
    assert_eq!(row(0), json!(["internal", "kept", true]));
    assert_eq!(row(1), json!(["confidential", "kept", false]));
    assert_eq!(row(2), json!(["confidential", "none", false]));
    assert_eq!(row(3), json!([null, null, false]));
    Ok(())
}

//! What every search engine must keep (W4.4, W4.5, D-064, D-204): it finds
//! what a person may open, by the words they typed, and gives no sign of
//! anything else. It is run against [`ENGINE`]. Company B is A's look-alike
//! and holds the same words.

mod support;

use app::search::{Answer, Asked, MOST_WORDS, PER_PAGE, Postgres, Sort, Status};
use app::testing::fixtures;
use app::versions::State;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::date;
use support::folders::office;
use support::search::{document, find, says, titles, words};

/// The engine the contract is run against. Another one (W16.1) runs every
/// test here as well before it takes over.
const ENGINE: Postgres = Postgres;

/// What makes a search of nothing look the same whoever asks: everything
/// but the words asked for.
fn emptied(answer: Option<Answer>) -> Option<Answer> {
    answer.map(|answer| Answer {
        asked: Asked::default(),
        ..answer
    })
}

#[laravel::test]
async fn a_word_in_a_draft_is_for_those_who_contribute(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let lease = document(a, office.contracts, "Lease of Unit 9", maria).await?;
    says(a, lease, maria, ("withdrawn", &["earnest money"])).await?;
    says(a, lease, maria, ("official", &["rent is due"])).await?;
    says(a, lease, maria, ("draft", &["escalation of rent"])).await?;
    let trashed = says(a, lease, maria, ("draft", &["penthouse"])).await?;
    db::query!("UPDATE version_states SET trashed_at = now(), trashed_by = {maria} WHERE version_id = {trashed}")
        .update()
        .await?;

    let lease = ["Lease of Unit 9"];
    for (text, jose, vera) in [
        ("due", &lease[..], &lease[..]),
        ("escalation", &lease, &[]),
        // A word of the title, and one of the Draft.
        ("unit escalation", &lease, &[]),
        // Neither Version has both.
        ("due escalation", &[], &[]),
        // Only with older Versions (W9.3), and never what is in Trash.
        ("earnest", &[], &[]),
        ("penthouse", &[], &[]),
    ] {
        assert_eq!(
            titles(&ENGINE, a, office.jose.id, text).await?,
            jose,
            "{text}"
        );
        assert_eq!(
            titles(&ENGINE, a, office.vera.id, text).await?,
            vera,
            "{text}"
        );
    }

    let from = async |user: i64, text: &str| -> laravel::Result<Option<(i32, State)>> {
        let found = find(&ENGINE, a, user, words(text))
            .await?
            .expect("an answer");
        Ok(found.documents[0]
            .snippet
            .as_ref()
            .map(|snippet| (snippet.version, snippet.state)))
    };
    let jose = office.jose.id;
    // In both, the Official one is shown.
    assert_eq!(from(jose, "rent").await?, Some((2, State::Official)));
    assert_eq!(from(jose, "escalation").await?, Some((3, State::Draft)));
    assert_eq!(from(jose, "lease").await?, None);
    // And View is not told that a Draft waits.
    let waits = async |user| -> laravel::Result<Option<i32>> {
        let found = find(&ENGINE, a, user, words("due"))
            .await?
            .expect("an answer");
        Ok(found.documents[0].waiting_draft)
    };
    assert_eq!(
        (waits(jose).await?, waits(office.vera.id).await?),
        (Some(3), None)
    );
    // Of two Drafts that have the words, the newer.
    let lease =
        db::query!("SELECT id FROM documents WHERE title = 'Lease of Unit 9' AND company_id = {a}")
            .scalar::<Ulid>()
            .await?
            .expect("the lease");
    says(a, lease, maria, ("draft", &["escalation again"])).await?;
    assert_eq!(from(jose, "escalation").await?, Some((5, State::Draft)));
    Ok(())
}

/// W9.3 (D-065, D-210): what is Superseded or Withdrawn is found on request,
/// by whoever contributes to the Folder; whoever Views it sees no difference.
#[laravel::test]
async fn older_versions_are_found_only_when_asked_for(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let lease = document(a, office.contracts, "Lease of Unit 9", maria).await?;
    // The next one that is marked Official supersedes the one before it.
    says(a, lease, maria, ("official", &["earnest money", "rent"])).await?;
    says(a, lease, maria, ("withdrawn", &["earnest deposit"])).await?;
    says(a, lease, maria, ("draft", &["escalation of rent"])).await?;
    says(a, lease, maria, ("official", &["escalation"])).await?;
    let trashed = says(a, lease, maria, ("withdrawn", &["penthouse"])).await?;
    says(a, lease, maria, ("official", &["rent is due"])).await?;
    db::query!("UPDATE version_states SET trashed_at = now(), trashed_by = {maria} WHERE version_id = {trashed}")
        .update()
        .await?;

    let ask = async |user: i64, text: &str, history: bool| {
        let asked = Asked {
            history,
            ..words(text)
        };
        find(&ENGINE, a, user, asked).await
    };
    let from = async |user: i64, text: &str, history: bool| -> laravel::Result<_> {
        let found = ask(user, text, history).await?.expect("an answer");
        assert_eq!(found.total, i64::try_from(found.documents.len())?, "{text}");
        assert_eq!(found.asked.history, history);
        Ok(found.documents.first().map(|one| {
            let snippet = one.snippet.as_ref();
            snippet.map(|snippet| (snippet.version, snippet.state))
        }))
    };
    let jose = office.jose.id;
    for (text, without, with) in [
        // The newest that has it.
        ("earnest", None, Some(Some((2, State::Withdrawn)))),
        ("money", None, Some(Some((1, State::Superseded)))),
        // A word of the title, and one of an older Version.
        ("unit money", None, Some(Some((1, State::Superseded)))),
        // No Version has both.
        ("money deposit", None, None),
        // The Official Version comes first, and then a Draft, also when an
        // older one was added after it.
        (
            "rent",
            Some(Some((6, State::Official))),
            Some(Some((6, State::Official))),
        ),
        (
            "escalation",
            Some(Some((3, State::Draft))),
            Some(Some((3, State::Draft))),
        ),
        // What the details have needs no Version.
        ("lease", Some(None), Some(None)),
        ("penthouse", None, None),
    ] {
        assert_eq!(from(jose, text, false).await?, without, "{text}");
        assert_eq!(from(jose, text, true).await?, with, "{text}, with history");
    }
    // Someone who Views, or cannot open the Folder, is told of none of it.
    for person in [office.vera.id, office.pair.both.id] {
        let blind = person == office.vera.id;
        for text in ["earnest", "escalation", "rent"] {
            let (mut with, without) = (
                ask(person, text, true).await?.expect("an answer"),
                ask(person, text, false).await?.expect("an answer"),
            );
            with.asked.history = false;
            assert_eq!(with == without, blind || text != "earnest", "{text}");
        }
    }
    assert_eq!(from(office.vera.id, "earnest", true).await?, None);
    let b = office.pair.b.company;
    let elsewhere = Asked {
        history: true,
        ..words("earnest")
    };
    let found = find(&ENGINE, b, maria, elsewhere).await?;
    assert_eq!(found.expect("an answer").total, 0);
    Ok(())
}

/// A rare word is looked up in another way than a common one, by how many
/// have it. Either way every Document is found.
#[laravel::test]
async fn every_document_with_a_word_is_found_however_many(
    _app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let first = document(a, office.contracts, "Ledger", maria).await?;
    for (word, many) in [("basalt", 300_i64), ("gneiss", 4_200)] {
        db::query!(
            "INSERT INTO documents (company_id, id, title, status, folder_id, document_type_id, created_by, filed_by, filed_at)
             SELECT company_id, new_ulid(), {word} || ' ' || n, status, folder_id, document_type_id, created_by, filed_by, filed_at
             FROM documents, generate_series(1, {many}) n WHERE id = {first}"
        )
        .insert()
        .await?;
        let found = find(&ENGINE, a, maria, words(word))
            .await?
            .expect("an answer");
        assert_eq!(found.total, many, "{word}");
    }
    Ok(())
}

#[laravel::test]
async fn the_page_with_most_of_the_words_is_quoted(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let lease = document(a, office.contracts, "Lease", maria).await?;
    let pages = ["a deposit", "deposit and rent", "rent and deposit"];
    says(a, lease, maria, ("official", &pages)).await?;
    for (text, page) in [("deposit", 1), ("rent", 2), ("rent deposit", 2)] {
        let found = find(&ENGINE, a, maria, words(text))
            .await?
            .expect("an answer");
        let snippet = found.documents[0].snippet.as_ref();
        assert_eq!(snippet.map(|snippet| snippet.page), Some(page), "{text}");
    }
    // Each Document found is quoted with its own page.
    let other = document(a, office.contracts, "Other lease", maria).await?;
    says(a, other, maria, ("official", &["x", "y", "z", "rent"])).await?;
    let found = find(&ENGINE, a, maria, words("rent"))
        .await?
        .expect("an answer");
    let mut quoted: Vec<_> = found
        .documents
        .iter()
        .map(|one| (one.id, one.snippet.as_ref().map(|snippet| snippet.page)))
        .collect();
    quoted.sort_by_key(|(_, page)| *page);
    assert_eq!(quoted, [(lease, Some(2)), (other, Some(4))]);
    Ok(())
}

/// D-056: the answer for a word that is only in what someone cannot open is
/// the answer for a word that is nowhere, counts and all.
#[laravel::test]
async fn what_is_closed_looks_like_what_is_nowhere(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let maria = office.pair.both.id;
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let secret = async |company, folder, title: &str| -> laravel::Result<Ulid> {
        let id = document(company, folder, title, maria).await?;
        says(company, id, maria, ("official", &["quintessence"])).await?;
        db::query!("UPDATE documents SET reference = 'QX-7788' WHERE id = {id}")
            .update()
            .await?;
        Ok(id)
    };
    secret(b, office.pair.b.folders[0], "Quicksilver of B").await?;
    secret(a, office.payroll, "Quicksilver payroll").await?;
    secret(a, office.personnel, "Quicksilver of someone").await?;
    let trashed = secret(a, office.contracts, "Quicksilver in Trash").await?;
    db::query!(
        "UPDATE documents SET trashed_at = now(), trashed_by = {maria} WHERE id = {trashed}"
    )
    .update()
    .await?;
    // In the Inbox still.
    fixtures::document(a, "Quicksilver unfiled", maria).await?;

    let vera = office.vera.id;
    let nowhere = emptied(find(&ENGINE, a, vera, words("zzyzx")).await?);
    assert_eq!(nowhere.as_ref().map(|answer| answer.total), Some(0));
    for text in [
        "quintessence",
        "quicksilver",
        "QX-7788",
        "qx7788",
        "\"quintessence\"",
    ] {
        let answer = emptied(find(&ENGINE, a, vera, words(text)).await?);
        assert_eq!(answer, nowhere, "{text}");
    }
    // Asking for the Folder itself says no more than asking for one that is
    // not there.
    for status in [Status::Official, Status::NoOfficial, Status::WaitingDraft] {
        let in_folder = |folder| Asked {
            folder: Some(folder),
            status: Some(status),
            ..Asked::default()
        };
        let answer = emptied(find(&ENGINE, a, vera, in_folder(office.payroll)).await?);
        let not_there = emptied(find(&ENGINE, a, vera, in_folder(str::ulid())).await?);
        assert_eq!(answer.as_ref().map(|answer| answer.total), Some(0));
        assert_eq!(answer, not_there, "a Folder she cannot open");
    }
    // An admin finds what they may open: not what is Confidential.
    assert_eq!(
        titles(&ENGINE, a, maria, "quintessence").await?,
        ["Quicksilver payroll"]
    );
    assert_eq!(
        titles(&ENGINE, b, maria, "quintessence").await?,
        ["Quicksilver of B"]
    );
    Ok(())
}

/// The total, and each Document type and Folder with its number.
type Counted = (i64, Vec<(String, i64)>, Vec<(String, i64)>);

#[laravel::test]
async fn the_counts_are_what_the_person_can_open(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let contract = fixtures::preset_type(a, "contract").await?;
    for (folder, title) in [
        (office.general, "Pumice one"),
        (office.contracts, "Pumice two"),
        (office.contracts, "Pumice three"),
        (office.payroll, "Pumice four"),
        (office.personnel, "Pumice five"),
    ] {
        let id = document(a, folder, title, maria).await?;
        if title != "Pumice two" {
            db::query!("UPDATE documents SET document_type_id = {contract} WHERE id = {id}")
                .update()
                .await?;
        }
    }
    let count = async |user, asked: Asked| -> laravel::Result<Counted> {
        let answer = find(&ENGINE, a, user, asked).await?.expect("an answer");
        assert_eq!(
            usize::try_from(answer.total).ok(),
            Some(answer.documents.len())
        );
        Ok((
            answer.total,
            answer
                .types
                .into_iter()
                .map(|one| (one.name, one.documents))
                .collect(),
            answer
                .folders
                .into_iter()
                .map(|one| (one.name, one.documents))
                .collect(),
        ))
    };
    let folders = |all: &[(&str, i64)]| -> Vec<(String, i64)> {
        all.iter()
            .map(|(name, n)| ((*name).to_owned(), *n))
            .collect()
    };
    // Jose: everything but nothing hidden; a Folder counts those inside it.
    let jose = office.jose.id;
    assert_eq!(
        count(jose, words("pumice")).await?,
        (
            5,
            folders(&[("Contract / Agreement", 4), ("Supporting Document", 1)]),
            folders(&[
                ("Contracts", 3),
                ("Contracts › Payroll", 1),
                ("General", 1),
                ("Personnel", 1)
            ])
        )
    );
    // Pia: not Payroll, nor Personnel, by no count.
    let pia = office.pia.id;
    assert_eq!(
        count(pia, words("pumice")).await?,
        (
            3,
            folders(&[("Contract / Agreement", 2), ("Supporting Document", 1)]),
            folders(&[("Contracts", 2), ("General", 1)])
        )
    );
    // Choosing one gives exactly what it said, and leaves the others their
    // counts.
    let chosen = |folder, document_type| Asked {
        folder,
        document_type,
        ..words("pumice")
    };
    assert_eq!(
        count(jose, chosen(Some(office.contracts), None)).await?.0,
        3
    );
    assert_eq!(
        count(pia, chosen(Some(office.contracts), None)).await?,
        (
            2,
            folders(&[("Contract / Agreement", 1), ("Supporting Document", 1)]),
            folders(&[("Contracts", 2), ("General", 1)])
        )
    );
    assert_eq!(
        count(pia, chosen(None, Some(contract))).await?,
        (
            2,
            folders(&[("Contract / Agreement", 2), ("Supporting Document", 1)]),
            folders(&[("Contracts", 1), ("General", 1)])
        )
    );
    // The chosen one stays among the choices, or nobody could take it away.
    let none = Asked {
        folder: Some(office.general),
        ..words("two")
    };
    assert_eq!(
        count(pia, none).await?,
        (0, vec![], folders(&[("Contracts", 1), ("General", 0)]))
    );
    let none = Asked {
        document_type: Some(contract),
        ..words("two")
    };
    assert_eq!(
        count(pia, none).await?,
        (
            0,
            folders(&[("Supporting Document", 1), ("Contract / Agreement", 0)]),
            vec![]
        )
    );
    Ok(())
}

#[laravel::test]
async fn every_word_must_be_there(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let bill = document(a, office.general, "Power bill", maria).await?;
    says(
        a,
        bill,
        maria,
        (
            "official",
            &["Manila Electric Company", "Due in March 2026"],
        ),
    )
    .await?;
    let field = {
        let (document_type, field) = fixtures::custom_type(a, "Bill", "Meter").await?;
        db::query!(
            "UPDATE documents SET document_type_id = {document_type}, reference = 'Ref 55', paper_original = 'kept',
                    paper_location = 'Box 12', type_details = jsonb_build_object({field}::text, 'Sampaloc') WHERE id = {bill}"
        )
        .update()
        .await?;
        field
    };
    assert!(!field.to_string().is_empty());
    let found = ["Power bill"];
    for (text, expected) in [
        ("manila march", &found[..]),
        ("electric power", &found),
        // Its type, a detail, where the paper is.
        ("bill march", &found),
        ("sampaloc electric", &found),
        ("box 12 power", &found),
        ("ref 55", &found),
        ("manila april", &[]),
        ("the march of the power", &found),
        ("\"electric company\"", &found),
        ("\"company electric\"", &[]),
        ("\"electric march\"", &[]),
        ("“electric company” march", &found),
        // What is no word is not looked for, and neither is code.
        ("power -- %", &found),
        ("power & !march | (", &found),
        ("power:* march", &found),
        ("'; DROP TABLE documents", &[]),
        ("the", &[]),
    ] {
        assert_eq!(titles(&ENGINE, a, maria, text).await?, expected, "{text}");
    }
    // The name of a field is not a value.
    let named = titles(&ENGINE, a, maria, &field.to_string()).await?;
    assert_eq!(named, [""; 0]);
    // Nothing asked is no search.
    for text in ["", "  ", "-- ! \"\""] {
        assert_eq!(find(&ENGINE, a, maria, words(text)).await?, None, "{text}");
    }
    // More words than are looked for: the rest is left out.
    let many = format!(
        "{}nowhere",
        "power bill manila electric ".repeat(MOST_WORDS)
    );
    assert_eq!(titles(&ENGINE, a, maria, &many).await?, found);
    Ok(())
}

#[laravel::test]
async fn words_are_found_as_people_type_them(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let deed = document(a, office.general, "Kasunduan sa Pag-upa", maria).await?;
    let body = "Barangay San Isidro, Parañaque City. Receipts of ABC Realty, Inc. Total ₱1,080,000.50, corporate basilica";
    says(a, deed, maria, ("official", &[body])).await?;
    let found = ["Kasunduan sa Pag-upa"];
    for (text, expected) in [
        ("PARANAQUE", &found[..]),
        ("parañaque", &found),
        // Decomposed, as some phones type it.
        ("paran\u{303}aque", &found),
        // Between quotes: "contract", its English, is in the name of a type (W9.4).
        ("\"kasunduan\"", &found),
        ("\"upa\"", &found),
        ("pag-upa", &found),
        ("receipt", &found),
        ("receipts", &found),
        // The beginning of a word, but not its middle.
        ("real", &found),
        ("ealty", &[]),
        // An "s" is taken off only where it makes a plural.
        ("basis", &[]),
        ("corps", &found),
        ("1080000", &found),
        ("1,080,000", &found),
        ("₱1,080,000.50", &found),
        ("108", &[]),
        ("ABC Realty Inc.", &found),
    ] {
        assert_eq!(titles(&ENGINE, a, maria, text).await?, expected, "{text}");
    }
    Ok(())
}

/// D-066: however a number is written, it is the same number.
/// The words kept beside each record were worked out by the function of 0060:
/// any other answer now would leave the old ones unfound. A backup is put
/// back without a search path.
#[laravel::test]
async fn the_words_of_a_text_are_what_they_always_were(_app: Application) -> laravel::Result<()> {
    db::query!("SET LOCAL search_path = ''").statement().await?;
    for text in [
        "",
        "Ana Reyes ana.reyes@delacruz.test",
        "Parañaque, Señor Muñoz — ₱1,250,000.50",
        "SI-2026-00123 and receipt 0012345, TIN 123 456 789 000",
        "1 2 3 4 5 6 7 8 9 0",
        "日本語 العربية",
    ] {
        let same: Option<bool> = db::query!(
            "SELECT public.words_of(t.v) = to_tsvector('simple', public.plain_words(t.v))
                    || to_tsvector('simple', coalesce(public.joined_numbers(t.v), '') || ' '
                                             || coalesce(public.bare_numbers(public.plain_words(t.v)), ''))
             FROM (SELECT {text}::text AS v) t"
        )
        .scalar()
        .await?;
        assert_eq!(same, Some(true), "{text}");
    }
    // What has more than letters from A to Z is read up to 150,000 of them.
    let many: Option<i32> = db::query!(
        "SELECT length(public.words_of(string_agg('я' || n, ' '))) FROM generate_series(1, 30000) n"
    )
    .scalar()
    .await?;
    assert!(
        many.is_some_and(|many| many > 20_000 && many < 30_000),
        "{many:?}"
    );
    Ok(())
}

#[laravel::test]
async fn numbers_are_found_with_or_without_dashes(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    for (title, body) in [
        ("Dashes", "VAT REG TIN: 123-456-789-000"),
        ("Plain", "TIN 123456789000"),
        ("Spaces", "TIN 123 456 789 000"),
        ("Boxes", "TIN 1 2 3 4 5 6 7 8 9 0 0 0"),
        ("Another", "TIN 123-456-780-000"),
    ] {
        let id = document(a, office.general, title, maria).await?;
        says(a, id, maria, ("official", &[body])).await?;
    }
    for (title, body) in [
        ("Zeros", "TIN 000-101-528-000"),
        ("Bare zeros", "TIN 000101528000"),
    ] {
        let id = document(a, office.general, title, maria).await?;
        says(a, id, maria, ("official", &[body])).await?;
    }
    let invoice = document(a, office.general, "Invoice", maria).await?;
    db::query!("UPDATE documents SET reference = 'SI-2026-00123' WHERE id = {invoice}")
        .update()
        .await?;
    says(a, invoice, maria, ("official", &["Receipt No. 0012345"])).await?;

    let sorted = async |text: &str| -> laravel::Result<Vec<String>> {
        let mut titles = titles(&ENGINE, a, maria, text).await?;
        titles.sort();
        Ok(titles)
    };
    let same = ["Boxes", "Dashes", "Plain", "Spaces"];
    for text in [
        "123-456-789-000",
        "123456789000",
        "123 456 789 000",
        "123-456-789",
        "123456789",
        "123 456 789",
    ] {
        assert_eq!(sorted(text).await?, same, "{text}");
    }
    for text in [
        "SI-2026-00123",
        "si202600123",
        "SI 2026 00123",
        "si-2026-00123",
        "0012345",
        "12345",
    ] {
        assert_eq!(sorted(text).await?, ["Invoice"], "{text}");
    }
    for text in [
        "000101528000",
        "000-101-528-000",
        "000 101 528 000",
        "000101528",
        "000-101-528",
    ] {
        assert_eq!(sorted(text).await?, ["Bare zeros", "Zeros"], "{text}");
    }
    // Three short words are no TIN.
    document(a, office.general, "Red Oak Inn", maria).await?;
    assert_eq!(sorted("red oak inn").await?, ["Red Oak Inn"]);
    let words: Vec<String> = app::search::terms("inn 123 oak 456 red")
        .into_iter()
        .map(|term| term.text)
        .collect();
    assert_eq!(words, ["inn", "123", "oak", "456", "red"]);
    // A branch may be written with five digits.
    let words: Vec<String> = app::search::terms("inn 123 456 789 00000 oak")
        .into_iter()
        .map(|term| term.text)
        .collect();
    assert_eq!(words, ["inn", "123 456 789 00000", "oak"]);
    for text in ["2026-00124", "1234", "012-345"] {
        assert_eq!(sorted(text).await?, [""; 0], "{text}");
    }
    Ok(())
}

/// D-023: "OR" and "2307" are other names of Document types.
#[laravel::test]
async fn another_name_of_a_type_chooses_it(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let receipts = fixtures::preset_type(a, "payment_receipt").await?;
    let certificates = fixtures::preset_type(a, "bir_2307").await?;
    let receipt = document(a, office.general, "Meralco payment", maria).await?;
    let certificate = document(a, office.general, "Withheld in March", maria).await?;
    for (id, kind) in [(receipt, receipts), (certificate, certificates)] {
        db::query!("UPDATE documents SET document_type_id = {kind} WHERE id = {id}")
            .update()
            .await?;
    }
    let letter = document(a, office.general, "Lease or sale", maria).await?;
    says(
        a,
        letter,
        maria,
        ("official", &["OR no. 4521, form 2307, rent or sale"]),
    )
    .await?;

    let read = async |text: &str| -> laravel::Result<(Vec<String>, Option<String>)> {
        let answer = find(&ENGINE, a, maria, words(text))
            .await?
            .expect("an answer");
        Ok((
            answer.documents.into_iter().map(|one| one.title).collect(),
            answer.read_as.map(|read| {
                assert!(answer.asked.document_type.is_some());
                read.text
            }),
        ))
    };
    let one = |title: &str, read: &str| (vec![title.to_owned()], Some(read.to_owned()));
    assert_eq!(read("OR").await?, one("Meralco payment", "OR"));
    assert_eq!(read("or").await?, one("Meralco payment", "or"));
    assert_eq!(read("OR Meralco").await?, one("Meralco payment", "OR"));
    assert_eq!(
        read("official receipt").await?,
        one("Meralco payment", "official receipt")
    );
    assert_eq!(read("2307").await?, one("Withheld in March", "2307"));
    assert_eq!(read("2307 march").await?, one("Withheld in March", "2307"));
    // The number is looked for among receipts.
    // It may stand before the name as well as after it.
    for text in ["or 4521", "4521 or"] {
        assert_eq!(read(text).await?, (vec![], Some("or".to_owned())), "{text}");
    }
    // An everyday "or", and words between quotes, are only words.
    assert_eq!(
        read("rent or sale").await?,
        (vec!["Lease or sale".to_owned()], None)
    );
    assert_eq!(read("\"2307\"").await?.1, None);

    let answer = async |asked| find(&ENGINE, a, maria, asked).await;
    let as_typed = answer(Asked {
        as_typed: true,
        ..words("2307")
    });
    let as_typed = as_typed.await?.expect("an answer");
    assert_eq!((as_typed.total, as_typed.read_as), (2, None));
    // Asked again with what the answer applied, it is the same search; with
    // another type, the word is a word.
    let first = answer(words("OR")).await?.expect("an answer");
    let again = answer(first.asked.clone()).await?;
    assert_eq!(again, Some(first));
    let other = answer(Asked {
        document_type: Some(certificates),
        ..words("OR")
    });
    assert_eq!(
        other.await?.map(|answer| (answer.total, answer.read_as)),
        Some((0, None))
    );
    Ok(())
}

/// W9.4 (D-211): "resibo" finds what says "receipt", and the other way round.
#[laravel::test]
async fn a_word_finds_what_says_it_in_the_other_language(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let bill = document(a, office.general, "Meralco, March", maria).await?;
    says(a, bill, maria, ("official", &["Official Receipt no. 4521"])).await?;
    document(a, office.general, "Resibo ng tubig", maria).await?;
    let store = document(a, office.general, "Store in Makati", maria).await?;
    says(
        a,
        store,
        maria,
        ("official", &["Upang mabayaran", "Kontrata sa upa"]),
    )
    .await?;
    let notice = document(a, office.general, "Notice", maria).await?;
    says(a, notice, maria, ("official", &["upang magbigay-alam"])).await?;
    // The name of a Document type counts as well.
    let kind = fixtures::preset_type(a, "payment_receipt").await?;
    let paid = document(a, office.general, "Globe", maria).await?;
    db::query!("UPDATE documents SET document_type_id = {kind} WHERE id = {paid}")
        .update()
        .await?;

    let found = async |text: &str| -> laravel::Result<Vec<String>> {
        let mut found = titles(&ENGINE, a, maria, text).await?;
        found.sort();
        Ok(found)
    };
    let receipts = ["Globe", "Meralco, March", "Resibo ng tubig"];
    assert_eq!(found("resibo").await?, receipts);
    assert_eq!(found("Receipts").await?, receipts);
    assert_eq!(found("resibo meralco").await?, ["Meralco, March"]);
    assert_eq!(found("receipt water").await?, ["Resibo ng tubig"]);
    // "Upang" is not "upa", which stands for "rent" only by itself.
    assert_eq!(found("rent contract").await?, ["Store in Makati"]);
    assert_eq!(found("rent").await?, ["Store in Makati"]);
    // Another word of the same language is another word.
    assert_eq!(found("salary wage").await?, [""; 0]);
    // Between quotes, only the word itself.
    assert_eq!(found("\"resibo\"").await?, ["Resibo ng tubig"]);

    // The page says so, and marks the word that was found.
    let answer = find(&ENGINE, a, maria, words("resibo, meralco 4521")).await?;
    let answer = answer.expect("an answer");
    let also: Vec<(&str, &[&str])> = answer
        .also
        .iter()
        .map(|one| (one.text.as_str(), one.words))
        .collect();
    assert_eq!(also, [("resibo", &["receipt"][..])]);
    let snippet = answer.documents[0].snippet.as_ref().expect("a snippet");
    let marked: Vec<&str> = snippet
        .parts
        .iter()
        .filter(|part| part.found)
        .map(|part| part.text.as_str())
        .collect();
    assert_eq!(marked, ["Receipt", "4521"]);
    Ok(())
}

/// W9.4 (D-211): when nothing is found, a word the person can read that is
/// a letter or two away, if it finds something. One that is only in
/// something closed is never named.
#[laravel::test]
async fn a_mistake_is_answered_with_what_was_meant(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let (maria, jose) = (office.pair.both.id, office.jose.id);
    let lease = document(a, office.contracts, "Meralco lease", maria).await?;
    says(a, lease, maria, ("official", &["receipt of the deposit"])).await?;
    // Confidential: Jose manages it, and it is closed to an admin.
    document(a, office.personnel, "Quintessence", maria).await?;
    document(b, office.pair.b.folders[1], "Gneiss", maria).await?;
    let binned = document(a, office.contracts, "Feldspar", maria).await?;
    support::trash::trash_document(a, binned, maria).await?;

    let meant = async |user: i64, asked: Asked| -> laravel::Result<(i64, Option<String>)> {
        let answer = find(&ENGINE, a, user, asked).await?.expect("an answer");
        Ok((answer.total, answer.meant))
    };
    for (user, typed, says) in [
        (jose, "meralko", Some("meralco")),
        (jose, "Laese, meralko", Some("lease, meralco")),
        // A word of a file, when it is on the list of meanings.
        (jose, "reciept meralco", Some("receipt meralco")),
        // Each is there, and no Document has both.
        (jose, "quintesence lease", None),
        (jose, "quintesence", Some("quintessence")),
        // Closed to Maria, another company's, and in Trash.
        (maria, "quintesence", None),
        (maria, "gneis", None),
        (maria, "feldspat", None),
        (jose, "zzzzzzz", None),
        (jose, "12345", None),
    ] {
        assert_eq!(
            meant(user, words(typed)).await?,
            (0, says.map(str::to_owned)),
            "{typed}"
        );
    }
    // Nothing is guessed at when there is something, though a word like it is
    // in another title.
    assert_eq!(meant(jose, words("meralco")).await?, (1, None));
    let slip = document(a, office.contracts, "Slip 7", maria).await?;
    says(a, slip, maria, ("official", &["a load of gabbrox"])).await?;
    document(a, office.contracts, "Gabbro", maria).await?;
    assert_eq!(meant(jose, words("gabbrox")).await?, (1, None));
    // Two letters too many.
    assert_eq!(
        meant(jose, words("meralcosy")).await?,
        (0, Some("meralco".to_owned()))
    );
    // A nearer word in something closed, or in Trash, stands in the way of
    // none that the person can read: that would say that it is there.
    document(a, office.personnel, "Quartzite", maria).await?;
    document(a, office.contracts, "Quartzes", maria).await?;
    document(a, office.contracts, "Feldstr", maria).await?;
    for (user, typed, says) in [
        (jose, "quartzte", "quartzite"),
        (maria, "quartzte", "quartzes"),
        (maria, "feldspr", "feldstr"),
    ] {
        assert_eq!(
            meant(user, words(typed)).await?,
            (0, Some(says.to_owned())),
            "{typed}"
        );
    }
    // From an address with a page that is not there.
    let further = Asked {
        page: Some(3),
        ..words("meralko")
    };
    assert_eq!(meant(jose, further).await?, (0, Some("meralco".to_owned())));
    // What it offers finds something with the same filters.
    let elsewhere = Asked {
        folder: Some(office.payroll),
        ..words("meralko")
    };
    assert_eq!(meant(maria, elsewhere).await?, (0, None));
    // A word read as a Document type stays as it was typed.
    let kind = fixtures::preset_type(a, "payment_receipt").await?;
    db::query!("UPDATE documents SET document_type_id = {kind} WHERE id = {lease}")
        .update()
        .await?;
    assert_eq!(
        meant(jose, words("OR meralko")).await?,
        (0, Some("OR meralco".to_owned()))
    );
    Ok(())
}

#[laravel::test]
async fn each_filter_narrows_the_results(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let contact = fixtures::contact(a, "ABC Realty", None, maria).await?;
    let project = fixtures::project(a, "Tower One", None, None, maria).await?;
    let one = document(a, office.contracts, "Slate one", maria).await?;
    let two = document(a, office.payroll, "Slate two", maria).await?;
    let three = document(a, office.general, "Slate three", maria).await?;
    says(a, one, maria, ("official", &["x"])).await?;
    says(a, one, maria, ("draft", &["x"])).await?;
    says(a, two, maria, ("draft", &["x"])).await?;
    // A Draft older than the Official Version waits for nobody.
    says(a, three, maria, ("draft", &["x"])).await?;
    says(a, three, maria, ("official", &["x"])).await?;
    // Four in the morning in London is noon in Manila, the same day.
    app.travel_to("2026-12-27T04:00:00Z".parse::<Timestamp>()?);
    db::query!(
        "UPDATE documents SET document_date = '2026-03-31', amount = 100.5, currency = 'PHP', expiry_date = '2020-01-01' WHERE id = {one}"
    )
    .update()
    .await?;
    db::query!("UPDATE documents SET document_date = '2026-04-01', amount = 100.51, currency = 'USD', expiry_date = '2026-12-27' WHERE id = {two}")
        .update()
        .await?;
    for (document, contact, project) in [(one, Some(contact), None), (two, None, Some(project))] {
        let (id, named) = (
            str::ulid(),
            if contact.is_some() {
                "contact"
            } else {
                "project"
            },
        );
        db::query!(
            "INSERT INTO document_links (company_id, id, document_id, contact_id, project_id, type_id, created_by)
             SELECT {a}, {id}, {document}, {contact}, {project}, t.id, {maria} FROM link_types t
             WHERE t.company_id = {a} AND CASE {named} WHEN 'contact' THEN t.for_contacts ELSE t.for_projects END
             ORDER BY t.id LIMIT 1"
        )
        .insert()
        .await?;
    }

    let slate = || Asked {
        sort: Some(Sort::Title),
        ..words("slate")
    };
    let text = |text: &str| Some(text.to_owned());
    let cases = [
        ("nothing", slate(), &["one", "three", "two"][..]),
        (
            "a Folder",
            Asked {
                folder: Some(office.contracts),
                ..slate()
            },
            &["one", "two"],
        ),
        (
            "another's Folder",
            Asked {
                folder: Some(office.pair.b.folders[0]),
                ..slate()
            },
            &[],
        ),
        (
            "from",
            Asked {
                dated_from: Some(date(2026, 4, 1)),
                ..slate()
            },
            &["two"],
        ),
        (
            "to",
            Asked {
                dated_to: Some(date(2026, 3, 31)),
                ..slate()
            },
            &["one"],
        ),
        (
            "a year of no record",
            Asked {
                dated_from: Some(date(9999, 1, 1)),
                ..slate()
            },
            &["one", "three", "two"],
        ),
        (
            "at least",
            Asked {
                amount_from: text("100.50"),
                ..slate()
            },
            &["one"],
        ),
        (
            "at most",
            Asked {
                amount_to: text("100.49"),
                ..slate()
            },
            &[],
        ),
        (
            "at most, itself",
            Asked {
                amount_to: text("100.50"),
                ..slate()
            },
            &["one"],
        ),
        (
            "no number",
            Asked {
                amount_to: text("much"),
                ..slate()
            },
            &["one", "three", "two"],
        ),
        (
            "a currency",
            Asked {
                currency: text("USD"),
                amount_to: text("1,000"),
                ..slate()
            },
            &["two"],
        ),
        (
            "a Contact",
            Asked {
                contact: Some(contact),
                ..slate()
            },
            &["one"],
        ),
        (
            "a Project",
            Asked {
                project: Some(project),
                ..slate()
            },
            &["two"],
        ),
        (
            "Official",
            Asked {
                status: Some(Status::Official),
                ..slate()
            },
            &["one", "three"],
        ),
        (
            "no Official",
            Asked {
                status: Some(Status::NoOfficial),
                ..slate()
            },
            &["two"],
        ),
        (
            "a Draft",
            Asked {
                status: Some(Status::WaitingDraft),
                ..slate()
            },
            &["one", "two"],
        ),
        (
            "expired",
            Asked {
                status: Some(Status::Expired),
                ..slate()
            },
            &["one"],
        ),
        (
            "two at once",
            Asked {
                status: Some(Status::WaitingDraft),
                dated_to: Some(date(2026, 3, 31)),
                ..slate()
            },
            &["one"],
        ),
        (
            "no words",
            Asked {
                text: None,
                contact: Some(contact),
                ..slate()
            },
            &["one"],
        ),
    ];
    for (what, asked, expected) in cases {
        let answer = find(&ENGINE, a, maria, asked).await?.expect("an answer");
        let found: Vec<String> = answer
            .documents
            .iter()
            .map(|one| one.title.replace("Slate ", ""))
            .collect();
        assert_eq!(found, expected, "{what}");
        assert_eq!(
            answer.total,
            i64::try_from(expected.len()).unwrap_or(0),
            "{what}"
        );
    }
    // Each narrows by itself, with no words; an order does not.
    let nothing = Asked::default;
    let alone = [
        Asked {
            document_type: Some(str::ulid()),
            ..nothing()
        },
        Asked {
            folder: Some(office.general),
            ..nothing()
        },
        Asked {
            contact: Some(contact),
            ..nothing()
        },
        Asked {
            project: Some(project),
            ..nothing()
        },
        Asked {
            dated_from: Some(date(2026, 1, 1)),
            ..nothing()
        },
        Asked {
            dated_to: Some(date(2026, 1, 1)),
            ..nothing()
        },
        Asked {
            currency: text("PHP"),
            ..nothing()
        },
        Asked {
            amount_from: text("1"),
            ..nothing()
        },
        Asked {
            status: Some(Status::Official),
            ..nothing()
        },
    ];
    for asked in alone {
        let said = format!("{asked:?}");
        assert!(find(&ENGINE, a, maria, asked).await?.is_some(), "{said}");
    }
    let order = Asked {
        sort: Some(Sort::Newest),
        page: Some(2),
        ..nothing()
    };
    assert!(find(&ENGINE, a, maria, order).await?.is_none());
    // Someone with View finds none by a Draft they are not told of.
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let waiting = Asked {
        status: Some(Status::WaitingDraft),
        ..slate()
    };
    let answer = find(&ENGINE, a, office.vera.id, waiting).await?;
    assert_eq!(answer.map(|answer| answer.total), Some(0));
    app.travel_back();
    Ok(())
}

#[laravel::test]
async fn the_best_come_first(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    for (title, reference, body, dated) in [
        ("Basalt deed", None, None, "2024-05-01"),
        ("Basalt plan", None, None, "2025-05-01"),
        ("A letter", Some("Basalt 7"), None, "2026-05-01"),
        ("Minutes", None, Some("on basalt"), "2026-12-01"),
        ("Notes", None, Some("on basalt"), "2026-12-02"),
    ] {
        let id = document(a, office.general, title, maria).await?;
        db::query!("UPDATE documents SET reference = {reference}, document_date = {dated}::date WHERE id = {id}")
            .update()
            .await?;
        if let Some(body) = body {
            says(a, id, maria, ("official", &[body])).await?;
        }
    }
    for (sort, expected) in [
        (
            None,
            ["Basalt plan", "Basalt deed", "A letter", "Notes", "Minutes"],
        ),
        (
            Some(Sort::Newest),
            ["Notes", "Minutes", "A letter", "Basalt plan", "Basalt deed"],
        ),
        (
            Some(Sort::Oldest),
            ["Basalt deed", "Basalt plan", "A letter", "Minutes", "Notes"],
        ),
        (
            Some(Sort::Title),
            ["A letter", "Basalt deed", "Basalt plan", "Minutes", "Notes"],
        ),
    ] {
        let asked = Asked {
            sort,
            ..words("basalt")
        };
        let answer = find(&ENGINE, a, maria, asked).await?.expect("an answer");
        let found: Vec<&str> = answer
            .documents
            .iter()
            .map(|one| one.title.as_str())
            .collect();
        assert_eq!(found, expected, "{sort:?}");
    }
    Ok(())
}

#[laravel::test]
async fn a_long_list_comes_in_pages(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    for n in 1..=PER_PAGE + 1 {
        document(a, office.general, &format!("Chalk {n:02}"), maria).await?;
    }
    let page = async |page| -> laravel::Result<(Vec<String>, i64, Option<i64>)> {
        let asked = Asked {
            page: Some(page),
            sort: Some(Sort::Title),
            ..words("chalk")
        };
        let answer = find(&ENGINE, a, maria, asked).await?.expect("an answer");
        let titles = answer.documents.into_iter().map(|one| one.title).collect();
        Ok((titles, answer.total, answer.asked.page))
    };
    let (first, total, _) = page(1).await?;
    assert_eq!((first.len(), total), (20, 21));
    assert_eq!(first[0], "Chalk 01");
    let last = (vec!["Chalk 21".to_owned()], 21, Some(2));
    assert_eq!(page(2).await?, last);
    // A page that is no longer there gives the last one.
    assert_eq!(page(9).await?, last);
    assert_eq!(page(-3).await?.0[0], "Chalk 01");
    // A page that is just full is the last one.
    db::query!("UPDATE documents SET title = 'Slate' WHERE title = 'Chalk 21'")
        .update()
        .await?;
    let (full, total, at) = page(2).await?;
    assert_eq!((full.len(), total, at), (20, 20, Some(1)));
    Ok(())
}

/// PostgreSQL is told how many rows to expect (`FEW` in
/// `src/search/postgres.rs`), and none is left out by it.
#[laravel::test]
async fn all_are_counted_however_many_there_are(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let contract = fixtures::preset_type(a, "contract").await?;
    for (word, many) in [("shale", 250_i64), ("gypsum", 4200)] {
        db::query!(
            "INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id)
             SELECT {a}, new_ulid(), {word}, {maria}, 'filed', {office.general}, now(), {contract} FROM generate_series(1, {many}::bigint)"
        )
        .insert()
        .await?;
        let answer = find(&ENGINE, a, maria, words(word)).await?;
        assert_eq!(answer.map(|answer| answer.total), Some(many), "{word}");
    }
    Ok(())
}

/// Nothing is kept beside the records that could lag behind them.
#[laravel::test]
async fn a_change_shows_at_once(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria, pia) = (office.pair.a.company, office.pair.both.id, office.pia.id);
    let id = document(a, office.payroll, "Granite", maria).await?;
    let version = says(a, id, maria, ("official", &["feldspar"])).await?;
    assert_eq!(titles(&ENGINE, a, pia, "feldspar").await?, [""; 0]);
    let general = office.general;
    db::query!("UPDATE documents SET folder_id = {general}, title = 'Marble' WHERE id = {id}")
        .update()
        .await?;
    assert_eq!(titles(&ENGINE, a, pia, "feldspar").await?, ["Marble"]);
    assert_eq!(titles(&ENGINE, a, pia, "granite").await?, [""; 0]);
    db::query!("UPDATE page_texts SET body = 'mica' WHERE version_id = {version}")
        .update()
        .await?;
    assert_eq!(titles(&ENGINE, a, pia, "feldspar").await?, [""; 0]);
    assert_eq!(titles(&ENGINE, a, pia, "mica marble").await?, ["Marble"]);
    Ok(())
}

/// The functions that look words up skip the company guard, so each keeps
/// to the company of the open transaction by itself (D-204), and answers the
/// app's own login alone.
#[laravel::test]
async fn words_are_looked_up_in_one_company(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b, maria) = (
        office.pair.a.company,
        office.pair.b.company,
        office.pair.both.id,
    );
    let mut theirs = Vec::new();
    for (company, folder) in [(a, office.general), (b, office.pair.b.folders[0])] {
        let id = document(company, folder, "Tourmaline", maria).await?;
        theirs.push((
            id,
            says(company, id, maria, ("official", &["tourmaline"])).await?,
        ));
    }
    let versions = json!([theirs[0].1, theirs[1].1]);
    let looked_up = async |company: Option<Ulid>| {
        db::transaction(async |tx| {
            // As the web server's own login.
            let company = company.map(|id| id.to_string()).unwrap_or_default();
            db::query!(
                tx,
                "SELECT set_config('role', 'recordant_app', true), set_config('app.company_id', {company}, true)"
            )
            .select()
            .await?;
            db::query!(
                tx,
                "WITH q AS (SELECT ARRAY[search_for('tourmaline', false)] AS words,
                                   ARRAY(SELECT jsonb_array_elements_text({versions}::jsonb))::varchar[] AS versions)
                 SELECT (SELECT string_agg(f.document_id, ',') FROM q, documents_with(q.words) f) AS documents,
                        (SELECT string_agg(f.version_id, ',') FROM q, versions_with(q.words) f) AS versions,
                        (SELECT string_agg(f.version_id, ',') FROM q, page_with_most(q.versions, q.words) f) AS pages,
                        (SELECT words_are_in(q.words, 10) FROM q) AS rows"
            )
            .select_one_as::<(Option<String>, Option<String>, Option<String>, i32)>()
            .await
        })
        .await
    };
    for (company, (document, version)) in [a, b].into_iter().zip(theirs) {
        let (document, version) = (document.to_string(), version.to_string());
        assert_eq!(
            looked_up(Some(company)).await?,
            Some((Some(document), Some(version.clone()), Some(version), 2))
        );
    }
    let refused = looked_up(None).await.expect_err("no company is set");
    assert!(
        refused.to_string().contains("no company is set"),
        "{refused}"
    );
    Ok(())
}

/// Facts are looked for on the first page alone, for words, and never beside a
/// filter that only a Document has (W14.18, D-246).
#[test]
fn facts_are_looked_for_beside_what_can_filter_them() {
    let on = Some(date(2026, 1, 2));
    let id = Some(str::ulid());
    let asked = |change: fn(&mut Asked)| {
        let mut asked = words("rent");
        change(&mut asked);
        asked
    };
    let with = |asked: Asked| asked.of_facts().map(str::to_owned);
    let looked_for = Some("rent".to_owned());

    assert_eq!(with(words("rent")), looked_for);
    assert_eq!(with(asked(|a| a.page = Some(1))), looked_for);
    assert_eq!(with(asked(|a| a.page = Some(2))), None);
    assert_eq!(with(words(" ")), None);
    assert_eq!(with(Asked::default()), None);

    // A Fact is about a Contact or a Project, never about both.
    let about = |contact, project| {
        with(Asked {
            contact,
            project,
            ..words("rent")
        })
    };
    assert_eq!(about(id, None), looked_for);
    assert_eq!(about(None, id), looked_for);
    assert_eq!(about(id, id), None);

    let of_a_document = [
        Asked {
            document_type: id,
            ..words("rent")
        },
        Asked {
            folder: id,
            ..words("rent")
        },
        Asked {
            dated_from: on,
            ..words("rent")
        },
        Asked {
            dated_to: on,
            ..words("rent")
        },
        asked(|a| a.currency = Some("PHP".to_owned())),
        asked(|a| a.amount_from = Some("1".to_owned())),
        asked(|a| a.amount_to = Some("1".to_owned())),
        asked(|a| a.status = Some(Status::Official)),
    ];
    for one in of_a_document {
        assert_eq!(with(one.clone()), None, "{one:?}");
    }
}

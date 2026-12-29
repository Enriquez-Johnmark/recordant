//! W4.8 (D-050, D-068): how well files are read and found again. Runs on the
//! made-up pages of `tests/files/benchmark/`, or on the folder `BENCHMARK`
//! names, through the reader, the storage and the Search of the app
//! (`docs/planning/OCR-BENCHMARK.md`, `scripts/benchmark.sh`).

mod support;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use app::reading;
use app::search::Postgres;
use app::storage::{Folder, Marks};
use app::testing::fixtures;
use app::{tenancy, versions};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use sha2::{Digest, Sha256};
use support::benchmark::{MISTAKE, Sample, Score, Search, TextScore, media_type, report, samples};
use support::folders::office;
use support::reading::{AN_HOUR, storage, tools};
use support::search::{document, find, words};
use support::storage::{app_with_storage, storage_running};
use support::tools::tools_ready;

/// The sample as an Official Version of a Document that says nothing of what
/// is in it, read by the app's own reader.
async fn filed(
    company: Ulid,
    folder: Ulid,
    by: i64,
    (title, sample): (&str, &Sample),
) -> laravel::Result<(Ulid, Ulid)> {
    let id = document(company, folder, title, by).await?;
    let content = std::fs::read(&sample.path)?;
    let place = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let stored = storage()
        .put_original(
            (&place, id),
            &sample.path,
            hex::encode(Sha256::digest(&content)),
            i64::try_from(content.len())?,
            media_type(&sample.path),
            Marks::default(),
        )
        .await?;
    let version = tenancy::within(company, async |tx| {
        versions::add(tx, company, id, &stored, "file", Some(by), None).await
    })
    .await?
    .id;
    fixtures::state(company, version, "official").await?;
    Ok((id, version))
}

/// How many different words Search would keep of what a page `says`, and how
/// many of them it kept of what was `read`.
async fn kept(says: &str, read: &str) -> laravel::Result<(usize, usize)> {
    let (all, kept): (i32, i64) = db::query!(
        "SELECT cardinality(t.says), (SELECT count(*) FROM unnest(t.says) AS w (word) WHERE word = ANY(t.read))
         FROM (SELECT tsvector_to_array(words_of({says})) AS says, tsvector_to_array(words_of({read})) AS read) t"
    )
    .select_one_as()
    .await?
    .expect("a row");
    Ok((usize::try_from(all)?, usize::try_from(kept)?))
}

async fn scores(samples: Vec<Sample>) -> laravel::Result<Vec<Score>> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let mut read = Vec::new();
    for (at, sample) in samples.into_iter().enumerate() {
        let title = format!("Benchmark {at}");
        let (id, version) = filed(a, office.general, maria, (&title, &sample)).await?;
        let began = Instant::now();
        reading::read(&storage(), &tools(), (a, version), AN_HOUR).await?;
        let took = began.elapsed();
        let bodies: Vec<(String,)> =
            db::query!("SELECT body FROM page_texts WHERE version_id = {version} ORDER BY page")
                .select_as()
                .await?;
        read.push((sample, id, took, bodies));
    }
    // Only when all are there: each is looked for among all the others.
    let mut scores = Vec::new();
    for (sample, id, took, bodies) in read {
        let body: Vec<String> = bodies.into_iter().map(|(body,)| body).collect();
        let text = match &sample.text {
            Some(says) => {
                let read = body.join("\n");
                Some(TextScore::of(says, &read, kept(says, &read).await?))
            }
            None => None,
        };
        let mut searches = Vec::new();
        for search in sample.searches {
            let answer = find(&Postgres, a, maria, words(&search.words)).await?;
            let place = answer.and_then(|answer| {
                let at = answer.documents.iter().position(|one| one.id == id);
                at.map(|at| at + 1)
            });
            searches.push((search, place));
        }
        scores.push(Score {
            set: sample.set,
            name: sample.name,
            pages: body.len(),
            took,
            text,
            searches,
        });
    }
    Ok(scores)
}

#[laravel::test(app = app_with_storage)]
async fn pages_are_read_and_found_again(_app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let folder = std::env::var_os("BENCHMARK").map(PathBuf::from);
    let made_up = folder.is_none();
    let folder = folder.unwrap_or_else(|| PathBuf::from("tests/files/benchmark"));
    let scores = scores(samples(&folder)).await?;
    let report = report(&scores);
    if let Some(to) = std::env::var_os("BENCHMARK_REPORT") {
        std::fs::write(&to, &report)?;
    }
    println!("{report}");
    if !made_up {
        // What is good enough of the real pages is the owner's to say.
        return Ok(());
    }
    for score in &scores {
        for (search, place) in &score.searches {
            assert!(
                place.is_some() || search.kind == MISTAKE,
                "{} is not found by {:?}\n{report}",
                score.name,
                search.words
            );
        }
        let text = score.text.expect("each has its text");
        assert!(
            text.kept * 100 >= text.to_find * 90 && text.wrong_letters * 100 <= text.letters * 3,
            "{} is read badly: {text:?}\n{report}",
            score.name
        );
    }
    Ok(())
}

#[test]
fn a_page_is_scored_letter_by_letter_and_word_by_word() {
    let of = |says, read| TextScore::of(says, read, (0, 0));
    let same = of("Total ₱5  “due”", "Total PHP 5\n\"due\"");
    assert_eq!(
        (same.letters, same.wrong_letters, same.wrong_words),
        (14, 0, 0)
    );
    // One changed, one lost, one added.
    let wrong = of("rent is due", "rant is du now");
    assert_eq!((wrong.wrong_letters, wrong.letters), (5, 11));
    assert_eq!((wrong.wrong_words, wrong.words, wrong.extra), (3, 3, 3));
    let lost = of("rent is due", "");
    assert_eq!(
        (lost.wrong_letters, lost.wrong_words, lost.extra),
        (11, 3, 0)
    );
}

#[test]
fn the_report_adds_up_each_set_and_names_what_was_missed() {
    let search = |kind: &str, words: &str, place| {
        let (kind, words) = (kind.to_owned(), words.to_owned());
        (Search { kind, words }, place)
    };
    let score = |set: &str, name: &str, text, searches| Score {
        set: set.to_owned(),
        name: name.to_owned(),
        pages: 2,
        took: Duration::from_secs(3),
        text,
        searches,
    };
    let text = TextScore {
        letters: 200,
        wrong_letters: 3,
        words: 40,
        wrong_words: 2,
        to_find: 30,
        kept: 29,
        extra: 1,
    };
    let page = report(&[
        score(
            "Receipts",
            "a.jpg",
            Some(text),
            vec![
                search("Number", "0012", Some(1)),
                search("Name", "Santos", None),
            ],
        ),
        score(
            "Receipts",
            "b.jpg",
            Some(text),
            vec![search(MISTAKE, "snatos", None)],
        ),
        score(
            "Signed",
            "c.pdf",
            None,
            vec![search("Name", "Reyes", Some(3))],
        ),
    ]);
    for line in [
        "| Receipts | 2 | 4 | 1 of 2 (50.0%) | 96.7% | 1.5% | 5.0% | 0.5% | 1.5 |",
        "| Signed | 1 | 2 | 1 of 1 (100.0%) | – | – | – | – | 1.5 |",
        "| Name | 1 of 2 (50.0%) |",
        "| Typing mistake | 0 of 1 (0.0%) |",
        "| a.jpg | Name | Santos |",
        "| b.jpg | Typing mistake | snatos |",
    ] {
        assert!(page.lines().any(|one| one == line), "{line}\n{page}");
    }
}

#[test]
#[should_panic(expected = "searches.csv names b.txt, which pages.csv does not")]
fn a_list_that_does_not_fit_is_named() {
    let folder = tempfile::tempdir().expect("a folder");
    let write = |name: &str, text: &str| std::fs::write(folder.path().join(name), text);
    write("a.txt", "rent").expect("a page");
    write(
        "pages.csv",
        "\u{feff}set,file,text\r\nLetters,a.txt,a.txt\r\n,,\r\n",
    )
    .expect("pages");
    write("searches.csv", "file,kind,words\nb.txt,Word,rent\n").expect("searches");
    let _ = samples(Path::new(folder.path()));
}

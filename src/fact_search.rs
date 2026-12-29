//! Search of Facts by words and by meaning (W14.18, D-246): "magkano ang renta
//! ng Santos Bakery" finds "Monthly rent: PHP 45,000.00".
//!
//! - **By meaning** goes first: a model on our own server (`src/meaning.rs`)
//!   says how near a question is to each Fact. **By words** comes to its help:
//!   a Fact that has the words of the question goes up a little, and without
//!   the model words are all there is.
//! - **Who finds one** is asked in the query that reads them
//!   ([`access::Gate::facts_to_search`]): whoever can open one of its sources.
//!   Nothing is taken out afterwards, and how rare a word is, is counted over
//!   what the reader can see.
//! - **Of one day.** Only what was true on the day asked about is looked in.
//! - **Better nothing than anything.** Some Fact is always the nearest, so
//!   only one near enough is shown, and none far behind the best.
//! - What was asked is kept nowhere (D-067), and leaves this server never.

use std::collections::HashMap;
use std::time::Duration;

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::time::civil::Date;
use serde::Serialize;

use crate::access::{Gate, Sought, Whose};
use crate::facts::{self, Fact};
use crate::links::To;
use crate::meaning::{self, Meaning, likeness};
use crate::{search, tenancy};

/// The most Facts one search shows.
pub const MOST: usize = 5;
/// How near a Fact must be to be shown. Under this hardly any of our
/// questions had its answer, and half of what asks for no Fact finds none
/// (R26).
const NEAR: f64 = 0.45;
/// How near one must be to stand above the Documents: nine in ten of the
/// right ones are, and one in ten of the others.
const SURE: f64 = 0.55;
/// How far behind the best one may be. In our questions the right one never
/// was so far.
const BEHIND: f64 = 0.1;
/// What it counts to have every word of the question.
const WORDS: f64 = 0.1;
/// How much of the words one must have, that is found by them alone.
const MOST_OF_THEM: f64 = 0.6;

/// How long a question waits for the model. It takes 30 ms by itself; when it
/// does not come, words must do.
const PATIENCE: Duration = Duration::from_secs(1);
/// How long the command waits for many Facts at once.
const LONG_PATIENCE: Duration = Duration::from_secs(60);

/// What a question is asked with and no Fact has. The everyday words are left
/// out by [`search::terms`].
const ASKING: [&str; 47] = [
    "what", "when", "who", "whom", "whose", "where", "which", "why", "how", "much", "many", "long",
    "do", "does", "did", "can", "must", "will", "be", "have", "has", "had", "were", "its", "their",
    "our", "we", "they", "us", "ano", "anong", "sino", "sinong", "kailan", "saan", "magkano",
    "ilan", "ilang", "gaano", "kanino", "bakit", "paano", "ba", "po", "nila", "namin", "natin",
];

/// A question, as the model understood it.
#[derive(Clone, Debug, Default)]
pub struct Question {
    text: String,
    meaning: Option<meaning::Read>,
}

/// Have the model read `text`. This is done before the database is asked, so
/// that no connection waits for it.
pub async fn understood(meaning: &Meaning, text: &str) -> Question {
    let text: String = text.chars().take(search::LONGEST).collect();
    let read = if text.chars().any(char::is_alphanumeric) {
        meaning::of(meaning, std::slice::from_ref(&text), PATIENCE).await
    } else {
        Ok(None)
    };
    let meaning = read.unwrap_or_else(|error| {
        // Says that it did not answer, never what was asked.
        laravel::report(error);
        None
    });
    Question { text, meaning }
}

/// What to look in.
#[derive(Clone, Copy, Debug)]
pub struct Within {
    /// What was true on this day.
    pub on: Date,
    /// About this Contact or this Project alone.
    pub about: Option<(To, Ulid)>,
}

/// What was found, for one reader.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Found {
    pub on: Date,
    /// One of them is near enough to be what was asked for, and stands above
    /// the Documents. Otherwise they stand below.
    pub sure: bool,
    pub facts: Vec<Fact>,
}

/// The Facts that answer `question` best, of those the person of `gate` can
/// read, the best first.
///
/// # Errors
///
/// Returns the database's error.
pub async fn find(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    question: &Question,
    within: Within,
) -> laravel::Result<Found> {
    let mut found = Found {
        on: within.on,
        sure: false,
        facts: Vec::new(),
    };
    let words = asked_for(&question.text);
    if words.is_empty() {
        return Ok(found);
    }
    let sought = gate
        .facts_to_search(
            tx,
            &search::as_the_database_reads(&words),
            question.meaning.as_ref().map(|read| read.model.as_str()),
            within,
        )
        .await?;
    let asked = question
        .meaning
        .as_ref()
        .and_then(|read| read.numbers.first());
    let (best, sure) = best(&sought, asked.map(Vec::as_slice), words.len());
    if best.is_empty() {
        return Ok(found);
    }
    let ids = best.iter().map(Ulid::to_string).collect::<Vec<_>>();
    let mut read: HashMap<Ulid, Fact> = facts::these(tx, gate, Whose::These(&ids.join(",")))
        .await?
        .into_iter()
        .map(|fact| (fact.id, fact))
        .collect();
    found.sure = sure;
    found.facts = best.iter().filter_map(|id| read.remove(id)).collect();
    Ok(found)
}

/// The words of a question that a Fact may have.
fn asked_for(text: &str) -> Vec<search::Term> {
    let all = search::terms_of(text, usize::MAX);
    let tells = |term: &search::Term| {
        term.exact
            || !ASKING.contains(
                &term
                    .text
                    .trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase()
                    .as_str(),
            )
    };
    let mut words: Vec<_> = if all.iter().any(tells) {
        all.into_iter().filter(tells).collect()
    } else {
        all
    };
    words.truncate(search::MOST_WORDS);
    words
}

/// A Fact that is near enough to be shown.
struct Near {
    id: Ulid,
    likeness: f64,
    /// The same, with what the words it has add.
    with_words: f64,
    every_word: bool,
}

/// The keys of the best of `sought`, the best first, and whether one is near
/// enough to be sure of. `asked` is what the
/// question means, and `words` how many words it has.
#[expect(
    clippy::cast_precision_loss,
    reason = "no company has 2^52 Facts to count"
)]
fn best(sought: &[Sought], asked: Option<&[u8]>, words: usize) -> (Vec<Ulid>, bool) {
    // A word that few Facts have says more than one that many have.
    let weights: Vec<f64> = (0..words)
        .map(|word| {
            let having = sought.iter().filter(|one| one.has(word)).count();
            (1.0 + sought.len() as f64 / having.max(1) as f64).ln()
        })
        .collect();
    let all: f64 = weights.iter().sum();
    let mut near: Vec<Near> = sought
        .iter()
        .filter_map(|one| {
            let every_word = (0..words).all(|word| one.has(word));
            let has = weights
                .iter()
                .enumerate()
                .filter(|(word, _)| one.has(*word))
                .map(|(_, weight)| weight)
                .sum::<f64>();
            // Rounding must not take the last word away.
            let share = if every_word { 1.0 } else { has / all };
            let (likeness, near_enough) = match asked.zip(one.numbers.as_deref()) {
                Some((asked, numbers)) => {
                    let likeness = likeness(asked, numbers);
                    (likeness, likeness >= NEAR)
                }
                // Not read by the model yet, or there is none.
                None => (NEAR * share, share >= MOST_OF_THEM),
            };
            (near_enough || every_word).then_some(Near {
                id: one.id,
                likeness,
                with_words: likeness + WORDS * share,
                every_word,
            })
        })
        .collect();
    // One with every word goes before what is only near. Two as near as each
    // other always come in the same order.
    near.sort_by(|a, b| {
        b.every_word
            .cmp(&a.every_word)
            .then(b.with_words.total_cmp(&a.with_words))
            .then(a.id.cmp(&b.id))
    });
    // By meaning alone: a word that another has as well must not hide one.
    let nearest = near.iter().map(|one| one.likeness).fold(0.0, f64::max);
    let sure = nearest >= SURE || near.iter().any(|one| one.every_word);
    let best = near
        .iter()
        .filter(|one| one.every_word || one.likeness >= nearest - BEHIND)
        .take(MOST)
        .map(|one| one.id)
        .collect();
    (best, sure)
}

/// A Fact that the model has yet to read.
#[derive(db::FromRow)]
struct Waiting {
    id: Ulid,
    says: String,
    since: String,
}

/// Have the model read the Facts it has not, in every company: how many it
/// read. Nothing happens where there is no model.
///
/// # Errors
///
/// When the model or the database does not answer.
pub async fn read_waiting(meaning: &Meaning) -> laravel::Result<u64> {
    let Some(here) = meaning::of(meaning, &[], PATIENCE).await? else {
        return Ok(0);
    };
    let companies = db::query!("SELECT c AS id FROM companies_with_facts_to_read({here.model}) c")
        .select_as::<(Ulid,)>()
        .await?;
    let mut read = 0;
    for (company,) in companies {
        // Each is looked at once, however many there are. One that changed
        // while it was read waits for the next run.
        let mut after = String::new();
        loop {
            let waiting = waiting(company, &here.model, &after).await?;
            let Some(last) = waiting.last() else {
                break;
            };
            after = last.id.to_string();
            let says: Vec<String> = waiting.iter().map(|one| one.says.clone()).collect();
            let Some(means) = meaning::of(meaning, &says, LONG_PATIENCE).await? else {
                return Ok(read);
            };
            // Another took its place meanwhile: the next run begins anew.
            if means.model != here.model {
                return Ok(read);
            }
            keep(company, &means, &waiting).await?;
            read += u64::try_from(waiting.len())?;
        }
    }
    Ok(read)
}

/// The first of them after the one with the key `after`.
async fn waiting(company: Ulid, model: &str, after: &str) -> laravel::Result<Vec<Waiting>> {
    let most = i64::try_from(meaning::AT_ONCE)?;
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT m.fact_id AS id, m.since::text AS since,
                    fact_in_words(f, coalesce(k.name, o.name)) AS says
             FROM fact_meanings m
             JOIN facts f ON f.company_id = m.company_id AND f.id = m.fact_id
             LEFT JOIN contacts c ON c.company_id = f.company_id AND c.id = f.contact_id
             LEFT JOIN contacts k ON k.company_id = c.company_id AND k.id = coalesce(c.merged_into, c.id)
             LEFT JOIN projects p ON p.company_id = f.company_id AND p.id = f.project_id
             LEFT JOIN projects o ON o.company_id = p.company_id AND o.id = coalesce(p.merged_into, p.id)
             WHERE m.model IS DISTINCT FROM {model} AND m.fact_id > {after}
             ORDER BY m.fact_id
             LIMIT {most}"
        )
        .select_as::<Waiting>()
        .await
    })
    .await
}

/// Keep what `waiting` means, except of one that reads otherwise by now.
async fn keep(company: Ulid, means: &meaning::Read, waiting: &[Waiting]) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        for (one, numbers) in waiting.iter().zip(&means.numbers) {
            db::query!(
                tx,
                "UPDATE fact_meanings SET model = {means.model}, numbers = {numbers}
                 WHERE fact_id = {one.id} AND since = {one.since}::timestamptz"
            )
            .update()
            .await?;
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use laravel::str;

    use super::*;

    fn said(text: &str) -> Vec<String> {
        asked_for(text).into_iter().map(|term| term.text).collect()
    }

    #[test]
    fn a_question_is_looked_for_without_the_words_that_ask() {
        assert_eq!(
            said("How much is the rent of Santos Bakery?"),
            ["rent", "Santos", "Bakery?"]
        );
        assert_eq!(said("magkano po ang renta ng Santos"), ["renta", "Santos"]);
        // Between quotes every word counts, and nothing else is no question.
        assert_eq!(said("who is \"The Who\""), ["The Who"]);
        assert_eq!(said("kailan"), ["kailan"]);
        assert!(said("?!").is_empty());
        // What asks does not take the place of what is asked for.
        let long = format!(
            "what when who where why how does did can must will have has {}",
            "rent"
        );
        assert_eq!(said(&long), ["rent"]);
    }

    fn sought(mask: i32, numbers: Option<&[i8]>) -> Sought {
        Sought {
            id: str::ulid(),
            has: mask,
            numbers: numbers.map(|row| row.iter().map(|one| one.cast_unsigned()).collect()),
        }
    }

    fn places(sought: &[Sought], asked: Option<&[i8]>, words: usize) -> Vec<usize> {
        let asked: Option<Vec<u8>> =
            asked.map(|row| row.iter().map(|one| one.cast_unsigned()).collect());
        best(sought, asked.as_deref(), words)
            .0
            .into_iter()
            .map(|id| sought.iter().position(|one| one.id == id).expect("one"))
            .collect()
    }

    #[test]
    fn the_nearest_come_first_and_what_is_far_not_at_all() {
        let all = [
            sought(0, Some(&[80, 60])), // 0.80
            sought(0, Some(&[100, 0])), // 1.00
            sought(0, Some(&[94, 34])), // 0.94
            sought(0, Some(&[40, 92])), // 0.40
        ];
        // The first is near enough, and too far behind the best.
        assert_eq!(places(&all, Some(&[100, 0]), 1), [1, 2]);
        assert_eq!(places(&all[..1], Some(&[100, 0]), 1), [0]);
        assert!(places(&all[3..], Some(&[100, 0]), 1).is_empty());
        assert!(places(&[], Some(&[100, 0]), 1).is_empty());
    }

    #[test]
    fn words_decide_between_two_that_are_as_near() {
        let all = [sought(0b00, Some(&[94, 34])), sought(0b01, Some(&[94, 34]))];
        assert_eq!(places(&all, Some(&[100, 0]), 2), [1, 0]);
        // One that has every word is shown, however far it is.
        let far = [sought(0b11, Some(&[0, 100])), sought(0b01, Some(&[0, 100]))];
        assert_eq!(places(&far, Some(&[100, 0]), 2), [0]);
    }

    #[test]
    fn without_the_model_one_needs_most_of_the_words() {
        // Two words that one Fact in four has, and one that all have.
        let all = [
            sought(0b111, None),
            sought(0b100, None),
            sought(0b100, None),
            sought(0b100, None),
        ];
        assert_eq!(places(&all, None, 3), [0]);
        assert_eq!(places(&all[1..], None, 1), [0; 0]);
        // One not read yet stands before those that are only near.
        let new = [sought(0b1, None), sought(0b0, Some(&[60, 80]))];
        assert_eq!(places(&new, Some(&[100, 0]), 1), [0, 1]);
    }

    #[test]
    fn one_stands_above_the_documents_when_it_is_near_or_has_every_word() {
        let sure = |one: Sought, asked: Option<&[u8]>| best(&[one], asked, 2).1;
        let asked: Option<&[u8]> = Some(&[100, 0]);
        assert!(sure(sought(0, Some(&[60, 80])), asked));
        assert!(!sure(sought(0, Some(&[50, 87])), asked));
        assert!(sure(sought(0b11, Some(&[50, 87])), asked));
        assert!(sure(sought(0b11, None), None));
        assert!(!sure(sought(0b01, None), None));
    }

    #[test]
    fn a_word_that_another_has_hides_none_that_is_as_near() {
        // 0.94 with the word, and 0.86 without it.
        let all = [sought(0b1, Some(&[94, 34])), sought(0b0, Some(&[86, 51]))];
        assert_eq!(places(&all, Some(&[100, 0]), 1), [0, 1]);
    }

    #[test]
    fn no_more_than_five_are_shown() {
        let all: Vec<Sought> = (0..7).map(|_| sought(0b1, None)).collect();
        assert_eq!(places(&all, None, 1).len(), MOST);
    }
}

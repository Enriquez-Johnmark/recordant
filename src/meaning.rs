//! Asking a model on our own server what a text means (W14.18, D-246).
//!
//! It runs in a container of its own without network (`scripts/meaning.sh`)
//! and answers through a socket file, as the virus scanner does: what someone
//! asks and what a Fact says go nowhere. The answer is a row of numbers, and
//! two texts that mean the same have rows that point the same way, in English,
//! in Filipino or in both. Without it, Facts are found by their words alone
//! (`src/fact_search.rs`).

use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::config::Section;
use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

#[derive(Clone, Section)]
pub struct Meaning {
    /// The socket of the model, in a folder only the app's user can open.
    /// None: Facts are searched by words alone.
    #[env("MEANING_SOCKET")]
    pub socket: Option<PathBuf>,
}

/// The most texts it reads at once.
pub const AT_ONCE: usize = 32;
/// The longest answer: that many texts, with room to spare.
const LONGEST_ANSWER: u64 = 1_000_000;

/// What texts mean, one row of numbers for each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    /// Rows of another model cannot be compared with these.
    pub model: String,
    pub numbers: Vec<Vec<u8>>,
}

#[derive(Deserialize)]
struct Answer {
    model: String,
    numbers: Vec<String>,
}

/// What `texts` mean, at most [`AT_ONCE`] of them; none when there is no
/// model here. No texts asks only which model it is.
///
/// # Errors
///
/// When it does not answer within `patience`, or not with a row for each.
pub async fn of(
    meaning: &Meaning,
    texts: &[String],
    patience: Duration,
) -> laravel::Result<Option<Read>> {
    let Some(socket) = &meaning.socket else {
        return Ok(None);
    };
    let question = format!("{}\n", json!({ "texts": texts }));
    let asked = async {
        let mut model = UnixStream::connect(socket).await?;
        model.write_all(question.as_bytes()).await?;
        let mut answer = Vec::new();
        model.take(LONGEST_ANSWER).read_to_end(&mut answer).await?;
        Ok::<_, std::io::Error>(answer)
    };
    let answer = tokio::time::timeout(patience, asked)
        .await
        .map_err(|_| laravel::Error::msg("the model of meanings took too long"))??;
    // Its own words are left out: they could repeat what was asked (D-067).
    let wrong = || laravel::Error::msg("the model of meanings gave no whole answer");
    let answer: Answer = serde_json::from_slice(&answer).map_err(|_| wrong())?;
    let numbers = answer
        .numbers
        .iter()
        .map(|row| STANDARD.decode(row).ok().filter(|row| !row.is_empty()))
        .collect::<Option<Vec<_>>>()
        .filter(|rows| rows.len() == texts.len())
        .ok_or_else(wrong)?;
    Ok(Some(Read {
        model: answer.model,
        numbers,
    }))
}

/// How alike two rows of one model are: 1 when they mean the same, about 0
/// when they have nothing to do with each other. The numbers of a row go from
/// -127 to 127, a byte each.
#[must_use]
pub fn likeness(one: &[u8], other: &[u8]) -> f64 {
    let (mut both, mut first, mut second) = (0_i64, 0_i64, 0_i64);
    if one.len() != other.len() {
        return 0.0;
    }
    for (a, b) in one.iter().zip(other) {
        let (a, b) = (i64::from(a.cast_signed()), i64::from(b.cast_signed()));
        both += a * b;
        first += a * a;
        second += b * b;
    }
    if first == 0 || second == 0 {
        return 0.0;
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "4,096 numbers of at most 127 squared stay far below 2^52"
    )]
    let (both, first, second) = (both as f64, first as f64, second as f64);
    both / (first * second).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(numbers: &[i8]) -> Vec<u8> {
        numbers.iter().map(|one| one.cast_unsigned()).collect()
    }

    #[test]
    fn rows_that_point_the_same_way_are_alike() {
        let one = row(&[100, -50, 0]);
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} is not {b}");
        near(likeness(&one, &one), 1.0);
        // How long they are says nothing.
        near(likeness(&one, &row(&[50, -25, 0])), 1.0);
        near(likeness(&one, &row(&[-100, 50, 0])), -1.0);
        near(likeness(&one, &row(&[0, 0, 7])), 0.0);
        near(likeness(&row(&[3, 4]), &row(&[4, 3])), 0.96);
    }

    #[test]
    fn rows_that_cannot_be_compared_are_not_alike() {
        let near = |a: f64| assert!(a.abs() < 1e-9, "{a}");
        near(likeness(&row(&[1, 2]), &row(&[1, 2, 3])));
        near(likeness(&row(&[0, 0]), &row(&[1, 2])));
        near(likeness(&row(&[1, 2]), &row(&[0, 0])));
        near(likeness(&[], &[]));
    }
}

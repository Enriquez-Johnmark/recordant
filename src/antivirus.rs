//! Asking the virus scanner about a file (W3.4, D-047, D-110, D-190).
//!
//! ClamAV runs in a container of its own without network
//! (`scripts/clamav.sh`), and answers through a socket file. Only the word
//! "OK" is clean. Everything else, and no answer at all, is not: a file is
//! never let through because the scanner was not there (fail closed, D-047).

use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use laravel::config::Section;
use laravel::time::Timestamp;
use laravel::time::civil::DateTime;
use laravel::time::tz::TimeZone;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

#[derive(Clone, Section)]
pub struct Antivirus {
    /// The scanner's socket, in a folder only the worker's user can open.
    #[env(
        "ANTIVIRUS_SOCKET",
        default = "/tmp/recordant-clamav/socket/clamd.sock"
    )]
    pub socket: PathBuf,

    /// How long it may take over one file. Its own limit is 4 minutes.
    #[env("ANTIVIRUS_SECONDS", default = 300)]
    pub seconds: u64,
}

/// What the scanner says of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Clean,
    /// The virus, as ClamAV calls it.
    Infected(String),
    /// It could not look at all of it: too large, too deep or too slow. Not
    /// clean, and asking again gives the same answer.
    Unfinished,
}

/// How much of the file goes in one piece.
const PIECE: usize = 65_536;
/// The longest answer: a line with the virus's name.
const LONGEST_ANSWER: u64 = 4096;

/// What the scanner says of the file at `file`.
///
/// # Errors
///
/// When it does not answer, or answers anything but a verdict: the file must
/// wait, and the job try again.
pub async fn scan(antivirus: &Antivirus, file: &Path) -> laravel::Result<Verdict> {
    let mut file = File::open(file).await?;
    let answer = ask(antivirus, b"zINSTREAM\0", Some(&mut file)).await?;
    verdict(&answer).ok_or_else(|| {
        // Its own words, about the scan and never from the file.
        laravel::Error::msg(format!("the virus scanner gave no verdict: {answer}"))
    })
}

/// How old its signatures may be, in days (W3.3, D-193). With older ones it
/// would call new viruses clean, so then files wait.
const DAYS: i64 = 7;

/// Whether files can be checked now: the scanner answers, and its signatures
/// are not too old.
///
/// # Errors
///
/// When it is not so: the file must wait.
pub async fn ready(antivirus: &Antivirus) -> laravel::Result<()> {
    let made = signatures_made(antivirus).await?;
    if laravel::now().timestamp().as_second() - made.as_second() > DAYS * 24 * 60 * 60 {
        return Err(laravel::Error::msg(
            "the virus scanner's signatures are more than 7 days old",
        ));
    }
    Ok(())
}

/// When its newest signatures were made.
///
/// # Errors
///
/// When the scanner does not answer, or has no signatures.
pub async fn signatures_made(antivirus: &Antivirus) -> laravel::Result<Timestamp> {
    let answer = ask(antivirus, b"zVERSION\0", None).await?;
    // ClamAV 1.5.5/28210/Sun Dec 13 06:26:32 2026
    answer
        .splitn(3, '/')
        .nth(2)
        .and_then(|made| DateTime::strptime("%a %b %d %H:%M:%S %Y", made).ok())
        .and_then(|made| TimeZone::UTC.to_timestamp(made).ok())
        .ok_or_else(|| laravel::Error::msg("the virus scanner has no signatures"))
}

fn verdict(answer: &str) -> Option<Verdict> {
    let said = answer.strip_prefix("stream: ")?;
    if said == "OK" {
        return Some(Verdict::Clean);
    }
    let found = said.strip_suffix(" FOUND")?;
    Some(if found.starts_with("Heuristics.Limits.Exceeded") {
        Verdict::Unfinished
    } else {
        Verdict::Infected(found.to_owned())
    })
}

async fn ask(
    antivirus: &Antivirus,
    question: &[u8],
    file: Option<&mut File>,
) -> laravel::Result<String> {
    let asked = async {
        let mut scanner = UnixStream::connect(&antivirus.socket).await?;
        scanner.write_all(question).await?;
        if let Some(file) = file {
            // It stops reading a file over its limit, and says so.
            if let Err(error) = send(&mut scanner, file).await? {
                tracing::warn!(%error, "the virus scanner stopped reading a file");
            }
        }
        let mut answer = Vec::new();
        scanner
            .take(LONGEST_ANSWER)
            .read_to_end(&mut answer)
            .await?;
        Ok::<_, std::io::Error>(answer)
    };
    let answer = tokio::time::timeout(Duration::from_secs(antivirus.seconds), asked)
        .await
        .map_err(|_| laravel::Error::msg("the virus scanner took too long"))??;
    // The zero ends an answer: without it only part of one came, and with
    // another inside it is not one answer.
    let answer = answer
        .strip_suffix(b"\0")
        .filter(|answer| !answer.contains(&0))
        .ok_or_else(|| laravel::Error::msg("the virus scanner gave no whole answer"))?;
    Ok(String::from_utf8_lossy(answer).into_owned())
}

/// Send the file in pieces, each after its length. The outer error is our
/// own reading; the inner one the scanner's end.
async fn send(scanner: &mut UnixStream, file: &mut File) -> std::io::Result<std::io::Result<()>> {
    let mut piece = vec![0; PIECE];
    loop {
        let read = file.read(&mut piece).await?;
        let length = u32::try_from(read).expect("a piece is small").to_be_bytes();
        // A piece of no length is the end.
        let sent = async {
            scanner.write_all(&length).await?;
            scanner.write_all(&piece[..read]).await
        };
        if let Err(error) = sent.await {
            return Ok(Err(error));
        }
        if read == 0 {
            return Ok(Ok(()));
        }
    }
}

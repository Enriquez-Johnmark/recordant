//! Asking the virus scanner about a file (W3.4, D-047, D-190): what the real
//! one says, and that nothing but its "OK" is clean. The first needs it
//! running: `scripts/clamav.sh start`.

mod support;

use std::path::Path;
use std::time::{Duration, Instant};

use app::antivirus::{self, Antivirus, Verdict};
use laravel::testing::prelude::*;
use support::antivirus::scanner_ready;
use support::zips::zip;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixListener;

fn settings() -> Antivirus {
    let mut scanner = Antivirus::clone(laravel::config().section::<Antivirus>());
    scanner.seconds = 20;
    scanner
}

/// What `antivirus` says of a file with this content.
async fn asked(antivirus: &Antivirus, content: &[u8]) -> laravel::Result<Verdict> {
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), content)?;
    antivirus::scan(antivirus, file.path()).await
}

/// The file every scanner calls a virus and that does nothing (EICAR). In
/// pieces, or this source file would be one.
fn test_virus() -> String {
    [
        r"X5O!P%@AP[4\PZX54(P^)7CC)7}$",
        "EICAR-STANDARD-",
        "ANTIVIRUS-TEST-FILE!$H+H*",
    ]
    .concat()
}

#[laravel::test]
async fn the_scanner_tells_a_virus_from_a_clean_file(_app: Application) -> laravel::Result<()> {
    if !scanner_ready() {
        return Ok(());
    }
    let scanner = settings();
    let virus = test_virus();
    let found = Verdict::Infected("Eicar-Test-Signature".to_owned());
    assert_eq!(asked(&scanner, virus.as_bytes()).await?, found);
    assert_eq!(asked(&scanner, b"Plain notes").await?, Verdict::Clean);
    assert_eq!(asked(&scanner, b"").await?, Verdict::Clean);
    // More than one piece, and one that ends on the edge of a piece.
    let large = vec![b'x'; 3 * 64 * 1024];
    assert_eq!(asked(&scanner, &large).await?, Verdict::Clean);

    // Inside a zip inside a zip, as someone would hide one.
    let folder = tempfile::tempdir()?;
    let zipped = folder.path().join("outer.zip");
    std::fs::write(
        &zipped,
        zip(&[("inner.zip", &zip(&[("a.txt", virus.as_bytes())]))]),
    )?;
    assert_eq!(antivirus::scan(&scanner, &zipped).await?, found);

    let made = antivirus::signatures_made(&scanner).await?;
    assert_eq!(
        made.split_whitespace().count(),
        5,
        "a day and a time: {made}"
    );
    Ok(())
}

#[laravel::test]
async fn a_file_too_deep_to_look_into_is_not_clean(_app: Application) -> laravel::Result<()> {
    if !scanner_ready() {
        return Ok(());
    }
    let mut nested = b"Plain notes".to_vec();
    for _ in 0..30 {
        nested = zip(&[("a.zip", &nested)]);
    }
    assert_eq!(asked(&settings(), &nested).await?, Verdict::Unfinished);
    Ok(())
}

/// A scanner that reads a whole file and says `answer`, for once.
async fn says(answer: &'static [u8], folder: &Path) -> laravel::Result<Antivirus> {
    let mut scanner = settings();
    scanner.seconds = 3;
    scanner.socket = folder.join("clamd.sock");
    let listener = UnixListener::bind(&scanner.socket)?;
    tokio::spawn(async move {
        let (mut asker, _) = listener.accept().await.expect("a question");
        let mut question = Vec::new();
        while question.last() != Some(&0) {
            question.push(asker.read_u8().await.expect("the question"));
        }
        if question == b"zINSTREAM\0" {
            loop {
                let length = asker.read_u32().await.expect("a length");
                if length == 0 {
                    break;
                }
                let mut piece = vec![0; length as usize];
                asker.read_exact(&mut piece).await.expect("a piece");
            }
        }
        asker.write_all(answer).await.expect("the answer");
    });
    Ok(scanner)
}

#[laravel::test]
async fn only_ok_is_clean(_app: Application) -> laravel::Result<()> {
    for answer in [
        &b""[..],
        b"stream: OK",
        b"OK\0",
        b"stream: ok\0",
        b"stream: NOT OK\0",
        b"stream: Can't allocate memory ERROR\0",
        b"INSTREAM size limit exceeded. ERROR\0",
        b"stream: OK\0stream: Eicar FOUND\0",
    ] {
        let folder = tempfile::tempdir()?;
        let scanner = says(answer, folder.path()).await?;
        let error = asked(&scanner, b"Plain notes").await;
        let error = error
            .expect_err(&String::from_utf8_lossy(answer))
            .to_string();
        assert!(error.contains("the virus scanner gave no"), "{error}");
    }
    let folder = tempfile::tempdir()?;
    let limit = b"stream: Heuristics.Limits.Exceeded.MaxFileSize FOUND\0";
    let scanner = says(limit, folder.path()).await?;
    assert_eq!(asked(&scanner, b"Plain notes").await?, Verdict::Unfinished);
    // A scanner without signatures, as it says it itself or by half.
    for answer in [&b"ClamAV 1.5.5\0"[..], b"ClamAV 1.5.5//\0"] {
        let folder = tempfile::tempdir()?;
        let scanner = says(answer, folder.path()).await?;
        assert!(antivirus::signatures_made(&scanner).await.is_err());
    }
    Ok(())
}

#[laravel::test]
async fn a_scanner_that_is_not_there_or_never_answers_gives_no_verdict(
    _app: Application,
) -> laravel::Result<()> {
    let folder = tempfile::tempdir()?;
    let mut scanner = settings();
    scanner.seconds = 1;
    scanner.socket = folder.path().join("clamd.sock");
    assert!(asked(&scanner, b"Plain notes").await.is_err(), "not there");

    // It takes the call and says nothing.
    let _listener = UnixListener::bind(&scanner.socket)?;
    let started = Instant::now();
    assert!(asked(&scanner, b"Plain notes").await.is_err(), "silent");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "given up in time"
    );
    Ok(())
}

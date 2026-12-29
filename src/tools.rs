//! The programs that open people's files, each run in a container that can
//! reach nothing (W3.4, D-051, D-190). A file made to attack its reader finds
//! itself alone there: no network, no rights, nothing to write but a
//! temporary folder in memory, nothing of any other file, and limits on time,
//! memory and what it may hand back. The container is gone when it ends.
//!
//! This is the only place that starts one. Only the scan worker does, and
//! what comes back is still what an untrusted program said: a picture or a
//! PDF to keep as a Derived file, never something to run or to trust.

use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use laravel::config::Section;
use laravel::str;
use tokio::fs::File;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};

use crate::splitting::Pages;

#[derive(Clone, Section)]
pub struct Tools {
    /// What starts the containers: `docker`, or `podman` in production, where
    /// it runs as the worker's own user. Whoever may talk to Docker is the
    /// administrator of its machine (D-190).
    #[env("TOOLS_ENGINE", default = "docker")]
    pub engine: String,

    /// The image of `containers/tools/`, made by `scripts/tools-image.sh`.
    #[env("TOOLS_IMAGE", default = "recordant-tools")]
    pub image: String,

    /// The image of `containers/reader/`, which reads text (W4.1, D-201),
    /// made by the same script.
    #[env("READER_IMAGE", default = "recordant-reader")]
    pub reader_image: String,

    /// How long one file may take.
    #[env("TOOLS_SECONDS", default = 120)]
    pub seconds: u64,

    /// How long the text of one file is read before the others have a turn
    /// (W4.1).
    #[env("READING_SECONDS", default = 120)]
    pub reading_seconds: u64,

    /// How many pages of one file are read at most (W4.3, D-203).
    #[env("READING_PAGES", default = 2000)]
    pub reading_pages: u32,

    /// How much memory it may use, its temporary folder included.
    #[env("TOOLS_MEMORY_MIB", default = 2048)]
    pub memory_mib: u64,
}

/// The most one run may hand back.
const MOST_OUTPUT: u64 = 1024 * 1024 * 1024;
/// And in how many parts.
const MOST_PARTS: usize = 1000;
/// How long the container may take to start and to go, besides its own time.
const AROUND: Duration = Duration::from_secs(30);

/// What to do with the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    /// How many pages a PDF has: one part, a number.
    CountPages,
    /// Pages of a PDF as JPEG pictures so many dots wide, each a part.
    PdfPages { first: u32, last: u32, width: u32 },
    /// A Word, Excel or PowerPoint file as a PDF. The ending is the kind's
    /// own, never the one the file came with.
    OfficeToPdf { ending: &'static str },
    /// A photo, or one page of a TIFF, as a JPEG at most this wide and high,
    /// turned upright and without anything else it says, such as the place.
    Photo { page: u32, size: u32 },
    /// An SVG as a PNG: a picture of it, with nothing of its code.
    Drawing { width: u32 },
    /// How many pages a photo's file has: one part, a number. Only a TIFF
    /// has more than one.
    CountPhotos,
    /// The words that pages of a PDF have of their own, each page a part.
    PdfText { first: u32, last: u32 },
    /// The words on pages of a PDF read from pictures of them (W4.1), each
    /// page a part: what the reader says of it, as JSON.
    ReadPdf { first: u32, last: u32 },
    /// Pages of a PDF as they look, two parts each: a JPEG picture, and the
    /// words the page has of its own with their places, as JSON (W9.5).
    Sheets { first: u32, last: u32 },
    /// The words on a photo, a JPEG, as one such part.
    ReadPhoto,
    /// The QR codes and barcodes on pages of a PDF, and the words each page
    /// has of its own with their places: each page a part, as JSON (W14.5).
    PdfCodes { first: u32, last: u32 },
    /// What each page of a PDF says of where a new paper begins (W14.4), each
    /// a part: `sheet`, `blank` or `page`.
    Papers { first: u32, last: u32 },
    /// The QR codes and barcodes on a photo, a JPEG, as one such part.
    PhotoCodes,
    /// A PDF that opens with a password, as one without it (W14.7). Give the
    /// password with [`unlock`].
    UnlockPdf,
    /// The same of a Word, Excel or PowerPoint file.
    UnlockOffice,
    /// What each signature in a PDF covers, and whether that is as it was
    /// (W14.9): one part, as the tool says it.
    Signatures,
    /// The words of an email, as one such part.
    ReadEmail,
    /// The words of a Visio or draw.io file, each page one such part.
    ReadDiagram,
}

impl Task {
    /// The image of the program that does it.
    fn image(self, tools: &Tools) -> &str {
        match self {
            Self::ReadPdf { .. }
            | Self::Sheets { .. }
            | Self::ReadPhoto
            | Self::PdfCodes { .. }
            | Self::PhotoCodes
            | Self::Papers { .. }
            | Self::UnlockOffice
            | Self::ReadEmail
            | Self::ReadDiagram => &tools.reader_image,
            _ => &tools.image,
        }
    }

    /// The script run in the container. The file is `/in/file`; what is left
    /// in `/tmp/out` is handed back, in the order of its names.
    fn script(self) -> String {
        match self {
            Self::CountPages => {
                "pdfinfo /in/file > /tmp/info; code=$?
                 sed -n 's/^Pages: *//p' /tmp/info > /tmp/out/1
                 [ \"$code\" = 0 ]"
                    .to_owned()
            }
            Self::PdfPages { first, last, width } => format!(
                "pdftoppm -jpeg -jpegopt quality=80 -scale-to-x {width} -scale-to-y -1 -f {first} -l {last} /in/file /tmp/out/page"
            ),
            // Its own copy of the settings, in the temporary folder; macros
            // never run without a person to allow them.
            Self::OfficeToPdf { ending } => format!(
                "ln -s /in/file /tmp/file.{ending}
                 soffice --headless --norestore --nolockcheck --convert-to pdf --outdir /tmp/out /tmp/file.{ending} >&2"
            ),
            Self::Photo { page, size } => format!(
                "case $(vipsheader -f vips-loader /in/file) in tiff*) at='[page={page}]';; *) at='';; esac
                 vipsthumbnail \"/in/file$at\" --size '{size}x{size}>' --output '/tmp/out/1.jpg[Q=80,strip]'"
            ),
            Self::Drawing { width } => format!(
                "rsvg-convert --format png --width {width} --height {width} --keep-aspect-ratio --background-color white --output /tmp/out/1.png < /in/file"
            ),
            Self::CountPhotos => {
                "vipsheader -a /in/file > /tmp/info; code=$?
                 sed -n 's/^n-pages: *//p' /tmp/info > /tmp/out/1
                 [ -s /tmp/out/1 ] || echo 1 > /tmp/out/1
                 [ \"$code\" = 0 ]"
                    .to_owned()
            }
            Self::PdfText { first, last } => format!(
                "page={first}
                 while [ \"$page\" -le {last} ]; do
                     pdftotext -enc UTF-8 -nopgbrk -f \"$page\" -l \"$page\" /in/file \"/tmp/out/$(printf %06d \"$page\")\" || exit 1
                     page=$((page + 1))
                 done"
            ),
            Self::ReadPdf { first, last } => read(&format!("pdf {first} {last}")),
            Self::Sheets { first, last } => read(&format!("sheets {first} {last}")),
            Self::ReadPhoto => read("picture"),
            Self::PdfCodes { first, last } => read(&format!("codes {first} {last}")),
            Self::Papers { first, last } => read(&format!("papers {first} {last}")),
            Self::PhotoCodes => read("codes"),
            // It ends with 3 when it made the file and has something to say
            // of the one it was given.
            Self::UnlockPdf => {
                "qpdf --decrypt --password-file=- /in/file /tmp/out/1 2> /tmp/said; code=$?
                 grep -q 'invalid password' /tmp/said && echo 'Incorrect password' >&2
                 [ $code = 0 ] || [ $code = 3 ]"
                    .to_owned()
            }
            Self::UnlockOffice => read("unlock"),
            // Without looking at who signed: that would ask the network.
            Self::Signatures => "pdfsig -nocert /in/file > /tmp/out/1".to_owned(),
            Self::ReadEmail => read("email"),
            Self::ReadDiagram => read("diagram"),
        }
    }
}

fn read(what: &str) -> String {
    format!("/reader/python/bin/python /reader/read.py {what}")
}

/// How it went. Only a machine that cannot run containers is an error: then
/// the job tries again, and the file waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// So many parts were written, `1`, `2` and so on.
    Made(usize),
    /// The PDF opens only with a password.
    NeedsPassword,
    /// The program could not open the file.
    Unreadable,
    /// It was stopped at the time limit.
    TookTooLong,
    /// It was stopped at the memory limit, or handed back too much.
    TooLarge,
}

/// Do `task` with the file at `file`, and write what comes of it in the
/// folder `into`, one file for each part: `1`, `2` and so on.
///
/// The container reads the file itself as nobody, so everyone on this machine
/// may read it from now on: keep it in a folder only the worker can open.
///
/// # Errors
///
/// When the container could not be started, or `into` not written.
pub async fn run(tools: &Tools, task: Task, file: &Path, into: &Path) -> laravel::Result<Ending> {
    run_in((task.image(tools), &task.script()), tools, None, file, into).await
}

/// [`run`] for a file that opens with `password`. It goes to the program
/// through a pipe, so it is in no list of what runs and in no file. A wrong
/// one ends with [`Ending::NeedsPassword`].
///
/// # Errors
///
/// As [`run`].
pub async fn unlock(
    tools: &Tools,
    task: Task,
    password: &str,
    file: &Path,
    into: &Path,
) -> laravel::Result<Ending> {
    let what = (task.image(tools), task.script());
    run_in((what.0, &what.1), tools, Some(password), file, into).await
}

/// A PDF of `pages` of the one at `file`, as one part (W14.4). They are copied
/// as they are, and nothing else of the file comes along. Made again, it is
/// the same to the last byte.
///
/// # Errors
///
/// As [`run`].
pub async fn cut(
    tools: &Tools,
    pages: &Pages,
    file: &Path,
    into: &Path,
) -> laravel::Result<Ending> {
    let script = format!(
        "qpdf --empty --deterministic-id --pages /in/file {} -- /tmp/out/1; code=$?
         [ $code = 0 ] || [ $code = 3 ]",
        pages.written()
    );
    run_in((&tools.image, &script), tools, None, file, into).await
}

/// [`run`] with any script, for the tests of the container itself.
///
/// # Errors
///
/// As [`run`].
#[doc(hidden)]
pub async fn run_script(
    tools: &Tools,
    script: &str,
    file: &Path,
    into: &Path,
) -> laravel::Result<Ending> {
    run_in((&tools.image, script), tools, None, file, into).await
}

async fn run_in(
    what: (&str, &str),
    tools: &Tools,
    secret: Option<&str>,
    file: &Path,
    into: &Path,
) -> laravel::Result<Ending> {
    tokio::fs::set_permissions(file, Permissions::from_mode(0o444)).await?;
    let name = format!("recordant-{}", str::ulid());
    let started = Instant::now();
    let mut container = start(what, tools, &name, secret.is_some(), file)?;
    if let (Some(secret), Some(mut to)) = (secret, container.stdin.take()) {
        // A container that did not start does not read it: that is seen below.
        let _ = to.write_all(secret.as_bytes()).await;
    }

    let mut errors = container.stderr.take().expect("a pipe");
    // All of it is read, or the program would wait for us; the start is kept.
    let said = tokio::spawn(async move {
        let mut start = Vec::new();
        let _ = (&mut errors).take(8192).read_to_end(&mut start).await;
        let _ = tokio::io::copy(&mut errors, &mut tokio::io::sink()).await;
        String::from_utf8_lossy(&start).into_owned()
    });

    let limit = Duration::from_secs(tools.seconds);
    let output = container.stdout.take().expect("a pipe");
    let ended = tokio::time::timeout(limit + AROUND, async {
        let parts = parts(output, into).await?;
        // One that hands back too much would go on: it is not waited for.
        let status = match parts {
            Ok(_) => Some(container.wait().await?),
            Err(_) => None,
        };
        Ok::<_, std::io::Error>((parts, status))
    })
    .await;
    let (parts, status) = match ended {
        Ok(Ok((Ok(parts), Some(status)))) => (parts, status),
        other => {
            remove(tools, &name).await;
            return match other {
                Ok(Ok((parts, _))) => Ok(parts.err().unwrap_or(Ending::Unreadable)),
                Ok(Err(error)) => Err(error.into()),
                // Its own clock should have ended it.
                Err(_) => Ok(Ending::TookTooLong),
            };
        }
    };

    let said = said.await.unwrap_or_default();
    let ending = match status.code() {
        Some(0) if parts > 0 => Ending::Made(parts),
        // Only the engine ends like this: see the script's last line.
        Some(125..=127) | None => {
            let said: String = said.chars().take(300).collect();
            return Err(laravel::Error::msg(format!(
                "the file tools could not be started: {said}"
            )));
        }
        _ if started.elapsed() >= limit => Ending::TookTooLong,
        Some(137) => Ending::TooLarge,
        _ if said.contains("Incorrect password") => Ending::NeedsPassword,
        _ => Ending::Unreadable,
    };
    // Never what the program said: it may quote the file.
    tracing::info!(?ending, "a file tool ended");
    Ok(ending)
}

fn start(
    (image, script): (&str, &str),
    tools: &Tools,
    name: &str,
    listens: bool,
    file: &Path,
) -> std::io::Result<Child> {
    let memory = format!("{}m", tools.memory_mib);
    let mount = format!(
        "type=bind,source={},destination=/in/file,readonly",
        file.display()
    );
    // Every limit is on the container itself, so none depends on what runs in
    // it but the clock, and that one is kept outside too.
    let around = format!(
        "mkdir /tmp/out
         timeout --signal KILL {} sh -c \"$SCRIPT\" >&2; code=$?
         [ $code = 0 ] || exit $(( code == 137 ? 137 : 1 ))
         cd /tmp/out && for part in *; do stat -c %s \"$part\" && cat \"$part\" || exit 1; done",
        tools.seconds
    );
    Command::new(&tools.engine)
        .args(["run", "--rm", "--name", name, "--pull", "never"])
        .args(listens.then_some("--interactive"))
        .args(["--network", "none", "--read-only", "--cap-drop", "ALL"])
        .args(["--security-opt", "no-new-privileges"])
        .args(["--user", "65534:65534", "--env", "HOME=/tmp"])
        .args(["--memory", &memory, "--memory-swap", &memory])
        .args(["--cpus", "1", "--pids-limit", "256"])
        .args(["--ulimit", "core=0"])
        .args(["--tmpfs", "/tmp:rw,noexec,nosuid,nodev,mode=1777"])
        // What it hands back is a person's file: the engine keeps none of it.
        .args(["--log-driver", "none"])
        .args(["--mount", &mount])
        .args(["--env", &format!("SCRIPT={script}")])
        .arg(image)
        .args(["sh", "-c", &around])
        .stdin(if listens {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
}

/// End the container at once. Where that fails, its own clock ends it.
async fn remove(tools: &Tools, name: &str) {
    let ended = Command::new(&tools.engine)
        .args(["rm", "--force", name])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
    if !ended.is_ok_and(|status| status.success()) {
        tracing::error!(name, "a container of the file tools could not be removed");
    }
}

/// Write the parts the container hands back: for each its size on a line, then
/// its content. A program that was taken over writes what it likes here, so
/// all of it is counted and nothing it says becomes a name.
async fn parts(
    output: impl AsyncRead + Unpin,
    into: &Path,
) -> std::io::Result<Result<usize, Ending>> {
    let mut output = BufReader::new(output);
    let (mut count, mut left) = (0, MOST_OUTPUT);
    loop {
        let mut line = Vec::new();
        (&mut output).take(20).read_until(b'\n', &mut line).await?;
        if line.is_empty() {
            return Ok(Ok(count));
        }
        let size = std::str::from_utf8(&line)
            .ok()
            .and_then(|line| line.strip_suffix('\n')?.parse::<u64>().ok());
        let Some(size) = size else {
            return Ok(Err(Ending::Unreadable));
        };
        if size > left || count == MOST_PARTS {
            return Ok(Err(Ending::TooLarge));
        }
        left -= size;
        count += 1;
        let mut part = File::create(into.join(count.to_string())).await?;
        let copied = tokio::io::copy(&mut (&mut output).take(size), &mut part).await?;
        part.flush().await?;
        if copied < size {
            return Ok(Err(Ending::Unreadable));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a container writes that no longer runs our script.
    #[laravel::test]
    async fn parts_that_are_none_are_refused() -> laravel::Result<()> {
        let folder = tempfile::tempdir()?;
        for (said, expected) in [
            (&b""[..], Ok(0)),
            (b"2\nab0\n1\nc", Ok(3)),
            (b"../../a\n", Err(Ending::Unreadable)),
            (b"-1\n", Err(Ending::Unreadable)),
            (b"5", Err(Ending::Unreadable)),
            (b"5\nabc", Err(Ending::Unreadable)),
            (b"99999999999999999999999\n", Err(Ending::Unreadable)),
            (b"1073741825\n", Err(Ending::TooLarge)),
        ] {
            let found = parts(said, folder.path()).await?;
            assert_eq!(found, expected, "{:?}", String::from_utf8_lossy(said));
        }
        assert_eq!(std::fs::read(folder.path().join("1"))?, b"abc");
        assert_eq!(std::fs::read(folder.path().join("3"))?, b"c");
        Ok(())
    }
}

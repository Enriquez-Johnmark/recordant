//! Runs on the worker, after a file was accepted and apart from its check, so
//! that a failure here never holds up the file (W3.6, D-192).
//!
//! Makes what is shown of a Version: a picture of each page, up to
//! [`MOST_PAGES`], or its text. The programs that read the file run in
//! containers that can reach nothing (`src/tools.rs`). Pages are stored a few
//! at a time, so the first ones are there soon and another attempt goes on
//! where the last one stopped.

use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use laravel::config::Section;
use laravel::db::{self, Transaction};
use laravel::queue::{Queueable, job};
use laravel::str::{self, Ulid};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

use crate::previews::{self, MOST_OF_A_PAGE, MOST_PAGES, MOST_TEXT, Problem, Shown};
use crate::storage::{Folder, Storage};
use crate::tools::{self, Ending, Task, Tools};
use crate::{formats, reading, tenancy};

/// How many pages of a PDF one container makes.
const AT_ONCE: u32 = 20;
/// How wide a picture is, in dots: sharp on a screen, small enough for a
/// phone.
const WIDTH: u32 = 1600;
/// How long one attempt goes on: one large file must not keep the others
/// waiting for the whole night. Less than the job's own limit, with room for
/// the pages it is at.
const LONGEST: Duration = Duration::from_secs(20 * 60);

const JPEG: &str = "image/jpeg";
const PNG: &str = "image/png";
const TEXT: &str = "text/plain; charset=utf-8";

#[derive(Queueable)]
pub struct MakePictures {
    pub company_id: Ulid,
    pub version_id: Ulid,
    /// Try again what could not be shown before.
    pub again: bool,
    /// Behind the files that people send now: what the night finds, and what
    /// an import brings (W15.4).
    pub later: bool,
}

/// The queue of those that can wait. The worker empties `pictures` first.
pub const LATER: &str = "pictures-later";

impl MakePictures {
    /// Send it to the queue it belongs in.
    ///
    /// # Errors
    ///
    /// Returns the queue's error.
    pub async fn send(self) -> laravel::Result<()> {
        if self.later {
            self.dispatch().on_queue(LATER).await?;
        } else {
            self.dispatch().await?;
        }
        Ok(())
    }
}

/// The Version, and how far its pages are.
#[derive(db::FromRow)]
struct Asked {
    document_id: Ulid,
    storage_key: String,
    sha256: String,
    unlocked: bool,
    filename: String,
    pages: Option<i32>,
    ready: Option<i32>,
    problem: Option<String>,
}

/// What is to be made of a file.
struct Plan {
    /// What the pages are made from: the file, or the PDF made of it.
    from: PathBuf,
    kind: Kind,
    pages: u32,
    cut: bool,
}

enum Kind {
    Pdf,
    Photos,
    Drawing,
    Text(String),
}

impl Plan {
    /// How many pages one container makes: of photos it takes one.
    const fn at_once(&self) -> u32 {
        match self.kind {
            Kind::Pdf => AT_ONCE,
            Kind::Photos | Kind::Drawing | Kind::Text(_) => 1,
        }
    }
}

#[job(
    name = "pictures.make",
    queue = "pictures",
    tries = 3,
    backoff = [1.minutes(), 10.minutes()],
    timeout = 30.minutes(),
)]
impl MakePictures {
    async fn handle(self, storage: Section<Storage>, tools: Section<Tools>) -> laravel::Result<()> {
        let started = Instant::now();
        let Some(asked) = self.asked().await? else {
            return Ok(()); // Deleted meanwhile, or nothing may be made of it.
        };
        let has = (asked.pages, asked.ready.unwrap_or(0));
        if let (Some(pages), ready) = has {
            let done = ready >= pages.min(MOST_PAGES.cast_signed());
            if (asked.problem.is_some() && !self.again) || (asked.problem.is_none() && done) {
                return Ok(());
            }
        }

        // Only the worker can open this folder.
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("file");
        let stored = (&*asked.storage_key, &*asked.sha256, asked.unlocked);
        if !reading::fetch_readable(&storage, stored, &file).await? {
            // The regular checks tell whoever must know (W5.3).
            tracing::warn!(version = %self.version_id, "A file is not shown: it is not the one that was stored");
            return Ok(());
        }
        let plan = match plan(&tools, &asked, &file, folder.path()).await? {
            Ok(plan) => plan,
            Err(problem) => return self.stop(problem).await,
        };

        let last = plan.pages.min(MOST_PAGES);
        let mut next = u32::try_from(has.1)? + 1;
        let mut at_once = plan.at_once();
        self.begin(&plan).await?;
        while next <= last {
            if started.elapsed() > LONGEST {
                return self.stop(Problem::TookTooLong).await;
            }
            let to = last.min(next + at_once - 1);
            match pages(&tools, &plan, (next, to), folder.path()).await? {
                Ok(made) => {
                    if !self.keep(&storage, asked.document_id, next, made).await? {
                        return Ok(());
                    }
                    next = to + 1;
                }
                // One page may be all that is heavy: fewer at a time.
                Err(Problem::TookTooLong | Problem::TooLarge) if at_once > 1 => at_once = 1,
                Err(problem) => return self.stop(problem).await,
            }
        }
        Ok(())
    }
}

impl MakePictures {
    /// None when nobody could look into the file (D-193) and it was not
    /// unlocked since (D-219), or when it is damaged (D-196).
    async fn asked(&self) -> laravel::Result<Option<Asked>> {
        let (company, version) = (self.company_id, self.version_id);
        tenancy::within_for_worker(company, async |tx| {
            db::query!(
                tx,
                "SELECT v.document_id, f.storage_key, f.sha256, f.unlocked, o.filename, p.pages, p.ready, p.problem
                 FROM versions v
                 JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
                 JOIN readable_files f ON f.company_id = v.company_id AND f.version_id = v.id
                 LEFT JOIN previews p ON p.company_id = v.company_id AND p.version_id = v.id
                 WHERE v.id = {version} AND file_is_sound({company}, {version})"
            )
            .select_one_as::<Asked>()
            .await
        })
        .await
    }

    /// Say how many pages there are to come, unless an attempt before did.
    async fn begin(&self, plan: &Plan) -> laravel::Result<()> {
        let pages = i32::try_from(plan.pages).unwrap_or(i32::MAX);
        self.write(pages, plan.cut, None).await
    }

    /// Say why there is no more to see.
    async fn stop(&self, problem: Problem) -> laravel::Result<()> {
        tracing::info!(version = %self.version_id, problem = problem.name(), "A file is not shown, or not all of it");
        self.write(0, false, Some(problem.name())).await
    }

    async fn write(&self, pages: i32, cut: bool, problem: Option<&str>) -> laravel::Result<()> {
        let (company, version) = (self.company_id, self.version_id);
        tenancy::within_for_worker(company, async |tx| {
            if !hold(tx, version).await? {
                return Ok(());
            }
            db::query!(
                tx,
                "INSERT INTO previews (company_id, version_id, pages, cut, problem)
                 VALUES ({company}, {version}, {pages}, {cut}, {problem})
                 ON CONFLICT (company_id, version_id)
                 DO UPDATE SET problem = excluded.problem, updated_at = now(),
                     pages = greatest(previews.pages, excluded.pages), cut = previews.cut OR excluded.cut"
            )
            .insert()
            .await?;
            Ok(())
        })
        .await
    }

    /// Store pages from number `first` on, and say they are there. False when
    /// the Version is gone, or someone else made them: then nothing of these
    /// stays.
    async fn keep(
        &self,
        storage: &Storage,
        document: Ulid,
        first: u32,
        made: Vec<Made>,
    ) -> laravel::Result<bool> {
        let (company, version) = (self.company_id, self.version_id);
        let folder =
            tenancy::within_for_worker(company, async |tx| Folder::of(tx, company).await).await?;
        // Object before row (D-075), as for the file itself.
        let mut stored = Vec::new();
        for (page, Made { file, kind }) in (first.cast_signed()..).zip(made) {
            let content = tokio::fs::read(&file).await?;
            let sha256 = hex::encode(Sha256::digest(&content));
            let size = i64::try_from(content.len())?;
            let key = storage
                .put_derived((&folder, document), &file, kind)
                .await?;
            stored.push((page, key, sha256, size, kind));
        }
        let before = first.cast_signed() - 1;
        let ready = before + i32::try_from(stored.len())?;
        let kept = tenancy::within_for_worker(company, async |tx| {
            if !hold(tx, version).await? {
                return Ok(false);
            }
            let ours = db::query!(
                tx,
                "UPDATE previews SET ready = {ready}, updated_at = now()
                 WHERE version_id = {version} AND ready = {before}"
            )
            .update()
            .await?;
            if ours == 0 {
                return Ok(false);
            }
            for &(page, ref key, ref sha256, size, kind) in &stored {
                let id = str::ulid();
                db::query!(
                    tx,
                    "INSERT INTO derived_files
                        (company_id, id, version_id, kind, page, storage_key, sha256, size_bytes, media_type)
                     VALUES ({company}, {id}, {version}, 'preview', {page}, {key}, {sha256}, {size}, {kind})"
                )
                .insert()
                .await?;
            }
            Ok(true)
        })
        .await?;
        if !kept {
            for (_, key, ..) in &stored {
                storage.drop_derived(key).await?;
            }
        }
        Ok(kept)
    }
}

/// Whether `version` is still there. Its Document is held until the
/// transaction ends, as everything that changes one holds it, so a permanent
/// delete comes before or after and never between.
async fn hold(tx: &mut Transaction<'_>, version: Ulid) -> laravel::Result<bool> {
    let held: Option<Ulid> = db::query!(
        tx,
        "SELECT d.id FROM documents d
         WHERE d.id = (SELECT v.document_id FROM versions v WHERE v.id = {version})
         FOR UPDATE"
    )
    .scalar()
    .await?;
    if held.is_none() {
        return Ok(false);
    }
    // Asked again: it may have gone while the Document was waited for.
    let there: Option<Ulid> = db::query!(tx, "SELECT id FROM versions WHERE id = {version}")
        .scalar()
        .await?;
    Ok(there.is_some())
}

/// The first `most` bytes of the file, and whether it goes on.
async fn start_of(file: &Path, most: usize) -> laravel::Result<(Vec<u8>, bool)> {
    let mut start = Vec::new();
    let file = tokio::fs::File::open(file).await?;
    file.take(most as u64 + 1).read_to_end(&mut start).await?;
    let goes_on = start.len() > most;
    start.truncate(most);
    Ok((start, goes_on))
}

/// What to make of `file`, or why nothing. What it is was found when it
/// arrived; it is looked at again for what we do with it (W3.4).
async fn plan(
    tools: &Tools,
    asked: &Asked,
    file: &Path,
    folder: &Path,
) -> laravel::Result<Result<Plan, Problem>> {
    let copy = std::fs::File::open(file)?;
    let (name, size) = (
        asked.filename.clone(),
        i64::try_from(copy.metadata()?.len())?,
    );
    let judged =
        tokio::task::spawn_blocking(move || formats::judge(&mut BufReader::new(copy), &name, size));
    // One that came in before a kind was refused.
    let Ok(format) = judged.await?? else {
        return Ok(Err(Problem::Kind));
    };
    let shown = match previews::how(format) {
        Ok(shown) => shown,
        Err(problem) => return Ok(Err(problem)),
    };
    let one = |kind, cut| Plan {
        from: file.to_owned(),
        kind,
        pages: 1,
        cut,
    };
    let (from, kind, count) = match shown {
        Shown::Photo => return Ok(Ok(one(Kind::Photos, false))),
        Shown::Drawing => return Ok(Ok(one(Kind::Drawing, false))),
        Shown::Text => {
            let (start, goes_on) = start_of(file, MOST_TEXT).await?;
            let text = previews::first_lines(&start, goes_on);
            let text = text.ok_or(Problem::Unreadable);
            return Ok(text.map(|(text, cut)| one(Kind::Text(text), cut)));
        }
        Shown::Email => {
            let made = subfolder(folder, "email").await?;
            let ended = tools::run(tools, Task::ReadEmail, file, &made).await?;
            if ended != Ending::Made(1) {
                return Ok(Err(Problem::of(ended)));
            }
            let (said, goes_on) = start_of(&made.join("1"), MOST_OF_A_PAGE).await?;
            if goes_on {
                return Ok(Err(Problem::TooLarge));
            }
            let Ok(Said { text }) = serde_json::from_slice(&said) else {
                return Ok(Err(Problem::Unreadable));
            };
            let (text, cut) = previews::first(&text, false);
            return Ok(Ok(one(Kind::Text(text), cut)));
        }
        Shown::Photos => (file.to_owned(), Kind::Photos, Task::CountPhotos),
        Shown::Pdf => (file.to_owned(), Kind::Pdf, Task::CountPages),
        Shown::Office(ending) => {
            let made = subfolder(folder, "pdf").await?;
            let ended = tools::run(tools, Task::OfficeToPdf { ending }, file, &made).await?;
            if ended != Ending::Made(1) {
                return Ok(Err(Problem::of(ended)));
            }
            (made.join("1"), Kind::Pdf, Task::CountPages)
        }
    };
    let counted = subfolder(folder, "count").await?;
    let ended = tools::run(tools, count, &from, &counted).await?;
    if ended != Ending::Made(1) {
        return Ok(Err(Problem::of(ended)));
    }
    let (said, _) = start_of(&counted.join("1"), 20).await?;
    let pages = String::from_utf8_lossy(&said).trim().parse::<u32>();
    Ok(match pages {
        Ok(pages) if pages > 0 => Ok(Plan {
            from,
            kind,
            pages,
            cut: pages > MOST_PAGES,
        }),
        _ => Err(Problem::Unreadable),
    })
}

/// What the reader says of an email.
#[derive(Deserialize)]
struct Said {
    text: String,
}

/// One page, made.
struct Made {
    file: PathBuf,
    kind: &'static str,
}

/// Make pages `first` to `last`, all of them or none.
async fn pages(
    tools: &Tools,
    plan: &Plan,
    (first, last): (u32, u32),
    folder: &Path,
) -> laravel::Result<Result<Vec<Made>, Problem>> {
    let (task, kind) = match &plan.kind {
        Kind::Text(text) => {
            let file = folder.join("text");
            tokio::fs::write(&file, text).await?;
            return Ok(Ok(vec![Made { file, kind: TEXT }]));
        }
        Kind::Pdf => {
            let width = WIDTH;
            (Task::PdfPages { first, last, width }, JPEG)
        }
        Kind::Photos => {
            let (page, size) = (first - 1, WIDTH);
            (Task::Photo { page, size }, JPEG)
        }
        Kind::Drawing => (Task::Drawing { width: WIDTH }, PNG),
    };
    let into = subfolder(folder, &format!("pages-{first}-{last}")).await?;
    let wanted = usize::try_from(last - first + 1)?;
    let ended = tools::run(tools, task, &plan.from, &into).await?;
    if ended != Ending::Made(wanted) {
        return Ok(Err(Problem::of(ended)));
    }
    let mut made = Vec::with_capacity(wanted);
    for part in 1..=wanted {
        let file = into.join(part.to_string());
        if tokio::fs::metadata(&file).await?.len() > MOST_OF_A_PAGE as u64 {
            return Ok(Err(Problem::TooLarge));
        }
        made.push(Made { file, kind });
    }
    Ok(Ok(made))
}

async fn subfolder(folder: &Path, name: &str) -> laravel::Result<PathBuf> {
    let made = folder.join(name);
    tokio::fs::create_dir_all(&made).await?;
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn no_more_of_a_file_is_read_than_asked_for() -> laravel::Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("1");
        tokio::fs::write(&file, b"12345").await?;
        for (most, start, goes_on) in [(4, "1234", true), (5, "12345", false), (6, "12345", false)]
        {
            let read = start_of(&file, most).await?;
            assert_eq!(read, (start.as_bytes().to_vec(), goes_on), "{most}");
        }
        Ok(())
    }
}

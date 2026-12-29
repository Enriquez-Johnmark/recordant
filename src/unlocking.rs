//! Unlocking a file that opens only with a password (W14.7, D-219). Someone
//! who can change the Document and knows the password gives it once; the
//! worker makes a copy without it, has that checked for viruses, and reads it
//! for search. The Original file stays as it came.
//!
//! * The password is in no log, session, address or job. It waits in
//!   `unlockings.sealed`, encrypted with a key that is in no database, and is
//!   gone once it was tried. The web app can write one there and not read it.
//! * The copy is a Derived file. Whoever may download the Document may
//!   download it: that is what unlocking means, and the page says so first.
//! * None is made of a PDF with a digital signature (D-159): it would pass
//!   for the signed one, and the database refuses it too.
//! * When a virus is found in it there is no copy, and the Original file is
//!   given out no more either ([`virus_in`]) until another try finds none.

use std::collections::HashMap;
use std::io::BufReader;
use std::path::Path;

use aes_gcm::aead::{Aead, Generate, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use laravel::config::Section;
use laravel::db::{self, Transaction};
use laravel::hash::Password;
use laravel::mail;
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::access::{self, Level};
use crate::activity::{self, Event};
use crate::antivirus::{self, Antivirus, Verdict};
use crate::confidential::{self, Recipient};
use crate::jobs::{MakePictures, ReadVersion, UnlockFile};
use crate::mail::{VirusUnlocked, manila};
use crate::storage::{Folder, Storage};
use crate::tools::{self, Ending, Task, Tools};
use crate::{formats, previews, reading, serving, tenancy};

/// The key passwords wait under. The web server and the worker have the same
/// one, and nothing else has it.
#[derive(Clone, Section)]
pub struct Sealing {
    #[env("UNLOCK_KEY")]
    pub key: Option<String>,
}

/// What someone is told of a file that cannot be unlocked.
pub const NOT_FOR_THIS: &str = "This file can't be unlocked.";
/// And of a PDF with a signature.
pub const SIGNED: &str = "This PDF contains a digital signature, so no copy is made of it. Download it and open it with its password.";

const PDF: &str = "application/pdf";
/// A Word, Excel or PowerPoint file with a password (`src/formats.rs`).
const OFFICE: &str = "application/x-ole-storage";

impl Sealing {
    fn cipher(&self) -> laravel::Result<Aes256Gcm> {
        let key = self.key.as_deref().filter(|key| !key.is_empty());
        let key = key.ok_or_else(|| laravel::Error::msg("UNLOCK_KEY is not set"))?;
        let key: [u8; 32] = Sha256::digest(key).into();
        Ok(Aes256Gcm::new(&key.into()))
    }

    /// `password` for the file of `version` alone: moved to another row, it
    /// does not open.
    fn seal(&self, password: &str, version: (Ulid, Ulid)) -> laravel::Result<Vec<u8>> {
        let nonce = Nonce::generate();
        let with = format!("{}/{}", version.0, version.1);
        let what = Payload {
            msg: password.as_bytes(),
            aad: with.as_bytes(),
        };
        let sealed = self.cipher()?.encrypt(&nonce, what);
        let sealed = sealed.map_err(|_| laravel::Error::msg("a password was not encrypted"))?;
        Ok([nonce.as_slice(), &sealed].concat())
    }

    fn open(&self, sealed: &[u8], version: (Ulid, Ulid)) -> laravel::Result<String> {
        let failed = || laravel::Error::msg("a password does not open with this UNLOCK_KEY");
        let (nonce, sealed) = sealed.split_at_checked(12).ok_or_else(failed)?;
        let nonce: [u8; 12] = nonce.try_into()?;
        let with = format!("{}/{}", version.0, version.1);
        let what = Payload {
            msg: sealed,
            aad: with.as_bytes(),
        };
        let password = self.cipher()?.decrypt(&nonce.into(), what);
        Ok(String::from_utf8(password.map_err(|_| failed())?)?)
    }
}

/// How it stands with a Version whose file has a password.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Unlocked {
    /// `none`, `waiting`, `ready`, `failed` or `removing`.
    pub state: String,
    /// Why it failed, as `unlockings.reason` has it.
    pub reason: Option<String>,
    /// The virus found in it.
    pub virus: Option<String>,
    /// Whether it can be unlocked at all: not a PDF with a signature.
    pub signed: bool,
}

impl Unlocked {
    /// The same for someone who may not try: how a try went is not for them.
    #[must_use]
    pub fn for_a_reader(mut self) -> Self {
        if self.state != "ready" {
            self.state = "none".to_owned();
            self.reason = None;
        }
        self
    }
}

#[derive(db::FromRow)]
struct Row {
    version_id: Ulid,
    state: String,
    reason: Option<String>,
    virus: Option<String>,
    signed: bool,
}

/// How it stands with those of `versions` whose files have a password. Ask
/// only for ones the person can see.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn of(
    tx: &mut Transaction<'_>,
    versions: &[Ulid],
) -> laravel::Result<HashMap<Ulid, Unlocked>> {
    let versions = json!(versions);
    let rows = db::query!(
        tx,
        "SELECT o.version_id, coalesce(u.state, 'none') AS state, u.reason, u.virus,
                o.media_type = {PDF} AND o.digitally_signed IS DISTINCT FROM false AS signed
         FROM original_files o
         LEFT JOIN unlockings u ON u.company_id = o.company_id AND u.version_id = o.version_id
         WHERE o.version_id = ANY (ARRAY(SELECT jsonb_array_elements_text({versions}::jsonb)))
           AND o.unchecked = 'password' AND o.media_type IN ({PDF}, {OFFICE})"
    )
    .select_as::<Row>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let unlocked = Unlocked {
                state: row.state,
                reason: row.reason,
                virus: row.virus,
                signed: row.signed,
            };
            (row.version_id, unlocked)
        })
        .collect())
}

/// The virus found in the file of `version` when it was unlocked: then
/// nobody is given that file.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn virus_in(
    tx: &mut Transaction<'_>,
    version: Ulid,
) -> laravel::Result<Option<String>> {
    db::query!(
        tx,
        "SELECT virus FROM unlockings WHERE version_id = {version} AND virus IS NOT NULL"
    )
    .scalar()
    .await
}

/// What someone is told of a file with a virus.
pub const INFECTED: &str =
    "A virus was found in this file when it was unlocked, so it can't be given out.";

/// What the unlocked copy of the file `name` is called.
pub(crate) fn name(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ending)) => format!("{stem} (unlocked).{ending}"),
        None => format!("{name} (unlocked)"),
    }
}

/// Have the file of `version`, a Document and a number, unlocked with
/// `password`, for `user`, who holds the `download` ability: the handler has
/// checked it.
///
/// # Errors
///
/// 404 when the person cannot open the Document, 403 without Contribute on
/// its Folder; a validation error on `password` when the file has none or
/// contains a signature; or the database's, the queue's or our own error.
pub async fn ask(
    sealing: &Sealing,
    company: Ulid,
    user: i64,
    version: (Ulid, i32),
    password: &Password,
) -> laravel::Result<()> {
    let version = access::within(company, user, async |tx, gate| {
        gate.document(tx, version.0, Level::Contribute).await?;
        let version = serving::may_open(tx, gate, version).await?;
        match of(tx, &[version]).await?.get(&version) {
            None => invalid!(password => NOT_FOR_THIS),
            Some(one) if one.signed => invalid!(password => SIGNED),
            Some(one) if one.state == "none" || one.state == "failed" => {}
            // There is a copy, or there will be one.
            Some(_) => return Ok(None),
        }
        let sealed = sealing.seal(password.as_str(), (company, version))?;
        db::query!(
            tx,
            "UPDATE unlockings SET state = 'waiting', reason = NULL, sealed = {sealed}, asked_by = {user}, asked_at = now()
             WHERE version_id = {version} AND state = 'failed'"
        )
        .update()
        .await?;
        // Nothing when someone else asked at the same moment; the worker does
        // a file once, however often it is sent.
        db::query!(
            tx,
            "INSERT INTO unlockings (company_id, version_id, sealed, asked_by)
             VALUES ({company}, {version}, {sealed}, {user}) ON CONFLICT DO NOTHING"
        )
        .insert()
        .await?;
        Ok(Some(version))
    })
    .await?;
    if let Some(version_id) = version {
        UnlockFile {
            company_id: company,
            version_id,
        }
        .dispatch()
        .await?;
    }
    Ok(())
}

/// Take the unlocked copy of `version` away again, with all that was read of
/// it: from then on the file opens only with its password.
///
/// # Errors
///
/// As [`ask`].
pub async fn remove(company: Ulid, user: i64, version: (Ulid, i32)) -> laravel::Result<()> {
    let removed = access::within(company, user, async |tx, gate| {
        gate.document(tx, version.0, Level::Contribute).await?;
        let id = serving::may_open(tx, gate, version).await?;
        let removed = db::query!(
            tx,
            "UPDATE unlockings SET state = 'removing' WHERE version_id = {id} AND state = 'ready'"
        )
        .update()
        .await?;
        if removed == 0 {
            return Ok(None);
        }
        let event = Event::VersionLockedAgain {
            version: id,
            number: version.1,
        };
        activity::record(tx, company, Some(user), &event).await?;
        Ok(Some(id))
    })
    .await?;
    if let Some(version_id) = removed {
        UnlockFile {
            company_id: company,
            version_id,
        }
        .dispatch()
        .await?;
    }
    Ok(())
}

#[derive(db::FromRow)]
struct Work {
    state: String,
    sealed: Option<Vec<u8>>,
    asked_by: i64,
    number: i32,
    document_id: Ulid,
    storage_key: String,
    sha256: String,
    filename: String,
    media_type: String,
}

/// Why there is no copy, as `unlockings.reason` has it.
enum Failed {
    Virus(String),
    Because(&'static str),
}

/// Do what is asked of the file of `version`, on the worker: unlock it, or
/// take the copy away.
///
/// # Errors
///
/// Returns the storage, disk or database error, that the scanner does not
/// answer, or that no container can be started here: the job tries again.
pub async fn work(
    (storage, tools, antivirus, sealing): (&Storage, &Tools, &Antivirus, &Sealing),
    (company, version): (Ulid, Ulid),
) -> laravel::Result<()> {
    let found = tenancy::within_for_worker(company, async |tx| {
        let work = db::query!(
            tx,
            "SELECT u.state, u.sealed, u.asked_by, v.number, v.document_id, o.storage_key, o.sha256, o.filename, o.media_type
             FROM unlockings u
             JOIN versions v ON v.company_id = u.company_id AND v.id = u.version_id
             JOIN original_files o ON o.company_id = u.company_id AND o.version_id = u.version_id
             WHERE u.version_id = {version}"
        )
        .select_one_as::<Work>()
        .await?;
        let folder = Folder::of(tx, company).await?;
        Ok(work.map(|work| (work, folder)))
    });
    let Some((work, folder)) = found.await? else {
        return Ok(());
    };
    let of = (company, version);
    let sealed = match (work.state.as_str(), &work.sealed) {
        ("removing", _) => return clear(storage, of).await,
        ("waiting", Some(sealed)) => sealed,
        _ => return Ok(()),
    };
    antivirus::ready(antivirus).await?;
    let password = sealing.open(sealed, of)?;
    let place = tempfile::tempdir()?;
    let file = place.path().join("file");
    if !reading::fetch(storage, (&work.storage_key, &work.sha256), &file).await? {
        // The regular checks tell whoever must know (W5.3).
        return fail(of, &work, Failed::Because("unreadable")).await;
    }
    let made = make((tools, antivirus), &work, &password, &file).await?;
    let (copy, media_type) = match made {
        Ok(made) => made,
        Err(failed) => return fail(of, &work, failed).await,
    };
    let content = tokio::fs::read(&copy).await?;
    let (sha256, size) = (
        hex::encode(Sha256::digest(&content)),
        i64::try_from(content.len())?,
    );
    let key = storage
        .put_derived((&folder, work.document_id), &copy, media_type)
        .await?;
    match keep(of, &work, (&key, &sha256, size), media_type).await {
        Ok(true) => {
            ReadVersion {
                company_id: company,
                version_id: version,
                later: false,
            }
            .send()
            .await?;
            MakePictures {
                company_id: company,
                version_id: version,
                again: false,
                later: false,
            }
            .send()
            .await
        }
        Ok(false) => storage.drop_derived(&key).await,
        Err(error) => {
            storage.drop_derived(&key).await?;
            Err(error)
        }
    }
}

/// The file at `file` without its password, once it passed the checks every
/// upload does, and what it is.
async fn make(
    (tools, antivirus): (&Tools, &Antivirus),
    work: &Work,
    password: &str,
    file: &Path,
) -> laravel::Result<Result<(std::path::PathBuf, &'static str), Failed>> {
    let task = if work.media_type == PDF {
        Task::UnlockPdf
    } else {
        Task::UnlockOffice
    };
    let into = file.with_file_name("unlocked");
    tokio::fs::create_dir(&into).await?;
    let because = |why| Ok(Err(Failed::Because(why)));
    match tools::unlock(tools, task, password, file, &into).await? {
        Ending::Made(_) => {}
        Ending::NeedsPassword => return because("wrong_password"),
        Ending::Unreadable => return because("unreadable"),
        Ending::TookTooLong | Ending::TooLarge => return because("too_large"),
    }
    let copy = into.join("1");
    match antivirus::scan(antivirus, &copy).await? {
        Verdict::Clean => {}
        Verdict::Infected(virus) => return Ok(Err(Failed::Virus(virus))),
        Verdict::Unfinished => return because("too_large"),
    }
    let (content, name) = (std::fs::File::open(&copy)?, work.filename.clone());
    let size = i64::try_from(content.metadata()?.len())?;
    let judged = tokio::task::spawn_blocking(move || {
        formats::judge(&mut BufReader::new(content), &name, size)
    });
    Ok(match judged.await?? {
        Ok(format) => Ok((copy, format.media_type)),
        Err(_) => Err(Failed::Because("unreadable")),
    })
}

/// Record the copy at `key`, and have it read. False when nobody waits for
/// it any more.
async fn keep(
    (company, version): (Ulid, Ulid),
    work: &Work,
    (key, sha256, size): (&str, &str, i64),
    media_type: &str,
) -> laravel::Result<bool> {
    let id = str::ulid();
    tenancy::within_for_worker(company, async |tx| {
        let waited = db::query!(
            tx,
            "UPDATE unlockings SET state = 'ready', reason = NULL, virus = NULL, sealed = NULL
             WHERE version_id = {version} AND state = 'waiting'"
        )
        .update()
        .await?;
        if waited == 0 {
            return Ok(false);
        }
        db::query!(
            tx,
            "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
             VALUES ({company}, {id}, {version}, 'unlocked', {key}, {sha256}, {size}, {media_type})"
        )
        .insert()
        .await?;
        previews::forget(tx, version).await?;
        reading::wait(tx, company, version, media_type).await?;
        let event = Event::VersionUnlocked {
            version,
            number: work.number,
        };
        activity::record(tx, company, Some(work.asked_by), &event).await?;
        Ok(true)
    })
    .await
}

/// Say why there is no copy. The password is gone from here on.
async fn fail(
    (company, version): (Ulid, Ulid),
    work: &Work,
    failed: Failed,
) -> laravel::Result<()> {
    let (reason, virus) = match failed {
        Failed::Virus(virus) => ("virus", Some(virus)),
        Failed::Because(why) => (why, None),
    };
    tenancy::within_for_worker(company, async |tx| {
        let waited = db::query!(
            tx,
            "UPDATE unlockings
             SET state = 'failed', reason = {reason}, sealed = NULL, virus = coalesce({virus}::text, virus),
                 told_at = CASE WHEN {virus}::text IS DISTINCT FROM virus AND {virus}::text IS NOT NULL THEN NULL ELSE told_at END
             WHERE version_id = {version} AND state = 'waiting'"
        )
        .update()
        .await?;
        if let (Some(virus), 1..) = (&virus, waited) {
            let event = Event::VersionInfected {
                version,
                number: work.number,
                virus,
            };
            activity::record(tx, company, Some(work.asked_by), &event).await?;
        }
        Ok(())
    })
    .await
}

/// Nothing came of it in all this time: whoever waits is told, and the
/// password goes.
///
/// # Errors
///
/// Returns the database's error.
pub async fn give_up(company: Ulid, version: Ulid) -> laravel::Result<()> {
    tenancy::within_for_worker(company, async |tx| {
        db::query!(
            tx,
            "UPDATE unlockings SET state = 'failed', reason = 'too_late', sealed = NULL
             WHERE version_id = {version} AND state = 'waiting'"
        )
        .update()
        .await?;
        Ok(())
    })
    .await
}

/// Finish what a lost job left: a password is kept for a day at most, and a
/// copy that was to go goes.
///
/// # Errors
///
/// Returns the database's or the storage error.
pub async fn tidy(storage: &Storage, company: Ulid) -> laravel::Result<()> {
    let removing = tenancy::within_for_worker(company, async |tx| {
        db::query!(
            tx,
            "UPDATE unlockings SET state = 'failed', reason = 'too_late', sealed = NULL
             WHERE state = 'waiting' AND asked_at < now() - interval '1 day'"
        )
        .update()
        .await?;
        db::query!(
            tx,
            "SELECT version_id FROM unlockings WHERE state = 'removing' ORDER BY version_id"
        )
        .select()
        .await
    });
    for row in removing.await? {
        clear(storage, (company, row.try_get("version_id")?)).await?;
    }
    Ok(())
}

#[derive(db::FromRow)]
struct Copied {
    storage_key: String,
}

/// Remove the copy of `version`, its pages and what was read of it. The rows
/// go first: a file no row names is swept away at night.
async fn clear(storage: &Storage, (company, version): (Ulid, Ulid)) -> laravel::Result<()> {
    let files = tenancy::within_for_worker(company, async |tx| {
        let files = db::query!(
            tx,
            "DELETE FROM derived_files WHERE version_id = {version} RETURNING storage_key"
        )
        .select_as::<Copied>()
        .await?;
        reading::forget(tx, version).await?;
        previews::forget(tx, version).await?;
        db::query!(tx, "DELETE FROM unlockings WHERE version_id = {version}")
            .delete()
            .await?;
        Ok(files)
    });
    for file in files.await? {
        storage.drop_derived(&file.storage_key).await?;
    }
    Ok(())
}

/// A virus nobody was told of yet.
#[derive(db::FromRow)]
struct Untold {
    version_id: Ulid,
    virus: String,
    asker_id: i64,
    asker: String,
    asker_email: String,
    /// They still work in the company.
    active: bool,
    at: i64,
}

/// Tell whoever gave the password, and the company's admins, of each virus
/// found in an unlocked file. The email names no file, as with a virus in an
/// upload (`quarantine::tell_of_viruses`).
///
/// # Errors
///
/// Returns the database's or the queue's error.
pub async fn tell_of_viruses(company: Ulid) -> laravel::Result<()> {
    let (untold, admins, name) = tenancy::within(company, async |tx| {
        let untold = db::query!(
            tx,
            "SELECT u.version_id, u.virus, usr.id AS asker_id, usr.name AS asker, usr.email AS asker_email,
                    EXISTS (SELECT 1 FROM memberships m
                            WHERE m.user_id = u.asked_by AND m.deactivated_at IS NULL) AS active,
                    extract(epoch FROM u.asked_at)::bigint AS at
             FROM unlockings u
             JOIN users usr ON usr.id = u.asked_by
             WHERE u.virus IS NOT NULL AND u.told_at IS NULL
             ORDER BY u.version_id"
        )
        .select_as::<Untold>()
        .await?;
        if untold.is_empty() {
            return Ok((untold, Vec::new(), String::new()));
        }
        let name: Option<String> = db::query!(tx, "SELECT name FROM companies").scalar().await?;
        Ok((untold, confidential::admins(tx).await?, name.unwrap_or_default()))
    })
    .await?;
    for file in untold {
        let mut told: Vec<Recipient> = admins.clone();
        if file.active && !told.iter().any(|person| person.id == file.asker_id) {
            told.push(Recipient {
                id: file.asker_id,
                name: file.asker.clone(),
                email: file.asker_email,
            });
        }
        for person in told {
            let email = VirusUnlocked {
                name: person.name.clone(),
                asker: file.asker.clone(),
                own: person.id == file.asker_id,
                company: name.clone(),
                virus: file.virus.clone(),
                at: manila(file.at),
            };
            mail::to((person.email.as_str(), person.name.as_str()))
                .queue(email)
                .await?;
        }
        tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "UPDATE unlockings SET told_at = now() WHERE version_id = {file.version_id}"
            )
            .update()
            .await
        })
        .await?;
    }
    Ok(())
}

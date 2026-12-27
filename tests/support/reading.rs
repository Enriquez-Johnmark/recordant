//! Files whose text is read (W4.1), and what was kept of it.

use std::time::Duration;

use app::reading::{self, Turn};
use app::storage::{Folder, Marks, Storage};
use app::tenancy;
use app::testing::look_alike::Pair;
use app::tools::Tools;
use app::versions;
use laravel::db;
use laravel::str::Ulid;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

pub const AN_HOUR: Duration = Duration::from_secs(3600);

pub fn storage() -> Storage {
    laravel::config().section::<Storage>().clone()
}

pub fn tools() -> Tools {
    Tools::clone(laravel::config().section::<Tools>())
}

pub fn sample(name: &str) -> Vec<u8> {
    std::fs::read(format!("tests/files/{name}")).expect("the sample")
}

/// A Version of A's last Document with `content` as its file.
pub async fn version_of(
    pair: &Pair,
    content: &[u8],
    media_type: &'static str,
    marks: Marks,
) -> laravel::Result<Ulid> {
    let (a, document) = (pair.a.company, *pair.a.documents.last().expect("one"));
    let place = TempDir::new()?;
    let file = place.path().join("file");
    std::fs::write(&file, content)?;
    let folder = tenancy::within(a, async |tx| Folder::of(tx, a).await).await?;
    let stored = storage()
        .put_original(
            (&folder, document),
            &file,
            hex::encode(Sha256::digest(content)),
            i64::try_from(content.len())?,
            media_type,
            marks,
        )
        .await?;
    let version = tenancy::within(a, async |tx| {
        versions::add(tx, a, document, &stored, "file", Some(pair.both.id)).await
    });
    Ok(version.await?.id)
}

/// How far the reading is: state, pages, pages done and the reason.
pub type Progress = Option<(String, Option<i32>, i32, Option<String>)>;

pub async fn progress(version: Ulid) -> laravel::Result<Progress> {
    let row = db::query!(
        "SELECT state, pages, pages_done, reason FROM version_texts WHERE version_id = {version}"
    )
    .select_one()
    .await?;
    row.map(|row| {
        Ok((
            row.try_get("state")?,
            row.try_get("pages")?,
            row.try_get("pages_done")?,
            row.try_get("reason")?,
        ))
    })
    .transpose()
}

pub fn read_whole(pages: i32) -> Progress {
    Some(("read".to_owned(), Some(pages), pages, None))
}

/// Each page's words, where they came from and how sure the reader was.
pub async fn pages(version: Ulid) -> laravel::Result<Vec<(String, String, Option<i16>)>> {
    let rows = db::query!(
        "SELECT body, read_from, sure FROM page_texts WHERE version_id = {version} ORDER BY page"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            Ok((
                row.try_get("body")?,
                row.try_get("read_from")?,
                row.try_get("sure")?,
            ))
        })
        .collect()
}

pub async fn read(pair: &Pair, version: Ulid) -> laravel::Result<Turn> {
    reading::read(&storage(), &tools(), (pair.a.company, version), AN_HOUR).await
}

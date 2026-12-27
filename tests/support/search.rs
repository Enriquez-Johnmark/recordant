//! Documents to search, with the text a file of theirs would have given.

use app::access::{self, Level};
use app::search::{self, Answer, Asked, Engine};
use app::testing::fixtures;
use app::{document_types, tenancy};
use laravel::db;
use laravel::str::Ulid;

/// A filed Document of `company` in `folder`.
pub async fn document(company: Ulid, folder: Ulid, title: &str, by: i64) -> laravel::Result<Ulid> {
    let id = fixtures::document(company, title, by).await?;
    fixtures::file(company, id, folder).await?;
    Ok(id)
}

/// A new Version of `document` in `state`, with these pages.
pub async fn says(
    company: Ulid,
    document: Ulid,
    by: i64,
    (state, pages): (&str, &[&str]),
) -> laravel::Result<Ulid> {
    let version = fixtures::version(company, document, by).await?;
    if state != "draft" {
        fixtures::state(company, version, "official").await?;
    }
    if state != "draft" && state != "official" {
        fixtures::state(company, version, state).await?;
    }
    let long = i32::try_from(pages.len()).unwrap_or(0);
    db::query!(
        "INSERT INTO version_texts (company_id, version_id, state, pages, pages_done)
         VALUES ({company}, {version}, 'read', {long}, {long})"
    )
    .insert()
    .await?;
    for (page, body) in (1_i32..).zip(pages.iter().copied()) {
        db::query!(
            "INSERT INTO page_texts (company_id, version_id, page, body, read_from)
             VALUES ({company}, {version}, {page}, {body}, 'file')"
        )
        .insert()
        .await?;
    }
    Ok(version)
}

/// What `user` finds in `company`.
pub async fn find(
    engine: &impl Engine,
    company: Ulid,
    user: i64,
    asked: Asked,
) -> laravel::Result<Option<Answer>> {
    tenancy::within(company, async |tx| {
        let types = document_types::all(tx).await?;
        let seen = access::folders(tx, user, Level::View).await?;
        search::find(tx, engine, user, asked, &types, &seen).await
    })
    .await
}

/// A search for these words alone.
#[must_use]
pub fn words(text: &str) -> Asked {
    Asked {
        text: Some(text.to_owned()),
        ..Asked::default()
    }
}

/// The titles found for these words, in order.
pub async fn titles(
    engine: &impl Engine,
    company: Ulid,
    user: i64,
    text: &str,
) -> laravel::Result<Vec<String>> {
    let answer = find(engine, company, user, words(text)).await?;
    Ok(answer.map_or_else(Vec::new, |answer| {
        assert_eq!(
            usize::try_from(answer.total).ok(),
            Some(answer.documents.len()),
            "the total is what is listed"
        );
        answer.documents.into_iter().map(|one| one.title).collect()
    }))
}

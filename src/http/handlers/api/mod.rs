//! The API (W15.1, D-240): what other software reads and does in a company,
//! through a connection. Each handler starts with `connections::require`,
//! which names what the connection must be allowed, and then asks the same
//! functions as the pages: the Folder check, the rules for what is typed and
//! the Activity log are theirs.
//!
//! What an answer holds is written out here, field by field, so that a change
//! to a page never changes the API. `docs/api/openapi.json` describes it, and
//! tests/api.rs holds the two together.

mod documents;
mod records;
mod uploads;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::connections::{self, Scope};

pub use documents::{
    document_types, file, folder_documents, folders, link, link_types, show as document, unlink,
};
pub use records::{
    add_contact, add_project, change_contact, change_project, contact, contact_documents, contacts,
    project, project_documents, projects,
};
pub use uploads::{
    abort, complete, for_contact, for_project, new_version, sign_parts, start, upload,
};

/// The description of the API, for people and their tools. It says nothing of
/// any company, so it needs no key.
pub const DESCRIPTION: &str = include_str!("../../../../docs/api/openapi.json");

pub async fn description() -> laravel::Result<Json<Value>> {
    Ok(Json(serde_json::from_str(DESCRIPTION)?))
}

/// The same for people to read, without signing in.
pub async fn reference() -> laravel::Result<Page> {
    let api: Value = serde_json::from_str(DESCRIPTION)?;
    Ok(inertia::render("ApiReference", props! { api }))
}

/// Whose connection it is and what it may do.
pub async fn me() -> laravel::Result<Json<Value>> {
    Ok(one(json!(connections::itself().await?)))
}

fn one(what: Value) -> Json<Value> {
    Json(json!({ "data": what }))
}

fn many(what: Vec<Value>) -> Json<Value> {
    one(Value::Array(what))
}

/// One page of a list.
fn paged(what: Vec<Value>, page: i64, per_page: i64, total: i64) -> Json<Value> {
    Json(json!({ "data": what, "page": page, "per_page": per_page, "total": total }))
}

/// What a request that made something gets.
fn made(what: Value) -> (StatusCode, Json<Value>) {
    (StatusCode::CREATED, one(what))
}

//! `company:allow-passwords`: let a company's people sign in with a password
//! again (W15.8, D-221), when it requires a Google or Microsoft account and
//! those no longer work: it moved from one to the other, or its domain is
//! gone. Nobody of it can sign in to change that.
//!
//! For whoever operates the servers, on the web server. An admin of the
//! company must have asked, in a way that shows it is them, and the
//! company's Activity log says who and why.

use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Ulid;

use crate::single_sign_on;

/// Let a company's people sign in with a password again.
#[command("company:allow-passwords")]
pub async fn allow_passwords(
    /// The company's id.
    company: String,
    /// The email address of the company's admin who asked for it.
    asked_by: String,
    /// Why, in one line. The company's admins read it in their Activity log.
    reason: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let name: Option<String> = db::query!(
        "SELECT name FROM console_companies() WHERE deleted_at IS NULL AND id = {company}"
    )
    .scalar()
    .await?;
    let (Some(name), Ok(id)) = (name, company.parse::<Ulid>()) else {
        console.error(format!("No company has the id {company}."));
        return Ok(1);
    };
    match single_sign_on::allow_passwords(id, &asked_by, &reason).await? {
        Ok(()) => {
            console.success(format!(
                "Everyone of {name} can sign in with a password again."
            ));
            Ok(0)
        }
        Err(refusal) => {
            console.error(refusal.sentence());
            Ok(1)
        }
    }
}

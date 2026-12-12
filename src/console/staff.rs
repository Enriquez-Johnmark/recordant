//! `staff:create`: make someone one of our staff (W1.1, D-139).
//!
//! Staff use the staff console and belong to no company. There is no page
//! that makes someone staff: only this command, run by whoever operates the
//! servers, with the app's own database login. A new account gets a random
//! password that nobody knows; the person sets their own through "Forgot
//! your password?" and enrols an authenticator at first sign-in, as everyone
//! does (D-058).

use laravel::console::{Console, command};
use laravel::db;
use laravel::str as strings;

use crate::security::{self, Event};

/// Make the person with this email address one of our staff, creating their
/// account if there is none. Refused for anyone who belongs to a company.
#[command("staff:create")]
pub async fn create_staff(
    /// Their work email address.
    email: String,
    /// Their name, for a new account.
    name: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let email = email.trim().to_lowercase();
    let name = name.trim().to_owned();
    if !email.contains('@') || email.len() > 255 || name.is_empty() || name.len() > 255 {
        console.error("Give a work email address and a name.");
        return Ok(1);
    }

    let existing: Option<i64> = db::query!("SELECT id FROM users WHERE email = {email}")
        .scalar()
        .await?;

    let made = match existing {
        Some(id) => db::query!("UPDATE users SET is_staff = true WHERE id = {id}")
            .update()
            .await
            .map(|_| id),
        None => create(&name, &email).await,
    };

    match made {
        Ok(staff) => {
            // The command fails without its row (W1.10, D-148).
            security::record(Event::StaffCreated { staff }).await?;
            console.success(format!("{email} is now staff."));
            if existing.is_none() {
                console.note(
                    "Next",
                    "They set a password with \"Forgot your password?\" on the sign-in page.",
                );
            }
            Ok(0)
        }
        Err(error) if format!("{error:#}").contains("a company member cannot be made staff") => {
            console.error(format!(
                "{email} belongs to a company, so it cannot be a staff account. Use a separate address."
            ));
            Ok(1)
        }
        Err(error) => Err(error),
    }
}

/// A new staff account: verified, since only an operator can run this, with
/// a password nobody knows until they set their own.
async fn create(name: &str, email: &str) -> laravel::Result<i64> {
    let unknown = laravel::hash::make(strings::random(48)).await?;
    let id: Option<i64> = db::query!(
        "INSERT INTO users (name, email, password, email_verified_at, is_staff, created_at, updated_at)
         VALUES ({name}, {email}, {unknown}, now(), true, now(), now())
         RETURNING id"
    )
    .scalar()
    .await?;
    id.ok_or(laravel::Error::msg("the new staff account has no id"))
}

//! `mfa:reset`: reset someone's two-step sign-in (W1.6, D-144).
//!
//! For a person a company admin may not reset (`factors::reset_member`):
//! our staff, and anyone who belongs to more than one company. Until a
//! staff console screen with an identity-check procedure exists, whoever
//! operates the servers runs this, after checking who is asking.
//!
//! It removes the person's app, passkeys and recovery codes and signs them
//! out everywhere; their next sign-in asks them to set up a second step
//! again. It is logged in each company they belong to, so its admins can
//! see it, and in the security log.

use laravel::console::{Console, command};
use laravel::db;
use laravel::str;

use crate::models::User;
use crate::tenancy;

/// Reset the two-step sign-in of the person with this email address.
#[command("mfa:reset")]
pub async fn reset(
    /// Their email address.
    email: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let email = email.trim().to_lowercase();
    let Some((user_id, removed)) = User::reset_two_step_by_operator(&email).await? else {
        console.error(format!("No account has the email address {email}."));
        return Ok(1);
    };

    let detail = removed.to_string();
    for company in tenancy::company_ids_for(user_id).await? {
        let entry = str::ulid();
        let detail = detail.as_str();
        tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, detail)
                 VALUES ({company}, {entry}, NULL, 'member.two_step_reset', 'user', {detail}::jsonb)"
            )
            .insert()
            .await?;
            Ok(())
        })
        .await?;
    }
    tracing::info!(target: "recordant::security", user_id, "two-step sign-in reset by an operator");

    console.success(format!(
        "The two-step sign-in of {email} is reset, and they are signed out everywhere."
    ));
    console.note(
        "Next",
        "At their next sign-in they set up a passkey or an authenticator app again.",
    );
    Ok(0)
}

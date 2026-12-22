//! `mfa:reset`: reset someone's two-step sign-in (W1.6, D-144). `mfa:check`:
//! find the admins without one (W8.3, D-169).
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
use laravel::str::Ulid;

use crate::activity::{self, Event};
use crate::models::{User, WithoutSecondStep};
use crate::{security, tenancy};

/// Reset the two-step sign-in of the person with this email address.
#[command("mfa:reset")]
pub async fn reset(
    /// Their email address.
    email: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let email = email.trim().to_lowercase();
    let Some(removed) = User::reset_two_step_by_operator(&email).await? else {
        console.error(format!("No account has the email address {email}."));
        return Ok(1);
    };

    let user_id = removed.user_id;
    let event = Event::TwoStepResetByOperator { removed };
    for company in tenancy::company_ids_for(user_id).await? {
        tenancy::within(company, async |tx| {
            activity::record(tx, company, None, &event).await
        })
        .await?;
    }
    security::record(security::Event::TwoStepResetByOperator { user: user_id }).await?;

    console.success(format!(
        "The two-step sign-in of {email} is reset, and they are signed out everywhere."
    ));
    console.note(
        "Next",
        "At their next sign-in they set up a passkey or an authenticator app again.",
    );
    Ok(0)
}

/// `mfa:check` (W8.3, D-169): list every admin account without a passkey or
/// an authenticator app, and end with 1 if there is one.
///
/// Nobody gets past their first sign-in without a second step, and nobody
/// can remove their last one (D-144), so these are people who never
/// finished signing in, or whose second step was reset.
#[command("mfa:check")]
pub async fn check(console: &mut Console) -> laravel::Result<u8> {
    let mut lacking = 0;
    let mut list = |console: &mut Console, place: &str, people: Vec<WithoutSecondStep>| {
        for WithoutSecondStep { name, email } in people {
            lacking += 1;
            console.error(format!("{place}: {name} ({email}) has no second step."));
        }
    };

    let companies = db::query!("SELECT id, name FROM console_companies() ORDER BY lower(name), id")
        .select()
        .await?;
    for row in &companies {
        let company = row.try_get::<Ulid>("id")?;
        let people = tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "SELECT u.name, u.email
                 FROM memberships m
                 JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
                 JOIN users u ON u.id = m.user_id
                 WHERE 'admin' = ANY (r.abilities) AND m.deactivated_at IS NULL
                   AND u.mfa_confirmed_at IS NULL
                   AND NOT EXISTS (SELECT 1 FROM passkeys p WHERE p.user_id = u.id)
                 ORDER BY lower(u.name), u.id"
            )
            .select_as::<WithoutSecondStep>()
            .await
        })
        .await?;
        list(console, &row.try_get::<String>("name")?, people);
    }
    list(
        console,
        "Our staff",
        User::staff_without_second_step().await?,
    );

    if lacking > 0 {
        console.error("They set one up at their next sign-in; until then they can do nothing.");
        return Ok(1);
    }
    console.success("Every admin and all our staff have a second step.");
    Ok(0)
}

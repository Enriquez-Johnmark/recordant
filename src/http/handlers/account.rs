//! The Account page (W1.7, D-141): a person's signed-in devices, signing out
//! the others, changing their password, and their two-step sign-in (W1.6,
//! D-144). The same page for company users and our staff; it shows nothing
//! of any company.
//!
//! Both actions ask for the current password, checked by `reentry::check`
//! rather than by the `current_password` rule, so a wrong one counts toward
//! the sign-in lockout as a wrong sign-in password does, the try that locks
//! the address signs this session out, and a right one starts the ten
//! minutes of a password re-entry (W1.9, D-143).

use laravel::auth::{Auth, Authenticated};
use laravel::crypt;
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::time::Timestamp;
use laravel::validation::{ValidRequest, invalid};
use serde::Serialize;

use crate::http::handlers::authenticator;
use crate::models::User;
use crate::passwords::{self, GoodPassword};
use crate::reentry::{self, Check};
use crate::security::{self, Event};
use crate::{mfa, recovery, sessions, single_sign_on};

/// New recovery codes, kept encrypted in the session for the one page view
/// that shows them.
const NEW_CODES: &str = "account.new_recovery_codes";

#[laravel::input]
#[validate(authenticated)]
pub struct ChangePassword {
    #[validate(required)]
    current_password: Password,
    #[validate(bail, required, password, confirmed, GoodPassword)]
    password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmPassword {
    #[validate(required)]
    current_password: Password,
}

/// One signed-in device. Session ids stay on the server: the page only
/// learns which row is this device.
#[derive(Serialize)]
struct Device {
    description: String,
    ip_address: Option<String>,
    last_active: String,
    this_device: bool,
}

/// One of the person's passkeys, as the page lists it (W1.6).
#[derive(Serialize)]
struct Passkey {
    id: Ulid,
    name: String,
    created_at: Timestamp,
    last_used_at: Option<Timestamp>,
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    session: Session,
    request: Request,
) -> laravel::Result<Page> {
    let devices = devices(&user, &session, &request).await?;
    let passkeys: Vec<Passkey> = crate::passkeys::of(user.id)
        .await?
        .into_iter()
        .map(|stored| Passkey {
            id: stored.id,
            name: stored.name,
            created_at: stored.created_at,
            last_used_at: stored.last_used_at,
        })
        .collect();

    // Shown once: the next view of the page no longer has them.
    let new_codes = match session.get::<String>(NEW_CODES) {
        Some(stored) => {
            session.forget(NEW_CODES);
            Some(crypt::decrypt::<Vec<String>>(&stored)?)
        }
        None => None,
    };

    Ok(inertia::render(
        "account/Show",
        props! {
            devices => devices,
            two_step => props! {
                app_since => user.mfa_confirmed_at,
                passkeys => passkeys,
                recovery_left => recovery::remaining(user.id).await?,
                recovery_total => recovery::COUNT,
                recovery_few => recovery::FEW,
            },
            sign_in_accounts => single_sign_on::accounts(user.id).await?,
            new_codes => new_codes,
            new_app => authenticator::pending(&session, &user)?,
        },
    ))
}

/// Ten new recovery codes in place of the old ones, behind a password
/// re-entry (D-144). The page shows them once.
pub async fn replace_recovery_codes(
    Authenticated(user): Authenticated<User>,
    session: Session,
) -> laravel::Result<Redirect> {
    let reentered = reentry::require(&session)?;

    let codes = recovery::replace(&reentered, user.id).await?;
    session.put(NEW_CODES, crypt::encrypt(&codes)?);
    security::record(Event::RecoveryCodesReplaced { user: user.id }).await?;

    inertia::flash(
        "status",
        "You have ten new recovery codes. Your old codes no longer work.",
    )?;
    Ok(redirect!(show))
}

pub async fn update_password(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    session: Session,
    form: ValidRequest<ChangePassword>,
) -> laravel::Result<Redirect> {
    let ip = form.request().ip().to_string();
    if let Check::Locked =
        reentry::check(&auth, &session, &user, &ip, &form.current_password).await?
    {
        return reentry::sign_out_locked(&auth).await;
    }
    if passwords::mentions_the_account(form.password.as_str(), Some(&user.email)) {
        invalid!(password => passwords::MENTIONS_THE_ACCOUNT);
    }

    // Signs out every other device and keeps this one (D-141).
    auth.update_password(&form.password).await?;
    security::record(Event::PasswordChanged { user: user.id }).await?;
    inertia::flash(
        "status",
        "Your password has been changed, and your other devices are signed out.",
    )?;
    Ok(redirect!(show))
}

pub async fn sign_out_other_devices(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    session: Session,
    form: ValidRequest<ConfirmPassword>,
) -> laravel::Result<Redirect> {
    let ip = form.request().ip().to_string();
    if let Check::Locked =
        reentry::check(&auth, &session, &user, &ip, &form.current_password).await?
    {
        return reentry::sign_out_locked(&auth).await;
    }

    // Storing the same password again with a new salt signs out every other
    // device and keeps this one, the framework's way to do it.
    auth.update_password(&form.current_password).await?;
    // Written after the change, which fails without its row (D-148).
    security::record(Event::OtherDevicesSignedOut { user: user.id }).await?;
    inertia::flash("status", "Your other devices are signed out.")?;
    Ok(redirect!(show))
}

/// The person's devices that are still signed in, this one first. Sessions
/// idle longer than the session lifetime are over, so they are left out.
/// With a driver that keeps no table (tests use memory), the list is this
/// device alone.
async fn devices(
    user: &User,
    session: &Session,
    request: &Request,
) -> laravel::Result<Vec<Device>> {
    let lifetime = i64::try_from(laravel::config().session.lifetime.as_secs()).unwrap_or(i64::MAX);
    let now = i64::try_from(mfa::now()).unwrap_or(i64::MAX);
    let since = now.saturating_sub(lifetime);
    let rows = db::query!(
        "SELECT id, ip_address, user_agent,
                to_char(last_activity AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS last_active
         FROM sessions
         WHERE user_id = {user.id} AND extract(epoch FROM last_activity) > {since}
         ORDER BY last_activity DESC, id"
    )
    .select()
    .await?;

    let current = session.id();
    let mut devices = Vec::with_capacity(rows.len() + 1);
    let mut found_this_device = false;
    for row in &rows {
        let this_device = row.try_get::<String>("id")? == current;
        found_this_device |= this_device;
        devices.push(Device {
            description: sessions::describe_device(
                row.try_get::<Option<String>>("user_agent")?
                    .as_deref()
                    .unwrap_or(""),
            ),
            ip_address: row.try_get("ip_address")?,
            last_active: row.try_get("last_active")?,
            this_device,
        });
    }
    if !found_this_device {
        devices.push(Device {
            description: sessions::describe_device(
                request
                    .headers()
                    .get("user-agent")
                    .and_then(|agent| agent.to_str().ok())
                    .unwrap_or(""),
            ),
            ip_address: Some(request.ip().to_string()),
            last_active: laravel::now()
                .timestamp()
                .strftime("%Y-%m-%dT%H:%M:%SZ")
                .to_string(),
            this_device: true,
        });
    }
    devices.sort_by_key(|device| !device.this_device);
    Ok(devices)
}

//! Our staff console (W1.1, F1.1, F1.13): create, suspend and reactivate
//! companies, and see what each uses. Only staff reach it (`RequireStaff`;
//! anyone else gets 404). It never shows document content (D-095): its
//! queries run through the console's database functions, whose role cannot
//! read a single column that holds any.

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::Serialize;

use crate::company_settings::{self, Correction, Record};
use crate::models::User;
use crate::search::watch;
use crate::security::{self, Event};
use crate::{invitations, leaving, reading, reentry};

const NOT_A_TIN: &str =
    "Enter the TIN as 9 digits, then the 3- or 5-digit branch code, for example 123-456-789-000.";
const NO_LETTER: &str = "Use at least one letter or digit in the name.";
const NAME_TAKEN: &str = "A company with this name already exists.";

/// One company as the console lists it: its own record, counts and sizes.
#[derive(Serialize, db::FromRow)]
pub struct CompanyRow {
    id: Ulid,
    name: String,
    legal_name: Option<String>,
    tin: Option<String>,
    status: String,
    suspended_at: Option<String>,
    created_at: String,
    members: i64,
    stored_bytes: i64,
    /// Read from pictures of them, in Manila's months (W4.3, W7.2).
    pages_this_month: i64,
    pages_last_month: i64,
    /// Until when the open invitation of the company's first admin works
    /// (W1.4, D-145); never the address.
    admin_invited_until: Option<String>,
    /// Whether that link has passed its 7 days, by the app's clock.
    admin_invitation_expired: bool,
    /// Until when its people can read its records, its contract having
    /// ended, and since when they are deleted (W7.3).
    readable_until: Option<String>,
    deleted_at: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewCompany {
    #[validate(required, max_length(200))]
    name: String,
    #[validate(required, max_length(200), label = "registered name")]
    legal_name: String,
    /// The BIR TIN as typed: dashes and spaces are dropped.
    #[serde(default)]
    #[validate(max_length(30))]
    tin: Option<String>,
}

pub async fn companies(_staff: Authenticated<User>) -> laravel::Result<Page> {
    let now = i64::try_from(crate::mfa::now()).unwrap_or(i64::MAX);
    let days = i32::try_from(leaving::DAYS).unwrap_or(i32::MAX);
    let (this, last) = (reading::month(0)?, reading::month(1)?);
    let companies = db::query!(
        "SELECT id, name, legal_name, tin, status,
                to_char(suspended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS suspended_at,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                members, stored_bytes,
                coalesce(t.pages, 0) AS pages_this_month, coalesce(l.pages, 0) AS pages_last_month,
                to_char(a.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS admin_invited_until,
                coalesce(a.expires_at <= to_timestamp({now}), false) AS admin_invitation_expired,
                to_char(leaving_at AT TIME ZONE 'UTC' + make_interval(days => {days}), 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS readable_until,
                to_char(deleted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS deleted_at
         FROM console_companies() c
         LEFT JOIN console_admin_invitations() a ON a.company_id = c.id
         LEFT JOIN console_pages_read({this}::text::date) t ON t.company_id = c.id
         LEFT JOIN console_pages_read({last}::text::date) l ON l.company_id = c.id
         ORDER BY lower(c.name), c.id"
    )
    .select_as::<CompanyRow>()
    .await?;

    Ok(inertia::render(
        "console/Companies",
        props! { companies => companies },
    ))
}

/// How search does (W4.7, D-205): counts alone, never what was looked for.
pub async fn search(_staff: Authenticated<User>) -> laravel::Result<Page> {
    let watched = watch::watched().await?;
    let (enough, most_text) = (watch::ENOUGH, watch::MOST_TEXT);
    Ok(inertia::render(
        "console/Search",
        props! { watched, enough, most_text },
    ))
}

pub async fn create_company(
    staff: Authenticated<User>,
    Valid(form): Valid<NewCompany>,
) -> laravel::Result<Redirect> {
    let tin = match form.tin.as_deref().map(tin_digits) {
        None | Some(Some(None)) => None,
        Some(Some(Some(digits))) => Some(digits),
        Some(None) => invalid!(
            tin => NOT_A_TIN
        ),
    };
    // `required` has refused blank fields already.
    let name = form.name.trim();
    let legal_name = form.legal_name.trim();
    let slug = str::slug(name);
    if slug.is_empty() {
        invalid!(name => NO_LETTER);
    }

    let id = str::ulid();
    let created: Option<bool> =
        db::query!("SELECT console_create_company({id}, {name}, {legal_name}, {tin}, {slug})")
            .scalar()
            .await?;
    if created != Some(true) {
        invalid!(name => NAME_TAKEN);
    }

    // Each console action answers an error without its row (W1.10, D-148).
    security::record(Event::CompanyCreated {
        staff: staff.id,
        company: id,
    })
    .await?;
    inertia::flash("status", format!("{name} was created."))?;
    Ok(Redirect::to("/console"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct CompanyRecord {
    #[validate(required, max_length(200))]
    name: String,
    #[validate(required, max_length(200))]
    legal_name: String,
    #[serde(default)]
    #[validate(max_length(30))]
    tin: Option<String>,
    /// The company's admins read it.
    #[validate(required, max_length(500))]
    reason: String,
}

/// Correct a company's name, registered name or TIN (D-264): only we can, so
/// that nobody of a company makes it look like another. It needs a password
/// re-entry.
pub async fn correct(
    staff: Authenticated<User>,
    session: Session,
    Params(company): Params<Ulid>,
    Valid(form): Valid<CompanyRecord>,
) -> laravel::Result<Redirect> {
    let to = Record {
        name: form.name.trim().to_owned(),
        legal_name: Some(form.legal_name.trim().to_owned()),
        tin: match form.tin.as_deref().map(tin_digits) {
            None | Some(Some(None)) => None,
            Some(Some(digits)) => digits,
            Some(None) => invalid!(tin => NOT_A_TIN),
        },
    };
    let slug = str::slug(&to.name);
    if slug.is_empty() {
        invalid!(name => NO_LETTER);
    }
    let reentered = reentry::require(&session)?;
    let reason = form.reason.trim();
    let said = match company_settings::correct(&reentered, company, &to, &slug, reason).await? {
        Correction::Taken => invalid!(name => NAME_TAKEN),
        Correction::Nothing => "Nothing was changed: the record says that already.",
        Correction::Done => {
            security::record(Event::CompanyCorrected {
                staff: staff.id,
                company,
            })
            .await?;
            "The company’s record is corrected. Its Activity log says what changed and why."
        }
    };
    inertia::flash("status", said)?;
    Ok(Redirect::to("/console"))
}

/// Suspending locks a whole company out, so it needs a password re-entry
/// (W1.9, D-143); reactivating does not.
pub async fn suspend(
    staff: Authenticated<User>,
    session: Session,
    Params(company): Params<Ulid>,
) -> laravel::Result<Redirect> {
    reentry::require(&session)?;
    set_status(&staff, company, "suspended").await
}

pub async fn reactivate(
    staff: Authenticated<User>,
    Params(company): Params<Ulid>,
) -> laravel::Result<Redirect> {
    set_status(&staff, company, "active").await
}

async fn set_status(staff: &User, company: Ulid, status: &str) -> laravel::Result<Redirect> {
    let found: Option<bool> = db::query!("SELECT console_set_company_status({company}, {status})")
        .scalar()
        .await?;
    if found != Some(true) {
        laravel::abort!(404);
    }

    let staff = staff.id;
    security::record(if status == "active" {
        Event::CompanyReactivated { staff, company }
    } else {
        Event::CompanySuspended { staff, company }
    })
    .await?;
    inertia::flash(
        "status",
        if status == "active" {
            "The company is active again. Its people can sign in."
        } else {
            "The company is suspended. Its people cannot sign in; its records are kept."
        },
    )?;
    Ok(Redirect::to("/console"))
}

/// The end of a company's contract (W7.3, D-200): nobody can change its
/// records any more, and in 30 days they are deleted, so it needs a password
/// re-entry. Taking it back does not.
pub async fn end_contract(
    staff: Authenticated<User>,
    session: Session,
    Params(company): Params<Ulid>,
) -> laravel::Result<Redirect> {
    reentry::require(&session)?;
    set_leaving(&staff, company, true).await
}

pub async fn continue_contract(
    staff: Authenticated<User>,
    Params(company): Params<Ulid>,
) -> laravel::Result<Redirect> {
    set_leaving(&staff, company, false).await
}

async fn set_leaving(staff: &User, company: Ulid, ends: bool) -> laravel::Result<Redirect> {
    if !leaving::set(company, ends).await? {
        laravel::abort!(404);
    }
    let staff = staff.id;
    security::record(if ends {
        Event::ContractEnded { staff, company }
    } else {
        Event::ContractContinued { staff, company }
    })
    .await?;
    inertia::flash(
        "status",
        if ends {
            "The contract has ended. The company's people can read and download its records for 30 days, and change nothing."
        } else {
            "The contract goes on. The company's people can work as before."
        },
    )?;
    Ok(Redirect::to("/console"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct FirstAdmin {
    #[validate(required, max_length(255))]
    name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    email: String,
}

/// Invite a new company's first admin (W1.4, D-145). It gives a stranger
/// the keys to a company, so it needs a password re-entry.
pub async fn invite_admin(
    staff: Authenticated<User>,
    session: Session,
    Params(company): Params<Ulid>,
    Valid(form): Valid<FirstAdmin>,
) -> laravel::Result<Redirect> {
    let reentered = reentry::require(&session)?;
    let email = form.email.trim();
    let sent =
        invitations::invite_first_admin(&reentered, company, staff.id, email, form.name.trim())
            .await?;
    if !sent {
        invalid!(email => "This company already has members or an invitation waiting.");
    }

    security::record(Event::FirstAdminInvited {
        staff: staff.id,
        company,
    })
    .await?;
    inertia::flash("status", "Invitation sent.")?;
    Ok(Redirect::to("/console"))
}

pub async fn resend_admin(
    staff: Authenticated<User>,
    session: Session,
    Params(company): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let reentered = reentry::require(&session)?;
    invitations::resend_first_admin(&reentered, company, staff.id).await?;
    security::record(Event::FirstAdminInvitationResent {
        staff: staff.id,
        company,
    })
    .await?;

    inertia::flash(
        "status",
        "Invitation sent again. The earlier link no longer works.",
    )?;
    Ok(Redirect::to("/console"))
}

pub async fn cancel_admin(
    staff: Authenticated<User>,
    Params(company): Params<Ulid>,
) -> laravel::Result<Redirect> {
    invitations::cancel_first_admin(company, staff.id).await?;
    security::record(Event::FirstAdminInvitationCancelled {
        staff: staff.id,
        company,
    })
    .await?;

    inertia::flash("status", "Invitation cancelled. Its link no longer works.")?;
    Ok(Redirect::to("/console"))
}

/// A typed TIN as digits: `None` when it is not a valid TIN, `Some(None)`
/// when it is blank.
fn tin_digits(typed: &str) -> Option<Option<String>> {
    let digits: String = typed.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
    if digits.is_empty() {
        return Some(None);
    }
    let valid = digits.chars().all(|c| c.is_ascii_digit()) && matches!(digits.len(), 9 | 12 | 14);
    valid.then_some(Some(digits))
}

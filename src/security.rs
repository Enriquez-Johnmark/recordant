//! Our Security log's writer (W1.10, W2.4, D-147, D-148).
//!
//! Sign-ins, two-step changes, passwords, refused access, company switches
//! and our staff's actions go to a log of our own, apart from any company's
//! Activity log: the app may add to it but never read, change or delete it
//! (database/sql/0018_security_log.sql). Each row is one of the [`Event`]s
//! below and holds ids, a fixed event name and a fixed [`Reason`] only,
//! never an email address, a name or anything typed. Semgrep refuses any
//! other insert into it.
//!
//! During a request each row also records where the request came from: the
//! `remember_origin` middleware keeps the IP address and device in the
//! request's context, out of log lines, and [`record`] reads them from
//! there, so code without the request (the ability check) needs nothing
//! passed down. A console command has no origin.
//!
//! What to do when a row cannot be written (D-148): an action that changes
//! something, or starts a session, fails with the error ([`record`]); a
//! refusal stays a refusal and a sign-out still signs out, and the failed
//! write is reported ([`record_or_report`]). Named ops staff read the log
//! with a database query.

use aws_sdk_s3::types::ChecksumAlgorithm;
use laravel::context;
use laravel::db;
use laravel::str::{self, Ulid};

use crate::abilities::Ability;
use crate::access::Level;
use crate::activity::Origin;
use crate::chain::Break;
use crate::sessions;
use crate::single_sign_on::Provider;
use crate::storage::{Storage, s3_error};

/// The context key for the request's origin; hidden, so log lines do not
/// carry the IP address.
const ORIGIN: &str = "security.origin";

/// How a second step was passed or tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Factor {
    App,
    Passkey,
    RecoveryCode,
}

impl Factor {
    const fn name(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Passkey => "passkey",
            Self::RecoveryCode => "recovery_code",
        }
    }
}

/// Why a step failed, was refused or ended: a fixed list, never typed text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The password was wrong, or the address has no account.
    WrongPassword,
    /// The code, passkey or recovery code was wrong.
    WrongCode,
    /// The address is locked after repeated failures (W1.3).
    Locked,
    /// The person's companies are all suspended (W1.1).
    CompanySuspended,
    /// The person is deactivated in every company of theirs (W7.1).
    Deactivated,
    /// The person's companies all require another way of signing in (W15.8).
    SingleSignOn,
    /// Nobody here has the address of this Google or Microsoft account.
    NoAccount,
    /// Its provider has not confirmed its address.
    UnconfirmedAddress,
    /// The person signs in with another account of the same provider.
    AnotherAccount,
    /// Our staff sign in with their password alone.
    Staff,
    /// The person's role lacks this ability (W1.8).
    Missing(Ability),
    /// The person can View the Folder but does not hold this level (W2.7).
    FolderLevel(Level),
    /// Someone who is not our staff asked for the staff console.
    NotStaff,
    /// Someone of our staff asked for a company's page without being let in,
    /// or for one support access does not open (W9.1).
    NotLetIn,
    /// Someone of our staff tried to change something of a company's.
    ReadOnly,
    /// The connection was not made for this (W15.1).
    NotInScope,
    /// A tab still on another company (W1.5).
    OtherCompanyTab,
    /// The person signed out.
    SignedOut,
    /// The company's idle time passed (W1.7).
    Idle,
    /// Twelve hours since sign-in (W1.7).
    TwelveHours,
    /// Why a company's hash chain does not hold (W5.1).
    Chain(Break),
}

impl Reason {
    fn name(self) -> String {
        match self {
            Self::WrongPassword => "wrong_password".to_owned(),
            Self::WrongCode => "wrong_code".to_owned(),
            Self::Locked => "locked".to_owned(),
            Self::CompanySuspended => "company_suspended".to_owned(),
            Self::Deactivated => "deactivated".to_owned(),
            Self::SingleSignOn => "single_sign_on".to_owned(),
            Self::NoAccount => "no_account".to_owned(),
            Self::UnconfirmedAddress => "unconfirmed_address".to_owned(),
            Self::AnotherAccount => "another_account".to_owned(),
            Self::Staff => "staff".to_owned(),
            Self::Missing(ability) => format!("ability:{}", ability.name()),
            Self::FolderLevel(level) => format!("folder:{}", level.name()),
            Self::NotStaff => "not_staff".to_owned(),
            Self::NotLetIn => "not_let_in".to_owned(),
            Self::ReadOnly => "read_only".to_owned(),
            Self::NotInScope => "not_in_scope".to_owned(),
            Self::OtherCompanyTab => "other_company_tab".to_owned(),
            Self::SignedOut => "signed_out".to_owned(),
            Self::Idle => "idle".to_owned(),
            Self::TwelveHours => "twelve_hours".to_owned(),
            Self::Chain(why) => format!("chain:{}", why.name()),
        }
    }
}

/// One security event (D-148).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    // Sign-in.
    /// The password step passed.
    PasswordAccepted {
        user: i64,
    },
    /// The password step was refused; `user` when the address has an
    /// account. The typed address is never kept.
    PasswordRefused {
        user: Option<i64>,
        reason: Reason,
    },
    /// A Google or Microsoft account took the place of the password (W15.8).
    AccountAccepted {
        user: i64,
        provider: Provider,
    },
    /// One was refused; `user` when we know whose it would be.
    AccountRefused {
        user: Option<i64>,
        provider: Provider,
        reason: Reason,
    },
    /// The person no longer signs in with theirs.
    AccountRemoved {
        user: i64,
        provider: Provider,
    },
    /// Repeated failures locked the address; `user` when it has an account.
    SignInLocked {
        user: Option<i64>,
    },
    /// A second step passed.
    SecondStepPassed {
        user: i64,
        factor: Factor,
    },
    /// A second step was refused.
    SecondStepRefused {
        user: i64,
        factor: Factor,
        reason: Reason,
    },
    /// The session started: written before it does.
    SignedIn {
        user: i64,
    },
    /// The session ended: signed out, idle, twelve hours, or a lock from a
    /// wrong re-entry or switch step.
    SignedOut {
        user: i64,
        reason: Reason,
    },
    /// The person signed out their other devices (W1.7).
    OtherDevicesSignedOut {
        user: i64,
    },

    // Two-step sign-in (W1.6).
    AppSetUp {
        user: i64,
    },
    AppReplaced {
        user: i64,
    },
    AppRemoved {
        user: i64,
    },
    PasskeyAdded {
        user: i64,
    },
    PasskeyRemoved {
        user: i64,
    },
    RecoveryCodesReplaced {
        user: i64,
    },
    /// A company admin reset a member's two-step sign-in.
    TwoStepResetByAdmin {
        admin: i64,
        member: i64,
        company: Ulid,
    },
    /// We let a company's people sign in with a password again (W15.8).
    PasswordsAllowed {
        company: Ulid,
    },
    /// Our operator exported every record of a company (`company:export`, W7.3).
    CompanyExported {
        company: Ulid,
    },
    /// A company admin asked for an export of every record of it (W9.6).
    CompanyExportAsked {
        admin: i64,
        company: Ulid,
    },
    /// Our operator reset someone's two-step sign-in (`mfa:reset`).
    TwoStepResetByOperator {
        user: i64,
    },

    // Passwords (W1.3, W1.9).
    PasswordChanged {
        user: i64,
    },
    /// A reset link was asked for; `user` when the address has an account.
    PasswordResetRequested {
        user: Option<i64>,
    },
    PasswordReset {
        user: i64,
    },
    /// Ten wrong passwords at re-entry locked the address.
    ReentryLocked {
        user: i64,
    },

    // Refused access.
    /// A request was refused: a missing ability (with the company), the
    /// staff console for someone else, or a tab on another company.
    AccessRefused {
        user: i64,
        company: Option<Ulid>,
        reason: Reason,
    },

    // Companies (W1.5).
    Switched {
        user: i64,
        from: Ulid,
        to: Ulid,
    },
    SwitchRefused {
        user: i64,
        from: Ulid,
        to: Ulid,
        reason: Reason,
    },
    /// The company the person was working in became unavailable, and they
    /// were moved to another.
    MovedOffUnavailable {
        user: i64,
        from: Ulid,
        to: Ulid,
    },

    // The Activity log's hash chain (W5.1, D-161).
    /// A check found a company's chain broken. Which entry it is, the
    /// command says; the row holds the company and why.
    ActivityChainBroken {
        company: Ulid,
        reason: Reason,
    },

    /// Rows of this log past their 2 years were deleted (W5.5, D-168).
    OldRowsForgotten,

    /// `restore:finish` ran for a company after a restore from backup, and
    /// deleted again what had come back (W7.4, D-199).
    RestoreFinished {
        company: Ulid,
    },

    /// Every record of a company that had left was deleted (W7.3, D-200).
    CompanyDeleted {
        company: Ulid,
    },

    // Our staff (W1.1, W1.4).
    CompanyCreated {
        staff: i64,
        company: Ulid,
    },
    CompanySuspended {
        staff: i64,
        company: Ulid,
    },
    CompanyReactivated {
        staff: i64,
        company: Ulid,
    },
    /// The end of a company's contract, and taking it back (W7.3, D-200).
    ContractEnded {
        staff: i64,
        company: Ulid,
    },
    ContractContinued {
        staff: i64,
        company: Ulid,
    },
    /// The company's name, registered name or TIN, corrected (D-264).
    CompanyCorrected {
        staff: i64,
        company: Ulid,
    },
    FirstAdminInvited {
        staff: i64,
        company: Ulid,
    },
    /// Support access (W9.1, D-234): asked for, given by an admin or, in an
    /// emergency, by a second one of us, used and ended.
    SupportAsked {
        staff: i64,
        company: Ulid,
    },
    SupportApproved {
        admin: i64,
        company: Ulid,
    },
    SupportEmergency {
        staff: i64,
        of: i64,
        company: Ulid,
    },
    SupportEntered {
        staff: i64,
        company: Ulid,
    },
    SupportEnded {
        by: i64,
        company: Ulid,
    },
    FirstAdminInvitationResent {
        staff: i64,
        company: Ulid,
    },
    FirstAdminInvitationCancelled {
        staff: i64,
        company: Ulid,
    },
    /// One of us published a version of an industry pack (W13.1, D-238):
    /// which one is in `pack_versions`, with the same person and moment.
    PackPublished {
        staff: i64,
    },
    /// A pack is no longer offered to companies, or is again.
    PackWithdrawn {
        staff: i64,
    },
    PackOffered {
        staff: i64,
    },
    /// `staff:create` made a staff account.
    StaffCreated {
        staff: i64,
    },
}

/// An event as the log stores it.
struct Row {
    event: String,
    actor: Option<i64>,
    subject_user: Option<i64>,
    company: Option<Ulid>,
    other_company: Option<Ulid>,
    reason: Option<Reason>,
}

impl Row {
    fn new(event: impl Into<String>, actor: Option<i64>) -> Self {
        Self {
            event: event.into(),
            actor,
            subject_user: None,
            company: None,
            other_company: None,
            reason: None,
        }
    }

    const fn company(mut self, company: Option<Ulid>) -> Self {
        self.company = company;
        self
    }

    const fn reason(mut self, reason: Reason) -> Self {
        self.reason = Some(reason);
        self
    }
}

impl Event {
    fn row(self) -> Row {
        match self {
            Self::PasswordAccepted { user } => Row::new("sign_in.password_accepted", Some(user)),
            Self::PasswordRefused { user, reason } => {
                Row::new("sign_in.password_refused", user).reason(reason)
            }
            Self::AccountAccepted { user, provider } => Row::new(
                format!("sign_in.account_accepted.{}", provider.name()),
                Some(user),
            ),
            Self::AccountRefused {
                user,
                provider,
                reason,
            } => Row::new(format!("sign_in.account_refused.{}", provider.name()), user)
                .reason(reason),
            Self::AccountRemoved { user, provider } => Row::new(
                format!("sign_in.account_removed.{}", provider.name()),
                Some(user),
            ),
            Self::SignInLocked { user } => Row::new("sign_in.locked", user).reason(Reason::Locked),
            Self::SecondStepPassed { user, factor } => Row::new(
                format!("sign_in.second_step_passed.{}", factor.name()),
                Some(user),
            ),
            Self::SecondStepRefused {
                user,
                factor,
                reason,
            } => Row::new(
                format!("sign_in.second_step_refused.{}", factor.name()),
                Some(user),
            )
            .reason(reason),
            Self::SignedIn { user } => Row::new("sign_in.completed", Some(user)),
            Self::SignedOut { user, reason } => {
                Row::new("session.ended", Some(user)).reason(reason)
            }
            Self::OtherDevicesSignedOut { user } => {
                Row::new("session.others_signed_out", Some(user))
            }
            Self::AppSetUp { user } => Row::new("two_step.app_set_up", Some(user)),
            Self::AppReplaced { user } => Row::new("two_step.app_replaced", Some(user)),
            Self::AppRemoved { user } => Row::new("two_step.app_removed", Some(user)),
            Self::PasskeyAdded { user } => Row::new("two_step.passkey_added", Some(user)),
            Self::PasskeyRemoved { user } => Row::new("two_step.passkey_removed", Some(user)),
            Self::RecoveryCodesReplaced { user } => {
                Row::new("two_step.recovery_codes_replaced", Some(user))
            }
            Self::TwoStepResetByAdmin {
                admin,
                member,
                company,
            } => Row {
                subject_user: Some(member),
                ..Row::new("two_step.reset_by_admin", Some(admin)).company(Some(company))
            },
            Self::PasswordsAllowed { company } => {
                Row::new("company.passwords_allowed", None).company(Some(company))
            }
            Self::CompanyExported { company } => {
                Row::new("company.exported", None).company(Some(company))
            }
            Self::CompanyExportAsked { admin, company } => {
                Row::new("company.export_asked", Some(admin)).company(Some(company))
            }
            Self::TwoStepResetByOperator { user } => Row {
                subject_user: Some(user),
                ..Row::new("two_step.reset_by_operator", None)
            },
            Self::PasswordChanged { user } => Row::new("password.changed", Some(user)),
            Self::PasswordResetRequested { user } => Row::new("password.reset_requested", user),
            Self::PasswordReset { user } => Row::new("password.reset", Some(user)),
            Self::ReentryLocked { user } => {
                Row::new("reentry.locked", Some(user)).reason(Reason::Locked)
            }
            Self::AccessRefused {
                user,
                company,
                reason,
            } => Row::new("access.refused", Some(user))
                .company(company)
                .reason(reason),
            Self::Switched { user, from, to } => Row {
                other_company: Some(from),
                ..Row::new("company.switched", Some(user)).company(Some(to))
            },
            Self::SwitchRefused {
                user,
                from,
                to,
                reason,
            } => Row {
                other_company: Some(from),
                ..Row::new("company.switch_refused", Some(user))
                    .company(Some(to))
                    .reason(reason)
            },
            Self::MovedOffUnavailable { user, from, to } => Row {
                other_company: Some(from),
                ..Row::new("company.moved_off_unavailable", Some(user)).company(Some(to))
            },
            Self::ActivityChainBroken { company, reason } => {
                Row::new("activity_chain.broken", None)
                    .company(Some(company))
                    .reason(reason)
            }
            Self::OldRowsForgotten => Row::new("security_log.old_rows_deleted", None),
            Self::RestoreFinished { company } => {
                Row::new("restore.finished", None).company(Some(company))
            }
            Self::CompanyDeleted { company } => {
                Row::new("company.deleted", None).company(Some(company))
            }
            Self::SupportAsked { staff, company } => {
                Row::new("support.asked", Some(staff)).company(Some(company))
            }
            Self::SupportApproved { admin, company } => {
                Row::new("support.approved", Some(admin)).company(Some(company))
            }
            Self::SupportEmergency { staff, of, company } => Row {
                subject_user: Some(of),
                ..Row::new("support.emergency", Some(staff)).company(Some(company))
            },
            Self::SupportEntered { staff, company } => {
                Row::new("support.entered", Some(staff)).company(Some(company))
            }
            Self::SupportEnded { by, company } => {
                Row::new("support.ended", Some(by)).company(Some(company))
            }
            Self::ContractEnded { staff, company } => {
                Row::new("console.contract_ended", Some(staff)).company(Some(company))
            }
            Self::ContractContinued { staff, company } => {
                Row::new("console.contract_continued", Some(staff)).company(Some(company))
            }
            Self::CompanyCorrected { staff, company } => {
                Row::new("console.company_corrected", Some(staff)).company(Some(company))
            }
            Self::CompanyCreated { staff, company } => {
                Row::new("console.company_created", Some(staff)).company(Some(company))
            }
            Self::CompanySuspended { staff, company } => {
                Row::new("console.company_suspended", Some(staff)).company(Some(company))
            }
            Self::CompanyReactivated { staff, company } => {
                Row::new("console.company_reactivated", Some(staff)).company(Some(company))
            }
            Self::FirstAdminInvited { staff, company } => {
                Row::new("console.first_admin_invited", Some(staff)).company(Some(company))
            }
            Self::FirstAdminInvitationResent { staff, company } => {
                Row::new("console.first_admin_invitation_resent", Some(staff))
                    .company(Some(company))
            }
            Self::FirstAdminInvitationCancelled { staff, company } => {
                Row::new("console.first_admin_invitation_cancelled", Some(staff))
                    .company(Some(company))
            }
            Self::PackPublished { staff } => Row::new("console.pack_published", Some(staff)),
            Self::PackWithdrawn { staff } => Row::new("console.pack_withdrawn", Some(staff)),
            Self::PackOffered { staff } => Row::new("console.pack_offered", Some(staff)),
            Self::StaffCreated { staff } => Row {
                subject_user: Some(staff),
                ..Row::new("console.staff_created", None)
            },
        }
    }
}

/// Keep where the current request came from, for every row written while
/// it runs. Called by the `remember_origin` middleware, and by tests.
pub fn remember(origin: &Origin) {
    context::add_hidden(ORIGIN, origin);
}

/// The device the current request came from, as [`Origin`] describes it.
pub(crate) fn device() -> String {
    context::get_hidden::<Origin>(ORIGIN).map_or_else(
        || sessions::describe_device(""),
        |origin| origin.device().to_owned(),
    )
}

/// Add `event` to the Security log. Call it outside any transaction: a
/// query inside one joins it, so a rollback would take the row along. A
/// check inside a company's transaction logs its refusal after the rollback,
/// as `abilities::within_requiring` does.
///
/// # Errors
///
/// Returns the database's error: an action that changes something, or
/// starts a session, must not go ahead without its row (D-148).
pub async fn record(event: Event) -> laravel::Result<()> {
    let Row {
        event,
        actor,
        subject_user,
        company,
        other_company,
        reason,
    } = event.row();
    let id = str::ulid();
    let origin = context::get_hidden::<Origin>(ORIGIN);
    let ip = origin.as_ref().map(|origin| origin.ip().to_string());
    let device = origin.as_ref().map(Origin::device);
    let reason = reason.map(Reason::name);
    db::query!(
        "SELECT security_add({id}, {event}, {actor}, {subject_user}, {company}, {other_company},
                             {reason}, {ip}::inet, {device})"
    )
    .statement()
    .await?;
    Ok(())
}

/// Delete the rows past their 2 years, and say how many went (W5.5, D-168).
/// The period is the database's: see 0042.
///
/// # Errors
///
/// Returns the query's error.
pub async fn forget_old() -> laravel::Result<i64> {
    let gone: Option<i64> = db::query!("SELECT forget_old_security_rows()")
        .scalar()
        .await?;
    Ok(gone.unwrap_or(0))
}

#[derive(db::FromRow)]
struct Due {
    id: String,
    content: String,
}

/// Keep a copy of every row that has none yet outside the database, and say
/// how many there were (W5.5, D-102, D-198). One file for up to a thousand
/// rows, a line for each. After a failure a row may be in two files.
///
/// # Errors
///
/// Returns the database's or the storage's error; what has no copy then
/// gets one from the next run.
pub async fn copy_outside(storage: &Storage) -> laravel::Result<usize> {
    let mut copied = 0;
    loop {
        let rows = db::query!("SELECT id, content FROM security_rows_to_copy()")
            .select_as::<Due>()
            .await?;
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
            return Ok(copied);
        };
        let day = laravel::now().timestamp().strftime("%Y-%m-%d");
        let name = format!("{day}/{}-{}.jsonl", first.id, last.id);
        let lines: String = rows
            .iter()
            .map(|row| format!("{}\n", row.content))
            .collect();
        storage
            .security()?
            .put_object()
            .bucket(&storage.security_bucket)
            .key(name)
            .content_type("application/x-ndjson")
            .checksum_algorithm(ChecksumAlgorithm::Sha256)
            .body(lines.into_bytes().into())
            .send()
            .await
            .map_err(s3_error)?;
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        let ids = ids.join(",");
        db::query!("SELECT security_rows_copied({ids})")
            .statement()
            .await?;
        copied += rows.len();
    }
}

/// Add an event whose outcome must stand whether or not it is logged: a
/// refusal stays a refusal, and a sign-out still signs out. A row that
/// cannot be written is reported, not returned (D-148).
pub async fn record_or_report(event: Event) {
    if let Err(error) = record(event).await {
        laravel::report(error);
    }
}

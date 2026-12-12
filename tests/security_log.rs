//! W2.4 (D-147): our Security log. The app adds rows through its one writer,
//! with or without a company, but cannot read, change or delete them; the
//! owner cannot change or delete them either. Rows hold ids only.

use std::net::{IpAddr, Ipv4Addr};

use app::abilities::Ability;
use app::activity::Origin;
use app::security::{self, Event, Factor, Reason};
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;

const CHROME_ON_WINDOWS: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// A row as stored, without its id and time.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Stored {
    event: String,
    actor: Option<i64>,
    subject_user: Option<i64>,
    company: Option<Ulid>,
    other_company: Option<Ulid>,
    reason: Option<String>,
    ip: Option<String>,
    device: Option<String>,
}

async fn rows() -> laravel::Result<Vec<Stored>> {
    let rows = db::query!(
        "SELECT event, actor_id, subject_user_id, company_id, other_company_id, reason,
                host(ip) AS ip, device
         FROM security_log"
    )
    .select()
    .await?;
    let mut stored = rows
        .iter()
        .map(|row| {
            Ok(Stored {
                event: row.try_get("event")?,
                actor: row.try_get("actor_id")?,
                subject_user: row.try_get("subject_user_id")?,
                company: row.try_get("company_id")?,
                other_company: row.try_get("other_company_id")?,
                reason: row.try_get("reason")?,
                ip: row.try_get("ip")?,
                device: row.try_get("device")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    stored.sort();
    Ok(stored)
}

/// What one event should store: its name, who, about whom, the company,
/// the other company and the reason.
type Expected = (
    &'static str,
    Option<i64>,
    Option<i64>,
    Option<Ulid>,
    Option<Ulid>,
    Option<&'static str>,
);

/// Every event, stored with its fixed name and reason and ids only (D-148).
#[laravel::test]
async fn each_event_is_stored_with_its_name_ids_and_reason(
    _app: Application,
) -> laravel::Result<()> {
    let luzon = fixtures::company("Luzon Freight", "luzon").await?;
    let visayas = fixtures::company("Visayas Freight", "visayas").await?;
    let rosa = fixtures::user("Rosa", "rosa@luzon.test").await?.id;
    let lea = fixtures::user("Lea", "lea@luzon.test").await?.id;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?.id;
    let (r, l, s) = (Some(rosa), Some(lea), Some(sam));
    let (a, b) = (Some(luzon), Some(visayas));
    let console = |name, event| -> (Event, Expected) { (event, (name, s, None, a, None, None)) };
    let own = |name, event| -> (Event, Expected) { (event, (name, r, None, None, None, None)) };

    let events: Vec<(Event, Expected)> = vec![
        own(
            "sign_in.password_accepted",
            Event::PasswordAccepted { user: rosa },
        ),
        (
            Event::PasswordRefused {
                user: None,
                reason: Reason::WrongPassword,
            },
            (
                "sign_in.password_refused",
                None,
                None,
                None,
                None,
                Some("wrong_password"),
            ),
        ),
        (
            Event::PasswordRefused {
                user: r,
                reason: Reason::RateLimited,
            },
            (
                "sign_in.password_refused",
                r,
                None,
                None,
                None,
                Some("rate_limited"),
            ),
        ),
        (
            Event::PasswordRefused {
                user: r,
                reason: Reason::CompanySuspended,
            },
            (
                "sign_in.password_refused",
                r,
                None,
                None,
                None,
                Some("company_suspended"),
            ),
        ),
        (
            Event::SignInLocked { user: None },
            ("sign_in.locked", None, None, None, None, Some("locked")),
        ),
        own(
            "sign_in.second_step_passed.app",
            Event::SecondStepPassed {
                user: rosa,
                factor: Factor::App,
            },
        ),
        own(
            "sign_in.second_step_passed.recovery_code",
            Event::SecondStepPassed {
                user: rosa,
                factor: Factor::RecoveryCode,
            },
        ),
        (
            Event::SecondStepRefused {
                user: rosa,
                factor: Factor::Passkey,
                reason: Reason::WrongCode,
            },
            (
                "sign_in.second_step_refused.passkey",
                r,
                None,
                None,
                None,
                Some("wrong_code"),
            ),
        ),
        own("sign_in.completed", Event::SignedIn { user: rosa }),
        (
            Event::SignedOut {
                user: rosa,
                reason: Reason::SignedOut,
            },
            ("session.ended", r, None, None, None, Some("signed_out")),
        ),
        (
            Event::SignedOut {
                user: rosa,
                reason: Reason::Idle,
            },
            ("session.ended", r, None, None, None, Some("idle")),
        ),
        (
            Event::SignedOut {
                user: rosa,
                reason: Reason::TwelveHours,
            },
            ("session.ended", r, None, None, None, Some("twelve_hours")),
        ),
        own(
            "session.others_signed_out",
            Event::OtherDevicesSignedOut { user: rosa },
        ),
        own("two_step.app_set_up", Event::AppSetUp { user: rosa }),
        own("two_step.app_replaced", Event::AppReplaced { user: rosa }),
        own("two_step.app_removed", Event::AppRemoved { user: rosa }),
        own("two_step.passkey_added", Event::PasskeyAdded { user: rosa }),
        own(
            "two_step.passkey_removed",
            Event::PasskeyRemoved { user: rosa },
        ),
        own(
            "two_step.recovery_codes_replaced",
            Event::RecoveryCodesReplaced { user: rosa },
        ),
        (
            Event::TwoStepResetByAdmin {
                admin: rosa,
                member: lea,
                company: luzon,
            },
            ("two_step.reset_by_admin", r, l, a, None, None),
        ),
        (
            Event::TwoStepResetByOperator { user: lea },
            ("two_step.reset_by_operator", None, l, None, None, None),
        ),
        own("password.changed", Event::PasswordChanged { user: rosa }),
        (
            Event::PasswordResetRequested { user: None },
            ("password.reset_requested", None, None, None, None, None),
        ),
        own("password.reset", Event::PasswordReset { user: rosa }),
        (
            Event::ReentryLocked { user: rosa },
            (
                "reentry.locked",
                r,
                None,
                None,
                None,
                Some("reentry_locked"),
            ),
        ),
        (
            Event::AccessRefused {
                user: rosa,
                company: a,
                reason: Reason::Missing(Ability::Admin),
            },
            ("access.refused", r, None, a, None, Some("ability:admin")),
        ),
        (
            Event::AccessRefused {
                user: rosa,
                company: None,
                reason: Reason::NotStaff,
            },
            ("access.refused", r, None, None, None, Some("not_staff")),
        ),
        (
            Event::AccessRefused {
                user: rosa,
                company: a,
                reason: Reason::OtherCompanyTab,
            },
            (
                "access.refused",
                r,
                None,
                a,
                None,
                Some("other_company_tab"),
            ),
        ),
        (
            Event::Switched {
                user: rosa,
                from: luzon,
                to: visayas,
            },
            ("company.switched", r, None, b, a, None),
        ),
        (
            Event::SwitchRefused {
                user: rosa,
                from: luzon,
                to: visayas,
                reason: Reason::Locked,
            },
            ("company.switch_refused", r, None, b, a, Some("locked")),
        ),
        (
            Event::MovedOffUnavailable {
                user: rosa,
                from: luzon,
                to: visayas,
            },
            ("company.moved_off_unavailable", r, None, b, a, None),
        ),
        console(
            "console.company_created",
            Event::CompanyCreated {
                staff: sam,
                company: luzon,
            },
        ),
        console(
            "console.company_suspended",
            Event::CompanySuspended {
                staff: sam,
                company: luzon,
            },
        ),
        console(
            "console.company_reactivated",
            Event::CompanyReactivated {
                staff: sam,
                company: luzon,
            },
        ),
        console(
            "console.first_admin_invited",
            Event::FirstAdminInvited {
                staff: sam,
                company: luzon,
            },
        ),
        console(
            "console.first_admin_invitation_resent",
            Event::FirstAdminInvitationResent {
                staff: sam,
                company: luzon,
            },
        ),
        console(
            "console.first_admin_invitation_cancelled",
            Event::FirstAdminInvitationCancelled {
                staff: sam,
                company: luzon,
            },
        ),
        (
            Event::StaffCreated { staff: sam },
            ("console.staff_created", None, s, None, None, None),
        ),
    ];
    let mut expected = Vec::new();
    for (event, (name, actor, subject_user, company, other_company, reason)) in events {
        security::record(event).await?;
        expected.push(Stored {
            event: name.to_owned(),
            actor,
            subject_user,
            company,
            other_company,
            reason: reason.map(str::to_owned),
            ip: None,
            device: None,
        });
    }
    expected.sort();
    // Outside a request (a console command, here) there is no origin.
    assert_eq!(rows().await?, expected);
    Ok(())
}

/// During a request every row records where it came from, kept in the
/// request's context by the middleware, so the writer needs nothing passed.
#[laravel::test]
async fn rows_written_in_a_request_record_where_it_came_from(
    _app: Application,
) -> laravel::Result<()> {
    let rosa = fixtures::user("Rosa", "rosa@luzon.test").await?.id;
    security::remember(&Origin::new(
        IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7)),
        CHROME_ON_WINDOWS,
    ));
    security::record(Event::PasswordAccepted { user: rosa }).await?;
    let stored = rows().await?;
    assert_eq!(
        stored
            .iter()
            .map(|row| (row.ip.as_deref(), row.device.as_deref()))
            .collect::<Vec<_>>(),
        [(Some("203.0.113.7"), Some("Chrome on Windows"))]
    );
    Ok(())
}

#[laravel::test]
async fn the_app_adds_rows_but_cannot_read_change_or_delete_them(
    _app: Application,
) -> laravel::Result<()> {
    let luzon = fixtures::company("Luzon Freight", "luzon").await?;
    let rosa = fixtures::user("Rosa", "rosa@luzon.test").await?;
    let as_app = async |sql: &'static str| {
        db::transaction(async |tx| {
            tx.query("SET LOCAL ROLE recordant_app").statement().await?;
            tx.query(sql).unprepared().await
        })
        .await
    };
    let user = rosa.id;

    // The app adds a row with no company set, and inside a company's
    // transaction.
    let id = str::ulid();
    db::transaction(async |tx| {
        tx.query("SET LOCAL ROLE recordant_app").statement().await?;
        db::query!(
            tx,
            "SELECT security_add({id}, 'sign_in.completed', {user}, NULL, NULL, NULL, NULL, NULL, NULL)"
        )
        .statement()
        .await
    })
    .await?;
    let id = str::ulid();
    tenancy::within(luzon, async |tx| {
        db::query!(
            tx,
            "SELECT security_add({id}, 'sign_in.completed', {user}, NULL, {luzon}, NULL, NULL, NULL, NULL)"
        )
        .statement()
        .await
    })
    .await?;
    let count: Option<i64> = db::query!("SELECT count(*) FROM security_log")
        .scalar()
        .await?;
    assert_eq!(count, Some(2));

    // It cannot read, change or delete them.
    for sql in [
        "SELECT event FROM security_log",
        "UPDATE security_log SET event = 'x'",
        "DELETE FROM security_log",
        "TRUNCATE security_log",
    ] {
        refused(
            as_app(sql).await,
            "permission denied for table security_log",
        );
    }
    // Nor may the owner change or delete them.
    for (sql, op) in [
        ("UPDATE security_log SET event = 'x'", "UPDATE"),
        ("DELETE FROM security_log", "DELETE"),
        ("TRUNCATE security_log", "TRUNCATE"),
    ] {
        let result = db::transaction(async |tx| tx.query(sql).unprepared().await).await;
        refused(
            result,
            &format!("security_log is write-once: {op} is not allowed"),
        );
    }

    // Typed text cannot arrive as an event name or a reason.
    for (event, reason, check) in [
        ("rosa@luzon.test", None, "security_log_event_is_a_name"),
        (
            "sign_in.password_refused",
            Some("Rosa typed this"),
            "security_log_reason_check",
        ),
    ] {
        let id = str::ulid();
        let result = db::query!(
            "SELECT security_add({id}, {event}, NULL, NULL, NULL, NULL, {reason}, NULL, NULL)"
        )
        .statement()
        .await;
        refused(result, check);
    }
    Ok(())
}

fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    match result {
        Ok(value) => panic!("expected a refusal ({reason}), but it succeeded: {value:?}"),
        Err(error) => {
            let message = format!("{error:#}");
            assert!(
                message.contains(reason),
                "expected a refusal containing {reason:?}, got: {message}"
            );
        }
    }
}

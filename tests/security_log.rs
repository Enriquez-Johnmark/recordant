//! W2.4 (D-147): our Security log. The app adds rows through its one writer,
//! with or without a company, but cannot read, change or delete them; the
//! owner cannot change or delete them either. Rows hold ids only.

use std::net::{IpAddr, Ipv4Addr};

use app::activity::Origin;
use app::security::{self, Event};
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;

const CHROME_ON_WINDOWS: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// The rows as stored: event, actor, company, other company, IP, device.
type Row = (
    String,
    Option<i64>,
    Option<Ulid>,
    Option<Ulid>,
    Option<String>,
    Option<String>,
);

async fn rows() -> laravel::Result<Vec<Row>> {
    let rows = db::query!(
        "SELECT event, actor_id, company_id, other_company_id, host(ip) AS ip, device
         FROM security_log ORDER BY event"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            Ok((
                row.try_get("event")?,
                row.try_get("actor_id")?,
                row.try_get("company_id")?,
                row.try_get("other_company_id")?,
                row.try_get("ip")?,
                row.try_get("device")?,
            ))
        })
        .collect()
}

#[laravel::test]
async fn the_writer_records_events_with_ids_and_where_they_came_from(
    _app: Application,
) -> laravel::Result<()> {
    let luzon = fixtures::company("Luzon Freight", "luzon").await?;
    let visayas = fixtures::company("Visayas Freight", "visayas").await?;
    let rosa = fixtures::user("Rosa", "rosa@luzon.test").await?;
    let origin = Origin::new(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7)), CHROME_ON_WINDOWS);

    security::record(
        Event::Switched {
            user: rosa.id,
            from: luzon,
            to: visayas,
        },
        Some(&origin),
    )
    .await?;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let r = Some(rosa.id);
    let staff = Some(sam.id);
    // The rest without a request: an address with no account, before any
    // company is chosen, has no one and no company.
    let others = [
        (
            Event::SignInLocked { user: None },
            "sign_in.locked",
            None,
            None,
            None,
        ),
        (
            Event::SignInLocked { user: r },
            "sign_in.locked",
            r,
            None,
            None,
        ),
        (
            Event::SignedInWithPasskey { user: rosa.id },
            "sign_in.passkey",
            r,
            None,
            None,
        ),
        (
            Event::ReentryLocked { user: rosa.id },
            "reentry.locked",
            r,
            None,
            None,
        ),
        (
            Event::SwitchRefused {
                user: rosa.id,
                from: luzon,
                to: visayas,
            },
            "company.switch_refused",
            r,
            Some(visayas),
            Some(luzon),
        ),
        (
            Event::CompanyCreated {
                staff: sam.id,
                company: luzon,
            },
            "console.company_created",
            staff,
            Some(luzon),
            None,
        ),
        (
            Event::CompanySuspended {
                staff: sam.id,
                company: luzon,
            },
            "console.company_suspended",
            staff,
            Some(luzon),
            None,
        ),
        (
            Event::CompanyReactivated {
                staff: sam.id,
                company: luzon,
            },
            "console.company_reactivated",
            staff,
            Some(luzon),
            None,
        ),
        (
            Event::FirstAdminInvited {
                staff: sam.id,
                company: luzon,
            },
            "console.first_admin_invited",
            staff,
            Some(luzon),
            None,
        ),
    ];
    let mut expected = vec![(
        "company.switched".to_owned(),
        r,
        Some(visayas),
        Some(luzon),
        Some("203.0.113.7".to_owned()),
        Some("Chrome on Windows".to_owned()),
    )];
    for (event, name, actor, company, other) in others {
        security::record(event, None).await?;
        expected.push((name.to_owned(), actor, company, other, None, None));
    }
    expected.sort();
    let mut stored = rows().await?;
    stored.sort();
    assert_eq!(stored, expected);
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
            "SELECT security_add({id}, 'sign_in.passkey', {user}, NULL, NULL, NULL, NULL)"
        )
        .statement()
        .await
    })
    .await?;
    let id = str::ulid();
    tenancy::within(luzon, async |tx| {
        db::query!(
            tx,
            "SELECT security_add({id}, 'sign_in.passkey', {user}, {luzon}, NULL, NULL, NULL)"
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

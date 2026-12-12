//! W1.10 (D-148, D-146): company switches in our Security log. A refused
//! switch step, a switch, and a move off a company that was suspended while
//! the person worked in it are each a row with the person, the company
//! switched to and the one left. A switch answers an error without its row.

mod support;

use app::http::handlers::switching::WRONG_CODE;
use app::testing::look_alike;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use support::security::rows;
use support::switching::{right, signed_in, with_code, working_in, wrong};

/// The log's company rows, as (event, person, company, other company,
/// reason).
async fn company_rows() -> laravel::Result<
    Vec<(
        String,
        Option<i64>,
        Option<Ulid>,
        Option<Ulid>,
        Option<String>,
    )>,
> {
    let mut found: Vec<_> = rows()
        .await?
        .into_iter()
        .filter(|row| row.event.starts_with("company."))
        .map(|row| {
            (
                row.event,
                row.actor,
                row.company,
                row.other_company,
                row.reason,
            )
        })
        .collect();
    found.sort();
    Ok(found)
}

#[laravel::test]
async fn switches_and_refused_steps_are_logged_with_both_companies(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    let maria = Some(pair.both.id);
    let (device, secret) = signed_in(&app, &pair.both).await?;
    working_in(&app, &device, pair.a.name).await;

    with_code(&app, &device, b, &wrong(&secret))
        .await
        .assert_invalid_messages(&[("code", WRONG_CODE)]);
    with_code(&app, &device, b, &right(&secret))
        .await
        .assert_redirect_to("/inbox");

    // The row names the company switched to, and the one left.
    assert_eq!(
        company_rows().await?,
        [
            (
                "company.switch_refused".to_owned(),
                maria,
                Some(b),
                Some(a),
                Some("wrong_code".to_owned()),
            ),
            ("company.switched".to_owned(), maria, Some(b), Some(a), None),
        ]
    );
    Ok(())
}

#[laravel::test]
async fn a_move_off_a_suspended_company_is_logged(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (device, _) = signed_in(&app, &pair.both).await?;
    working_in(&app, &device, pair.a.name).await;

    let suspended = pair.a.company;
    db::query!("SELECT console_set_company_status({suspended}, 'suspended')")
        .select()
        .await?;
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/inbox");

    assert_eq!(
        company_rows().await?,
        [(
            "company.moved_off_unavailable".to_owned(),
            Some(pair.both.id),
            Some(pair.b.company),
            Some(pair.a.company),
            None,
        )]
    );
    Ok(())
}

/// The switch is made, but without its row the answer is an error.
#[laravel::test]
async fn a_switch_without_its_row_answers_an_error(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (device, secret) = signed_in(&app, &pair.both).await?;
    working_in(&app, &device, pair.a.name).await;
    db::query!(
        "ALTER TABLE security_log
         ADD CONSTRAINT no_switches CHECK (event <> 'company.switched') NOT VALID"
    )
    .statement()
    .await?;

    let refused = with_code(&app, &device, pair.b.company, &right(&secret)).await;
    assert!(refused.status().is_server_error(), "{}", refused.status());
    Ok(())
}

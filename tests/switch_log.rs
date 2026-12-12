//! W1.5 (D-146): switches and refused switch steps go to the app log, under
//! `recordant::security`, until the Security log takes them (W1.10). This test
//! has a binary of its own: `tracing` remembers per log line whether anyone
//! listens, and another test running at the same time in the same process can
//! make a line forget this test's listener.

mod support;

use app::http::handlers::switching::WRONG_CODE;
use app::testing::look_alike;
use laravel::testing::prelude::*;
use support::switching::{right, signed_in, with_code, working_in, wrong};

/// Switches and refused switch steps go to the app log with the person and
/// both companies, until the Security log takes them (W1.10, D-146).
#[laravel::test]
async fn switches_and_refused_steps_are_logged_with_the_person_and_both_companies(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    let maria = pair.both.id;
    let (device, secret) = signed_in(&app, &pair.both).await?;
    working_in(&app, &device, pair.a.name).await;
    let (logs, _listening) = support::logs::capture();

    with_code(&app, &device, b, &wrong(&secret))
        .await
        .assert_invalid_messages(&[("code", WRONG_CODE)]);
    let refused = logs.with_message("switch step refused");
    assert_eq!(refused.len(), 1, "{:?}", logs.lines());
    assert!(
        refused[0].starts_with(&format!(
            "WARN switch step refused user_id={maria} from={a} to={b} ip="
        )),
        "{refused:?}"
    );
    assert!(logs.with_message("switched company").is_empty());

    with_code(&app, &device, b, &right(&secret))
        .await
        .assert_redirect_to("/inbox");
    assert_eq!(
        logs.with_message("switched company"),
        [format!(
            "INFO switched company user_id={maria} from={a} to={b}"
        )]
    );

    Ok(())
}

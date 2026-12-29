//! The Scan page (W15.5, D-252): the phone keeps the page, so it names
//! nobody; whose scans may be sent is asked apart, and the answer is theirs.

use app::testing::look_alike;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn the_page_is_the_same_for_a_guest_and_for_someone_signed_in(
    app: Application,
) -> laravel::Result<()> {
    let two = look_alike::create().await?;
    let guest = app.get("/scan").await;
    guest.assert_ok();
    let theirs = app.get("/scan").acting_as(&two.both).await;
    theirs
        .assert_ok()
        .assert_dont_see(&two.both.name)
        .assert_dont_see(&two.both.email);
    let without_number = |page: &str| {
        page.split("nonce=\"")
            .enumerate()
            .map(|(at, part)| {
                if at == 0 {
                    part
                } else {
                    part.split_once('"').unwrap().1
                }
            })
            .collect::<String>()
    };
    assert_eq!(
        without_number(&guest.text()),
        without_number(&theirs.text()),
        "what the phone keeps would say who asked for it"
    );
    Ok(())
}

#[laravel::test]
async fn whose_scans_they_are_is_the_person_and_the_company_they_work_in(
    app: Application,
) -> laravel::Result<()> {
    let two = look_alike::create().await?;
    app.get("/scan/for")
        .header("accept", "application/json")
        .await
        .assert_status(401);
    for side in [&two.a, &two.b] {
        app.get("/scan/for")
            .acting_as(&two.both)
            .with_session(json!({ "company_id": side.company.to_string() }))
            .await
            .assert_ok()
            .assert_json_path("user", two.both.id)
            .assert_json_path("company", side.company.to_string())
            .assert_json_path("company_name", side.name);
    }
    Ok(())
}

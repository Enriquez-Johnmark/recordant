//! W1.5 (D-146): several companies per person. After signing in, a person
//! lands in the company they worked in last; the switcher names their other
//! active companies; every switch asks for the second step again, and tabs
//! still on the old company are refused.

use app::tenancy::{self, Named};
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;

/// Mark `user`'s membership of `company` as used `minutes_ago`, as the app
/// role does inside that company.
async fn used(company: Ulid, user_id: i64, minutes_ago: i32) -> laravel::Result<u64> {
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE memberships SET last_used_at = now() - make_interval(mins => {minutes_ago}::int)
             WHERE user_id = {user_id}"
        )
        .update()
        .await
    })
    .await
}

/// The sign-in lookup puts the company used last first; companies never used
/// keep their old order (oldest first) after those that were.
#[laravel::test]
async fn the_company_used_last_comes_first(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    let c = fixtures::company("Bago Hardware", "bago").await?;
    fixtures::member(c, pair.both.id, "Viewer").await?;
    let maria = pair.both.id;

    // Never used: the oldest first, as before W1.5.
    assert_eq!(tenancy::company_ids_for(maria).await?, vec![a, b, c]);

    // Inside a company, the app role reaches only that company's membership.
    assert_eq!(used(b, maria, 10).await?, 1);
    assert_eq!(tenancy::company_ids_for(maria).await?, vec![b, a, c]);
    assert_eq!(used(c, maria, 5).await?, 1);
    assert_eq!(tenancy::company_ids_for(maria).await?, vec![c, b, a]);

    // Another person's order is their own.
    let jose = fixtures::user("Lea Tan", "lea@example.test").await?;
    fixtures::member(a, jose.id, "Staff").await?;
    fixtures::member(b, jose.id, "Staff").await?;
    assert_eq!(tenancy::company_ids_for(jose.id).await?, vec![a, b]);

    // A suspended company leaves the list, wherever it stood.
    db::query!("SELECT console_set_company_status({c}, 'suspended')")
        .select()
        .await?;
    assert_eq!(tenancy::company_ids_for(maria).await?, vec![b, a]);
    Ok(())
}

/// The switcher's names: only the person's own active companies, by name,
/// also when asked from inside another company.
#[laravel::test]
async fn the_switcher_names_only_the_persons_active_companies(
    _app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let c = fixtures::company("Bago Hardware", "bago").await?;
    fixtures::member(c, pair.both.id, "Viewer").await?;
    // A company Maria does not belong to.
    fixtures::company("Aklan Rice Mill", "aklan").await?;

    let named = |id: Ulid, name: &str| Named {
        id,
        name: name.to_owned(),
    };
    let expected = vec![
        named(c, "Bago Hardware"),
        named(pair.a.company, pair.a.name),
        named(pair.b.company, pair.b.name),
    ];
    assert_eq!(tenancy::companies_of(pair.both.id).await?, expected);

    // From inside company A, as the app role: the lookup reads only what it
    // must, so it answers the same.
    let inside: Vec<(Ulid, String)> = tenancy::within(pair.a.company, async |tx| {
        let rows = db::query!(
            tx,
            "SELECT company_id, name FROM user_companies({pair.both.id})"
        )
        .select()
        .await?;
        rows.iter()
            .map(|row| Ok((row.try_get("company_id")?, row.try_get("name")?)))
            .collect()
    })
    .await?;
    assert_eq!(inside.len(), 3);

    // Jose works only for A: he sees A alone.
    let jose: Option<i64> =
        db::query!("SELECT id FROM users WHERE email = {pair.a.colleague_email}")
            .scalar()
            .await?;
    assert_eq!(
        tenancy::companies_of(jose.expect("Jose")).await?,
        vec![named(pair.a.company, pair.a.name)]
    );

    db::query!("SELECT console_set_company_status({c}, 'suspended')")
        .select()
        .await?;
    assert_eq!(tenancy::companies_of(pair.both.id).await?, expected[1..]);
    Ok(())
}

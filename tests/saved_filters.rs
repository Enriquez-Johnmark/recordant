//! W2.12 (D-160): saved filters of the Folder list. Whoever saved one, its
//! viewer gets only what they may open, and its count is that list's own
//! total, so it cannot hint at a Document or a Draft they may not know of
//! (D-056, D-158). A private one is unknown to everyone else, an admin
//! included; a shared one changes only by its owner or an admin. The log
//! says who did what, never what a filter looks for (D-060).

mod support;

use app::models::User;
use app::saved_filters::{
    BUTTONS, MOST, NAME_TAKEN, NOT_YOURS, NOTHING_TO_SAVE, OWNER_LEFT, TOO_MANY,
};
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};

/// The Folders page's list for `user` in company A, `query` after `folder`.
async fn list(app: &Application, office: &Office, user: &User, folder: Ulid, query: &str) -> Value {
    let page = app
        .get(format!("/folders?folder={folder}{query}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    let inertia = page.assert_inertia();
    inertia.equals("selected", folder.to_string());
    inertia.prop("documents").cloned().unwrap_or(Value::Null)
}

fn quick(list: &Value) -> &Vec<Value> {
    list["quick"].as_array().expect("the filters offered")
}

fn named<'a>(list: &'a Value, name: &str) -> &'a Value {
    quick(list)
        .iter()
        .find(|filter| filter["name"] == json!(name))
        .unwrap_or_else(|| panic!("no filter named {name}"))
}

/// Each filter offered as (name, count).
fn counts(list: &Value) -> Vec<(&str, Option<i64>)> {
    quick(list)
        .iter()
        .map(|filter| {
            (
                filter["name"].as_str().expect("a name"),
                filter["count"].as_i64(),
            )
        })
        .collect()
}

fn names(list: &Value) -> Vec<&str> {
    counts(list).into_iter().map(|(name, _)| name).collect()
}

/// The address a filter's button leads to, as the page builds it.
fn address(filter: &Value) -> String {
    filter["asked"]
        .as_object()
        .expect("what it asks")
        .iter()
        .filter(|(key, value)| *key != "page" && !value.is_null())
        .map(|(key, value)| match value {
            Value::String(text) => format!("&{key}={text}"),
            value => format!("&{key}={value}"),
        })
        .collect()
}

async fn post(
    app: &Application,
    office: &Office,
    user: &User,
    uri: &str,
    form: &[(&'static str, &str)],
) -> TestResponse {
    app.post(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .form(form)
        .await
}

async fn delete(app: &Application, office: &Office, user: &User, filter: Ulid) -> TestResponse {
    app.delete(format!("/saved-filters/{filter}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

/// Company A's saved filters as (name, owner, whom it is private to, what it
/// asks), oldest first, without the pair's own two.
async fn stored(
    office: &Office,
) -> laravel::Result<Vec<(String, Option<i64>, Option<i64>, Value)>> {
    let a = office.pair.a.company;
    db::query!(
        "SELECT name, owner_id, private_to, asked::text AS asked FROM saved_filters
         WHERE company_id = {a} AND name NOT IN ('My leases', 'Our leases') ORDER BY id"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        let asked: String = row.try_get("asked")?;
        Ok((
            row.try_get("name")?,
            row.try_get("owner_id")?,
            row.try_get("private_to")?,
            serde_json::from_str(&asked)?,
        ))
    })
    .collect()
}

/// Filed in `folder`, with one Version in `state`.
async fn filed(
    office: &Office,
    folder: Ulid,
    title: &str,
    state: Option<&str>,
) -> laravel::Result<Ulid> {
    let (a, by) = (office.pair.a.company, office.pair.both.id);
    let document = fixtures::document(a, title, by).await?;
    fixtures::file(a, document, folder).await?;
    let version = fixtures::version(a, document, by).await?;
    if let Some(state) = state {
        fixtures::state(a, version, state).await?;
    }
    Ok(document)
}

#[laravel::test]
async fn every_company_has_the_built_in_filters(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    app.travel_to("2026-02-20T17:00:00Z".parse::<laravel::time::Timestamp>()?);
    // 1 a.m. on 21 February in Manila: 60 days on is 22 April.
    let shelf = office.general;
    for (title, state, expiry, paper) in [
        ("Expired", Some("official"), "2026-02-20", "none"),
        ("Today", Some("official"), "2026-02-21", "kept"),
        ("Last day", Some("official"), "2026-04-22", "kept"),
        ("Later", None, "2026-04-23", "none"),
    ] {
        let document = filed(&office, shelf, title, state).await?;
        db::query!(
            "UPDATE documents SET expiry_date = {expiry}::text::date, paper_original = {paper}
             WHERE id = {document}"
        )
        .update()
        .await?;
    }
    let seen = list(&app, &office, &office.vera, shelf, "").await;
    assert_eq!(seen["all"], json!(4));
    assert_eq!(
        counts(&seen),
        [
            ("No Official version", Some(1)),
            ("Expiring in 60 days", Some(2)),
            ("Paper original kept", Some(2)),
            ("Our leases", Some(0)),
        ]
    );
    // Each opens the very Documents it counts, and says it is on.
    for (name, expected) in [
        ("No Official version", vec!["Later"]),
        ("Expiring in 60 days", vec!["Today", "Last day"]),
        ("Paper original kept", vec!["Last day", "Today"]),
    ] {
        let filter = named(&seen, name);
        for key in ["shared", "can_change", "outdated", "active"] {
            assert_eq!(filter[key], json!(false), "{name}: {key}");
        }
        assert_eq!(filter["id"], Value::Null, "{name}");
        let opened = list(&app, &office, &office.vera, shelf, &address(filter)).await;
        let mut titles: Vec<&str> = opened["documents"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["title"].as_str())
            .collect();
        if name == "Paper original kept" {
            titles.sort_unstable();
        }
        assert_eq!(titles, expected, "{name}");
        let on: Vec<&Value> = quick(&opened)
            .iter()
            .filter(|filter| filter["active"] == json!(true))
            .map(|filter| &filter["name"])
            .collect();
        assert_eq!(on, [&json!(name)]);
        assert_eq!(opened["all"], json!(4), "{name}");
    }

    // A company made today by our staff has them as well as an old one.
    let new = fixtures::company("Bagong Kompanya", "bago").await?;
    fixtures::member(new, office.vera.id, "Viewer").await?;
    let general = fixtures::general(new).await?;
    let page = app
        .get(format!("/folders?folder={general}"))
        .acting_as(&office.vera)
        .with_session(json!({ "company_id": new.to_string() }))
        .await;
    let theirs = page
        .assert_inertia()
        .prop("documents")
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        counts(&theirs),
        [
            ("No Official version", Some(0)),
            ("Expiring in 60 days", Some(0)),
            ("Paper original kept", Some(0)),
        ]
    );
    Ok(())
}

/// Whoever saved it, each viewer gets their own list and their own count.
#[laravel::test]
async fn a_shared_filter_shows_each_viewer_only_what_they_may_open(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    // Jose manages Personnel, which is Confidential, and Payroll.
    for (folder, title) in [
        (office.personnel, "Salary A"),
        (office.personnel, "Salary B"),
        (office.payroll, "Salary C"),
        (office.general, "Salary D"),
    ] {
        filed(&office, folder, title, None).await?;
    }
    let asked = json!({ "official": "no" });
    fixtures::filter(a, jose.id, "Unsigned", &asked, true).await?;

    let count = |list: &Value| named(list, "Unsigned")["count"].clone();
    let seen = list(&app, &office, jose, office.personnel, "").await;
    assert_eq!(count(&seen), json!(2));
    assert_eq!(
        count(&list(&app, &office, jose, office.payroll, "").await),
        1
    );
    // Vera has General alone: that Folder's one, and no word of the others.
    let seen = list(&app, &office, &office.vera, office.general, "").await;
    assert_eq!(count(&seen), json!(1));
    assert_eq!(seen["all"], json!(1));
    for closed in [office.personnel, office.payroll, office.contracts] {
        let page = app
            .get(format!("/folders?folder={closed}&official=no"))
            .acting_as(&office.vera)
            .with_session(in_a(&office))
            .await;
        page.assert_ok();
        page.assert_inertia()
            .equals("selected", office.general.to_string());
        for title in ["Salary A", "Salary B", "Salary C"] {
            page.assert_dont_see(title);
        }
    }
    // An admin who cannot open Personnel is told nothing of it either.
    let page = app
        .get(format!("/folders?folder={}&official=no", office.personnel))
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .await;
    page.assert_dont_see("Salary A");
    Ok(())
}

/// With View, a Draft someone adds changes no filter and no count; with
/// Trash and other Folders' Documents left out of every one.
#[laravel::test]
async fn no_count_hints_at_a_draft_or_at_trash(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, vera, jose) = (office.pair.a.company, &office.vera, &office.jose);
    let shelf = office.general;
    let signed = filed(&office, shelf, "Signed", Some("official")).await?;
    let old = filed(&office, shelf, "Old", None).await?;
    fixtures::filter(
        a,
        jose.id,
        "Signed ones",
        &json!({ "official": "yes" }),
        true,
    )
    .await?;
    let before = list(&app, &office, vera, shelf, "").await;
    assert_eq!(named(&before, "Signed ones")["count"], json!(1));
    assert_eq!(named(&before, "No Official version")["count"], json!(1));

    for document in [signed, old] {
        fixtures::version(a, document, jose.id).await?;
    }
    assert_eq!(list(&app, &office, vera, shelf, "").await, before);

    let trashed = filed(&office, shelf, "Gone", None).await?;
    support::trash::trash_document(a, trashed, jose.id).await?;
    filed(&office, office.contracts, "Elsewhere", None).await?;
    assert_eq!(list(&app, &office, vera, shelf, "").await, before);
    Ok(())
}

#[laravel::test]
async fn a_filter_keeps_what_the_list_was_asked_for(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, vera) = (office.pair.a.company, &office.vera);
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    let vat = fixtures::preset_field(a, invoice, "vat").await?;
    // The Folder, the page, and what does not fit are not kept.
    let query = format!(
        "folder={}&page=3&type={invoice}&field={vat}&value=1,000.5&amount_from=1,000&reference=SI-&expires_within=30&official=no&sensitivity=secret&sort=amount&direction=asc",
        office.general
    );
    let uri = format!("/saved-filters?{query}");
    post(&app, &office, vera, &uri, &[("name", "  Large invoices ")])
        .await
        .assert_redirect()
        .assert_valid(&["name", "shared"]);
    let asked = json!({
        "type": invoice, "field": vat, "value": "1,000.5", "amount_from": "1000", "currency": "PHP",
        "reference": "SI-", "expires_within": 30, "official": "no", "sort": "amount", "direction": "asc",
    });
    let mine = Some(vera.id);
    assert_eq!(
        stored(&office).await?,
        [("Large invoices".into(), mine, mine, asked)]
    );
    // It opens as it was saved, in any Folder.
    let seen = list(&app, &office, vera, office.general, "").await;
    let saved = named(&seen, "Large invoices");
    assert_eq!(saved["outdated"], json!(false));
    assert_eq!(saved["can_change"], json!(true));
    let opened = list(&app, &office, vera, office.general, &address(saved)).await;
    assert_eq!(named(&opened, "Large invoices")["active"], json!(true));
    assert_eq!(opened["asked"], saved["asked"]);
    assert_eq!(
        opened["order"],
        json!({ "by": "amount", "descending": false })
    );
    // In another order it is another filter.
    let other = format!("{}&", address(saved)).replace("direction=asc", "direction=desc");
    let opened = list(&app, &office, vera, office.general, &other).await;
    assert_eq!(named(&opened, "Large invoices")["active"], json!(false));

    // Nothing asked for is nothing to save, whatever else the address says.
    for query in [
        "",
        "?page=4&folder=x",
        "?type=nonsense",
        "?expires_within=0",
        "?expires_within=3651",
    ] {
        post(
            &app,
            &office,
            vera,
            &format!("/saved-filters{query}"),
            &[("name", "Nothing")],
        )
        .await
        .assert_invalid_messages(&[("name", NOTHING_TO_SAVE)]);
    }
    let long = "x".repeat(101);
    for name in ["", "   ", long.as_str()] {
        post(
            &app,
            &office,
            vera,
            "/saved-filters?paper=kept",
            &[("name", name)],
        )
        .await
        .assert_invalid(&["name"]);
    }
    assert_eq!(stored(&office).await?.len(), 1);
    Ok(())
}

/// A type or field the company deleted would leave a filter that finds too
/// much: it is offered, to be changed or deleted, without a count.
#[laravel::test]
async fn a_filter_whose_type_is_gone_says_so(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let [waybill, driver, _] = office.pair.a.document_types[..] else {
        panic!("the Waybill type and its field")
    };
    let by_field = json!({ "type": waybill, "field": driver, "value": "Ben" });
    fixtures::filter(a, maria.id, "By Ben", &by_field, false).await?;
    let by_type = json!({ "type": waybill });
    fixtures::filter(a, maria.id, "Waybills", &by_type, false).await?;
    let theirs = json!({ "type": office.pair.b.document_types[0] });
    fixtures::filter(a, maria.id, "Theirs", &theirs, false).await?;
    let seen = list(&app, &office, maria, office.general, "").await;
    assert_eq!(named(&seen, "By Ben")["outdated"], json!(false));
    assert_eq!(named(&seen, "By Ben")["count"], json!(0));
    // One of the other company's is no type of this one.
    assert_eq!(named(&seen, "Theirs")["outdated"], json!(true));
    assert_eq!(named(&seen, "Theirs")["count"], Value::Null);

    db::query!("DELETE FROM document_type_fields WHERE id = {driver}")
        .delete()
        .await?;
    let seen = list(&app, &office, maria, office.general, "").await;
    let gone = named(&seen, "By Ben");
    assert_eq!(gone["outdated"], json!(true));
    assert_eq!(gone["count"], Value::Null);
    assert_eq!(named(&seen, "Waybills")["count"], json!(0));
    // Opening what is left of it does not count as opening it.
    let opened = list(&app, &office, maria, office.general, &address(gone)).await;
    assert_eq!(named(&opened, "By Ben")["active"], json!(false));
    assert_eq!(named(&opened, "Waybills")["active"], json!(true));
    Ok(())
}

#[laravel::test]
async fn a_private_filter_is_unknown_to_everyone_else(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let id = fixtures::filter(
        a,
        office.pia.id,
        "Raise letters",
        &json!({ "paper": "kept" }),
        false,
    )
    .await?;
    let before = stored(&office).await?;

    // Maria is an admin.
    for other in [maria, &office.jose, &office.vera] {
        let seen = list(&app, &office, other, office.general, "").await;
        assert!(!names(&seen).contains(&"Raise letters"), "{}", other.name);
        let uri = format!("/saved-filters/{id}");
        post(&app, &office, other, &uri, &[("name", "Taken")])
            .await
            .assert_not_found();
        post(
            &app,
            &office,
            other,
            &format!("{uri}/shared"),
            &[("shared", "yes")],
        )
        .await
        .assert_not_found();
        delete(&app, &office, other, id).await.assert_not_found();
    }
    assert_eq!(stored(&office).await?, before);
    // The same as an id that never was, and no refusal in our log to tell.
    assert!(refused("ability:admin").await?.is_empty());
    let seen = list(&app, &office, &office.pia, office.general, "").await;
    assert_eq!(names(&seen)[3], "Raise letters");
    Ok(())
}

#[laravel::test]
async fn a_shared_filter_changes_only_by_its_owner_or_an_admin(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria, pia, vera) = (
        office.pair.a.company,
        &office.pair.both,
        &office.pia,
        &office.vera,
    );
    let id = fixtures::filter(a, vera.id, "Kept", &json!({ "paper": "kept" }), false).await?;
    let uri = format!("/saved-filters/{id}");
    let share = format!("{uri}/shared");
    let state = async || -> laravel::Result<(String, bool, Value)> {
        let (name, _, private_to, asked) = stored(&office).await?.remove(0);
        Ok((name, private_to.is_none(), asked))
    };
    let kept = json!({ "paper": "kept" });

    // Its owner shares it, though a Viewer; everyone sees who did.
    post(&app, &office, vera, &share, &[("shared", "yes")])
        .await
        .assert_redirect()
        .assert_valid(&["name", "shared"]);
    assert_eq!(state().await?, ("Kept".into(), true, kept.clone()));
    let seen = list(&app, &office, pia, office.general, "").await;
    let theirs = named(&seen, "Kept");
    assert_eq!(theirs["shared"], json!(true));
    assert_eq!(theirs["shared_by"], json!("Vera Cruz"));
    assert_eq!(theirs["can_change"], json!(false));
    let seen = list(&app, &office, vera, office.general, "").await;
    assert_eq!(named(&seen, "Kept")["shared_by"], Value::Null);
    assert_eq!(named(&seen, "Kept")["can_change"], json!(true));

    // Pia uses it and no more.
    for response in [
        post(&app, &office, pia, &uri, &[("name", "Mine now")]).await,
        post(&app, &office, pia, &share, &[("shared", "no")]).await,
        delete(&app, &office, pia, id).await,
    ] {
        response.assert_forbidden();
        response.assert_see(NOT_YOURS);
    }
    assert_eq!(state().await?, ("Kept".into(), true, kept.clone()));
    assert_eq!(
        refused("ability:admin").await?,
        [(Some(pia.id), Some(a)); 3]
    );

    // An admin renames it, then its owner changes what it looks for too.
    let seen = list(&app, &office, maria, office.general, "").await;
    assert_eq!(named(&seen, "Kept")["can_change"], json!(true));
    let ignored = format!("{uri}?paper=none");
    post(&app, &office, maria, &ignored, &[("name", "On paper")])
        .await
        .assert_redirect()
        .assert_valid(&["name", "shared"]);
    assert_eq!(state().await?, ("On paper".into(), true, kept));
    post(
        &app,
        &office,
        vera,
        &ignored,
        &[("name", "Digital"), ("replace", "1")],
    )
    .await
    .assert_redirect()
    .assert_valid(&["name", "shared"]);
    let digital = json!({ "paper": "none" });
    assert_eq!(state().await?, ("Digital".into(), true, digital.clone()));
    post(
        &app,
        &office,
        vera,
        &uri,
        &[("name", "Digital"), ("replace", "1")],
    )
    .await
    .assert_invalid_messages(&[("name", NOTHING_TO_SAVE)]);

    // An admin unshares it: it is Vera's again, and unknown to the admin.
    post(&app, &office, maria, &share, &[("shared", "no")])
        .await
        .assert_redirect()
        .assert_valid(&["name", "shared"]);
    assert_eq!(state().await?, ("Digital".into(), false, digital));
    delete(&app, &office, maria, id).await.assert_not_found();
    delete(&app, &office, vera, id)
        .await
        .assert_redirect()
        .assert_valid(&["name", "shared"]);
    assert!(stored(&office).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn two_shared_filters_never_have_one_name(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, pia, maria) = (office.pair.a.company, &office.pia, &office.pair.both);
    let kept = json!({ "paper": "kept" });
    // The pair's other company has one of each name already.
    let same = fixtures::filter(a, pia.id, "OUR LEASES", &kept, false).await?;
    let share = format!("/saved-filters/{same}/shared");
    post(&app, &office, pia, &share, &[("shared", "yes")])
        .await
        .assert_invalid_messages(&[("name", NAME_TAKEN)]);
    let other = fixtures::filter(a, pia.id, "Mine", &kept, true).await?;
    let uri = format!("/saved-filters/{other}");
    post(&app, &office, pia, &uri, &[("name", "our Leases")])
        .await
        .assert_invalid_messages(&[("name", NAME_TAKEN)]);
    assert!(logged(a, "filter.shared").await?.is_empty());
    assert!(logged(a, "filter.changed").await?.is_empty());

    // A private one of the same name stops nothing, and an admin who
    // unshares a filter does not learn that its owner has one.
    let same = fixtures::filter(a, pia.id, "Mine", &kept, false).await?;
    let share = format!("/saved-filters/{other}/shared");
    post(&app, &office, maria, &share, &[("shared", "no")])
        .await
        .assert_redirect()
        .assert_valid(&["name", "shared"]);
    let seen = list(&app, &office, pia, office.general, "").await;
    let mine: Vec<&Value> = quick(&seen)
        .iter()
        .filter(|filter| filter["name"] == json!("Mine"))
        .map(|filter| &filter["id"])
        .collect();
    assert_eq!(mine, [&json!(other), &json!(same)]);
    Ok(())
}

/// When someone leaves, their private filters go and the ones they shared
/// stay, for an admin to look after.
#[laravel::test]
async fn a_shared_filter_outlives_its_owners_membership(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, pia, maria) = (office.pair.a.company, &office.pia, &office.pair.both);
    let kept = json!({ "paper": "kept" });
    fixtures::filter(a, pia.id, "Private", &kept, false).await?;
    let id = fixtures::filter(a, pia.id, "Shared", &kept, true).await?;
    let leaver = pia.id;
    app::tenancy::within(a, async |tx| {
        db::query!(tx, "DELETE FROM memberships WHERE user_id = {leaver}")
            .delete()
            .await
    })
    .await?;
    assert_eq!(
        stored(&office).await?,
        [("Shared".into(), None, None, kept)]
    );

    let seen = list(&app, &office, maria, office.general, "").await;
    assert_eq!(named(&seen, "Shared")["shared_by"], Value::Null);
    let uri = format!("/saved-filters/{id}");
    post(
        &app,
        &office,
        maria,
        &format!("{uri}/shared"),
        &[("shared", "no")],
    )
    .await
    .assert_invalid_messages(&[("shared", OWNER_LEFT)]);
    delete(&app, &office, &office.vera, id)
        .await
        .assert_forbidden();
    post(&app, &office, maria, &uri, &[("name", "On paper")])
        .await
        .assert_redirect()
        .assert_valid(&["name", "shared"]);
    delete(&app, &office, maria, id)
        .await
        .assert_redirect()
        .assert_valid(&["name", "shared"]);
    assert!(stored(&office).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn the_log_says_who_and_never_what_it_looks_for(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, pia, maria) = (office.pair.a.company, &office.pia, &office.pair.both);
    let kept = async |what: &str, of: &User, uri: String, form: &[(&'static str, &str)]| {
        post(&app, &office, of, &uri, form)
            .await
            .assert_redirect()
            .assert_valid(&["name", "shared"]);
        logged(a, what).await
    };
    let saved = kept(
        "filter.saved",
        pia,
        "/saved-filters?reference=SECRET-TERM".into(),
        &[("name", "Private name")],
    )
    .await?;
    let id = saved[0].0;
    assert_eq!(saved, [(id, pia.id, json!({}))]);
    let uri = format!("/saved-filters/{id}");
    let other = format!("{uri}?reference=OTHER-TERM");
    let changed = kept(
        "filter.changed",
        pia,
        other,
        &[("name", "Private name"), ("replace", "1")],
    )
    .await?;
    assert_eq!(changed, [(id, pia.id, json!({}))]);
    // The same again changes nothing, and says nothing.
    let other = format!("{uri}?reference=OTHER-TERM");
    let changed = kept(
        "filter.changed",
        pia,
        other,
        &[("name", "Private name"), ("replace", "1")],
    )
    .await?;
    assert_eq!(changed.len(), 1);

    let share = format!("{uri}/shared");
    let name = json!({ "name": "Private name" });
    for _ in 0..2 {
        let shared = kept("filter.shared", pia, share.clone(), &[("shared", "yes")]).await?;
        assert_eq!(shared, [(id, pia.id, name.clone())]);
    }
    let changed = kept("filter.changed", maria, uri, &[("name", "Shared name")]).await?;
    let renamed = json!({ "old": "Private name", "new": "Shared name" });
    assert_eq!(changed[1], (id, maria.id, renamed));
    let name = json!({ "name": "Shared name" });
    let unshared = kept("filter.unshared", maria, share.clone(), &[("shared", "no")]).await?;
    assert_eq!(unshared, [(id, maria.id, name.clone())]);
    delete(&app, &office, pia, id)
        .await
        .assert_redirect()
        .assert_valid(&["name", "shared"]);
    assert_eq!(
        logged(a, "filter.deleted").await?,
        [(id, pia.id, json!({}))]
    );
    let ours = office.pair.a.filters[1];
    delete(&app, &office, maria, ours)
        .await
        .assert_redirect()
        .assert_valid(&["name", "shared"]);
    let deleted = logged(a, "filter.deleted").await?;
    assert_eq!(
        deleted[1],
        (ours, maria.id, json!({ "name": "Our leases" }))
    );

    let telling: Option<i64> = db::query!(
        "SELECT count(*) FROM activity_log l
         LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l::text ILIKE '%-TERM%' OR p::text ILIKE '%-TERM%'"
    )
    .scalar()
    .await?;
    assert_eq!(telling, Some(0));
    Ok(())
}

/// The first few saved ones have a count; the others wait under "More".
#[laravel::test]
async fn only_the_first_few_saved_filters_are_counted(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, pia) = (office.pair.a.company, &office.pia);
    let mut saved = Vec::new();
    for n in 0..MOST {
        let (name, asked) = (
            format!("Filter {n:02}"),
            json!({ "reference": format!("SI-{n}") }),
        );
        let id = fixtures::filter(a, pia.id, &name, &asked, false).await?;
        saved.push((id, name));
    }
    // An id says when to the millisecond; two made within one sort by chance.
    saved.sort();
    let seen = list(&app, &office, pia, office.general, "").await;
    // Hers in the order she saved them, then what colleagues share.
    assert_eq!(
        names(&seen)[3..5],
        [saved[0].1.as_str(), saved[1].1.as_str()]
    );
    assert_eq!(names(&seen).last(), Some(&"Our leases"));
    let counted = counts(&seen)
        .iter()
        .filter(|(_, count)| count.is_some())
        .count();
    assert_eq!(counted, 3 + BUTTONS);
    assert_eq!(counts(&seen)[3 + BUTTONS].1, None);

    let uri = "/saved-filters?paper=kept";
    post(&app, &office, pia, uri, &[("name", "One more")])
        .await
        .assert_invalid_messages(&[("name", TOO_MANY)]);
    // Hers are not Vera's.
    post(&app, &office, &office.vera, uri, &[("name", "One more")])
        .await
        .assert_redirect()
        .assert_valid(&["name", "shared"]);
    Ok(())
}

/// The database holds the rules too, checked as the app role.
#[laravel::test]
async fn the_database_refuses_what_the_code_never_asks(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let (pia, maria) = (office.pia.id, office.pair.both.id);
    let other = laravel::str::ulid();
    let insert = async |company: Ulid, name: &str, asked: &str, owner: i64, private_to: i64| {
        app::tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "INSERT INTO saved_filters (company_id, id, name, asked, owner_id, private_to)
                 VALUES ({company}, {other}, {name}, {asked}::jsonb, {owner}, {private_to})"
            )
            .insert()
            .await
        })
        .await
        .err()
        .map(|error| format!("{error:#}"))
        .unwrap_or_default()
    };
    let kept = r#"{"paper":"kept"}"#;
    for (error, reason) in [
        (
            insert(b, "x", kept, maria, maria).await,
            "row-level security",
        ),
        (
            insert(a, " x", kept, pia, pia).await,
            "saved_filters_name_is_tidy",
        ),
        (
            insert(a, "x", "{}", pia, pia).await,
            "saved_filters_ask_for_something",
        ),
        (
            insert(a, "x", "[1]", pia, pia).await,
            "saved_filters_ask_for_something",
        ),
        (
            insert(a, "x", kept, pia, maria).await,
            "saved_filters_private_to_the_owner",
        ),
    ] {
        assert!(error.contains(reason), "{reason}: {error}");
    }
    let stranger = fixtures::user("Nora Cruz", "nora@nowhere.test").await?.id;
    let error = insert(a, "x", kept, stranger, stranger).await;
    assert!(error.contains("saved_filters_owner_works_here"), "{error}");

    // Nobody hands a filter to someone else.
    let filter = office.pair.a.filters[0];
    let handed = app::tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "UPDATE saved_filters SET owner_id = {pia} WHERE id = {filter}"
        )
        .update()
        .await
    })
    .await;
    let error = format!("{:#}", handed.expect_err("an owner was changed"));
    assert!(error.contains("permission denied"), "{error}");
    // Company B's are not there at all.
    let seen: Option<i64> = app::tenancy::within(a, async |tx| {
        db::query!(tx, "SELECT count(*) FROM saved_filters")
            .scalar()
            .await
    })
    .await?;
    assert_eq!(seen, Some(2));
    Ok(())
}

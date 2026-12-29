//! W13.1 (D-238, F13.16): our staff write an industry pack on the console and
//! publish it, without a change to the code. A published version never
//! changes, what was renamed keeps its key, and a draft saved from an older
//! page is refused. That nobody else finds the console is in the route sweep
//! (tests/isolation.rs); what a company takes of a pack is in tests/packs.rs.

use app::document_types::Kind;
use app::models::User;
use app::packs::Content;
use app::packs::builder::{
    self, CHANGED, EMPTY, KIND_KEPT, NAME_TAKEN, PUBLISHED, SAME, TWICE, Written,
};
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

async fn sam() -> laravel::Result<User> {
    fixtures::staff("Sam Cruz", "sam@recordant.test").await
}

/// The password typed again just now (W1.9).
fn typed() -> Value {
    json!({ "reentry.confirmed_at": laravel::now().timestamp().as_second() })
}

/// The builder's form, filled in.
fn form(edits: i32) -> Value {
    json!({
        "edits": edits, "name": " Accounting  firms ", "about": "For firms.\n\nAll of them.", "one": "engagement", "many": "engagements",
        "types": [{
            "name": "Engagement Letter", "aliases": ["EL"], "draft": true, "sensitivity": "confidential", "on_paper": true,
            "remind_days": ["30", "60"], "keep_years": "10", "keep_from": "expiry_date", "keep_source": "An example, no law",
            "fields": [
                { "label": "Period", "kind": "choice", "options": ["Monthly", "Yearly"] },
                { "label": "2316 filed?", "kind": "yes_no" }
            ],
            "facts": [
                { "name": " Monthly  fee ", "kind": "amount", "unit": "pesos" },
                { "name": "Work", "kind": "number", "unit": "hours", "several": true }
            ]
        }],
        "folders": [{ "name": "Clients", "inside": [{ "name": "Letters" }, { "name": "Clients" }] }]
    })
}

async fn save(app: &Application, by: &User, pack: Ulid, body: &Value) -> TestResponse {
    app.post(format!("/console/packs/{pack}"))
        .acting_as(by)
        .json(body)
        .await
}

async fn publish(app: &Application, by: &User, pack: Ulid, edits: i32) -> TestResponse {
    app.post(format!("/console/packs/{pack}/publish"))
        .acting_as(by)
        .with_session(typed())
        .json(json!({ "edits": edits }))
        .await
}

/// The draft as it is kept.
async fn draft(pack: Ulid) -> laravel::Result<Content> {
    let draft: Option<String> = db::query!("SELECT draft::text FROM packs WHERE id = {pack}")
        .scalar()
        .await?;
    Ok(serde_json::from_str(&draft.expect("a pack"))?)
}

async fn versions(pack: Ulid) -> laravel::Result<Vec<Content>> {
    db::query!(
        "SELECT content::text AS content FROM pack_versions WHERE pack_id = {pack} ORDER BY number"
    )
    .select()
    .await?
    .iter()
    .map(|row| Ok(serde_json::from_str(&row.try_get::<String>("content")?)?))
    .collect()
}

/// The form with the keys the draft has now, as the page sends it.
fn with_keys(mut form: Value, draft: &Content) -> Value {
    for (index, one) in draft.types.iter().enumerate() {
        form["types"][index]["key"] = json!(one.key);
        for (at, field) in one.fields.iter().enumerate() {
            form["types"][index]["fields"][at]["key"] = json!(field.key);
        }
        for (at, fact) in one.facts.iter().enumerate() {
            form["types"][index]["facts"][at]["key"] = json!(fact.key);
        }
    }
    for (index, top) in draft.folders.iter().enumerate() {
        form["folders"][index]["key"] = json!(top.key);
        for (at, sub) in top.inside.iter().enumerate() {
            form["folders"][index]["inside"][at]["key"] = json!(sub.key);
        }
    }
    form
}

#[laravel::test]
async fn a_pack_is_built_and_published_on_the_console(app: Application) -> laravel::Result<()> {
    let sam = sam().await?;
    let started = app
        .post("/console/packs")
        .acting_as(&sam)
        .json(json!({ "name": "Accounting" }))
        .await;
    let pack: Option<Ulid> = db::query!("SELECT id FROM packs").scalar().await?;
    let pack = pack.expect("the pack");
    started.assert_redirect_to(format!("/console/packs/{pack}"));

    save(&app, &sam, pack, &form(0))
        .await
        .assert_redirect_to(format!("/console/packs/{pack}"));
    let kept = draft(pack).await?;
    assert_eq!(
        json!(kept),
        json!({
            "name": "Accounting firms", "about": "For firms.\nAll of them.",
            "word": { "one": "Engagement", "many": "Engagements" },
            "types": [{
                "key": "engagement_letter", "name": "Engagement Letter", "aliases": ["EL"], "default_file_as": "draft",
                "default_sensitivity": "confidential", "issue_statuses": [], "usually_on_paper": true, "usually_expires": false,
                "remind_days": [60, 30], "keep": { "years": 10, "from": "expiry_date", "source": "An example, no law" },
                "fields": [
                    { "key": "period", "kind": "choice", "label": "Period", "options": ["Monthly", "Yearly"] },
                    { "key": "n_2316_filed", "kind": "yes_no", "label": "2316 filed?", "options": [] }
                ],
                "facts": [
                    { "key": "monthly_fee", "name": "Monthly fee", "kind": "amount", "unit": null, "several": false },
                    { "key": "work", "name": "Work", "kind": "number", "unit": "hours", "several": true }
                ]
            }],
            "folders": [{ "key": "clients", "name": "Clients", "inside": [
                { "key": "letters", "name": "Letters" }, { "key": "clients_2", "name": "Clients" }
            ] }]
        })
    );
    assert_eq!(versions(pack).await?, Vec::new());

    publish(&app, &sam, pack, 1)
        .await
        .assert_redirect_to(format!("/console/packs/{pack}"));
    assert_eq!(versions(pack).await?, vec![kept]);
    let published: Option<i64> = db::query!(
        "SELECT count(*) FROM security_log WHERE event = 'console.pack_published' AND actor_id = {sam.id}"
    )
    .scalar()
    .await?;
    assert_eq!(published, Some(1));
    app.get("/console/packs")
        .acting_as(&sam)
        .await
        .assert_ok()
        .assert_inertia()
        .component("console/Packs")
        .equals("packs.0.name", "Accounting firms")
        .equals("packs.0.number", 1)
        .equals("packs.0.changed", false);
    app.get(format!("/console/packs/{pack}"))
        .acting_as(&sam)
        .await
        .assert_ok()
        .assert_inertia()
        .component("console/Pack")
        .equals("pack.edits", 1)
        .equals("pack.draft.types.0.key", "engagement_letter");
    Ok(())
}

/// The packs we wrote (W13.13, W13.15, D-242) are drafts like any other, and
/// say nothing yet of how long to keep what they add (CT-03, CT-04).
#[laravel::test]
async fn a_pack_starts_as_one_we_wrote(app: Application) -> laravel::Result<()> {
    let sam = sam().await?;
    let page = app.get("/console/packs").acting_as(&sam).await;
    page.assert_inertia().has_count("written", 15);

    for (index, written) in Written::ALL.into_iter().enumerate() {
        let content = written.content()?;
        page.assert_inertia().equals(
            &format!("written.{index}"),
            json!({ "from": written, "name": content.name }),
        );
        assert!(content.types.iter().all(|one| one.keep.is_none()));
        assert!(!content.types.is_empty() && !content.folders.is_empty());

        // Under its own name, or under another.
        for (name, called) in [
            ("", content.name.as_str()),
            ("Another name", "Another name"),
        ] {
            let answer = app
                .post("/console/packs")
                .acting_as(&sam)
                .json(json!({ "name": name, "from": written }))
                .await;
            let to = answer.header("location").expect("the pack").to_owned();
            let pack: Ulid = to.rsplit('/').next().expect("an id").parse()?;
            let mut wanted = content.clone();
            wanted.name = called.to_owned();
            assert_eq!(draft(pack).await?, wanted);
            assert!(versions(pack).await?.is_empty());
            db::query!("DELETE FROM packs WHERE id = {pack}")
                .delete()
                .await?;
        }
    }

    let again = json!({ "name": "", "from": "quality" });
    let first = app
        .post("/console/packs")
        .acting_as(&sam)
        .json(&again)
        .await;
    first.assert_redirect();
    app.post("/console/packs")
        .acting_as(&sam)
        .json(&again)
        .await
        .assert_invalid_messages(&[("name", NAME_TAKEN)]);
    app.post("/console/packs")
        .acting_as(&sam)
        .json(json!({ "name": "Firms", "from": "banks" }))
        .await
        .assert_invalid(&["from"]);
    Ok(())
}

#[laravel::test]
async fn publishing_asks_for_the_password(app: Application) -> laravel::Result<()> {
    let sam = sam().await?;
    let pack = fixtures::pack(&serde_json::from_value(json!({
        "name": "Firms", "about": "", "word": null, "types": [], "folders": [{ "key": "a", "name": "A", "inside": [] }]
    }))?, sam.id)
    .await?;
    app.post(format!("/console/packs/{pack}/publish"))
        .acting_as(&sam)
        .json(json!({ "edits": 0 }))
        .await
        .assert_invalid(&["reentry"]);
    assert_eq!(versions(pack).await?, Vec::new());
    publish(&app, &sam, pack, 0).await.assert_redirect();
    assert_eq!(versions(pack).await?.len(), 1);
    Ok(())
}

#[laravel::test]
async fn what_was_renamed_keeps_its_key_and_no_key_is_used_again(
    app: Application,
) -> laravel::Result<()> {
    let sam = sam().await?;
    let pack = started(&app, &sam).await?;
    publish(&app, &sam, pack, 1).await.assert_redirect();

    // Renamed, moved up, and one more with the first one's old name.
    let mut next = with_keys(form(1), &draft(pack).await?);
    next["types"][0]["name"] = json!("Letter");
    next["types"][0]["fields"][0]["label"] = json!("Term");
    next["types"][0]["fields"]
        .as_array_mut()
        .expect("fields")
        .reverse();
    let more =
        json!({ "name": "Engagement Letter", "fields": [{ "label": "Period", "kind": "text" }] });
    next["types"].as_array_mut().expect("types").insert(0, more);
    next["folders"][0]["inside"]
        .as_array_mut()
        .expect("Folders")
        .remove(0);
    next["types"][1]["facts"][0]["name"] = json!("Fee");
    let again = json!({ "name": "Monthly fee", "kind": "amount" });
    next["types"][1]["facts"]
        .as_array_mut()
        .expect("Facts")
        .push(again);
    save(&app, &sam, pack, &next).await.assert_redirect();
    let kept = draft(pack).await?;
    let facts = kept.types[1].facts.iter();
    let facts: Vec<(&str, &str)> = facts
        .map(|one| (one.key.as_str(), one.usual.name.as_str()))
        .collect();
    assert_eq!(
        facts,
        [
            ("monthly_fee", "Fee"),
            ("work", "Work"),
            ("monthly_fee_2", "Monthly fee")
        ]
    );
    let keys = |content: &Content| -> Vec<(String, String)> {
        let types = content.types.iter();
        types
            .map(|one| (one.key.clone(), one.settings.name.clone()))
            .collect()
    };
    let pair = |key: &str, name: &str| (key.to_owned(), name.to_owned());
    assert_eq!(
        keys(&kept),
        [
            pair("engagement_letter_2", "Engagement Letter"),
            pair("engagement_letter", "Letter")
        ]
    );
    let fields: Vec<&str> = kept.types[1]
        .fields
        .iter()
        .map(|one| one.key.as_str())
        .collect();
    assert_eq!(fields, ["n_2316_filed", "period"]);

    // One that was taken out is not given to another, whatever its name, and
    // a key is not made up by the page.
    let mut later = with_keys(next.clone(), &kept);
    later["edits"] = json!(2);
    let again = json!([{ "name": "Letters" }, { "name": "Papers", "key": "letters" }]);
    later["folders"][0]["inside"] = again;
    save(&app, &sam, pack, &later).await.assert_redirect();
    let inside: Vec<String> = draft(pack).await?.folders[0]
        .inside
        .iter()
        .map(|one| one.key.clone())
        .collect();
    assert_eq!(inside, ["letters_2", "papers"]);
    // Nor is one that only a draft ever had, while that draft is there.
    later["edits"] = json!(3);
    later["folders"][0]["inside"] = json!([{ "name": "Letters" }]);
    save(&app, &sam, pack, &later).await.assert_redirect();
    assert_eq!(
        draft(pack).await?.folders[0].inside[0].key,
        "letters_3",
        "the page left out the key it was given"
    );
    // What was published is as it was.
    assert_eq!(
        keys(&versions(pack).await?[0]),
        [pair("engagement_letter", "Engagement Letter")]
    );
    Ok(())
}

/// A pack with the form saved once.
async fn started(app: &Application, by: &User) -> laravel::Result<Ulid> {
    let empty: Content = serde_json::from_value(json!({
        "name": "Firms", "about": "", "word": null, "types": [], "folders": []
    }))?;
    let pack = fixtures::pack(&empty, by.id).await?;
    save(app, by, pack, &form(0)).await.assert_redirect();
    Ok(pack)
}

#[laravel::test]
async fn a_published_field_keeps_its_kind(app: Application) -> laravel::Result<()> {
    let sam = sam().await?;
    let pack = started(&app, &sam).await?;
    let with_kind = |edits: i32, content: &Content, kind: &str| {
        let mut form = with_keys(form(edits), content);
        form["types"][0]["fields"][1]["kind"] = json!(kind);
        form
    };
    // Before it is published nobody has it.
    let kept = draft(pack).await?;
    save(&app, &sam, pack, &with_kind(1, &kept, "date"))
        .await
        .assert_redirect();
    publish(&app, &sam, pack, 2).await.assert_redirect();
    let answer = save(&app, &sam, pack, &with_kind(2, &kept, "number")).await;
    answer.assert_invalid_messages(&[("types.0.fields.1.kind", KIND_KEPT)]);
    assert_eq!(draft(pack).await?.types[0].fields[1].kind, Kind::Date);
    Ok(())
}

#[laravel::test]
async fn what_does_not_fit_is_said_where_it_is(app: Application) -> laravel::Result<()> {
    let sam = sam().await?;
    let pack = started(&app, &sam).await?;
    let kept = draft(pack).await?;
    let wrong = json!({
        "edits": 1, "name": " ", "about": "", "one": "Case", "many": "",
        "types": [
            { "name": "Letter", "aliases": ["EL"], "remind_days": ["often"], "keep_years": "1000" },
            { "name": "", "fields": [
                { "label": "Period", "kind": "choice" }, { "label": "period", "kind": "text" }, { "label": "", "kind": "text" }
            ] },
            { "name": "letter", "issue_statuses": ["For Approval", "for approval"] },
            { "name": "Paper", "aliases": ["el"], "facts": [
                { "name": "Fee", "kind": "text" }, { "name": "fee", "kind": "date" }, { "name": "", "kind": "text" }
            ] }
        ],
        "folders": [{ "name": "Clients", "inside": [{ "name": "A" }, { "name": "a" }] }, { "name": "CLIENTS" }, { "name": "" }]
    });
    let answer = save(&app, &sam, pack, &wrong).await;
    answer.assert_invalid(&[
        "name",
        "about",
        "many",
        "types.0.remind_days",
        "types.0.keep_years",
        "types.0.keep_from",
        "types.0.keep_source",
        "types.1.name",
        "types.1.fields.0.options",
        "types.1.fields.2.label",
        "types.2.issue_statuses",
        "types.3.facts.2.name",
        "folders.2.name",
    ]);
    answer.assert_invalid_messages(&[
        ("types.1.fields.1.label", TWICE),
        ("types.2.name", TWICE),
        ("types.3.aliases", TWICE),
        ("types.3.facts.1.name", TWICE),
        ("folders.0.inside.1.name", TWICE),
        ("folders.1.name", TWICE),
    ]);
    assert_eq!(draft(pack).await?, kept);

    let other = app
        .post("/console/packs")
        .acting_as(&sam)
        .json(json!({ "name": "Law firms" }))
        .await;
    other.assert_redirect();
    for name in ["law firms", "ACCOUNTING FIRMS"] {
        app.post("/console/packs")
            .acting_as(&sam)
            .json(json!({ "name": name }))
            .await
            .assert_invalid_messages(&[("name", NAME_TAKEN)]);
    }
    let mut taken = form(1);
    taken["name"] = json!("Law Firms");
    save(&app, &sam, pack, &taken)
        .await
        .assert_invalid_messages(&[("name", NAME_TAKEN)]);
    // What else the database refuses is not said to be the name's fault: here
    // someone who is not there.
    let free = serde_json::from_value(json!({ "name": "Bakeries" }))?;
    let error = builder::start(-1, &free).await.expect_err("nobody has it");
    assert!(error.downcast_ref::<InvalidInput>().is_none(), "{error:#}");
    Ok(())
}

#[laravel::test]
async fn an_older_page_changes_and_publishes_nothing(app: Application) -> laravel::Result<()> {
    let sam = sam().await?;
    let pack = started(&app, &sam).await?;
    let mut mine = form(1);
    mine["about"] = json!("Mine");
    save(&app, &sam, pack, &mine).await.assert_redirect();
    let mut older = form(1);
    older["about"] = json!("Older");
    save(&app, &sam, pack, &older)
        .await
        .assert_invalid_messages(&[("pack", CHANGED)]);
    assert_eq!(draft(pack).await?.about, "Mine");
    publish(&app, &sam, pack, 1)
        .await
        .assert_invalid_messages(&[("pack", CHANGED)]);
    publish(&app, &sam, pack, 2).await.assert_redirect();
    publish(&app, &sam, pack, 2)
        .await
        .assert_invalid_messages(&[("pack", SAME)]);
    assert_eq!(versions(pack).await?.len(), 1);
    Ok(())
}

#[laravel::test]
async fn a_pack_is_withdrawn_offered_again_and_deleted_only_before_it_is_published(
    app: Application,
) -> laravel::Result<()> {
    let sam = sam().await?;
    let empty: Content = serde_json::from_value(json!({
        "name": "Empty", "about": "", "word": null, "types": [], "folders": []
    }))?;
    let nothing = fixtures::pack(&empty, sam.id).await?;
    publish(&app, &sam, nothing, 0)
        .await
        .assert_invalid_messages(&[("pack", EMPTY)]);
    let post = |uri: String| {
        let (app, sam) = (&app, &sam);
        async move { app.post(uri).acting_as(sam).json(json!({})).await }
    };
    post(format!("/console/packs/{nothing}/withdraw"))
        .await
        .assert_not_found();
    let delete = |pack: Ulid| {
        let (app, sam) = (&app, &sam);
        async move {
            app.delete(format!("/console/packs/{pack}"))
                .acting_as(sam)
                .await
        }
    };
    delete(nothing).await.assert_redirect_to("/console/packs");
    delete(nothing).await.assert_not_found();

    let pack = started(&app, &sam).await?;
    publish(&app, &sam, pack, 1).await.assert_redirect();
    delete(pack)
        .await
        .assert_invalid_messages(&[("pack", PUBLISHED)]);
    for (uri, withdrawn) in [
        ("withdraw", true),
        ("withdraw", true),
        ("offer", false),
        ("offer", false),
    ] {
        post(format!("/console/packs/{pack}/{uri}"))
            .await
            .assert_redirect();
        let now: Option<bool> =
            db::query!("SELECT withdrawn_at IS NOT NULL FROM packs WHERE id = {pack}")
                .scalar()
                .await?;
        assert_eq!(now, Some(withdrawn), "{uri}");
    }
    // Once each: the second had nothing to do.
    let events: Option<String> = db::query!(
        "SELECT string_agg(event, ',' ORDER BY event) FROM security_log WHERE event IN ('console.pack_withdrawn', 'console.pack_offered')"
    )
    .scalar()
    .await?;
    assert_eq!(
        events.as_deref(),
        Some("console.pack_offered,console.pack_withdrawn")
    );
    Ok(())
}

#[laravel::test]
async fn the_database_keeps_a_published_version_as_it_is(app: Application) -> laravel::Result<()> {
    let sam = sam().await?;
    let pack = started(&app, &sam).await?;
    publish(&app, &sam, pack, 1).await.assert_redirect();
    let refused = |result: laravel::Result<()>, reason: &str| {
        let error = format!("{:#}", result.expect_err("it was not refused"));
        assert!(error.contains(reason), "{error}");
    };
    let run = |sql: &'static str| async move {
        db::transaction(async |tx| {
            tx.query(sql).unprepared().await?;
            Ok::<_, laravel::Error>(())
        })
        .await
    };
    refused(
        run("UPDATE pack_versions SET content = '{}'").await,
        "a published version of a pack never changes",
    );
    refused(
        run("DELETE FROM pack_versions").await,
        "a published version of a pack never changes",
    );
    refused(
        run(
            "INSERT INTO pack_versions (pack_id, number, content, published_by)
             SELECT pack_id, 3, content, published_by FROM pack_versions",
        )
        .await,
        "the versions of a pack are numbered one after another",
    );
    Ok(())
}

//! W13.1 (D-117, D-238, F13.16): what a company takes of an industry pack,
//! through the app's routes, in a look-alike pair of companies. Only what was
//! ticked is added, and to that company alone; an update leaves what is there
//! as it is; and switching a pack off deletes only what nothing uses. How our
//! staff build one is in tests/pack_builder.rs.

mod support;

use app::document_types::TYPE_LIMIT;
use app::links::To;
use app::models::User;
use app::packs::builder::Written;
use app::packs::{Content, NOTHING_CHOSEN, PARENT_NEEDED, STALE};
use app::testing::fixtures;
use app::testing::look_alike::{self, Pair};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, office};
use support::trash::filed;

/// A pack for accounting firms, as version 1 has it.
fn first() -> Content {
    serde_json::from_value(json!({
        "name": "Accounting firms",
        "about": "For firms that keep books for others.",
        "word": { "one": "Engagement", "many": "Engagements" },
        "types": [
            {
                "key": "engagement_letter", "name": "Engagement Letter", "aliases": ["EL", "Contract / Agreement"],
                "default_file_as": "draft", "default_sensitivity": "confidential", "issue_statuses": ["For Signature"],
                "usually_on_paper": true, "usually_expires": true, "remind_days": [60, 30],
                "keep": { "years": 10, "from": "expiry_date", "source": "An example, no law" },
                "fields": [
                    { "key": "period", "kind": "choice", "label": "Period", "options": ["Monthly", "Yearly"] },
                    { "key": "fee", "kind": "amount", "label": "Fee", "options": [] }
                ]
            },
            {
                "key": "working_paper", "name": "Working Paper", "aliases": [], "default_file_as": "official",
                "default_sensitivity": null, "issue_statuses": [], "usually_on_paper": false, "usually_expires": false,
                "remind_days": [], "keep": null, "fields": []
            },
            {
                "key": "contract", "name": "Contract / Agreement", "aliases": [], "default_file_as": "official",
                "default_sensitivity": null, "issue_statuses": [], "usually_on_paper": false, "usually_expires": false,
                "remind_days": [], "keep": null, "fields": []
            }
        ],
        "folders": [
            { "key": "clients", "name": "Clients", "inside": [{ "key": "letters", "name": "Letters" }] },
            { "key": "contracts", "name": "contracts", "inside": [{ "key": "signed", "name": "Signed" }] },
            { "key": "personnel", "name": "Personnel", "inside": [{ "key": "payslips", "name": "Payslips" }] }
        ]
    }))
    .expect("a pack")
}

/// What version 2 adds: a field, a type and a Folder. It renames one of each.
fn second() -> Content {
    let mut content = json!(first());
    content["types"][0]["name"] = json!("Letter of Engagement");
    content["types"][0]["fields"][1]["label"] = json!("Monthly fee");
    let field = json!({ "key": "partner", "kind": "text", "label": "Partner", "options": [] });
    let fields = content["types"][0]["fields"].as_array_mut();
    fields.expect("fields").push(field);
    let mut report = content["types"][1].clone();
    report["key"] = json!("audit_report");
    report["name"] = json!("Audit Report");
    let types = content["types"].as_array_mut();
    types.expect("types").push(report);
    let reports = json!({ "key": "reports", "name": "Reports" });
    let inside = content["folders"][0]["inside"].as_array_mut();
    inside.expect("Folders").push(reports);
    serde_json::from_value(content).expect("a pack")
}

/// The office, and the pack as published by one of our staff.
struct Firm {
    office: Office,
    sam: User,
    pack: Ulid,
}

impl Firm {
    const fn company(&self) -> Ulid {
        self.office.pair.a.company
    }

    const fn maria(&self) -> &User {
        &self.office.pair.both
    }
}

async fn firm() -> laravel::Result<Firm> {
    let office = office().await?;
    let sam = fixtures::staff("Sam Cruz", "sam@recordant.test").await?;
    let pack = fixtures::pack(&first(), sam.id).await?;
    fixtures::publish(pack, &first(), sam.id).await?;
    Ok(Firm { office, sam, pack })
}

async fn take(app: &Application, firm: &Firm, body: Value) -> TestResponse {
    app.post(format!("/packs/{}", firm.pack))
        .acting_as(firm.maria())
        .with_session(in_a(&firm.office))
        .json(body)
        .await
}

/// What the page says after `answer`.
async fn said(app: &Application, firm: &Firm, answer: &TestResponse, words: &str) {
    answer.assert_redirect_to(format!("/packs/{}", firm.pack));
    app.get(format!("/packs/{}", firm.pack))
        .acting_as(firm.maria())
        .with_cookies_from(answer)
        .await
        .assert_inertia()
        .flash("status", words);
}

async fn page(app: &Application, firm: &Firm) -> laravel::Result<Value> {
    let page = app
        .get(format!("/packs/{}", firm.pack))
        .acting_as(firm.maria())
        .with_session(in_a(&firm.office))
        .await;
    page.assert_ok();
    Ok(page
        .assert_inertia()
        .prop("pack")
        .cloned()
        .unwrap_or(Value::Null))
}

/// How each part stands, by its key.
fn standings(pack: &Value, list: &str) -> Vec<(String, String)> {
    pack[list]
        .as_array()
        .expect("a list")
        .iter()
        .map(|one| {
            let text = |name: &str| one[name].as_str().expect("text").to_owned();
            (text("key"), text("standing"))
        })
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(key, standing)| ((*key).to_owned(), (*standing).to_owned()))
        .collect()
}

/// The types the company has beyond what it began with (the look-alike
/// companies have a Waybill), as text.
async fn types_of(company: Ulid) -> laravel::Result<Vec<String>> {
    lines(
        db::query!(
            "SELECT concat_ws('|', t.name, array_to_string(t.aliases, ','), t.default_file_as, t.default_sensitivity,
                              array_to_string(t.issue_statuses, ','), t.usually_on_paper, t.usually_expires,
                              array_to_string(t.remind_days, ','), t.keep_years, t.keep_from, t.keep_source,
                              (SELECT string_agg(concat_ws(':', f.label, f.kind, nullif(array_to_string(f.options, ','), '')), ';'
                                                 ORDER BY f.position)
                               FROM document_type_fields f WHERE f.company_id = t.company_id AND f.type_id = t.id)) AS line
             FROM document_types t WHERE t.company_id = {company} AND t.preset_key IS NULL AND t.name <> 'Waybill' ORDER BY t.name"
        )
        .select()
        .await?,
    )
}

async fn folders_of(company: Ulid) -> laravel::Result<Vec<String>> {
    lines(
        db::query!(
            "SELECT concat_ws(' › ', p.name, f.name) AS line FROM folders f
             LEFT JOIN folders p ON p.company_id = f.company_id AND p.id = f.parent_id
             WHERE f.company_id = {company} ORDER BY 1"
        )
        .select()
        .await?,
    )
}

fn lines(rows: Vec<db::Row>) -> laravel::Result<Vec<String>> {
    rows.iter().map(|row| row.try_get("line")).collect()
}

async fn type_called(company: Ulid, name: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM document_types WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    id.ok_or_else(|| laravel::Error::msg(format!("no type {name}")))
}

/// Every action in its Activity log.
async fn actions(company: Ulid) -> laravel::Result<Vec<String>> {
    lines(
        db::query!(
            "SELECT action AS line FROM activity_log WHERE company_id = {company} ORDER BY id"
        )
        .select()
        .await?,
    )
}

async fn times(company: Ulid, action: &str) -> laravel::Result<usize> {
    let all = actions(company).await?;
    Ok(all.iter().filter(|one| *one == action).count())
}

const LETTER: &str = "Engagement Letter|EL|draft|confidential|For Signature|t|t|60,30|Period:choice:Monthly,Yearly;Fee:amount";

#[laravel::test]
async fn the_page_says_what_a_pack_adds_and_what_it_leaves_out(
    app: Application,
) -> laravel::Result<()> {
    let firm = firm().await?;
    let pack = page(&app, &firm).await?;
    assert_eq!(pack["on"], false);
    assert_eq!(pack["news"], false);
    assert_eq!(
        pack["word"],
        json!({
            "word": { "one": "Engagement", "many": "Engagements" },
            "now": { "one": "Project", "many": "Projects" },
            "suggested": true
        })
    );
    // The company has a Contract / Agreement already, whose name the letter
    // does not get as an alias.
    assert_eq!(
        standings(&pack, "types"),
        pairs(&[
            ("engagement_letter", "new"),
            ("working_paper", "new"),
            ("contract", "name_taken")
        ])
    );
    assert_eq!(pack["types"][0]["aliases"], json!(["EL"]));
    assert_eq!(pack["types"][0]["keep"]["source"], "An example, no law");
    // Personnel is Confidential, and Maria does not manage it: what is in it
    // is not told. Contracts is there, whatever the capitals.
    assert_eq!(
        standings(&pack, "folders"),
        pairs(&[
            ("clients", "new"),
            ("letters", "new"),
            ("contracts", "name_taken"),
            ("signed", "new"),
            ("personnel", "name_taken"),
            ("payslips", "closed")
        ])
    );
    Ok(())
}

#[laravel::test]
async fn switching_a_pack_on_adds_what_was_ticked_to_that_company_only(
    app: Application,
) -> laravel::Result<()> {
    let firm = firm().await?;
    let (a, b) = (firm.company(), firm.office.pair.b.company);
    let (types_b, folders_b) = (types_of(b).await?, folders_of(b).await?);
    let folders = folders_of(a).await?;

    let answer = take(
        &app,
        &firm,
        json!({
            "number": 1, "word": true, "types": ["engagement_letter"], "keep": ["engagement_letter"],
            "folders": ["clients", "letters", "signed"]
        }),
    )
    .await;
    answer.assert_redirect_to(format!("/packs/{}", firm.pack));

    let kept = LETTER.replace("|Period", "|10|expiry_date|An example, no law|Period");
    assert_eq!(types_of(a).await?, [kept]);
    let mut wanted = folders;
    wanted.extend(["Clients", "Clients › Letters", "Contracts › Signed"].map(str::to_owned));
    wanted.sort();
    let mut now = folders_of(a).await?;
    now.sort();
    assert_eq!(now, wanted);
    assert_eq!(types_of(b).await?, types_b);
    assert_eq!(folders_of(b).await?, folders_b);
    let words: Option<String> = db::query!(
        "SELECT string_agg(coalesce(project_words, '-'), ',' ORDER BY id = {a} DESC) FROM companies WHERE id IN ({a}, {b})"
    )
    .scalar()
    .await?;
    assert_eq!(words.as_deref(), Some("Engagements,-"));

    // Every step is in the log, as when it is done by hand.
    for (action, wanted) in [
        ("pack.switched_on", 1),
        ("document_type.created", 1),
        ("document_type.field_added", 2),
        ("document_type.retention_changed", 1),
        ("folder.created", 3),
        ("projects.renamed", 1),
    ] {
        assert_eq!(times(a, action).await?, wanted, "{action}");
    }

    // Nobody is let into the new Folder, and it is there as the pack's own.
    let grants: Option<i64> = db::query!(
        "SELECT count(*) FROM folder_grants g JOIN folders f ON f.company_id = g.company_id AND f.id = g.folder_id
         WHERE g.company_id = {a} AND f.name IN ('Clients', 'Letters', 'Signed')"
    )
    .scalar()
    .await?;
    assert_eq!(grants, Some(0));
    let pack = page(&app, &firm).await?;
    assert_eq!(pack["on"], true);
    assert_eq!(pack["word"], Value::Null);
    assert_eq!(
        standings(&pack, "types"),
        pairs(&[
            ("engagement_letter", "there"),
            // Shown, and not taken.
            ("working_paper", "left_out"),
            ("contract", "name_taken")
        ])
    );
    assert_eq!(pack["types"][0]["keep"], Value::Null);
    assert_eq!(standings(&pack, "folders")[0].1, "there");
    Ok(())
}

/// A company takes the whole of each pack we wrote (D-242 to D-245), and
/// switches it off again: nothing in one clashes with what every company
/// begins with, and none of its types stays behind.
#[laravel::test]
async fn all_of_one_we_wrote_fits_beside_the_presets(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let sam = fixtures::staff("Sam Cruz", "sam@recordant.test").await?;
    let a = office.pair.a.company;
    let mut firm = Firm {
        office,
        sam,
        pack: laravel::str::ulid(),
    };
    let mut called = None;
    for written in Written::ALL {
        let content = written.content()?;
        firm.pack = fixtures::pack(&content, firm.sam.id).await?;
        fixtures::publish(firm.pack, &content, firm.sam.id).await?;
        let before = (types_of(a).await?.len(), folders_of(a).await?.len());

        let shown = page(&app, &firm).await?;
        let keys = |list: &str| -> Vec<String> {
            let all = standings(&shown, list);
            let news = all.iter().filter(|(_, standing)| standing == "new");
            assert_eq!(news.count(), all.len(), "{all:?}");
            all.into_iter().map(|(key, _)| key).collect()
        };
        let (types, folders) = (keys("types"), keys("folders"));
        for (index, one) in content.types.iter().enumerate() {
            assert_eq!(
                shown["types"][index]["aliases"],
                json!(one.settings.aliases)
            );
        }
        let all = json!({ "number": 1, "word": content.word.is_some(), "types": types, "keep": [], "folders": folders });
        take(&app, &firm, all).await.assert_redirect();
        let now = (types_of(a).await?.len(), folders_of(a).await?.len());
        assert_eq!(now, (before.0 + types.len(), before.1 + folders.len()));
        let word: Option<String> = db::query!("SELECT project_words FROM companies WHERE id = {a}")
            .scalar()
            .await?;
        // One without a word of its own leaves the company's.
        called = content.word.map(|word| word.many).or(called);
        assert_eq!(word, called);

        app.delete(format!("/packs/{}", firm.pack))
            .acting_as(firm.maria())
            .with_session(in_a(&firm.office))
            .await
            .assert_redirect_to("/packs");
        assert_eq!(types_of(a).await?.len(), before.0);
    }
    Ok(())
}

#[laravel::test]
async fn nothing_is_added_that_was_not_offered(app: Application) -> laravel::Result<()> {
    let firm = firm().await?;
    let a = firm.company();
    let folders = folders_of(a).await?;
    let stale = [
        json!({ "number": 2, "types": ["working_paper"] }),
        json!({ "number": 1, "types": ["contract"] }),
        json!({ "number": 1, "types": ["unheard_of"] }),
        json!({ "number": 1, "fields": ["engagement_letter"] }),
        json!({ "number": 1, "keep": ["engagement_letter"] }),
        json!({ "number": 1, "types": ["working_paper"], "keep": ["working_paper"] }),
        json!({ "number": 1, "folders": ["payslips"] }),
        json!({ "number": 1, "folders": ["contracts"] }),
        json!({ "number": 1, "folders": ["unheard_of"] }),
    ];
    for body in stale {
        take(&app, &firm, body.clone())
            .await
            .assert_invalid_messages(&[("pack", STALE)]);
    }
    take(&app, &firm, json!({ "number": 1 }))
        .await
        .assert_invalid_messages(&[("pack", NOTHING_CHOSEN)]);
    take(
        &app,
        &firm,
        json!({ "number": 1, "types": ["working_paper"], "folders": ["letters"] }),
    )
    .await
    .assert_invalid_messages(&[("folders", PARENT_NEEDED)]);
    assert_eq!(types_of(a).await?, Vec::<String>::new());
    assert_eq!(folders_of(a).await?, folders);
    assert!(
        actions(a)
            .await?
            .iter()
            .all(|one| !one.starts_with("pack."))
    );

    // Its word is offered only when it has one.
    let mut wordless = first();
    wordless.word = None;
    fixtures::publish(firm.pack, &wordless, firm.sam.id).await?;
    take(&app, &firm, json!({ "number": 2, "word": true }))
        .await
        .assert_invalid_messages(&[("pack", STALE)]);

    // One that is not offered any more, or never was, is not there.
    db::query!("UPDATE packs SET withdrawn_at = now() WHERE id = {firm.pack}")
        .update()
        .await?;
    take(
        &app,
        &firm,
        json!({ "number": 2, "types": ["working_paper"] }),
    )
    .await
    .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn an_update_leaves_what_the_company_changed_as_it_is(
    app: Application,
) -> laravel::Result<()> {
    let firm = firm().await?;
    let a = firm.company();
    let on = take(
        &app,
        &firm,
        json!({ "number": 1, "types": ["engagement_letter", "working_paper"], "folders": ["clients", "letters"] }),
    )
    .await;
    let words = "“Accounting firms” is switched on. What it added is yours to change.";
    said(&app, &firm, &on, words).await;
    // The company makes them its own.
    let letter = type_called(a, "Engagement Letter").await?;
    let paper = type_called(a, "Working Paper").await?;
    db::query!(
        "UPDATE document_types SET name = 'Our Letter', aliases = '{{}}' WHERE id = {letter}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE document_type_fields SET label = 'Price' WHERE type_id = {letter} AND label = 'Fee'"
    )
    .update()
    .await?;
    db::query!("DELETE FROM document_types WHERE id = {paper}")
        .delete()
        .await?;
    db::query!(
        "UPDATE folders SET name = 'Our clients' WHERE company_id = {a} AND name = 'Clients'"
    )
    .update()
    .await?;
    let before = types_of(a).await?;
    // What it has already is not added a second time.
    take(
        &app,
        &firm,
        json!({ "number": 1, "types": ["engagement_letter"] }),
    )
    .await
    .assert_invalid_messages(&[("pack", STALE)]);

    fixtures::publish(firm.pack, &second(), firm.sam.id).await?;
    let list = app
        .get("/packs")
        .acting_as(firm.maria())
        .with_session(in_a(&firm.office))
        .await;
    list.assert_ok()
        .assert_inertia()
        .equals("packs.0.on", true)
        .equals("packs.0.news", true);
    let pack = page(&app, &firm).await?;
    assert_eq!(
        standings(&pack, "types"),
        pairs(&[
            ("engagement_letter", "there"),
            ("working_paper", "left_out"),
            ("contract", "name_taken"),
            ("audit_report", "new")
        ])
    );
    assert_eq!(pack["types"][0]["called"], "Our Letter");
    // The word they were shown and left is there to take, and not ticked.
    assert_eq!(pack["word"]["suggested"], false);
    assert_eq!(
        pack["types"][0]["new_fields"],
        json!([{ "label": "Partner", "kind": "text" }])
    );
    assert_eq!(
        standings(&pack, "folders")[2],
        ("reports".into(), "new".into())
    );

    // To take nothing changes nothing, and it is no news any more.
    let saved = take(&app, &firm, json!({ "number": 2 })).await;
    said(&app, &firm, &saved, "Saved. What you had is as it was.").await;
    assert_eq!(types_of(a).await?, before);
    let pack = page(&app, &firm).await?;
    assert_eq!(pack["news"], false);
    assert_eq!(standings(&pack, "types")[3].1, "left_out");
    assert_eq!(pack["types"][0]["new_fields"][0]["label"], "Partner");
    assert_eq!(times(a, "pack.updated").await?, 1);
    // Nor is it written down again.
    take(&app, &firm, json!({ "number": 2 }))
        .await
        .assert_redirect();
    assert_eq!(times(a, "pack.updated").await?, 1);

    // What it takes later is added to the one it renamed.
    take(
        &app,
        &firm,
        json!({ "number": 2, "fields": ["engagement_letter"], "keep": ["engagement_letter"], "folders": ["reports"] }),
    )
    .await
    .assert_redirect();
    assert_eq!(
        types_of(a).await?,
        [
            "Our Letter||draft|confidential|For Signature|t|t|60,30|10|expiry_date|An example, no law|Period:choice:Monthly,Yearly;Price:amount;Partner:text"
        ]
    );
    let folders = folders_of(a).await?;
    assert!(
        folders.contains(&"Our clients › Reports".to_owned()),
        "{folders:?}"
    );
    assert!(!folders.contains(&"Clients".to_owned()), "{folders:?}");
    // A field it took and then deleted is not offered as a new one.
    db::query!("DELETE FROM document_type_fields WHERE type_id = {letter} AND label = 'Partner'")
        .delete()
        .await?;
    let pack = page(&app, &firm).await?;
    assert_eq!(pack["types"][0]["new_fields"], json!([]));
    // A rule of the company's own is never replaced.
    take(
        &app,
        &firm,
        json!({ "number": 2, "keep": ["engagement_letter"] }),
    )
    .await
    .assert_invalid_messages(&[("pack", STALE)]);
    Ok(())
}

#[laravel::test]
async fn a_new_field_is_left_out_where_the_type_has_its_label(
    app: Application,
) -> laravel::Result<()> {
    let firm = firm().await?;
    let a = firm.company();
    take(
        &app,
        &firm,
        json!({ "number": 1, "types": ["engagement_letter"] }),
    )
    .await
    .assert_redirect();
    let letter = type_called(a, "Engagement Letter").await?;
    db::query!(
        "UPDATE document_type_fields SET label = 'PARTNER' WHERE type_id = {letter} AND label = 'Fee'"
    )
    .update()
    .await?;
    fixtures::publish(firm.pack, &second(), firm.sam.id).await?;
    assert_eq!(
        page(&app, &firm).await?["types"][0]["new_fields"],
        json!([])
    );
    take(
        &app,
        &firm,
        json!({ "number": 2, "fields": ["engagement_letter"] }),
    )
    .await
    .assert_invalid_messages(&[("pack", STALE)]);
    Ok(())
}

/// `content` with these usual Facts of its first type.
fn with_facts(content: &Content, facts: &Value) -> Content {
    let mut content = json!(content);
    content["types"][0]["facts"] = facts.clone();
    serde_json::from_value(content).expect("a pack")
}

/// W14.13, D-239: a pack says which Facts its types usually say.
#[laravel::test]
async fn a_type_brings_its_usual_facts(app: Application) -> laravel::Result<()> {
    let firm = firm().await?;
    let (a, b) = (firm.company(), firm.office.pair.b.company);
    let fee = json!({ "key": "fee", "name": "Monthly fee", "kind": "amount", "unit": null, "several": false });
    let partner = json!({ "key": "partner", "name": "Partner", "kind": "text", "unit": null, "several": true });
    let hours = json!({ "key": "hours", "name": "Work", "kind": "number", "unit": "hours", "several": false });
    let ends =
        json!({ "key": "ends", "name": "Ends on", "kind": "date", "unit": null, "several": false });
    let one = with_facts(&first(), &json!([fee, partner]));
    fixtures::publish(firm.pack, &one, firm.sam.id).await?;
    let facts = async |company: Ulid| {
        lines(
            db::query!(
                "SELECT concat_ws('|', t.name, f.name, f.kind, f.unit, f.several) AS line FROM document_type_facts f
                 JOIN document_types t ON t.company_id = f.company_id AND t.id = f.type_id
                 WHERE f.company_id = {company} AND t.name <> 'Waybill' ORDER BY f.id"
            )
            .select()
            .await?,
        )
    };
    assert_eq!(
        page(&app, &firm).await?["types"][0]["facts"],
        json!(["Monthly fee", "Partner"])
    );
    take(
        &app,
        &firm,
        json!({ "number": 2, "types": ["engagement_letter"] }),
    )
    .await
    .assert_redirect();
    assert_eq!(
        facts(a).await?,
        [
            "Engagement Letter|Monthly fee|amount|f",
            "Engagement Letter|Partner|text|t"
        ]
    );
    assert_eq!(facts(b).await?, [""; 0]);
    assert_eq!(times(a, "document_type.fact_added").await?, 2);

    // The company renames one, takes one off, and has one of its own.
    db::query!(
        "UPDATE document_type_facts SET name = 'WORK' WHERE company_id = {a} AND name = 'Monthly fee'"
    )
    .update()
    .await?;
    db::query!("DELETE FROM document_type_facts WHERE company_id = {a} AND name = 'Partner'")
        .delete()
        .await?;
    let two = with_facts(&first(), &json!([fee, partner, hours, ends]));
    fixtures::publish(firm.pack, &two, firm.sam.id).await?;
    let pack = page(&app, &firm).await?;
    assert_eq!(pack["types"][0]["new_fields"], json!([]));
    assert_eq!(pack["types"][0]["new_facts"], json!(["Ends on"]));
    take(
        &app,
        &firm,
        json!({ "number": 3, "fields": ["engagement_letter"] }),
    )
    .await
    .assert_redirect();
    assert_eq!(
        facts(a).await?,
        [
            "Engagement Letter|WORK|amount|f",
            "Engagement Letter|Ends on|date|f"
        ]
    );
    let pack = page(&app, &firm).await?;
    assert_eq!(pack["types"][0]["new_facts"], json!([]));
    Ok(())
}

#[laravel::test]
async fn a_company_with_all_the_types_it_can_have_is_told(app: Application) -> laravel::Result<()> {
    let firm = firm().await?;
    let a = firm.company();
    for n in types_count(a).await?..200 {
        fixtures::custom_type(a, &format!("Kind {n}"), "Note").await?;
    }
    take(
        &app,
        &firm,
        json!({ "number": 1, "types": ["working_paper"] }),
    )
    .await
    .assert_invalid_messages(&[("pack", TYPE_LIMIT)]);
    assert_eq!(types_count(a).await?, 200);
    assert_eq!(page(&app, &firm).await?["on"], false);
    Ok(())
}

async fn types_count(company: Ulid) -> laravel::Result<i64> {
    let count: Option<i64> =
        db::query!("SELECT count(*) FROM document_types WHERE company_id = {company}")
            .scalar()
            .await?;
    Ok(count.unwrap_or_default())
}

#[laravel::test]
async fn switching_a_pack_off_deletes_only_what_nothing_uses(
    app: Application,
) -> laravel::Result<()> {
    let firm = firm().await?;
    let a = firm.company();
    fixtures::publish(firm.pack, &second(), firm.sam.id).await?;
    let off = || async {
        app.delete(format!("/packs/{}", firm.pack))
            .acting_as(firm.maria())
            .with_session(in_a(&firm.office))
            .await
    };
    off().await.assert_not_found();
    take(
        &app,
        &firm,
        json!({ "number": 2, "types": ["engagement_letter", "working_paper", "audit_report"], "folders": ["clients"] }),
    )
    .await
    .assert_redirect();
    // One is on a Document in a Folder Maria cannot open, one on a checklist.
    let letter = type_called(a, "Letter of Engagement").await?;
    let paper = type_called(a, "Working Paper").await?;
    let secret = filed(
        a,
        firm.office.personnel,
        "Ana’s letter",
        firm.office.jose.id,
    )
    .await?;
    db::query!("UPDATE documents SET document_type_id = {letter} WHERE id = {secret}")
        .update()
        .await?;
    fixtures::checklist(a, "Client", To::Contact, &[paper], firm.maria().id).await?;

    // The page does not say which are in use, only that such a one stays.
    let pack = page(&app, &firm).await?.to_string();
    assert!(!pack.contains("use"), "{pack}");
    let answer = off().await;
    answer.assert_redirect_to("/packs");
    app.get("/packs")
        .acting_as(firm.maria())
        .with_cookies_from(&answer)
        .await
        .assert_see("1 Document type was deleted. 2 are in use and stay.")
        .assert_inertia()
        .equals("packs.0.on", false);
    let left: Vec<String> = types_of(a)
        .await?
        .iter()
        .filter_map(|line| line.split('|').next().map(str::to_owned))
        .collect();
    assert_eq!(left, ["Letter of Engagement", "Working Paper"]);
    assert!(folders_of(a).await?.contains(&"Clients".to_owned()));
    assert_eq!(times(a, "pack.switched_off").await?, 1);
    assert_eq!(times(a, "document_type.deleted").await?, 1);
    off().await.assert_not_found();

    // Switched on again, it knows those that stayed.
    let pack = page(&app, &firm).await?;
    assert_eq!(
        standings(&pack, "types"),
        pairs(&[
            ("engagement_letter", "there"),
            ("working_paper", "there"),
            ("contract", "name_taken"),
            ("audit_report", "new")
        ])
    );
    take(
        &app,
        &firm,
        json!({ "number": 2, "types": ["audit_report"] }),
    )
    .await
    .assert_redirect();
    assert_eq!(types_of(a).await?.len(), 3);
    Ok(())
}

/// The admin is told how many went and how many stayed, and nothing of why.
#[laravel::test]
async fn switching_off_says_how_many_went(app: Application) -> laravel::Result<()> {
    let firm = firm().await?;
    let a = firm.company();
    let said = async |types: &[&str], folders: &[&str], used: bool| -> laravel::Result<String> {
        take(
            &app,
            &firm,
            json!({ "number": 1, "types": types, "folders": folders }),
        )
        .await
        .assert_redirect();
        if used {
            let paper = type_called(a, "Working Paper").await?;
            fixtures::checklist(a, "Client", To::Contact, &[paper], firm.maria().id).await?;
        }
        let off = app
            .delete(format!("/packs/{}", firm.pack))
            .acting_as(firm.maria())
            .with_session(in_a(&firm.office))
            .await;
        off.assert_redirect_to("/packs");
        let page = app
            .get("/packs")
            .acting_as(firm.maria())
            .with_cookies_from(&off)
            .await;
        let text = page.text();
        let from = text.find("is switched off. ").expect("said") + 17;
        let to = text[from..]
            .find("&quot;")
            .or_else(|| text[from..].find('"'));
        Ok(text[from..from + to.expect("its end")].to_owned())
    };
    assert_eq!(
        said(&["engagement_letter", "working_paper"], &["clients"], false).await?,
        "2 Document types were deleted."
    );
    assert_eq!(
        said(&["working_paper"], &[], false).await?,
        "1 Document type was deleted."
    );
    // Folders stay, and one that is there cannot be added again.
    assert_eq!(
        said(&[], &["letters"], false).await?,
        "No Document type was deleted."
    );
    assert_eq!(
        said(&["working_paper"], &[], true).await?,
        "No Document type was deleted. 1 is in use and stays."
    );
    Ok(())
}

#[laravel::test]
async fn a_withdrawn_pack_stays_with_whoever_has_it(app: Application) -> laravel::Result<()> {
    let firm = firm().await?;
    take(
        &app,
        &firm,
        json!({ "number": 1, "types": ["working_paper"] }),
    )
    .await
    .assert_redirect();
    fixtures::publish(firm.pack, &second(), firm.sam.id).await?;
    db::query!("UPDATE packs SET withdrawn_at = now() WHERE id = {firm.pack}")
        .update()
        .await?;
    let pack = page(&app, &firm).await?;
    assert_eq!(pack["withdrawn"], true);
    // What came out before it was withdrawn is nothing to look at any more.
    assert_eq!(pack["news"], false);
    take(
        &app,
        &firm,
        json!({ "number": 2, "types": ["audit_report"] }),
    )
    .await
    .assert_invalid_messages(&[("pack", STALE)]);
    app.delete(format!("/packs/{}", firm.pack))
        .acting_as(firm.maria())
        .with_session(in_a(&firm.office))
        .await
        .assert_redirect_to("/packs");
    assert_eq!(types_of(firm.company()).await?, Vec::<String>::new());
    let list = app
        .get("/packs")
        .acting_as(firm.maria())
        .with_session(in_a(&firm.office))
        .await;
    list.assert_ok().assert_inertia().has_count("packs", 0);
    Ok(())
}

#[laravel::test]
async fn a_draft_is_seen_by_no_company(app: Application) -> laravel::Result<()> {
    let Pair { both, a, .. } = look_alike::create().await?;
    let sam = fixtures::staff("Sam Cruz", "sam@recordant.test").await?;
    let pack = fixtures::pack(&first(), sam.id).await?;
    let session = json!({ "company_id": a.company.to_string() });
    app.get("/packs")
        .acting_as(&both)
        .with_session(session.clone())
        .await
        .assert_ok()
        .assert_dont_see("Accounting firms");
    app.get(format!("/packs/{pack}"))
        .acting_as(&both)
        .with_session(session.clone())
        .await
        .assert_not_found();
    // Nor what was changed after the last version.
    fixtures::publish(pack, &first(), sam.id).await?;
    let draft = json!(second()).to_string();
    db::query!("UPDATE packs SET draft = {draft}::jsonb, name = 'Another name' WHERE id = {pack}")
        .update()
        .await?;
    for uri in ["/packs".to_owned(), format!("/packs/{pack}")] {
        app.get(uri)
            .acting_as(&both)
            .with_session(session.clone())
            .await
            .assert_ok()
            .assert_see("Accounting firms")
            .assert_dont_see("Another name")
            .assert_dont_see("Audit Report");
    }
    Ok(())
}

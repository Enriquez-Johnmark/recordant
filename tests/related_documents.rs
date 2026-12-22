//! Related documents (W9.2, D-040, D-166): each of the two shows the other,
//! from its own side, to someone who can open both and to nobody else.
//! Whoever contributes to one and can open the other adds and removes the
//! relation; neither Document changes.

mod support;

use app::abilities;
use app::models::User;
use app::relations::{ALREADY, CHOOSE, ITSELF, Relation, UNKNOWN};
use app::tenancy;
use app::testing::{fixtures, reentered};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};
use support::trash::{filed, lease, trash_document, whole};

async fn get(app: &Application, office: &Office, user: &User, uri: &str) -> TestResponse {
    app.get(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

async fn relate(
    app: &Application,
    office: &Office,
    user: &User,
    document: Ulid,
    (relation, other): (&str, Ulid),
) -> TestResponse {
    app.post(format!("/documents/{document}/related"))
        .acting_as(user)
        .with_session(in_a(office))
        .json(json!({ "relation": relation, "other": other }))
        .await
}

async fn remove(
    app: &Application,
    office: &Office,
    user: &User,
    document: Ulid,
    relation: Ulid,
) -> TestResponse {
    app.delete(format!("/documents/{document}/related/{relation}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

/// The page's props with this name; `Null` when it has none.
async fn prop(
    app: &Application,
    office: &Office,
    user: &User,
    document: Ulid,
    name: &str,
) -> Value {
    let page = get(app, office, user, &format!("/documents/{document}")).await;
    page.assert_ok();
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// What the page of `document` says it is to others: relation, title, and
/// whether `user` may remove it.
async fn shown(app: &Application, office: &Office, user: &User, document: Ulid) -> Value {
    prop(app, office, user, document, "related")
        .await
        .as_array()
        .expect("a list")
        .iter()
        .map(|one| json!([one["relation"], one["document"]["title"], one["can_remove"]]))
        .collect()
}

/// The relation sentences in the Activity panel of `document`, newest first.
async fn told(app: &Application, office: &Office, user: &User, document: Ulid) -> Vec<String> {
    prop(app, office, user, document, "activity").await["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .filter(|entry| {
            entry["action"]
                .as_str()
                .is_some_and(|a| a.contains("related"))
        })
        .map(|entry| entry["did"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The titles `user` is offered for `text`, to relate to `document`.
async fn offered(
    app: &Application,
    office: &Office,
    user: &User,
    document: Ulid,
    text: &str,
) -> Vec<String> {
    let answer = get(
        app,
        office,
        user,
        &format!("/documents/{document}/related?text={text}"),
    )
    .await;
    answer.assert_ok();
    let body: Value = serde_json::from_str(&answer.text()).expect("JSON");
    body["documents"]
        .as_array()
        .expect("documents")
        .iter()
        .map(|one| one["title"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The company's relations, as (kind, from, to).
async fn kept(company: Ulid) -> laravel::Result<Vec<(String, Ulid, Ulid)>> {
    let rows = db::query!(
        "SELECT kind, from_id, to_id FROM document_relations WHERE company_id = {company} ORDER BY id"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            Ok((
                row.try_get("kind")?,
                row.try_get("from_id")?,
                row.try_get("to_id")?,
            ))
        })
        .collect()
}

async fn only_relation(company: Ulid) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM document_relations WHERE company_id = {company}")
            .scalar()
            .await?;
    Ok(id.expect("a relation"))
}

#[laravel::test]
async fn each_document_shows_the_other_from_its_own_side(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let jose = &office.jose;
    let (lease, ..) = lease(&office);
    let title: Option<String> = db::query!("SELECT title FROM documents WHERE id = {lease}")
        .scalar()
        .await?;
    let title = title.expect("its title");
    let sides = [
        ("amends", "amended_by", "amends", "is amended by"),
        ("replaces", "replaced_by", "replaces", "is replaced by"),
        (
            "attachment_of",
            "has_attachment",
            "is an attachment of",
            "has the attachment",
        ),
    ];
    for (here, there, here_words, there_words) in sides {
        // Said from either page, it is the same relation.
        for from_the_other in [false, true] {
            let name = format!("Paper {here} {from_the_other}");
            let paper = filed(a, office.contracts, &name, jose.id).await?;
            let before = (whole(paper).await?, whole(lease).await?);
            let (page, sent) = if from_the_other {
                (lease, (there, paper))
            } else {
                (paper, (here, lease))
            };
            relate(&app, &office, jose, page, sent)
                .await
                .assert_redirect_to(format!("/documents/{page}"));
            assert_eq!(kept(a).await?, [(here.to_owned(), paper, lease)]);
            // Neither Document changed.
            assert_eq!((whole(paper).await?, whole(lease).await?), before);

            assert_eq!(
                shown(&app, &office, jose, paper).await,
                json!([[here, title, true]])
            );
            assert_eq!(
                shown(&app, &office, jose, lease).await,
                json!([[there, name, true]])
            );
            let other = &prop(&app, &office, jose, paper, "related").await[0]["document"];
            assert_eq!(other["id"], json!(lease));

            // Each has its own entry, by key and never by title.
            let entries = logged(a, "document.related").await?;
            let (mine, its) = (&entries[entries.len() - 2..], |document: Ulid| {
                mine_of(&entries, document)
            });
            assert_eq!(mine.len(), 2);
            assert_eq!(
                its(paper),
                (jose.id, json!({ "relation": here, "other_id": lease }))
            );
            assert_eq!(
                its(lease),
                (jose.id, json!({ "relation": there, "other_id": paper }))
            );
            assert_eq!(
                told(&app, &office, jose, paper).await,
                [format!("added that it {here_words} “{title}”")]
            );
            assert_eq!(
                told(&app, &office, jose, lease).await[0],
                format!("added that it {there_words} “{name}”")
            );

            // Removed from the other page than it was added on.
            let away = if from_the_other { paper } else { lease };
            remove(&app, &office, jose, away, only_relation(a).await?)
                .await
                .assert_redirect_to(format!("/documents/{away}"));
            assert_eq!(kept(a).await?, []);
            assert_eq!(shown(&app, &office, jose, paper).await, json!([]));
            assert_eq!(shown(&app, &office, jose, lease).await, json!([]));
            assert_eq!((whole(paper).await?, whole(lease).await?), before);
            assert_eq!(
                told(&app, &office, jose, paper).await[0],
                format!("removed that it {here_words} “{title}”")
            );
            assert_eq!(
                told(&app, &office, jose, lease).await[0],
                format!("removed that it {there_words} “{name}”")
            );
        }
    }
    Ok(())
}

/// The newest of `entries` about `document`: who did it, and what it holds.
fn mine_of(entries: &[(Ulid, i64, Value)], document: Ulid) -> (i64, Value) {
    entries
        .iter()
        .rev()
        .find(|(subject, ..)| *subject == document)
        .map(|(_, actor, payload)| (*actor, payload.clone()))
        .expect("an entry")
}

/// Payroll is Restricted: Pia, Staff, opens Contracts and not Payroll, and
/// Maria, an admin, opens both but not the Confidential Personnel.
#[laravel::test]
async fn nobody_learns_of_a_document_they_cannot_open(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (maria, jose, pia) = (&office.pair.both, &office.jose, &office.pia);
    let (lease, ..) = lease(&office);
    let salaries = filed(a, office.payroll, "Zamboanga salaries", jose.id).await?;
    let warning = filed(a, office.personnel, "Zamboanga warning", jose.id).await?;

    // Everything Pia is given before there is a relation, and after.
    let everything = async || {
        let page = get(&app, &office, pia, &format!("/documents/{lease}")).await;
        page.assert_ok();
        page.assert_dont_see("Zamboanga");
        page.assert_dont_see(&salaries.to_string());
        ["related", "activity", "document", "versions"].map(|name| {
            page.assert_inertia()
                .prop(name)
                .cloned()
                .expect("what the page shows")
        })
    };
    let before = everything().await;
    assert_eq!(before[0], json!([]));
    for hidden in [salaries, warning] {
        relate(&app, &office, jose, hidden, ("amends", lease))
            .await
            .assert_redirect();
    }
    assert_eq!(everything().await, before);

    // Asking for it answers as for one that does not exist.
    let relation = db::query!("SELECT id FROM document_relations WHERE from_id = {salaries}")
        .scalar::<Ulid>()
        .await?
        .expect("the relation");
    remove(&app, &office, pia, lease, relation)
        .await
        .assert_not_found();
    let theirs = filed(
        office.pair.b.company,
        fixtures::general(office.pair.b.company).await?,
        "Zamboanga lease",
        maria.id,
    )
    .await?;
    let mut answers = Vec::new();
    for other in [salaries, theirs, str::ulid()] {
        let refused = relate(&app, &office, pia, lease, ("amended_by", other)).await;
        refused.assert_invalid_messages(&[("other", CHOOSE)]);
        answers.push(app::testing::same_text(&refused));
    }
    assert!(answers.iter().all(|answer| *answer == answers[0]));
    assert_eq!(kept(a).await?.len(), 2);
    assert!(
        offered(&app, &office, pia, lease, "zamboanga")
            .await
            .is_empty()
    );
    for uri in ["", "/related?text=a"] {
        get(&app, &office, pia, &format!("/documents/{salaries}{uri}"))
            .await
            .assert_not_found();
    }

    // An admin outside a Confidential folder is one of them, on the page
    // and in the log of the whole company.
    assert_eq!(
        shown(&app, &office, maria, lease).await,
        json!([["amended_by", "Zamboanga salaries", true]])
    );
    assert_eq!(told(&app, &office, maria, lease).await.len(), 1);
    let log = get(&app, &office, maria, "/activity").await;
    log.assert_ok();
    let mut session = in_a(&office);
    session["reentry.confirmed_at"] = json!(laravel::now().timestamp().as_second());
    let file = app
        .post("/activity/export")
        .acting_as(maria)
        .with_session(session)
        .await;
    file.assert_ok();
    for told in [log, file] {
        told.assert_see("Zamboanga salaries");
        told.assert_dont_see("Zamboanga warning");
        told.assert_dont_see(&warning.to_string());
    }
    // The one who opens both has both.
    assert_eq!(
        shown(&app, &office, jose, lease)
            .await
            .as_array()
            .map(Vec::len),
        Some(2)
    );

    // Whoever is let in later sees it, and no longer once let go.
    let grant = fixtures::grant_person(a, office.payroll, pia.id, "view").await?;
    assert_eq!(
        shown(&app, &office, pia, lease).await,
        json!([["amended_by", "Zamboanga salaries", true]])
    );
    assert_eq!(
        told(&app, &office, pia, lease).await,
        ["added that it is amended by “Zamboanga salaries”"]
    );
    db::query!("DELETE FROM folder_grants WHERE id = {grant}")
        .delete()
        .await?;
    assert_eq!(everything().await, before);
    Ok(())
}

#[laravel::test]
async fn one_in_trash_is_not_shown_and_one_deleted_takes_its_relations(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let (lease, ..) = lease(&office);
    let annex = filed(a, office.contracts, "Annex A", maria.id).await?;
    let addendum = filed(a, office.contracts, "Addendum", maria.id).await?;
    for (document, relation) in [(annex, "attachment_of"), (addendum, "amends")] {
        relate(&app, &office, maria, document, (relation, lease))
            .await
            .assert_redirect();
    }
    let relation = db::query!("SELECT id FROM document_relations WHERE from_id = {annex}")
        .scalar::<Ulid>()
        .await?
        .expect("the relation");

    trash_document(a, annex, maria.id).await?;
    let without = json!([["amended_by", "Addendum", true]]);
    assert_eq!(shown(&app, &office, maria, lease).await, without);
    assert_eq!(told(&app, &office, maria, lease).await.len(), 1);
    assert!(
        offered(&app, &office, maria, lease, "annex")
            .await
            .is_empty()
    );
    remove(&app, &office, maria, lease, relation)
        .await
        .assert_not_found();
    relate(&app, &office, maria, addendum, ("amends", annex))
        .await
        .assert_invalid_messages(&[("other", CHOOSE)]);
    let log = get(&app, &office, maria, "/activity").await;
    log.assert_dont_see("has the attachment");
    log.assert_see("is amended by");

    // Back from Trash, it is related as before.
    app::trash::restore_document(a, maria.id, annex).await?;
    assert_eq!(
        shown(&app, &office, maria, lease).await,
        json!([
            ["amended_by", "Addendum", true],
            ["has_attachment", "Annex A", true]
        ])
    );

    trash_document(a, annex, maria.id).await?;
    app::trash::delete_document(
        &reentered(),
        a,
        maria.id,
        abilities::of(a, maria.id).await?,
        annex,
        app::trash::Category::CleanUp,
        "Filed twice",
    )
    .await?;
    assert_eq!(
        kept(a).await?,
        [("amends".to_owned(), addendum, lease)],
        "only its own relation went with it"
    );
    assert_eq!(shown(&app, &office, maria, lease).await, without);
    assert_eq!(told(&app, &office, maria, lease).await.len(), 1);
    Ok(())
}

#[laravel::test]
async fn it_takes_contribute_on_one_of_the_two(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (jose, vera) = (&office.jose, &office.vera);
    let (lease, ..) = lease(&office);
    let bir = fixtures::folder(a, None, "BIR", true).await?;
    let permit = filed(a, bir, "Permit", jose.id).await?;
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;
    let level = async |level: &str| {
        db::query!("DELETE FROM folder_grants WHERE folder_id = {bir} AND user_id = {vera.id}")
            .delete()
            .await?;
        fixtures::grant_person(a, bir, vera.id, level).await
    };

    // With View on both she reads what others added, and changes nothing.
    level("view").await?;
    fixtures::grant_person(a, bir, jose.id, "contribute").await?;
    relate(&app, &office, vera, permit, ("amends", lease))
        .await
        .assert_forbidden();
    assert_eq!(kept(a).await?, []);
    relate(&app, &office, jose, permit, ("amends", lease))
        .await
        .assert_redirect();
    assert_eq!(
        shown(&app, &office, vera, lease).await,
        json!([["amended_by", "Permit", false]])
    );
    // Its log is not hers to see, whatever is related.
    assert_eq!(
        prop(&app, &office, vera, lease, "activity").await,
        Value::Null
    );
    let relation = only_relation(a).await?;
    remove(&app, &office, vera, lease, relation)
        .await
        .assert_forbidden();
    assert_eq!(kept(a).await?.len(), 1);
    assert_eq!(
        refused("folder:contribute").await?,
        [(Some(vera.id), Some(a)); 2]
    );

    // Contribute on either is enough, from either page.
    level("contribute").await?;
    for page in [lease, permit] {
        let relation = only_relation(a).await?;
        assert_eq!(shown(&app, &office, vera, page).await[0][2], json!(true));
        remove(&app, &office, vera, page, relation)
            .await
            .assert_redirect();
        assert_eq!(kept(a).await?, []);
        let sent = if page == lease {
            ("amended_by", permit)
        } else {
            ("amends", lease)
        };
        relate(&app, &office, vera, page, sent)
            .await
            .assert_redirect();
        assert_eq!(kept(a).await?, [("amends".to_owned(), permit, lease)]);
    }
    Ok(())
}

#[laravel::test]
async fn what_makes_no_sense_is_refused(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let jose = &office.jose;
    let (lease, ..) = lease(&office);
    let addendum = filed(a, office.contracts, "Addendum", jose.id).await?;
    relate(&app, &office, jose, addendum, ("amends", lease))
        .await
        .assert_redirect();
    let entries = logged(a, "document.related").await?.len();

    // The same again, from the other side, and the other way round.
    for (page, relation, other) in [
        (addendum, "amends", lease),
        (lease, "amended_by", addendum),
        (lease, "amends", addendum),
    ] {
        relate(&app, &office, jose, page, (relation, other))
            .await
            .assert_invalid_messages(&[("other", ALREADY)]);
    }
    relate(&app, &office, jose, lease, ("amends", lease))
        .await
        .assert_invalid_messages(&[("other", ITSELF)]);
    relate(&app, &office, jose, lease, ("cites", addendum))
        .await
        .assert_invalid_messages(&[("relation", UNKNOWN)]);
    app.post(format!("/documents/{lease}/related"))
        .acting_as(jose)
        .with_session(in_a(&office))
        .json(json!({ "relation": "amends", "other": "the addendum" }))
        .await
        .assert_invalid_messages(&[("other", CHOOSE)]);
    // An item still in the Inbox has no page yet.
    let inbox = office.pair.a.documents[0];
    relate(&app, &office, jose, lease, ("amends", inbox))
        .await
        .assert_invalid_messages(&[("other", CHOOSE)]);
    assert_eq!(kept(a).await?.len(), 1);
    assert_eq!(logged(a, "document.related").await?.len(), entries);

    // Another relation between the same two is fine.
    relate(&app, &office, jose, addendum, ("replaces", lease))
        .await
        .assert_redirect();
    assert_eq!(kept(a).await?.len(), 2);

    // A relation is removed only on the page of one of its two.
    let third = filed(a, office.contracts, "Third", jose.id).await?;
    let relation = db::query!("SELECT id FROM document_relations WHERE kind = 'amends'")
        .scalar::<Ulid>()
        .await?
        .expect("it");
    // With a relation of its own, so the wrong one could be taken for it.
    let fourth = filed(a, office.contracts, "Fourth", jose.id).await?;
    relate(&app, &office, jose, third, ("amends", fourth))
        .await
        .assert_redirect();
    remove(&app, &office, jose, third, relation)
        .await
        .assert_not_found();
    assert_eq!(kept(a).await?.len(), 3);
    Ok(())
}

#[laravel::test]
async fn the_list_to_choose_from_is_what_the_person_can_open(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let (maria, pia) = (&office.pair.both, &office.pia);
    let (lease, ..) = lease(&office);
    for title in ["Second Invoice", "invoice 100% paid", "Receipt"] {
        filed(a, office.contracts, title, maria.id).await?;
    }
    let receipt = filed(a, office.general, "Delivery", maria.id).await?;
    db::query!("UPDATE documents SET reference = 'INV-7' WHERE id = {receipt}")
        .update()
        .await?;
    filed(a, office.payroll, "Invoice of the payroll", maria.id).await?;
    filed(b, fixtures::general(b).await?, "Invoice of B", maria.id).await?;

    // Those that start with it come first, whatever the capitals.
    assert_eq!(
        offered(&app, &office, maria, lease, "INVOICE").await,
        [
            "invoice 100% paid",
            "Invoice of the payroll",
            "Second Invoice"
        ]
    );
    assert_eq!(
        offered(&app, &office, pia, lease, "invoice").await,
        ["invoice 100% paid", "Second Invoice"]
    );
    // By reference too, and what is typed is text, never a pattern.
    assert_eq!(
        offered(&app, &office, maria, lease, "inv-7").await,
        ["Delivery"]
    );
    assert_eq!(
        offered(&app, &office, maria, lease, "%25").await,
        ["invoice 100% paid"]
    );
    assert!(offered(&app, &office, maria, lease, "%20").await.is_empty());
    // Not the Document itself.
    let own: Option<String> = db::query!("SELECT title FROM documents WHERE id = {lease}")
        .scalar()
        .await?;
    let own = own.expect("its title").replace(' ', "%20");
    assert!(offered(&app, &office, maria, lease, &own).await.is_empty());

    for i in 0..21 {
        filed(a, office.contracts, &format!("Waybill {i:02}"), maria.id).await?;
    }
    let first = offered(&app, &office, maria, lease, "waybill").await;
    assert_eq!((first.len(), first[19].as_str()), (20, "Waybill 19"));
    Ok(())
}

/// Run one statement as the app's role in `company`.
async fn as_app(company: Ulid, sql: &str) -> laravel::Result<()> {
    let sql: &'static str = sql.to_owned().leak();
    tenancy::within(company, async |tx| {
        tx.query(sql).unprepared().await.map(|_| ())
    })
    .await
}

/// As the app's own role, whatever our code does.
#[laravel::test]
async fn the_database_keeps_relations_sound(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let maria = office.pair.both.id;
    let (lease, ..) = lease(&office);
    let other = filed(a, office.contracts, "Addendum", maria).await?;
    let of_b = *office.pair.b.documents.last().expect("B's");
    let insert = |company: Ulid, kind: &str, from: Ulid, to: Ulid| {
        format!(
            "INSERT INTO document_relations (company_id, id, kind, from_id, to_id, created_by)
             VALUES ('{company}', '{}', '{kind}', '{from}', '{to}', {maria})",
            str::ulid()
        )
    };
    as_app(a, &insert(a, "amends", other, lease)).await?;
    for (sql, reason) in [
        (
            insert(a, "amends", lease, other),
            "document_relations_one_of_a_kind",
        ),
        (
            insert(a, "cites", lease, other),
            "document_relations_kind_is_known",
        ),
        (
            insert(a, "replaces", lease, lease),
            "document_relations_join_two",
        ),
        // Another company's Document, and another company's relation.
        (insert(a, "amends", lease, of_b), "document_relations_to"),
        (insert(a, "amends", of_b, lease), "document_relations_from"),
        (insert(b, "amends", of_b, lease), "row-level security"),
        (
            "UPDATE document_relations SET kind = 'replaces'".to_owned(),
            "permission denied",
        ),
    ] {
        let error = as_app(a, &sql).await.expect_err(&sql);
        assert!(format!("{error:#}").contains(reason), "{reason}: {error:#}");
    }
    // Company B's app sees and removes nothing of A's.
    as_app(b, "DELETE FROM document_relations").await?;
    assert_eq!(kept(a).await?, [("amends".to_owned(), other, lease)]);
    as_app(a, "DELETE FROM document_relations").await?;
    assert_eq!(kept(a).await?, []);
    Ok(())
}

#[laravel::test]
fn every_relation_has_its_other_side() {
    for relation in Relation::ALL {
        assert_eq!(relation.other_side().other_side(), relation);
        assert_ne!(relation.other_side(), relation);
        assert_eq!(Relation::from_name(relation.name()), Some(relation));
    }
    assert_eq!(Relation::from_name("cites"), None);
}

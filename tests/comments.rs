//! Comments and mentions (W10.6, D-230): who reads and writes them, who is
//! told, and what is left of one that was deleted.

mod support;

use app::abilities;
use app::activity::Reader;
use app::models::User;
use app::testing::fixtures;
use app::{notifications, personal_data, search, tenancy};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office};
use support::trash::{filed, lease, trash_document};

async fn page(app: &Application, office: &Office, user: &User, document: Ulid) -> Value {
    let page = app
        .get(format!("/documents/{document}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page.assert_inertia()
        .prop("comments")
        .cloned()
        .unwrap_or(Value::Null)
}

async fn say(
    app: &Application,
    office: &Office,
    user: &User,
    document: Ulid,
    comment: &str,
    mentions: &[i64],
) -> TestResponse {
    app.post(format!("/documents/{document}/comments"))
        .acting_as(user)
        .with_session(in_a(office))
        .json(json!({ "comment": comment, "mentions": mentions }))
        .await
}

async fn delete(
    app: &Application,
    office: &Office,
    user: &User,
    document: Ulid,
    comment: Ulid,
) -> TestResponse {
    app.delete(format!("/documents/{document}/comments/{comment}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

/// What the page's notifications of `user` are: "kind title", newest first.
async fn told(office: &Office, user: &User) -> laravel::Result<Vec<String>> {
    let (items, _) = notifications::read(office.pair.a.company, user.id).await?;
    Ok(items
        .iter()
        .map(|one| {
            let one = json!(one);
            format!("{} {}", one["kind"], one["title"]).replace('"', "")
        })
        .collect())
}

fn id_of(comments: &Value, says: &str) -> Ulid {
    let all = comments["comments"].as_array().expect("comments");
    let one = all.iter().find(|one| one["says"] == says).expect(says);
    one["id"].as_str().expect("an id").parse().expect("a key")
}

#[laravel::test]
async fn whoever_contributes_reads_and_writes_them(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let (document, ..) = lease(&office);
    let empty = page(&app, &office, jose, document).await;
    assert_eq!(empty["comments"], json!([]));
    assert_eq!(empty["more"], json!(null));

    say(
        &app,
        &office,
        jose,
        document,
        "  Is the rent right?\r\nPage 2.  ",
        &[],
    )
    .await
    .assert_redirect();
    say(&app, &office, maria, document, "Yes.", &[])
        .await
        .assert_redirect();
    let read = page(&app, &office, jose, document).await;
    let says: Vec<_> = read["comments"]
        .as_array()
        .expect("comments")
        .iter()
        .map(|one| (&one["by"]["name"], &one["says"], &one["can_delete"]))
        .collect();
    assert_eq!(
        json!(says),
        json!([
            [jose.name, "Is the rent right?\nPage 2.", true],
            [maria.name, "Yes.", false],
        ])
    );
    let read = page(&app, &office, maria, document).await;
    assert_eq!(
        read["comments"][0]["can_delete"],
        json!(true),
        "she manages"
    );

    // The log says that, and not what.
    let first = id_of(&read, "Is the rent right?\nPage 2.");
    let entries = logged(a, "document.commented").await?;
    assert_eq!(entries.len(), 2);
    assert_eq!(
        entries[0],
        (document, jose.id, json!({ "comment_id": first }))
    );

    // What cannot be one.
    for wrong in ["", " \n ", &"é".repeat(2001)] {
        say(&app, &office, jose, document, wrong, &[])
            .await
            .assert_invalid(&["comment"]);
    }
    say(&app, &office, jose, document, &"é".repeat(2000), &[])
        .await
        .assert_redirect();
    Ok(())
}

/// Someone with View is told nothing, not even that there are none to see.
#[laravel::test]
async fn someone_with_view_learns_nothing_of_them(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, vera) = (&office.jose, &office.vera);
    let (document, ..) = lease(&office);
    fixtures::grant_person(office.pair.a.company, office.contracts, vera.id, "view").await?;
    say(&app, &office, jose, document, "Draft 3 is wrong", &[])
        .await
        .assert_redirect();
    let comment = id_of(
        &page(&app, &office, jose, document).await,
        "Draft 3 is wrong",
    );

    let hers = app
        .get(format!("/documents/{document}"))
        .acting_as(vera)
        .with_session(in_a(&office))
        .await;
    hers.assert_ok();
    assert_eq!(hers.assert_inertia().prop("comments"), None);
    hers.assert_dont_see("omment");
    say(&app, &office, vera, document, "Me too", &[])
        .await
        .assert_forbidden();
    delete(&app, &office, vera, document, comment)
        .await
        .assert_forbidden();

    // In a Folder closed to someone, and in Trash, there is no Document.
    let closed = filed(office.pair.a.company, office.payroll, "Pay", jose.id).await?;
    let pia = &office.pia;
    say(&app, &office, pia, closed, "What is this?", &[])
        .await
        .assert_not_found();
    trash_document(office.pair.a.company, document, jose.id).await?;
    say(&app, &office, jose, document, "Gone?", &[])
        .await
        .assert_not_found();
    delete(&app, &office, jose, document, comment)
        .await
        .assert_not_found();
    Ok(())
}

/// The roadmap's first criterion.
#[laravel::test]
async fn a_mention_reaches_only_who_can_read_it(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, pia, vera) = (
        office.pair.a.company,
        &office.jose,
        &office.pia,
        &office.vera,
    );
    let document = filed(a, office.contracts, "Supply contract", jose.id).await?;
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;
    let people = page(&app, &office, jose, document).await["people"].clone();
    let names: Vec<_> = people
        .as_array()
        .expect("people")
        .iter()
        .map(|one| one["name"].as_str().expect("a name"))
        .collect();
    assert_eq!(names.len(), 4, "everyone of the company, and nobody else");
    assert!(names.contains(&"Pia Lim") && names.contains(&"Vera Cruz"));

    // Pia can read it; Vera has View, which is not enough.
    let sent = say(
        &app,
        &office,
        jose,
        document,
        "@Pia Lim and @Vera Cruz, is this signed?",
        &[pia.id, vera.id],
    )
    .await;
    sent.assert_redirect();
    let read = page(&app, &office, pia, document).await;
    assert_eq!(
        read["comments"][0]["mentions"],
        json!(["Pia Lim", "Vera Cruz"])
    );
    assert_eq!(told(&office, pia).await?, ["mentioned Supply contract"]);
    assert_eq!(told(&office, vera).await?, Vec::<String>::new());
    assert_eq!(told(&office, jose).await?, Vec::<String>::new(), "his own");
    // Nor is she told once she could read it.
    db::query!("UPDATE folder_grants SET level = 'contribute' WHERE user_id = {vera.id} AND folder_id = {office.contracts}")
        .update()
        .await?;
    assert_eq!(told(&office, vera).await?, Vec::<String>::new());
    Ok(())
}

#[laravel::test]
async fn the_writer_is_told_whom_a_mention_does_not_reach(
    _app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, pia, vera) = (
        office.pair.a.company,
        &office.jose,
        &office.pia,
        &office.vera,
    );
    let document = filed(a, office.payroll, "Pay", jose.id).await?;
    let said = |comment: &str, mentions: Value| {
        serde_json::from_value(json!({ "comment": comment, "mentions": mentions }))
            .expect("a comment")
    };
    let add = async |comment: &str, mentions: Value| {
        app::comments::add(a, jose.id, document, &said(comment, mentions)).await
    };
    let maria = &office.pair.both;
    let text = format!("@Vera Cruz @Pia Lim @{}", maria.name);
    let mut not_told = add(&text, json!([vera.id, pia.id, maria.id, pia.id])).await?;
    not_told.sort();
    assert_eq!(not_told, ["Pia Lim", "Vera Cruz"]);
    // Taken out of the text again, so not mentioned.
    assert_eq!(
        add("Never mind", json!([pia.id])).await?,
        Vec::<String>::new()
    );
    let mentions: Option<i64> =
        db::query!("SELECT count(*) FROM comment_mentions WHERE company_id = {a}")
            .scalar()
            .await?;
    assert_eq!(mentions, Some(3));

    // Someone who left, and someone of the other company, are not on the list.
    db::query!("UPDATE memberships SET deactivated_at = now(), deactivated_by = {jose.id} WHERE company_id = {a} AND user_id = {pia.id}")
        .update()
        .await?;
    let other = User::with_email(office.pair.b.colleague_email)
        .await?
        .expect("B's");
    for (name, id) in [(&pia.name, pia.id), (&other.name, other.id)] {
        let error = add(&format!("@{name}"), json!([id]))
            .await
            .expect_err("not on the list");
        assert!(error.to_string().contains("from the list"), "{error}");
    }
    Ok(())
}

#[laravel::test]
async fn the_page_says_whom_it_did_not_reach(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, pia, vera) = (&office.jose, &office.pia, &office.vera);
    let document = filed(office.pair.a.company, office.payroll, "Pay", jose.id).await?;
    for (comment, mentions, says) in [
        ("Hello", vec![], "Comment added."),
        (
            "@Pia Lim?",
            vec![pia.id],
            "Comment added. Pia Lim can’t read the comments on this Document, so nothing was sent.",
        ),
        (
            "@Pia Lim @Vera Cruz?",
            vec![pia.id, vera.id],
            "Comment added. Pia Lim and Vera Cruz can’t read the comments on this Document, so nothing was sent.",
        ),
    ] {
        let sent = say(&app, &office, jose, document, comment, &mentions).await;
        app.get(format!("/documents/{document}"))
            .acting_as(jose)
            .with_cookies_from(&sent)
            .await
            .assert_inertia()
            .flash("commented", says);
    }
    Ok(())
}

#[laravel::test]
async fn whoever_took_part_or_commented_is_told_once(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, pia, maria) = (
        office.pair.a.company,
        &office.jose,
        &office.pia,
        &office.pair.both,
    );
    // Pia sent it; Jose comments, then she does, then Maria.
    let document = filed(a, office.contracts, "Supply contract", pia.id).await?;
    let one = ["commented Supply contract"];
    say(&app, &office, jose, document, "Is it signed?", &[]).await;
    assert_eq!(told(&office, pia).await?, one);
    assert_eq!(told(&office, jose).await?, Vec::<String>::new());
    say(
        &app,
        &office,
        maria,
        document,
        "@Pia Lim, see page 2",
        &[pia.id],
    )
    .await;
    assert_eq!(
        told(&office, pia).await?,
        ["mentioned Supply contract", "commented Supply contract"]
    );
    assert_eq!(told(&office, jose).await?, one, "he commented before");

    // Deleting one takes its news back, and whoever only wrote that one is
    // told of no more.
    let read = page(&app, &office, jose, document).await;
    delete(&app, &office, jose, document, id_of(&read, "Is it signed?"))
        .await
        .assert_redirect();
    assert_eq!(told(&office, pia).await?, ["mentioned Supply contract"]);
    say(&app, &office, pia, document, "It is", &[]).await;
    assert_eq!(told(&office, jose).await?, one);
    assert_eq!(told(&office, maria).await?, one);

    // With View alone they are told no more.
    db::query!("UPDATE folder_grants SET level = 'view' WHERE company_id = {a} AND folder_id = {office.contracts}")
        .update()
        .await?;
    assert_eq!(told(&office, pia).await?, Vec::<String>::new());
    Ok(())
}

#[laravel::test]
async fn deleting_one_leaves_that_it_was_there(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, pia, maria) = (
        office.pair.a.company,
        &office.jose,
        &office.pia,
        &office.pair.both,
    );
    let document = filed(a, office.contracts, "Supply contract", pia.id).await?;
    say(
        &app,
        &office,
        jose,
        document,
        "Call @Pia Lim at 0917",
        &[pia.id],
    )
    .await;
    say(&app, &office, pia, document, "Mine", &[]).await;
    let read = page(&app, &office, jose, document).await;
    let (his, hers) = (id_of(&read, "Call @Pia Lim at 0917"), id_of(&read, "Mine"));

    // Someone else's takes Manage; and it is looked for on its own Document.
    delete(&app, &office, jose, document, hers)
        .await
        .assert_forbidden();
    let other = filed(a, office.contracts, "Other", jose.id).await?;
    delete(&app, &office, jose, other, his)
        .await
        .assert_not_found();
    let export = office.pair.a.export;
    delete(&app, &office, jose, document, his)
        .await
        .assert_redirect();
    delete(&app, &office, jose, document, his)
        .await
        .assert_not_found();
    delete(&app, &office, maria, document, hers)
        .await
        .assert_redirect();

    let read = page(&app, &office, maria, document).await;
    for one in read["comments"].as_array().expect("comments") {
        assert_eq!(one["says"], json!(null));
        assert_eq!(one["mentions"], json!([]));
        assert_eq!(one["can_delete"], json!(false));
    }
    assert_eq!(read["comments"][0]["by"]["name"], json!(jose.name));
    let gone = logged(a, "document.comment_deleted").await?;
    assert_eq!(
        gone,
        [
            (document, jose.id, json!({ "comment_id": his, "own": true })),
            (
                document,
                maria.id,
                json!({ "comment_id": hers, "own": false })
            ),
        ]
    );
    // An export that had it is withdrawn, and the ledger outside will have it.
    let state: Option<String> = db::query!("SELECT state FROM company_exports WHERE id = {export}")
        .scalar()
        .await?;
    assert_eq!(state.as_deref(), Some("withdrawn"));
    let due: Option<i64> = db::query!(
        "SELECT count(*) FROM deletions_due WHERE company_id = {a} AND kind = 'comment'"
    )
    .scalar()
    .await?;
    assert_eq!(due, Some(2));

    // The database lets the app do it in no other way.
    let kept = fixtures::comment(a, document, "Kept", jose.id).await?;
    for (sql, why) in [
        (
            format!("UPDATE comments SET body = 'Changed' WHERE id = '{kept}'"),
            "permission denied",
        ),
        (
            format!("DELETE FROM comments WHERE id = '{kept}'"),
            "permission denied",
        ),
        (
            format!("SELECT delete_comment('{kept}', NULL)"),
            "kept outside the database",
        ),
    ] {
        let tried = tenancy::within(a, async |tx| {
            tx.query(db::AssertSqlSafe(sql.clone()))
                .unprepared()
                .await?;
            Ok(())
        })
        .await;
        let error = format!("{:#}", tried.expect_err(&sql));
        assert!(error.contains(why), "{sql}: {error}");
    }
    Ok(())
}

#[laravel::test]
async fn the_newest_are_shown_and_earlier_ones_on_request(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let jose = &office.jose;
    let (document, ..) = lease(&office);
    let a = office.pair.a.company;
    for number in 1..=50 {
        fixtures::comment(a, document, &format!("No. {number}"), jose.id).await?;
    }
    let all = |page: &Value| page["comments"].as_array().expect("comments").clone();
    let full = page(&app, &office, jose, document).await;
    assert_eq!(all(&full).len(), 50);
    assert_eq!(full["more"], json!(null), "these are all there are");
    fixtures::comment(a, document, "No. 51", jose.id).await?;
    let first = page(&app, &office, jose, document).await;
    assert_eq!(all(&first).len(), 50);
    assert_eq!(first["comments"][0]["says"], json!("No. 2"));
    assert_eq!(first["comments"][49]["says"], json!("No. 51"));
    assert_eq!(first["more"], json!(100));
    let more = app
        .get(format!("/documents/{document}?comments=100"))
        .acting_as(jose)
        .with_session(in_a(&office))
        .await;
    let more = more
        .assert_inertia()
        .prop("comments")
        .cloned()
        .expect("them");
    assert_eq!(all(&more).len(), 51);
    assert_eq!(more["more"], json!(null));
    // The most a page gives, with one more than that there.
    let by = jose.id;
    db::query!(
        "INSERT INTO comments (company_id, id, document_id, author_id, body)
         SELECT {a}, new_ulid(), {document}, {by}, 'More' FROM generate_series(1, 950)"
    )
    .insert()
    .await?;
    let most = app
        .get(format!("/documents/{document}?comments=1000"))
        .acting_as(jose)
        .with_session(in_a(&office))
        .await;
    let most = most
        .assert_inertia()
        .prop("comments")
        .cloned()
        .expect("them");
    assert_eq!(all(&most).len(), 1000);
    assert_eq!(most["more"], json!(null));
    Ok(())
}

#[laravel::test]
async fn two_of_one_name_are_told_apart(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (document, ..) = lease(&office);
    let other = fixtures::user("pia lim", "pia.lim@delacruz.test").await?;
    fixtures::member(office.pair.a.company, other.id, "Staff").await?;
    let people = page(&app, &office, &office.jose, document).await["people"].clone();
    let emails: Vec<_> = people
        .as_array()
        .expect("people")
        .iter()
        .filter_map(|one| one["email"].as_str())
        .collect();
    assert_eq!(emails, ["pia@delacruz.test", "pia.lim@delacruz.test"]);
    Ok(())
}

/// W11.4: what people said of someone is part of what a company holds.
#[laravel::test]
async fn the_personal_data_page_finds_a_name_in_one(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b, jose, maria) = (
        office.pair.a.company,
        office.pair.b.company,
        &office.jose,
        &office.pair.both,
    );
    let (document, ..) = lease(&office);
    fixtures::comment(a, document, "Ask Liwayway Ocampo first", jose.id).await?;
    let gone = fixtures::comment(a, document, "Liwayway Ocampo again", jose.id).await?;
    app::comments::delete(a, maria.id, document, gone).await?;
    let theirs = *office.pair.b.documents.last().expect("B's");
    fixtures::comment(b, theirs, "Liwayway Ocampo of B", maria.id).await?;
    // In a Confidential folder that this admin is not on the list of.
    let secret = filed(a, office.personnel, "File", jose.id).await?;
    fixtures::comment(a, secret, "Liwayway Ocampo, warned", jose.id).await?;

    let abilities = abilities::of(a, maria.id).await?;
    let reader = Reader {
        user: maria.id,
        abilities,
    };
    let found = personal_data::find(a, reader, &["Liwayway Ocampo".to_owned()]).await?;
    let says: Vec<_> = found.comments.iter().map(|one| one.says.as_str()).collect();
    assert_eq!(says, ["Ask Liwayway Ocampo first"]);
    assert!(!found.more_comments);
    // As many as one report holds, and then one more, which it says.
    for (more, says_so) in [(1999, false), (1, true)] {
        db::query!(
            "INSERT INTO comments (company_id, id, document_id, author_id, body)
             SELECT {a}, new_ulid(), {document}, {maria.id}, 'Liwayway Ocampo' FROM generate_series(1, {more})"
        )
        .insert()
        .await?;
        let found = personal_data::find(a, reader, &["Liwayway Ocampo".to_owned()]).await?;
        assert_eq!((found.comments.len(), found.more_comments), (2000, says_so));
    }
    // And what they wrote themselves.
    let found = personal_data::find(a, reader, std::slice::from_ref(&jose.name)).await?;
    assert_eq!(found.comments.len(), 1);
    // Search does not look in them.
    let hits = tenancy::within(a, async |tx| {
        search::every(tx, &search::Postgres, maria.id, "Liwayway", 10).await
    })
    .await?;
    assert_eq!(hits.1, 0);
    Ok(())
}

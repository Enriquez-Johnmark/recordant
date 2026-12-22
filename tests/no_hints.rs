//! W2.9 (D-154, D-020, D-056): people can see why they can open a Folder,
//! those who manage one can see everyone who can, and nothing reveals what a
//! person cannot open. The acceptance example is built in two look-alike
//! companies: a Finance Folder with 10 Documents, 3 of them in a Restricted
//! subfolder. Someone who manages Finance but cannot open the subfolder gets
//! 7, and no trace of the other 3, on every surface there is: the Folders
//! page and both its panels, the filing picker, the Activity log and the
//! Version and Document routes. An empty state reads the same whether
//! nothing exists or nothing is visible.
//!
//! That both panels always agree with the access check is proven on random
//! Folders and grants in tests/folder_model.rs.

mod support;

use app::abilities;
use app::access::{self, Level};
use app::activity;
use app::folders::{self, NOT_EMPTY};
use app::models::User;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, office};

/// Finance in one company, with 7 Documents in it and 3 in its Restricted
/// subfolder.
struct Finance {
    finance: Ulid,
    minutes: Ulid,
    /// (Document, its first Version) filed in Finance.
    open: Vec<(Ulid, Ulid)>,
    /// The same in the Restricted subfolder.
    hidden: Vec<(Ulid, Ulid)>,
}

/// Words that appear only in or on the Restricted subfolder.
const HIDDEN: [&str; 2] = ["Board minutes", "Merger talks"];

/// Build Finance in `company`, filed by `admin` through the app's own writer
/// so the Activity log has entries for every Document. `colleague` alone is
/// on the Restricted subfolder's list.
async fn finance(company: Ulid, admin: i64, colleague: i64) -> laravel::Result<Finance> {
    let general = fixtures::general(company).await?;
    let finance = fixtures::folder(company, None, "Finance", false).await?;
    fixtures::grant_role(company, finance, "Staff", "contribute").await?;
    let minutes = fixtures::folder(company, Some(finance), "Board minutes", true).await?;
    fixtures::grant_person(company, minutes, colleague, "manage").await?;
    let mut open = Vec::new();
    let mut hidden = Vec::new();
    for i in 0..10 {
        let (title, folder, list) = if i < 7 {
            (format!("Invoice {i}"), finance, &mut open)
        } else {
            (format!("Merger talks {i}"), minutes, &mut hidden)
        };
        let document = fixtures::document(company, &title, admin).await?;
        fixtures::file(company, document, general).await?;
        let version = fixtures::version(company, document, admin).await?;
        app::folders::move_document(company, admin, document, folder).await?;
        list.push((document, version));
    }
    Ok(Finance {
        finance,
        minutes,
        open,
        hidden,
    })
}

struct Example {
    office: Office,
    a: Finance,
    b: Finance,
}

/// The acceptance example in both companies of the pair. Pia, Staff, also
/// manages Finance through a grant of her own.
async fn example() -> laravel::Result<Example> {
    let office = office().await?;
    let admin = office.pair.both.id;
    let a = finance(office.pair.a.company, admin, office.jose.id).await?;
    let their_jose = User::with_email(office.pair.b.colleague_email)
        .await?
        .ok_or_else(|| laravel::Error::msg("no colleague"))?;
    let b = finance(office.pair.b.company, admin, their_jose.id).await?;
    fixtures::grant_person(office.pair.a.company, a.finance, office.pia.id, "manage").await?;
    Ok(Example { office, a, b })
}

async fn folders_page(
    app: &Application,
    office: &Office,
    user: &User,
    query: &str,
) -> TestResponse {
    let page = app
        .get(format!("/folders{query}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page
}

fn prop(page: &TestResponse, name: &str) -> Value {
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// The Folder with this id among the page's Folders.
fn found(folders: &Value, id: Ulid) -> Option<Value> {
    folders
        .as_array()?
        .iter()
        .find(|folder| folder["id"] == json!(id))
        .cloned()
}

/// Nothing of the hidden subfolder, its Documents or company B's Finance.
/// The page echoes the address asked for (Inertia's `url`), which may carry
/// an id the person typed, so that is removed first, and nothing else.
#[track_caller]
fn assert_no_trace(page: &TestResponse, example: &Example, uri: &str) {
    let echo = format!(
        "\"url\":\"{}\"",
        uri.replace('/', "\\/").replace('&', "\\u0026")
    );
    let body = page.text().replace(&echo, "");
    for word in HIDDEN {
        assert!(!body.contains(word), "{uri} shows {word}");
    }
    let ids = [example.a.minutes, example.b.finance, example.b.minutes]
        .into_iter()
        .chain(
            example
                .a
                .hidden
                .iter()
                .chain(&example.b.open)
                .chain(&example.b.hidden)
                .flat_map(|(document, version)| [*document, *version]),
        );
    for id in ids {
        assert!(!body.contains(&id.to_string()), "{uri} shows {id}");
    }
}

#[laravel::test]
async fn ten_documents_three_hidden_show_as_seven_everywhere(
    app: Application,
) -> laravel::Result<()> {
    let example = example().await?;
    let office = &example.office;
    let a = office.pair.a.company;
    let pia = &office.pia;

    // The Folders page: the count is 7, whether Finance or (asked for by its
    // id) the hidden Folder is chosen, in the tree, the panels and the HTML.
    for query in [
        format!("?folder={}", example.a.finance),
        format!("?folder={}", example.a.minutes),
        String::new(),
        format!("?folder={}&tab=access", example.a.finance),
        format!("?folder={}&tab=access", example.a.minutes),
        "?tab=access".to_owned(),
    ] {
        let page = folders_page(&app, office, pia, &query).await;
        assert_no_trace(&page, &example, &format!("/folders{query}"));
        let folders = prop(&page, "folders");
        let finance = found(&folders, example.a.finance).expect("Finance");
        assert_eq!(finance["documents"], json!(7), "asking for {query:?}");
    }
    // Jose, on the subfolder's list, sees its 3 apart from Finance's 7, so
    // the example is what it says.
    let jose = prop(
        &folders_page(&app, office, &office.jose, "").await,
        "folders",
    );
    let counts = [example.a.finance, example.a.minutes]
        .map(|id| found(&jose, id).map(|folder| folder["documents"].clone()));
    assert_eq!(counts, [Some(json!(7)), Some(json!(3))]);

    // The move picker is made from the Folders she manages: only Finance.
    let page = folders_page(&app, office, pia, &format!("?folder={}", example.a.finance)).await;
    let managed: Vec<_> = prop(&page, "folders")
        .as_array()
        .into_iter()
        .flatten()
        .filter(|folder| folder["level"] == json!("manage"))
        .map(|folder| folder["path"].clone())
        .collect();
    assert_eq!(managed, vec![json!("Finance")]);

    // The filing picker.
    let inbox = app
        .get("/inbox")
        .acting_as(pia)
        .with_session(in_a(office))
        .await;
    inbox.assert_ok();
    assert_no_trace(&inbox, &example, "/inbox");
    let picker = prop(&inbox, "folders");
    assert!(found(&picker, example.a.finance).is_some());
    assert!(found(&picker, example.a.minutes).is_none());

    // A Document's page: one moved out of the hidden subfolder does not say
    // where it was, and the other three are nowhere on it (W2.13).
    let moved =
        support::trash::filed(a, example.a.minutes, "Lease of 2024", office.jose.id).await?;
    folders::move_document(a, office.pair.both.id, moved, example.a.finance).await?;
    let uri = format!("/documents/{moved}");
    let page = app
        .get(&uri)
        .acting_as(pia)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page.assert_see("document.moved");
    assert_no_trace(&page, &example, &uri);
    folders::move_document(a, office.pair.both.id, moved, example.a.minutes).await?;

    // The Activity log: the 7 Documents' entries and nothing about the 3.
    let entries = activity::entries(a, pia.id, abilities::of(a, pia.id).await?, 500).await?;
    let read = |document: Ulid| entries.iter().any(|e| e.subject_id == Some(document));
    assert!(example.a.open.iter().all(|(document, _)| read(*document)));
    let written = json!(entries).to_string();
    for word in HIDDEN {
        assert!(!written.contains(word), "the log names {word}");
    }
    for id in example
        .a
        .hidden
        .iter()
        .flat_map(|(document, version)| [*document, *version])
        .chain([example.a.minutes])
    {
        assert!(!written.contains(&id.to_string()), "the log names {id}");
    }

    // The Version and Document routes answer 404 for the 3, exactly as for
    // company B's and for an id that never was, and work for the 7.
    let gone = laravel::str::ulid();
    for (document, version) in [example.a.hidden[0], example.b.open[0], (gone, gone)] {
        for (uri, form) in [
            (format!("/versions/{version}/official"), ("note", "")),
            (format!("/versions/{version}/withdraw"), ("reason", "Old")),
            (
                format!("/documents/{document}/move"),
                ("folder", &*office.general.to_string()),
            ),
        ] {
            app.post(&uri)
                .acting_as(pia)
                .with_session(in_a(office))
                .form([form])
                .await
                .assert_not_found();
        }
    }
    app.post(format!("/versions/{}/official", example.a.open[0].1))
        .acting_as(pia)
        .with_session(in_a(office))
        .form([("note", "")])
        .await
        .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn why_can_i_open_this_names_every_way_in(app: Application) -> laravel::Result<()> {
    let example = example().await?;
    let office = &example.office;
    let a = office.pair.a.company;
    // A Folder inside Finance follows Finance's list.
    let payables = fixtures::folder(a, Some(example.a.finance), "Payables", false).await?;

    let why = async |user: &User, folder: Ulid| -> Value {
        let page = folders_page(&app, office, user, &format!("?folder={folder}&tab=access")).await;
        assert_eq!(prop(&page, "selected"), json!(folder));
        prop(&page, "why")
    };
    // Pia: her own Manage first, then the lower Contribute of her role, both
    // from Finance's list.
    let hers = json!([
        { "via": "person", "role": null, "level": "manage", "list": "Finance" },
        { "via": "role", "role": "Staff", "level": "contribute", "list": "Finance" },
    ]);
    assert_eq!(why(&office.pia, example.a.finance).await, hers);
    assert_eq!(why(&office.pia, payables).await, hers);
    // Jose: a Restricted subfolder's own list, by its path.
    assert_eq!(
        why(&office.jose, example.a.minutes).await,
        json!([{ "via": "person", "role": null, "level": "manage", "list": "Finance › Board minutes" }])
    );
    // An admin: her role, which no list gives; and in a Confidential folder,
    // once she is on its list, only that.
    assert_eq!(
        why(&office.pair.both, example.a.minutes).await,
        json!([{ "via": "admin", "role": "Admin", "level": "manage", "list": null }])
    );
    fixtures::grant_person(a, office.personnel, office.pair.both.id, "view").await?;
    assert_eq!(
        why(&office.pair.both, office.personnel).await,
        json!([{ "via": "person", "role": null, "level": "view", "list": "Personnel" }])
    );

    // Given only the subfolder, Vera is told its own name, never what it is in.
    fixtures::grant_person(a, example.a.minutes, office.vera.id, "view").await?;
    let page = folders_page(
        &app,
        office,
        &office.vera,
        &format!("?folder={}&tab=access", example.a.minutes),
    )
    .await;
    page.assert_dont_see("Finance");
    assert_eq!(
        prop(&page, "why"),
        json!([{ "via": "person", "role": null, "level": "view", "list": "Board minutes" }])
    );
    Ok(())
}

#[laravel::test]
async fn everyone_who_can_open_it_is_for_those_who_manage_it(
    app: Application,
) -> laravel::Result<()> {
    let example = example().await?;
    let office = &example.office;
    let a = office.pair.a.company;
    let person = |user: &User, level: &str, ways: Value| json!({ "id": user.id, "name": user.name, "email": user.email, "level": level, "ways": ways });
    let role_id = async |name: &str| -> laravel::Result<Option<Ulid>> {
        db::query!("SELECT id FROM roles WHERE company_id = {a} AND name = {name}")
            .scalar()
            .await
    };
    // A role on the list that nobody has yet still gets in.
    fixtures::role(a, "Auditor", &["use"]).await?;
    fixtures::grant_role(a, example.a.finance, "Auditor", "view").await?;

    let page = folders_page(
        &app,
        office,
        &office.pia,
        &format!("?folder={}&tab=access", example.a.finance),
    )
    .await;
    let everyone = prop(&page, "access")["everyone"].clone();
    assert_eq!(
        everyone["roles"],
        json!([
            { "id": role_id("Admin").await?, "name": "Admin", "level": "manage", "members": 1 },
            { "id": role_id("Staff").await?, "name": "Staff", "level": "contribute", "members": 2 },
            { "id": role_id("Auditor").await?, "name": "Auditor", "level": "view", "members": 0 },
        ])
    );
    // By level, then name: Maria and Pia manage it, Jose contributes. Vera,
    // a Viewer, is not on the list, nor is anyone of company B.
    assert_eq!(
        everyone["people"],
        json!([
            person(
                &office.pair.both,
                "manage",
                json!([
                    { "via": "admin", "role": "Admin", "level": "manage" },
                ])
            ),
            person(
                &office.pia,
                "manage",
                json!([
                    { "via": "person", "role": null, "level": "manage" },
                    { "via": "role", "role": "Staff", "level": "contribute" },
                ])
            ),
            person(
                &office.jose,
                "contribute",
                json!([
                    { "via": "role", "role": "Staff", "level": "contribute" },
                ])
            ),
        ])
    );
    page.assert_dont_see(office.pair.b.colleague_email);

    // Jose, on Contribute, gets no list of people; neither does Vera.
    for (user, folder) in [
        (&office.jose, example.a.finance),
        (&office.vera, office.general),
    ] {
        let page = folders_page(&app, office, user, &format!("?folder={folder}&tab=access")).await;
        assert_eq!(prop(&page, "selected"), json!(folder));
        assert_eq!(prop(&page, "access"), Value::Null);
        page.assert_dont_see(&office.pia.email);
    }

    // A Confidential folder: its manager sees that no admin gets in. An
    // admin without a grant has only D-152's list of grants.
    let page = folders_page(
        &app,
        office,
        &office.jose,
        &format!("?folder={}&tab=access", office.personnel),
    )
    .await;
    assert_eq!(
        prop(&page, "access")["everyone"],
        json!({
            "roles": [],
            "people": [person(&office.jose, "manage", json!([
                { "via": "person", "role": null, "level": "manage" },
            ]))],
        })
    );
    let page = folders_page(&app, office, &office.pair.both, "").await;
    let closed = prop(&page, "closed");
    assert_eq!(closed[0]["id"], json!(office.personnel));
    assert_eq!(closed[0].get("everyone"), None);
    Ok(())
}

/// A Document has no permissions of its own (D-053), so its answers are its
/// Folder's, asked through the Document's own check. The
/// page itself: `tests/document_page.rs`.
#[laravel::test]
async fn a_documents_answers_are_its_folders(_app: Application) -> laravel::Result<()> {
    let example = example().await?;
    let office = &example.office;
    let a = office.pair.a.company;
    let why = async |user: i64, document: Ulid| {
        access::within(a, user, async |tx, gate| {
            let folder = gate.document(tx, document, Level::View).await?;
            access::why(tx, user, folder).await
        })
        .await
        .map_err(|error| error.status().as_u16())
    };
    let who = async |user: i64, document: Ulid| {
        access::within(a, user, async |tx, gate| {
            let folder = gate.document(tx, document, Level::Manage).await?;
            access::everyone(tx, folder).await
        })
        .await
        .map_err(|error| error.status().as_u16())
    };
    let open = example.a.open[0].0;
    let hidden = example.a.hidden[0].0;
    let (pia, jose, maria) = (office.pia.id, office.jose.id, office.pair.both.id);

    let hers = why(pia, open).await.expect("Pia opens it");
    let levels: Vec<_> = hers.iter().map(|reason| reason.way.level).collect();
    assert_eq!(levels, [Level::Manage, Level::Contribute]);
    assert_eq!(hers[0].list.as_deref(), Some("Finance"));
    assert_eq!(why(pia, hidden).await, Err(404));

    let everyone = who(pia, open).await.expect("Pia manages it");
    let people: Vec<_> = everyone.people.iter().map(|p| (p.id, p.level)).collect();
    assert_eq!(
        people,
        [
            (maria, Level::Manage),
            (pia, Level::Manage),
            (jose, Level::Contribute),
        ]
    );
    // Contribute is not enough for who, and the hidden one is not there.
    assert_eq!(who(jose, open).await, Err(403));
    assert_eq!(who(pia, hidden).await, Err(404));
    assert_eq!(who(maria, example.b.open[0].0).await, Err(404));
    Ok(())
}

#[laravel::test]
async fn an_empty_state_reads_the_same_whether_nothing_exists_or_nothing_is_visible(
    app: Application,
) -> laravel::Result<()> {
    let example = example().await?;
    let office = &example.office;
    let a = office.pair.a.company;
    // Nena can open nothing in a company full of Folders and Documents; Tess
    // works in one that has none at all.
    let none = fixtures::company("Cebu Trading", "cebu").await?;
    db::query!("DELETE FROM folders WHERE company_id = {none}")
        .delete()
        .await?;
    let mut people = Vec::new();
    for (company, name, email) in [
        (a, "Nena", "nena@delacruz.test"),
        (none, "Tess", "tess@cebu.test"),
    ] {
        fixtures::role(company, "Clerk", &["use"]).await?;
        let user = fixtures::user(name, email).await?;
        fixtures::member(company, user.id, "Clerk").await?;
        people.push((company, user));
    }
    let mut pages = Vec::new();
    for (company, user) in &people {
        // Asked for by id, a Folder they cannot open changes nothing.
        for query in [
            String::new(),
            "?tab=access".to_owned(),
            format!("?folder={}", example.a.finance),
            format!("?folder={}&tab=access", example.a.finance),
        ] {
            let page = app
                .get(format!("/folders{query}"))
                .acting_as(user)
                .with_session(json!({ "company_id": company.to_string() }))
                .await;
            page.assert_ok();
            pages.push(
                [
                    "folders",
                    "selected",
                    "documents",
                    "why",
                    "access",
                    "closed",
                    "can_create_top_level",
                ]
                .map(|name| prop(&page, name)),
            );
        }
        let inbox = app
            .get("/inbox")
            .acting_as(user)
            .with_session(json!({ "company_id": company.to_string() }))
            .await;
        inbox.assert_ok();
        assert_eq!(prop(&inbox, "folders"), json!([]));
        let entries = activity::entries(
            *company,
            user.id,
            abilities::of(*company, user.id).await?,
            500,
        )
        .await?;
        assert_eq!(entries, Vec::new());
    }
    assert_eq!(
        pages[0],
        [
            json!([]),
            Value::Null,
            Value::Null,
            json!([]),
            Value::Null,
            json!([]),
            json!(false)
        ]
    );
    assert!(pages.iter().all(|page| *page == pages[0]), "{pages:?}");

    // To Pia, a Folder whose only contents are hidden reads like an empty
    // one, but for its name.
    let bare = fixtures::folder(a, None, "Aaa", false).await?;
    let holder = fixtures::folder(a, None, "Bbb", false).await?;
    let sealed = fixtures::folder(a, Some(holder), "Board minutes", true).await?;
    let document = fixtures::document(a, "Merger talks", office.jose.id).await?;
    fixtures::file(a, document, sealed).await?;
    for folder in [bare, holder] {
        fixtures::grant_person(a, folder, office.pia.id, "manage").await?;
    }
    let folders = prop(
        &folders_page(&app, office, &office.pia, "").await,
        "folders",
    );
    let [bare_row, holder_row] = [bare, holder].map(|id| {
        let mut row = found(&folders, id).expect("a Folder Pia manages");
        for field in ["id", "name", "path"] {
            row[field] = Value::Null;
        }
        row
    });
    assert_eq!(bare_row, holder_row);
    // Deleting it is refused, on purpose, without saying what or how much is
    // in it (D-154).
    app.delete(format!("/folders/{holder}"))
        .acting_as(&office.pia)
        .with_session(in_a(office))
        .from("/folders")
        .await
        .assert_invalid_messages(&[("folder", NOT_EMPTY)]);
    Ok(())
}

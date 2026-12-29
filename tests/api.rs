//! W15.1 (D-240): the API, through its routes, in a look-alike pair of
//! companies. What a key reaches is what whoever made it can open, and no
//! more; it stops the moment they may not; and `docs/api/openapi.json` says
//! what every route asks for and answers. That no key reaches another company
//! is in tests/isolation.rs; how one is made in tests/connections.rs.

mod support;

use std::collections::BTreeSet;

use app::connections::Scope;
use app::http::handlers::api::DESCRIPTION;
use app::http::middleware::REQUESTS_A_MINUTE;
use app::models::User;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, logged, office, refused};
use support::storage::{app_with_storage, pdf, put_part, storage_running};
use support::trash::filed;

const ALL: &str = "read,download,write,send";

fn description() -> Value {
    serde_json::from_str(DESCRIPTION).expect("JSON")
}

/// `user`'s key in company A, for a connection with `scopes`.
async fn key(office: &Office, user: &User, scopes: &str) -> laravel::Result<String> {
    let a = office.pair.a.company;
    fixtures::connection(a, user.id, scopes).await?;
    Ok(fixtures::key_of(a, user.id))
}

/// Let everyone in company A connect software, whatever their role: who may
/// is in tests/connections.rs.
async fn all_may_connect(office: &Office) -> laravel::Result<()> {
    let a = office.pair.a.company;
    db::query!(
        "UPDATE roles SET abilities = abilities || 'connect'::text
         WHERE company_id = {a} AND NOT 'connect' = ANY (abilities) AND preset IS DISTINCT FROM 'admin'"
    )
    .update()
    .await?;
    Ok(())
}

async fn raw(sql: &str) -> laravel::Result<()> {
    let sql = sql.to_owned();
    db::transaction(async |tx| tx.query(db::AssertSqlSafe(sql.clone())).unprepared().await).await?;
    Ok(())
}

async fn get(app: &Application, key: &str, path: &str) -> TestResponse {
    app.get(format!("/api/v1{path}")).token(key).await
}

/// The same, answered, and what it holds.
async fn read(app: &Application, key: &str, path: &str) -> Value {
    let answer = get(app, key, path).await;
    assert_eq!(answer.status(), 200, "{path}: {}", answer.text());
    answer.json()
}

async fn post(app: &Application, key: &str, path: &str, body: Value) -> TestResponse {
    app.post(format!("/api/v1{path}"))
        .token(key)
        .json(body)
        .await
}

/// What is wrong with `value` as `schema` has it, with `at` as where it is.
/// It knows the words the description uses, and refuses any other.
fn misfits(all: &Value, schema: &Value, value: &Value, at: &str) -> Vec<String> {
    if let Some(name) = schema["$ref"].as_str() {
        let name = name.trim_start_matches("#/components/schemas/");
        let schema = &all["components"]["schemas"][name];
        assert!(schema.is_object(), "no schema {name}");
        return misfits(all, schema, value, at);
    }
    let known = [
        "type",
        "description",
        "examples",
        "enum",
        "format",
        "items",
        "properties",
        "required",
        "additionalProperties",
        "maxLength",
    ];
    for word in schema.as_object().expect("a schema").keys() {
        assert!(known.contains(&word.as_str()), "{at}: what is {word}?");
    }
    let is = match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "integer",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    let fits = match &schema["type"] {
        Value::Null => true,
        Value::Array(any) => any.iter().any(|one| one == is),
        one => one == is,
    };
    let mut wrong = Vec::new();
    if !fits {
        wrong.push(format!("{at} is {is}, not {}", schema["type"]));
    }
    if let Some(choices) = schema["enum"].as_array()
        && !choices.contains(value)
    {
        wrong.push(format!("{at} is {value}, which is not in the list"));
    }
    if let (Some(text), Some(format)) = (value.as_str(), schema["format"].as_str()) {
        let right = match format {
            "date" => text.parse::<laravel::time::civil::Date>().is_ok(),
            "date-time" => text.parse::<laravel::time::Timestamp>().is_ok(),
            _ => panic!("{at}: what is {format}?"),
        };
        if !right {
            wrong.push(format!("{at} is {text}, not a {format}"));
        }
    }
    for (index, one) in value.as_array().into_iter().flatten().enumerate() {
        wrong.extend(misfits(
            all,
            &schema["items"],
            one,
            &format!("{at}[{index}]"),
        ));
    }
    if let (Some(parts), Some(described)) = (value.as_object(), schema["properties"].as_object()) {
        for (name, one) in parts {
            match described.get(name) {
                Some(schema) => wrong.extend(misfits(all, schema, one, &format!("{at}.{name}"))),
                None if schema["additionalProperties"] == false => {
                    wrong.push(format!("{at}.{name} is not described"));
                }
                None => {}
            }
        }
        for name in schema["required"].as_array().into_iter().flatten() {
            if !parts.contains_key(name.as_str().expect("a name")) {
                wrong.push(format!("{at} has no {name}"));
            }
        }
    }
    wrong
}

/// Whether `answer` is what the description says of `method route`.
#[track_caller]
fn fits(method: &str, route: &str, answer: &TestResponse) {
    let all = description();
    let status = answer.status().as_u16().to_string();
    let mut said = &all["paths"][route][method]["responses"][&status];
    if let Some(name) = said["$ref"].as_str() {
        let name = name.trim_start_matches("#/components/responses/");
        said = &all["components"]["responses"][name];
    }
    let schema = &said["content"]["application/json"]["schema"];
    assert!(
        schema.is_object(),
        "{method} {route} answered {status}, which is not described: {}",
        answer.text()
    );
    let wrong = misfits(&all, schema, &answer.json(), "answer");
    assert!(wrong.is_empty(), "{method} {route}: {}", wrong.join("\n"));
}

#[laravel::test]
fn every_route_is_described_and_every_description_has_its_route(app: Application) {
    let routes: BTreeSet<(String, String)> = app
        .routes()
        .iter()
        .filter_map(|route| {
            let path = route.uri.strip_prefix("/api/v1")?;
            // What answers an address that is none (the test below).
            if path == "/{fallback}" {
                return None;
            }
            let method = route.methods.iter().find(|method| *method != "HEAD")?;
            Some((path.to_owned(), method.to_lowercase()))
        })
        .collect();
    let all = description();
    let described: BTreeSet<(String, String)> = all["paths"]
        .as_object()
        .expect("paths")
        .iter()
        .flat_map(|(path, of)| {
            let methods = of.as_object().expect("a path").keys();
            methods
                .filter(|method| *method != "parameters")
                .map(|method| (path.clone(), method.clone()))
        })
        .collect();
    assert_eq!(routes, described);
    assert!(routes.len() > 25, "{routes:?}");
    // Every address and every schema it names is there, and is used.
    let text = all.to_string();
    let schemas = all["components"]["schemas"].as_object().expect("schemas");
    for name in schemas.keys() {
        assert!(
            text.contains(&format!("\"#/components/schemas/{name}\"")),
            "{name} is never used"
        );
    }
    for part in text.split("\"#/components/schemas/").skip(1) {
        let name = part.split('"').next().expect("a name");
        assert!(schemas.contains_key(name), "there is no {name}");
    }
    let message = &all["components"]["responses"]["429"]["description"];
    let limit = format!("More than {REQUESTS_A_MINUTE} requests in a minute.");
    assert!(
        message
            .as_str()
            .is_some_and(|text| text.starts_with(&limit))
    );
}

/// The description is for everyone; everything else needs a key, says so in
/// JSON whatever the software said it reads, and a page elsewhere is not
/// told that it may ask.
#[laravel::test]
async fn nothing_but_the_description_is_there_without_a_key(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let there = app.get("/api/v1/openapi.json").await;
    there.assert_ok();
    assert_eq!(there.json(), description());

    let all = description();
    let session = support::folders::in_a(&office);
    for (path, of) in all["paths"].as_object().expect("paths") {
        for method in of.as_object().expect("a path").keys() {
            if method == "parameters" || path == "/openapi.json" {
                continue;
            }
            let uri = format!("/api/v1{}", path.replace("{number}", "1"));
            for key in [None, Some("rcd_nobody"), Some("nobody")] {
                let request = match method.as_str() {
                    "get" => app.get(&uri),
                    "post" => app.post(&uri),
                    "delete" => app.delete(&uri),
                    _ => panic!("what is {method}?"),
                };
                // Someone signed in to the app has no key either.
                let request = request.with_session(session.clone());
                let answer = match key {
                    Some(key) => request.token(key).await,
                    None => request.await,
                };
                assert_eq!(answer.status(), 401, "{method} {path} with {key:?}");
                assert!(answer.json()["message"].is_string(), "{method} {path}");
            }
        }
    }
    let nowhere = app.get("/api/v1/nowhere").await;
    assert_eq!(nowhere.status(), 404);
    assert!(nowhere.json()["message"].is_string());

    let elsewhere = app
        .get("/api/v1/openapi.json")
        .header("origin", "https://elsewhere.test")
        .await;
    assert!(elsewhere.header("access-control-allow-origin").is_none());
    Ok(())
}

/// Each route needs the scope its description names, and a key without it is
/// refused in our Security log too.
#[laravel::test]
async fn a_key_does_what_its_scopes_say(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let key = key(&office, maria, ALL).await?;
    let all = description();
    let mut routes = 0;
    for (path, of) in all["paths"].as_object().expect("paths") {
        for (method, said) in of.as_object().expect("a path") {
            let Some(scope) = said["x-scope"].as_str() else {
                assert!(
                    ["/me", "/openapi.json"].contains(&path.as_str()) || method == "parameters",
                    "{method} {path} names no scope"
                );
                continue;
            };
            let others: Vec<_> = Scope::ALL
                .iter()
                .map(|scope| scope.name())
                .filter(|name| *name != scope)
                .collect();
            let others = others.join(",");
            db::query!("UPDATE connections SET scopes = string_to_array({others}, ',') WHERE company_id = {a}")
                .update()
                .await?;
            let mut uri = format!("/api/v1{}", path.replace("{number}", "1"));
            while let Some((before, rest)) = uri.split_once('{') {
                let (_, after) = rest.split_once('}').expect("its end");
                uri = format!("{before}{a}{after}");
            }
            let body = json!({
                "name": "Ang", "kind": "person", "revision": 1, "parts": [1], "to": "contact",
                "filename": "a.pdf", "mime_type": "application/pdf", "size": 9
            });
            let answer = match method.as_str() {
                "get" => app.get(&uri).token(&key).await,
                "post" => app.post(&uri).token(&key).json(body).await,
                _ => app.delete(&uri).token(&key).await,
            };
            assert_eq!(answer.status(), 403, "{method} {path}: {}", answer.text());
            assert_eq!(
                answer.json()["message"],
                json!(format!(
                    "This connection does not have the scope \"{scope}\"."
                )),
                "{method} {path}"
            );
            fits(method, path, &answer);
            routes += 1;
        }
    }
    assert_eq!(
        refused("not_in_scope").await?,
        vec![(Some(maria.id), Some(a)); routes]
    );
    Ok(())
}

/// A connection sees the Folders, Documents, Drafts and TINs its maker sees,
/// and is told of no others.
#[laravel::test]
async fn a_key_sees_no_more_than_whoever_made_it(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    all_may_connect(&office).await?;
    let a = office.pair.a.company;
    let jose = office.jose.id;
    let contact = fixtures::contact(a, "Ana Cruz", Some("123456782"), jose).await?;
    db::query!("UPDATE contacts SET kind = 'person' WHERE id = {contact}")
        .update()
        .await?;
    let about: Option<Ulid> =
        db::query!("SELECT id FROM link_types WHERE company_id = {a} AND name = 'About'")
            .scalar()
            .await?;
    let about = about.expect("a Link type");
    let mut documents = Vec::new();
    for (folder, title) in [
        (office.contracts, "Lease"),
        (office.payroll, "Payroll advice"),
        (office.personnel, "Contract of J. Reyes"),
    ] {
        let document = filed(a, folder, title, jose).await?;
        let link = laravel::str::ulid();
        db::query!(
            "INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, created_by)
             VALUES ({a}, {link}, {document}, {about}, {contact}, {jose})"
        )
        .insert()
        .await?;
        documents.push(document);
    }
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;

    let cases: [(&User, [bool; 3], bool); 4] = [
        (&office.jose, [true, true, true], true),
        (&office.pia, [true, false, false], true),
        (&office.vera, [true, false, false], false),
        (&office.pair.both, [true, true, false], true),
    ];
    for (person, opens, contributes) in cases {
        let who = &person.name;
        let key = key(&office, person, ALL).await?;
        let folders = read(&app, &key, "/folders").await.to_string();
        for (folder, opens) in [office.contracts, office.payroll, office.personnel]
            .iter()
            .zip(opens)
        {
            assert_eq!(
                folders.contains(&folder.to_string()),
                opens,
                "{who} {folder}"
            );
            let list = get(&app, &key, &format!("/folders/{folder}/documents")).await;
            assert_eq!(list.status(), if opens { 200 } else { 404 }, "{who}");
        }
        let linked = read(&app, &key, &format!("/contacts/{contact}/documents")).await;
        let count = opens.iter().filter(|opens| **opens).count();
        assert_eq!(linked["total"], json!(count), "{who}");
        assert_eq!(
            linked["data"].as_array().map(Vec::len),
            Some(count),
            "{who}"
        );
        for (document, opens) in documents.iter().zip(opens) {
            let answer = get(&app, &key, &format!("/documents/{document}")).await;
            assert_eq!(answer.status(), if opens { 200 } else { 404 }, "{who}");
            assert_eq!(linked.to_string().contains(&document.to_string()), opens);
            let file = get(
                &app,
                &key,
                &format!("/documents/{document}/versions/1/file"),
            )
            .await;
            // A Viewer downloads nothing, whatever it is.
            if !opens {
                let refused = if contributes { 404 } else { 403 };
                assert_eq!(file.status(), refused, "{who}");
            }
        }
        // Its one Version is a Draft: nothing for someone with View.
        let lease = read(&app, &key, &format!("/documents/{}", documents[0])).await;
        let versions = lease["data"]["versions"].as_array().map(Vec::len);
        assert_eq!(versions, Some(usize::from(contributes)), "{who}");
        // A person's TIN is for whoever may change Contacts.
        for path in [format!("/contacts/{contact}"), "/contacts?q=Ana".to_owned()] {
            let there = read(&app, &key, &path).await.to_string();
            assert_eq!(there.contains("123"), contributes, "{who} {path}: {there}");
        }
    }
    Ok(())
}

/// Every answer about something that is there, as the description has it.
#[laravel::test]
async fn an_answer_is_what_the_description_says(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let pair = &office.pair;
    let a = &pair.a;
    let maria = &pair.both;
    let key = key(&office, maria, ALL).await?;
    let mut added = Vec::new();
    for (route, form) in [
        (
            "/contacts",
            json!({
                "name": "Ang Realty", "kind": "organisation", "client": true, "tin": "123-456-782",
                "people": [{ "name": "Rey Ang", "job": "Owner" }]
            }),
        ),
        (
            "/projects",
            json!({ "name": "Fit-out", "code": "F-1", "contact": a.contacts[0], "starts_on": "2026-01-05" }),
        ),
    ] {
        let answer = post(&app, &key, route, form).await;
        assert_eq!(answer.status(), 201, "{}", answer.text());
        fits("post", route, &answer);
        let one = answer.json()["data"].clone();
        added.push((route, one["id"].as_str().expect("an id").to_owned(), one));
    }
    // What a change answers, sent as it was read.
    for (route, id, one) in &added {
        let mut form = one.clone();
        form["name"] = json!("Another name");
        form["contact"] = json!(a.contacts[0]);
        let answer = post(&app, &key, &format!("{route}/{id}"), form).await;
        answer.assert_ok();
        let name = if *route == "/contacts" {
            "{contact}"
        } else {
            "{project}"
        };
        fits("post", &format!("{route}/{name}"), &answer);
        assert_eq!(answer.json()["data"]["name"], json!("Another name"));
        assert_eq!(answer.json()["data"]["revision"], json!(2));
        // The rest stayed.
        for (part, value) in one.as_object().expect("a record") {
            if !["name", "revision"].contains(&part.as_str()) {
                assert_eq!(&answer.json()["data"][part], value, "{route} {part}");
            }
        }
    }

    let lease = *a.documents.last().expect("the Lease");
    let contract = fixtures::preset_type(a.company, "contract").await?;
    let field: Option<Ulid> =
        db::query!("SELECT id FROM document_type_fields WHERE type_id = {contract} AND kind = 'text' ORDER BY position LIMIT 1")
            .scalar()
            .await?;
    let field = field.expect("a field").to_string();
    db::query!(
        "UPDATE documents SET document_type_id = {contract}, reference = 'L-1', document_date = '2026-01-02',
                amount = 1234.5, currency = 'PHP', expiry_date = '2026-02-03', sensitivity = 'internal',
                type_details = jsonb_build_object({field}::text, 'Ang Realty')
         WHERE id = {lease}"
    )
    .update()
    .await?;
    let linking = {
        let types = read(&app, &key, "/link-types").await;
        let about = types["data"].as_array().expect("types").iter();
        about
            .filter(|one| one["for_contacts"] == true && one["for_projects"] == true)
            .map(|one| one["id"].clone())
            .next()
            .expect("a type for both")
    };
    let links = format!("/documents/{lease}/links");
    for (to, id) in [("contact", a.contacts[0]), ("project", a.projects[0])] {
        let form = json!({ "to": to, "id": id, "link_type": linking });
        let answer = post(&app, &key, &links, form).await;
        answer.assert_ok();
        fits("post", "/documents/{document}/links", &answer);
    }
    let folder = a.folders[1];
    let (contact, project) = (a.contacts[0], a.projects[0]);
    for (route, path) in [
        ("/me", "/me".to_owned()),
        ("/folders", "/folders".to_owned()),
        (
            "/folders/{folder}/documents",
            format!("/folders/{folder}/documents"),
        ),
        ("/document-types", "/document-types".to_owned()),
        ("/link-types", "/link-types".to_owned()),
        ("/documents/{document}", format!("/documents/{lease}")),
        ("/contacts", "/contacts".to_owned()),
        ("/contacts/{contact}", format!("/contacts/{contact}")),
        (
            "/contacts/{contact}/documents",
            format!("/contacts/{contact}/documents"),
        ),
        ("/projects", "/projects".to_owned()),
        ("/projects/{project}", format!("/projects/{project}")),
        (
            "/projects/{project}/documents",
            format!("/projects/{project}/documents"),
        ),
    ] {
        let answer = get(&app, &key, &path).await;
        answer.assert_ok();
        fits("get", route, &answer);
        let data = &answer.json()["data"];
        assert!(
            data.is_object() || data.as_array().is_some_and(|all| !all.is_empty()),
            "{route} is empty"
        );
    }
    let one = read(&app, &key, &format!("/documents/{lease}")).await["data"].clone();
    assert_eq!(one["amount"], json!("1234.50"));
    assert_eq!(one["folder_id"], json!(folder));
    assert_eq!(one["versions"].as_array().map(Vec::len), Some(2));
    let said = one["fields"].as_array().expect("fields").iter();
    let said: Vec<_> = said.filter(|one| one["value"] == "Ang Realty").collect();
    assert_eq!(said.len(), 1, "{one}");
    let link = one["links"][0]["id"].as_str().expect("a Link").to_owned();
    let gone = app
        .delete(format!("/api/v1/documents/{lease}/links/{link}"))
        .token(&key)
        .await;
    gone.assert_ok();
    fits("delete", "/documents/{document}/links/{link}", &gone);
    assert!(!gone.text().contains(&link));

    // A filter of the Folders page, and one that does not fit.
    let list = format!("/folders/{folder}/documents");
    for (filter, count) in [("reference=L-1", 1), ("reference=L-2", 0), ("type=none", 1)] {
        let found = get(&app, &key, &format!("{list}?{filter}")).await;
        assert_eq!(found.json()["total"], json!(count), "{filter}");
    }
    let me = read(&app, &key, "/me").await;
    assert_eq!(me["data"]["company"], json!(a.name));
    assert_eq!(
        me["data"]["scopes"],
        json!(["read", "download", "write", "send"])
    );
    Ok(())
}

/// A change that does not fit is refused in the words of the page's form, and
/// one from before somebody else's change too.
#[laravel::test]
async fn a_change_that_does_not_fit_is_refused(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = &office.pair.a;
    let key = key(&office, &office.pair.both, ALL).await?;
    let (contact, project) = (a.contacts[0], a.projects[0]);
    let lease = a.documents.last().expect("the Lease");
    let santos = json!({ "name": "Santos Hardware", "kind": "organisation" });
    let mut old = santos.clone();
    old["revision"] = json!(7);
    for (route, path, body, field) in [
        (
            "/contacts",
            "/contacts".to_owned(),
            json!({ "kind": "person" }),
            "name",
        ),
        (
            "/contacts",
            "/contacts".to_owned(),
            santos.clone(),
            "already_there",
        ),
        (
            "/contacts/{contact}",
            format!("/contacts/{contact}"),
            santos.clone(),
            "revision",
        ),
        (
            "/contacts/{contact}",
            format!("/contacts/{contact}"),
            old,
            "revision",
        ),
        ("/projects", "/projects".to_owned(), json!({}), "name"),
        (
            "/projects/{project}",
            format!("/projects/{project}"),
            json!({ "name": "A" }),
            "revision",
        ),
        (
            "/documents/{document}/links",
            format!("/documents/{lease}/links"),
            json!({ "to": "contact", "id": contact }),
            "link_type",
        ),
    ] {
        let answer = post(&app, &key, &path, body).await;
        answer.assert_invalid(&[field]);
        fits("post", route, &answer);
    }
    let mut anyway = santos;
    anyway["anyway"] = json!(true);
    post(&app, &key, "/contacts", anyway)
        .await
        .assert_status(201);
    Ok(())
}

/// The moment its maker may not, or the company does not want it, a key is
/// as good as none.
#[laravel::test]
async fn a_key_stops_when_its_maker_may_not(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    all_may_connect(&office).await?;
    let a = office.pair.a.company;
    let pia = office.pia.id;
    let key = key(&office, &office.pia, ALL).await?;
    let asks = async || get(&app, &key, "/folders").await.status().as_u16();
    assert_eq!(asks().await, 200);
    for (stop, go_on, status) in [
        (
            format!(
                "UPDATE memberships SET deactivated_at = now(), deactivated_by = {pia} WHERE company_id = '{a}' AND user_id = {pia}"
            ),
            format!(
                "UPDATE memberships SET deactivated_at = NULL, deactivated_by = NULL WHERE company_id = '{a}' AND user_id = {pia}"
            ),
            401,
        ),
        (
            format!(
                "UPDATE companies SET status = 'suspended', suspended_at = now() WHERE id = '{a}'"
            ),
            format!("UPDATE companies SET status = 'active', suspended_at = NULL WHERE id = '{a}'"),
            401,
        ),
        (
            format!("UPDATE users SET email_verified_at = NULL WHERE id = {pia}"),
            format!("UPDATE users SET email_verified_at = now() WHERE id = {pia}"),
            401,
        ),
        (
            format!(
                "UPDATE connections SET created_at = now() - interval '2 days', expires_at = now() - interval '1 second' WHERE company_id = '{a}'"
            ),
            format!(
                "UPDATE connections SET expires_at = now() + interval '1 day' WHERE company_id = '{a}'"
            ),
            401,
        ),
        (
            format!(
                "UPDATE roles SET abilities = array_remove(abilities, 'connect') WHERE company_id = '{a}' AND preset = 'staff'"
            ),
            format!(
                "UPDATE roles SET abilities = abilities || 'connect'::text WHERE company_id = '{a}' AND preset = 'staff'"
            ),
            403,
        ),
        (
            format!(
                "UPDATE roles SET abilities = ARRAY['connect'] WHERE company_id = '{a}' AND preset = 'staff'"
            ),
            format!(
                "UPDATE roles SET abilities = ARRAY['connect', 'use', 'download'] WHERE company_id = '{a}' AND preset = 'staff'"
            ),
            403,
        ),
    ] {
        raw(&stop).await?;
        assert_eq!(asks().await, status, "{stop}");
        raw(&go_on).await?;
        assert_eq!(asks().await, 200, "{go_on}");
    }
    // A role without downloads: the scope alone does not give them.
    db::query!("UPDATE roles SET abilities = ARRAY['use', 'connect'] WHERE company_id = {a} AND preset = 'staff'")
        .update()
        .await?;
    let lease = office.pair.a.documents.last().expect("the Lease");
    let file = get(&app, &key, &format!("/documents/{lease}/versions/1/file")).await;
    assert_eq!(file.status(), 403);
    file.assert_see("does not allow downloads");
    db::query!("UPDATE connections SET ended_at = now(), ended_by = {pia} WHERE company_id = {a}")
        .update()
        .await?;
    let ended = get(&app, &key, "/folders").await;
    assert_eq!(ended.status(), 401);
    fits("get", "/folders", &ended);
    assert!(!ended.text().contains("ended"), "{}", ended.text());
    Ok(())
}

/// A company whose contract ended reads on, and changes nothing (D-200).
#[laravel::test]
async fn a_company_that_leaves_is_only_read(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let key = key(&office, &office.pair.both, ALL).await?;
    db::query!("UPDATE companies SET leaving_at = now() WHERE id = {a}")
        .update()
        .await?;
    get(&app, &key, "/contacts").await.assert_ok();
    let form = json!({ "name": "Ang", "kind": "person", "filename": "a.pdf", "mime_type": "application/pdf", "size": 9 });
    for path in ["/contacts", "/projects", "/uploads"] {
        let refused = post(&app, &key, path, form.clone()).await;
        assert_eq!(refused.status(), 403);
        fits("post", path, &refused);
        refused.assert_see(app::leaving::read_only().split('.').next().expect("words"));
    }
    Ok(())
}

/// Each change is in the Activity log as its maker's, with the connection's
/// name; what they do themselves has none.
#[laravel::test]
async fn the_log_says_what_was_done_through_it(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let key = key(&office, maria, ALL).await?;
    let form = json!({ "name": "Ang Realty", "kind": "organisation" });
    post(&app, &key, "/contacts", form).await.assert_status(201);
    app.post("/contacts")
        .acting_as(maria)
        .with_session(support::folders::in_a(&office))
        .json(json!({ "name": "Bay Realty", "kind": "organisation" }))
        .await
        .assert_redirect();
    let entries = logged(a, "contact.added").await?;
    let last: Vec<_> = entries.iter().rev().take(2).collect();
    assert!(last.iter().all(|(_, actor, _)| *actor == maria.id));
    assert_eq!(last[1].2["through"], json!("Ledger app"));
    assert_eq!(last[0].2.get("through"), None);

    let page = app
        .get("/activity")
        .acting_as(maria)
        .with_session(support::folders::in_a(&office))
        .await;
    page.assert_see("Through the connection “Ledger app”");
    // When it was last used is noted, once a minute at most.
    let used: Option<bool> =
        db::query!("SELECT last_used_at IS NOT NULL FROM connections WHERE company_id = {a}")
            .scalar()
            .await?;
    assert_eq!(used, Some(true));
    Ok(())
}

/// One connection that asks too much is stopped, and only that one.
#[laravel::test]
async fn a_key_asks_so_often_a_minute(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    all_may_connect(&office).await?;
    let one = key(&office, &office.pair.both, "read").await?;
    // Another of the same person's, whose key the fixture would make the
    // same, and one of someone else.
    let another = format!("{one}x");
    db::query!(
        "UPDATE connections SET key_hash = encode(sha256(convert_to({another}, 'UTF8')), 'hex')"
    )
    .update()
    .await?;
    let others = [another, key(&office, &office.pia, "read").await?];
    key(&office, &office.pair.both, "read").await?;
    // What it has left comes back bit by bit, two a second.
    let mut asked = 0;
    let stopped = loop {
        let answer = get(&app, &one, "/me").await;
        if answer.status() != 200 {
            break answer;
        }
        asked += 1;
        assert!(asked < 2 * REQUESTS_A_MINUTE, "never stopped");
    };
    assert!(asked >= REQUESTS_A_MINUTE, "stopped after {asked}");
    assert_eq!(stopped.status(), 429);
    fits("get", "/me", &stopped);
    let wait = stopped.header("retry-after").expect("how long");
    let wait: u64 = wait.parse().expect("seconds");
    assert!((1..=60).contains(&wait), "{wait}");
    for other in &others {
        get(&app, other, "/me").await.assert_ok();
    }
    app.travel(61.seconds());
    get(&app, &one, "/me").await.assert_ok();
    Ok(())
}

/// A file sent through a connection is checked and filed like every other,
/// and the entry the check writes says how it came.
#[laravel::test(app = app_with_storage)]
async fn a_file_is_sent_checked_filed_and_read_back(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = &office.pair.a;
    let key = key(&office, &office.pair.both, ALL).await?;
    let (contact, folder) = (a.contacts[0], a.folders[1]);
    let bytes = pdf(2_000);
    let types = read(&app, &key, "/link-types").await;
    let link_type = types["data"].as_array().expect("types").iter();
    let link_type = link_type
        .filter(|one| one["for_contacts"] == true)
        .map(|one| one["id"].clone())
        .next();
    let form = json!({
        "filename": "Permit 2026.pdf", "mime_type": "application/pdf", "size": bytes.len(),
        "document_type": fixtures::preset_type(a.company, "contract").await?,
        "folder": folder, "link_type": link_type,
    });
    let begun = post(
        &app,
        &key,
        &format!("/contacts/{contact}/uploads"),
        form.clone(),
    )
    .await;
    assert_eq!(begun.status(), 201, "{}", begun.text());
    fits("post", "/contacts/{contact}/uploads", &begun);
    let id = begun.json()["data"]["id"]
        .as_str()
        .expect("an id")
        .to_owned();
    let upload = format!("/uploads/{id}");
    let parts = post(
        &app,
        &key,
        &format!("{upload}/parts"),
        json!({ "parts": [1] }),
    )
    .await;
    parts.assert_ok();
    fits("post", "/uploads/{upload}/parts", &parts);
    put_part(
        parts.json()["data"][0]["url"].as_str().expect("where"),
        bytes.clone(),
    )
    .await?;
    let waiting = get(&app, &key, &upload).await;
    fits("get", "/uploads/{upload}", &waiting);
    assert_eq!(waiting.json()["data"]["uploaded"], json!([1]));
    let complete = post(&app, &key, &format!("{upload}/complete"), json!({})).await;
    complete.assert_ok();
    fits("post", "/uploads/{upload}/complete", &complete);
    // Jobs run at once in tests, so it is checked by now.
    let there = get(&app, &key, &upload).await;
    fits("get", "/uploads/{upload}", &there);
    assert_eq!(
        there.json()["data"]["status"],
        json!("clean"),
        "{}",
        there.text()
    );
    let document = there.json()["data"]["document_id"]
        .as_str()
        .expect("filed")
        .to_owned();
    let one = read(&app, &key, &format!("/documents/{document}")).await;
    assert_eq!(one["data"]["folder_id"], json!(folder));
    let filed = logged(a.company, "document.filed").await?;
    let (.., said) = filed.last().expect("its entry");
    assert_eq!(said["through"], json!("Ledger app"), "{said}");
    // The Version says it too, for good (W3.7).
    let arrived: Option<Value> = db::query!(
        "SELECT json_build_array(channel, sent_from) FROM versions WHERE document_id = {document}"
    )
    .scalar()
    .await?;
    assert_eq!(arrived, Some(json!(["connection", "Ledger app"])));

    let file = get(
        &app,
        &key,
        &format!("/documents/{document}/versions/1/file"),
    )
    .await;
    file.assert_ok();
    assert_eq!(file.text().as_bytes(), bytes.as_slice());
    let seen = logged(a.company, "document.downloaded").await?;
    assert_eq!(
        seen.last().expect("its entry").2["through"],
        json!("Ledger app")
    );

    // The others begin too, and stop.
    for (route, path) in [
        ("/uploads", "/uploads".to_owned()),
        (
            "/documents/{document}/uploads",
            format!("/documents/{document}/uploads"),
        ),
        (
            "/projects/{project}/uploads",
            format!("/projects/{}/uploads", a.projects[0]),
        ),
    ] {
        let begun = post(&app, &key, &path, form.clone()).await;
        assert_eq!(begun.status(), 201, "{}", begun.text());
        fits("post", route, &begun);
        let id = begun.json()["data"]["id"]
            .as_str()
            .expect("an id")
            .to_owned();
        let stopped = app
            .delete(format!("/api/v1/uploads/{id}"))
            .token(&key)
            .await;
        stopped.assert_ok();
        fits("delete", "/uploads/{upload}", &stopped);
        get(&app, &key, &format!("/uploads/{id}"))
            .await
            .assert_status(404);
    }
    Ok(())
}

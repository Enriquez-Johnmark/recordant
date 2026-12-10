//! W1.11 (F1.14, D-052): the route sweep. Every route is listed in `ROUTES`
//! with how it is swept, and `every_route_is_in_the_sweep` fails when a route
//! is added without a line here. The sweep signs in a person who works for two
//! look-alike companies, working in the first, and gives every route the
//! second company's ids: each must answer 404, no page may show the second
//! company's data, and nothing of the second company may change.

use std::collections::BTreeSet;

use app::testing::look_alike::{self, Pair};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;

#[derive(Clone, Copy, Debug)]
enum Sweep {
    /// Takes a record id: with any of the other company's ids it answers 404.
    ForeignIds,
    /// Shows the signed-in company's data: it shows none of the other's, even
    /// when given the other company's ids in the query string.
    OnlyOwn,
    /// Reads and writes no company data. The reason says why.
    NoCompanyData(&'static str),
}

/// Every route, as `route:list` shows it (methods without HEAD).
const ROUTES: &[(&str, &str, Sweep)] = &[
    ("GET", "/", Sweep::NoCompanyData("the public welcome page")),
    ("GET", "/login", Sweep::NoCompanyData("the sign-in form")),
    (
        "POST",
        "/login",
        Sweep::NoCompanyData("checks a password; runs before any company is chosen"),
    ),
    ("GET", "/login/mfa", Sweep::NoCompanyData("the code form")),
    (
        "POST",
        "/login/mfa",
        Sweep::NoCompanyData("checks the person's own code"),
    ),
    (
        "GET",
        "/mfa/setup",
        Sweep::NoCompanyData("the person's own authenticator enrolment"),
    ),
    (
        "POST",
        "/mfa/setup",
        Sweep::NoCompanyData("confirms the person's own authenticator"),
    ),
    ("GET", "/inbox", Sweep::OnlyOwn),
    ("POST", "/inbox/{document}/file", Sweep::ForeignIds),
    ("POST", "/logout", Sweep::NoCompanyData("ends the session")),
    (
        "POST",
        "/uploads",
        Sweep::NoCompanyData(
            "starts a new upload in the signed-in company; takes no id (tests/uploads.rs)",
        ),
    ),
    ("GET", "/uploads/{upload}", Sweep::ForeignIds),
    ("POST", "/uploads/{upload}/parts", Sweep::ForeignIds),
    ("POST", "/uploads/{upload}/complete", Sweep::ForeignIds),
    ("DELETE", "/uploads/{upload}", Sweep::ForeignIds),
    (
        "GET|POST",
        "/_workflow/resume",
        Sweep::NoCompanyData("the framework's signed link that resumes a workflow; we have none"),
    ),
];

#[laravel::test]
fn every_route_is_in_the_sweep(app: Application) {
    let registered: BTreeSet<(String, String)> = app
        .routes()
        .iter()
        .map(|route| {
            let methods: Vec<&str> = route
                .methods
                .iter()
                .map(String::as_str)
                .filter(|method| *method != "HEAD")
                .collect();
            (methods.join("|"), route.uri.clone())
        })
        .collect();
    let swept: BTreeSet<(String, String)> = ROUTES
        .iter()
        .map(|(method, uri, _)| ((*method).to_owned(), (*uri).to_owned()))
        .collect();

    let missing: Vec<_> = registered.difference(&swept).collect();
    let stale: Vec<_> = swept.difference(&registered).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "routes not in the isolation sweep (add them to ROUTES in tests/isolation.rs): {missing:?}; \
         swept routes that no longer exist: {stale:?}"
    );
}

/// The form a valid filing sends, so a refusal is the route's, not validation's.
fn filing() -> [(&'static str, &'static str); 4] {
    [
        ("doc_type", "Contract"),
        ("file_as", "official"),
        ("title", "Taken"),
        ("folder", "Contracts"),
    ]
}

/// Call `method uri` (parameters already filled in) as the shared person,
/// working in company A.
async fn call(
    app: &Application,
    pair: &Pair,
    method: &str,
    route: &str,
    uri: &str,
) -> TestResponse {
    let session = json!({ "company_id": pair.a.company.to_string() });
    match (method, route) {
        ("GET", _) => {
            app.get(uri)
                .acting_as(&pair.both)
                .with_session(session)
                .await
        }
        ("POST", "/inbox/{document}/file") => {
            app.post(uri)
                .acting_as(&pair.both)
                .with_session(session)
                .form(filing())
                .await
        }
        ("POST", "/uploads/{upload}/parts") => {
            app.post(uri)
                .acting_as(&pair.both)
                .with_session(session)
                .json(json!({ "parts": [1] }))
                .await
        }
        ("POST", "/uploads/{upload}/complete") => {
            app.post(uri)
                .acting_as(&pair.both)
                .with_session(session)
                .json(json!({}))
                .await
        }
        ("DELETE", _) => {
            app.delete(uri)
                .acting_as(&pair.both)
                .with_session(session)
                .await
        }
        _ => panic!("the sweep does not know how to call {method} {route}: add it to `call`"),
    }
}

/// Fill every `{parameter}` of a route with `id`.
fn with_id(route: &str, id: Ulid) -> String {
    let mut uri = String::new();
    let mut rest = route;
    while let Some(start) = rest.find('{') {
        let end = rest[start..].find('}').expect("closing brace") + start;
        uri.push_str(&rest[..start]);
        uri.push_str(&id.to_string());
        rest = &rest[end + 1..];
    }
    uri.push_str(rest);
    uri
}

/// Everything company B holds, as text, to show the sweep changed nothing.
async fn snapshot(company: Ulid) -> laravel::Result<String> {
    let state: Option<String> = db::query!(
        "SELECT json_build_object(
            'documents', (SELECT json_agg(d ORDER BY d.id) FROM documents d WHERE d.company_id = {company}),
            'versions', (SELECT json_agg(v ORDER BY v.document_id) FROM document_versions v WHERE v.company_id = {company}),
            'uploads', (SELECT json_agg(u ORDER BY u.id) FROM uploads u WHERE u.company_id = {company}),
            'log', (SELECT json_agg(l ORDER BY l.id) FROM audit_log l WHERE l.company_id = {company}),
            'members', (SELECT json_agg(m ORDER BY m.user_id) FROM memberships m WHERE m.company_id = {company})
         )::text"
    )
    .scalar()
    .await?;
    Ok(state.expect("a snapshot"))
}

/// Nothing of company B appears in the response to `uri` for someone working
/// in A. The page echoes the requested URI (Inertia's `url`), which may carry
/// a foreign id the person typed; that echo is removed first, and nothing else.
#[track_caller]
fn shows_nothing_of_b(response: &TestResponse, pair: &Pair, uri: &str) {
    let echo = format!("\"url\":\"{}\"", uri.replace('/', "\\/"));
    let body = response.text().replace(&echo, "");
    let mut markers: Vec<String> = pair.b.ids().iter().map(ToString::to_string).collect();
    markers.push(pair.b.name.to_owned());
    markers.push(pair.b.colleague_email.to_owned());
    for marker in markers {
        assert!(
            !body.contains(&marker),
            "{uri} showed company B's {marker:?} to someone working in company A"
        );
    }
}

#[laravel::test]
async fn company_a_never_reaches_company_b(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let before = snapshot(pair.b.company).await?;
    let foreign = pair.b.ids();

    for (method, route, sweep) in ROUTES {
        match sweep {
            Sweep::ForeignIds => {
                for id in &foreign {
                    let uri = with_id(route, *id);
                    let response = call(&app, &pair, method, route, &uri).await;
                    assert_eq!(
                        response.status().as_u16(),
                        404,
                        "{method} {uri} with company B's id answered {}, not 404",
                        response.status()
                    );
                }
            }
            Sweep::OnlyOwn => {
                let page = call(&app, &pair, method, route, route).await;
                page.assert_ok();
                // The page really shows A's data, so "nothing of B" means something.
                page.assert_see(&pair.a.ready_upload.to_string());
                shows_nothing_of_b(&page, &pair, route);
                for id in &foreign {
                    let uri = format!("{route}?item={id}");
                    let page = call(&app, &pair, method, route, &uri).await;
                    page.assert_ok();
                    shows_nothing_of_b(&page, &pair, &uri);
                }
            }
            Sweep::NoCompanyData(reason) => {
                assert!(
                    reason.split_whitespace().count() >= 3,
                    "{method} {route} is exempt from the sweep without a written reason"
                );
                if method.split('|').any(|m| m == "GET") && !route.contains('{') {
                    let page = call(&app, &pair, "GET", route, route).await;
                    shows_nothing_of_b(&page, &pair, route);
                }
            }
        }
    }

    assert_eq!(
        snapshot(pair.b.company).await?,
        before,
        "the sweep changed company B's data"
    );

    Ok(())
}

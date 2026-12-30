//! Q6 (D-170): what every answer tells the browser to refuse, and how our
//! cookies are set.

mod support;

use std::time::Duration;

use app::storage::Storage;
use app::testing::fixtures;
use aws_sdk_s3::presigning::PresigningConfig;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;
use support::folders::{in_a, office};
use support::storage::app_with_storage;

const ID: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV";

/// The number the policy's scripts carry.
fn nonce(response: &TestResponse) -> String {
    let policy = header(response, "content-security-policy");
    let (_, after) = policy.split_once("'nonce-").expect("a nonce");
    after.split_once('\'').expect("its end").0.to_owned()
}

fn header(response: &TestResponse, name: &str) -> String {
    response
        .headers()
        .get(name)
        .unwrap_or_else(|| panic!("no {name}"))
        .to_str()
        .expect("text")
        .to_owned()
}

/// Every header a page with company data has, whatever the answer is.
fn refuses_all_but_ours(response: &TestResponse) {
    let nonce = nonce(response);
    assert_eq!(nonce.len(), 32);
    response
        .assert_header(
            "content-security-policy",
            &format!(
                "default-src 'self'; script-src 'self' 'nonce-{nonce}' 'strict-dynamic'; \
                 style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self' data:; \
                 connect-src 'self' http://127.0.0.1:9000; worker-src 'self'; object-src 'none'; base-uri 'none'; \
                 form-action 'self'; frame-ancestors 'none'"
            ),
        )
        .assert_header("x-frame-options", "DENY")
        .assert_header("x-content-type-options", "nosniff")
        .assert_header("referrer-policy", "same-origin")
        .assert_header("cross-origin-opener-policy", "same-origin")
        .assert_header("cross-origin-resource-policy", "same-origin")
        .assert_header(
            "permissions-policy",
            "camera=(), geolocation=(), microphone=(), payment=(), usb=()",
        )
        .assert_header("cache-control", "no-store");
}

/// A page, a redirect, a refusal, a page that does not exist, an answer in
/// JSON and a form's errors alike.
#[laravel::test(app = app_with_storage)]
async fn every_answer_has_them(app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Luzon Freight", "luzon").await?;
    let vera = fixtures::user("Vera", "vera@luzon.test").await?;
    fixtures::member(company, vera.id, "Viewer").await?;
    let session = json!({ "company_id": company.to_string() });

    let sign_in = app.get("/login").await;
    sign_in.assert_ok();
    refuses_all_but_ours(&sign_in);
    let page = app
        .get("/folders")
        .acting_as(&vera)
        .with_session(session.clone())
        .await;
    page.assert_ok();
    refuses_all_but_ours(&page);
    assert_ne!(nonce(&sign_in), nonce(&page), "new on every request");

    let away = app.get("/folders").await;
    away.assert_redirect();
    refuses_all_but_ours(&away);
    let refused = app
        .get("/people")
        .acting_as(&vera)
        .with_session(session.clone())
        .await;
    refused.assert_forbidden();
    refuses_all_but_ours(&refused);
    let nowhere = app.get("/nothing-here").await;
    nowhere.assert_not_found();
    refuses_all_but_ours(&nowhere);
    let form = app.post("/login").json(json!({})).await;
    form.assert_unprocessable();
    refuses_all_but_ours(&form);
    let json = app
        .get("/contacts/find?q=a")
        .acting_as(&vera)
        .with_session(session)
        .await;
    json.assert_ok();
    refuses_all_but_ours(&json);
    Ok(())
}

/// The page gives our scripts the number, and each one it has carries it.
/// GitHub runs this without a built front end, so there may be none:
/// `tests/browser/headers-flow.cjs` sees them run.
#[laravel::test(app = app_with_storage)]
async fn each_script_of_a_page_carries_the_number(app: Application) {
    let page = app.get("/login").await;
    let html = page.text();
    let carries = format!("nonce=\"{}\"", nonce(&page));
    assert!(html.contains(&format!("<meta property=\"csp-nonce\" {carries}>")));
    for (at, _) in html.match_indices("<script") {
        let tag = html[at..].split_once('>').expect("a tag").0;
        // Data for the page is no script: no browser runs it.
        if !tag.contains("application/json") {
            assert!(tag.contains(&carries), "{tag}");
        }
    }
}

fn app_on_https() -> Application {
    app::testing::configure()
        .with_envs([("APP_URL", "https://recordant.test")])
        .create()
}

/// What someone typed never ends the script a page keeps its data in, so it
/// stays text there; asked for as data, it comes as JSON, which no browser runs.
#[laravel::test]
async fn nothing_typed_ends_a_script(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let typed = "</script><script>alert(1);</script><!--typed";
    let lease = fixtures::document(a, typed, maria.id).await?;
    fixtures::file(a, lease, office.general).await?;
    let asked = || {
        app.get(format!("/documents/{lease}"))
            .acting_as(maria)
            .with_session(in_a(&office))
    };
    let page = asked().await;
    page.assert_ok()
        .assert_header("content-type", "text/html; charset=utf-8");
    page.assert_inertia().equals("document.title", json!(typed));
    let html = page.text();
    // The framework writes a comment of its own where no front end is built.
    assert!(!html.contains("</script><script>alert") && !html.contains("<!--typed"));
    assert!(html.contains(r"\u003cscript\u003ealert(1);") && html.contains(r"\u003c!--typed"));

    // As the app's own pages ask: with the version of the scripts they have.
    let version = html
        .split_once(r#""version":""#)
        .and_then(|(_, after)| after.split_once('"'))
        .map_or_else(String::new, |(version, _)| version.to_owned());
    let data = asked()
        .header("X-Inertia", "true")
        .header("X-Inertia-Version", version)
        .await;
    data.assert_ok()
        .assert_header("content-type", "application/json")
        .assert_header("x-content-type-options", "nosniff");
    Ok(())
}

/// Only an app that is itself on https tells browsers to use nothing else.
#[laravel::test(app = app_on_https)]
async fn on_https_nothing_else_is_used(app: Application) {
    let page = app.get("/login").await;
    page.assert_header("strict-transport-security", "max-age=31536000");
    for cookie in cookies(&page) {
        assert!(cookie.contains("; Secure"), "{cookie}");
    }
}

fn cookies(response: &TestResponse) -> Vec<String> {
    let cookies: Vec<String> = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|value| value.to_str().expect("text").to_owned())
        .collect();
    assert_eq!(cookies.len(), 2, "{cookies:?}");
    cookies
}

/// No script reads the session's cookie, and no other site sends it with a
/// form. The other one is for our own scripts to read.
#[laravel::test]
async fn the_session_cookie_is_ours_alone(app: Application) {
    let page = app.get("/login").await;
    page.assert_header_missing("strict-transport-security");
    for cookie in cookies(&page) {
        assert!(cookie.contains("; SameSite=Lax"), "{cookie}");
        assert_eq!(
            cookie.contains("; HttpOnly"),
            !cookie.starts_with("XSRF-TOKEN="),
            "{cookie}"
        );
    }
}

/// Another site cannot make a signed-in person's browser do anything here:
/// every route that changes something refuses what another site sends, before
/// anyone is asked who they are (Q6, D-177). A new route is covered at once.
#[laravel::test]
async fn no_route_that_changes_something_answers_another_site(
    app: Application,
) -> laravel::Result<()> {
    let rosa = fixtures::user("Rosa", "rosa@luzon.test").await?;
    let company = fixtures::company("Luzon Freight", "luzon").await?;
    fixtures::member(company, rosa.id, "Admin").await?;
    let ways_in: Vec<(String, String)> = app
        .routes()
        .iter()
        // The framework's own, called by a server: it takes a signed
        // address and knows no session.
        .filter(|route| route.uri != "/_workflow/resume")
        .flat_map(|route| {
            let address: Vec<&str> = route
                .uri
                .split('/')
                .map(|part| if part.starts_with('{') { ID } else { part })
                .collect();
            let address = address.join("/");
            route
                .methods
                .iter()
                .map(|method| method.as_str().to_owned())
                .filter(|method| method != "GET" && method != "HEAD")
                .map(move |method| (method, address.clone()))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(ways_in.len() > 80, "{} routes", ways_in.len());
    let browser = fixtures::sign_in(&app, &rosa, fixtures::PASSWORD).await?;
    // It is signed in, so that a refusal is not for want of that.
    app.get("/account")
        .with_cookies_from(&browser)
        .await
        .assert_ok();

    for (method, address) in ways_in {
        // Another site, and one that shares our domain.
        for site in ["cross-site", "same-site"] {
            // The API takes no session, so what a browser sends along opens
            // nothing there (W15.1). `acting_as` would pass its guard by.
            if address.starts_with("/api/") {
                app.request(method.parse()?, &address)
                    .with_cookies_from(&browser)
                    .header("sec-fetch-site", site)
                    .header("accept", "application/json")
                    .await
                    .assert_status(401);
                continue;
            }
            app.request(method.parse()?, &address)
                .acting_as(&rosa)
                .header("sec-fetch-site", site)
                .header("accept", "application/json")
                .await
                .assert_status(403)
                // Named, so no other refusal passes for this one.
                .assert_header("x-csrf-error", "token-mismatch");
        }
    }
    // Its own page may.
    app.post("/logout").acting_as(&rosa).await.assert_guest();
    Ok(())
}

/// Where the policy lets a page send parts is where their signed addresses
/// point, on our own server's address and on AWS.
#[laravel::test]
async fn the_browser_may_send_where_parts_go(_app: Application) -> laravel::Result<()> {
    for (endpoint, origin) in [
        (Some("http://127.0.0.1:9000/"), "http://127.0.0.1:9000"),
        (Some("http://s3/"), "http://s3"),
        (
            Some("https://files.recordant.test"),
            "https://files.recordant.test",
        ),
        (
            None,
            "https://recordant-quarantine.s3.ap-southeast-1.amazonaws.com",
        ),
        (
            Some(""),
            "https://recordant-quarantine.s3.ap-southeast-1.amazonaws.com",
        ),
    ] {
        let storage = Storage {
            endpoint: endpoint.map(ToOwned::to_owned),
            region: "ap-southeast-1".to_owned(),
            quarantine_bucket: "recordant-quarantine".to_owned(),
            quarantine_key: Some("test".to_owned()),
            quarantine_secret: Some("test".to_owned()),
            ..laravel::config().section::<Storage>().clone()
        };
        assert_eq!(storage.upload_origin(), origin);
        let signed = storage
            .quarantine()?
            .upload_part()
            .bucket(&storage.quarantine_bucket)
            .key("a")
            .upload_id("b")
            .part_number(1)
            .presigned(PresigningConfig::expires_in(Duration::from_secs(60)).expect("a time"))
            .await
            .expect("a signed address");
        assert!(
            signed.uri().starts_with(&format!("{origin}/")),
            "{}",
            signed.uri()
        );
    }
    Ok(())
}

/// A file in the folder our build goes to, gone again with the test.
struct Built(std::path::PathBuf);

impl Built {
    fn new() -> std::io::Result<(Self, String)> {
        let name = format!("/build/assets/{}.js", laravel::str::ulid());
        let path = std::path::PathBuf::from(format!("public{name}"));
        std::fs::create_dir_all("public/build/assets")?;
        std::fs::write(&path, "export {}")?;
        Ok((Self(path), name))
    }
}

impl Drop for Built {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Our scripts and styles may be kept: a changed one has another name. One
/// that is missing may be there a moment later, after a deploy.
#[laravel::test]
async fn only_what_we_built_is_kept(app: Application) -> laravel::Result<()> {
    let (_file, name) = Built::new()?;
    let built = app.get(&name).await;
    built.assert_ok();
    built
        .assert_header("cache-control", "public, max-age=31536000, immutable")
        .assert_header("x-content-type-options", "nosniff");
    app.get("/build/assets/gone.js")
        .await
        .assert_not_found()
        .assert_header("cache-control", "no-store");
    Ok(())
}

//! The language of the pages (W15.9, D-253): a choice of the browser, once
//! Filipino is offered, that a page has from its start.

use laravel::testing::prelude::*;
use serde_json::json;

/// The language the browser is told a page is in.
fn told(html: &str) -> &str {
    let (_, rest) = html.split_once("<html lang=\"").expect("a language");
    rest.split_once('"').expect("its end").0
}

fn offered() -> Application {
    app::testing::configure()
        .with_envs([("FILIPINO", "true")])
        .create()
}

#[laravel::test]
async fn filipino_is_not_there_until_it_is_offered(app: Application) {
    app.post("/language")
        .json(json!({ "language": "fil" }))
        .await
        .assert_not_found();
    let page = app.get("/login").cookie("language", "fil").await;
    page.assert_ok();
    assert_eq!(told(&page.text()), "en");
    assert!(!page.text().contains("/filipino"), "its words are sent");
}

#[laravel::test(app = offered)]
async fn a_browser_that_chose_filipino_gets_its_words_before_the_page(app: Application) {
    let chosen = app
        .post("/language")
        .header("referer", "/login")
        .form([("language", "fil")])
        .await;
    chosen
        .assert_redirect_to("/login")
        .assert_cookie("language", "fil");
    for path in ["/login", "/scan"] {
        let page = app.get(path).with_cookies_from(&chosen).await;
        page.assert_ok();
        assert_eq!(told(&page.text()), "fil");
    }
    // Without built pages, as where these tests run on GitHub, no script is
    // named in the answer, so this looks at what writes them.
    for view in ["app", "scan"] {
        let view =
            std::fs::read_to_string(format!("resources/views/{view}.html")).expect("the root view");
        let words = "{% if language == \"fil\" %}{{ vite(\"resources/js/filipino.ts\") }}";
        let (_, after) = view.split_once(words).expect("its words");
        assert!(after.contains("{{ vite("), "it starts before its words");
    }
    assert_eq!(told(&app.get("/login").await.text()), "en");
}

#[laravel::test(app = offered)]
async fn only_a_language_we_have_is_taken(app: Application) {
    app.post("/language")
        .json(json!({ "language": "tl" }))
        .await
        .assert_unprocessable();
    let odd = app.get("/login").cookie("language", "\"><script>").await;
    assert_eq!(told(&odd.text()), "en");
}

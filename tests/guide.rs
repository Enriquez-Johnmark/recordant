//! The guide for the people who use Recordant (W8.8, D-260): the same for
//! everyone, also before signing in, and each of its files is a page.

use app::guide::PARTS;
use app::testing::look_alike;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn anyone_reads_the_guide_and_it_says_nothing_of_their_company(
    app: Application,
) -> laravel::Result<()> {
    let two = look_alike::create().await?;
    for path in ["/guide", "/guide/daily-work/send-files"] {
        let guest = app.get(path).await;
        guest.assert_ok();
        let theirs = app.get(path).acting_as(&two.both).await;
        theirs.assert_ok();
        for prop in ["contents", "part", "page", "text"] {
            assert_eq!(
                guest.assert_inertia().prop(prop),
                theirs.assert_inertia().prop(prop),
                "{path} is not the same for everyone"
            );
        }
    }
    let page = app.get("/guide/daily-work/send-files").await;
    page.assert_inertia().component("guide/Show");
    let text = page.assert_inertia().prop("text").cloned();
    assert!(text.is_some_and(|text| text.as_str().is_some_and(|text| text.starts_with("# "))));
    Ok(())
}

#[laravel::test]
async fn what_is_not_a_page_is_not_found(app: Application) {
    for path in [
        "/guide/daily-work/nothing",
        "/guide/nothing/send-files",
        "/guide/first-steps/send-files",
        "/guide/daily-work/..%2F..%2FREADME",
    ] {
        app.get(path).await.assert_not_found();
    }
}

#[laravel::test]
async fn every_file_of_the_guide_is_a_page_and_has_a_title(app: Application) {
    let mut files = Vec::new();
    for part in std::fs::read_dir("docs/guide").expect("the guide") {
        let part = part.expect("a part").path();
        if !part.is_dir() {
            continue;
        }
        for file in std::fs::read_dir(&part).expect("its pages") {
            let file = file.expect("a page").path();
            let (part, page) = (part.file_name(), file.file_stem());
            files.push((part.map(ToOwned::to_owned), page.map(ToOwned::to_owned)));
        }
    }
    let mut pages: Vec<_> = PARTS
        .iter()
        .flat_map(|part| part.pages.iter().map(|page| (part.slug, page.slug)))
        .map(|(part, page)| (Some(part.into()), Some(page.into())))
        .collect();
    files.sort();
    pages.sort();
    assert_eq!(files, pages);

    let index = app.get("/guide").await;
    let contents = index.assert_inertia().prop("contents").cloned();
    let contents = contents.expect("contents");
    assert_eq!(
        contents[1]["pages"][0],
        json!({ "slug": "send-files", "title": "Send files to the Inbox" })
    );
    for part in contents.as_array().expect("parts") {
        for page in part["pages"].as_array().expect("pages") {
            let title = page["title"].as_str().expect("a title");
            assert!(!title.is_empty() && !title.starts_with('#'), "{page}");
        }
    }
}

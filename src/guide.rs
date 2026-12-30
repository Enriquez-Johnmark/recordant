//! The guide for the people who use Recordant (W8.8, D-260): one page for
//! each task, written in `docs/guide/` and read inside the app by anyone,
//! also before signing in. It says nothing of any company.

use serde::Serialize;

/// The pages of one part, in the order they are read.
pub struct Part {
    pub slug: &'static str,
    pub title: &'static str,
    pub pages: &'static [Page],
}

pub struct Page {
    pub slug: &'static str,
    /// Markdown as `docs/guide/README.md` says: its first line is the title.
    pub text: &'static str,
}

/// The pages `$slug` of the folder `$part`, each from its file.
macro_rules! part {
    ($part:literal, $title:literal, [$($slug:literal),+ $(,)?]) => {
        Part {
            slug: $part,
            title: $title,
            pages: &[$(Page {
                slug: $slug,
                text: include_str!(concat!("../docs/guide/", $part, "/", $slug, ".md")),
            }),+],
        }
    };
}

/// Everything in the guide. `tests/guide.rs` fails when a file of
/// `docs/guide/` is not here.
pub const PARTS: &[Part] = &[
    part!(
        "first-steps",
        "First steps",
        [
            "join-your-company",
            "sign-in",
            "first-day-for-an-admin",
            "company-settings",
            "make-folders",
            "who-can-open-a-folder",
            "confidential-folders",
            "document-types",
            "invite-people",
            "roles",
            "when-someone-leaves",
        ]
    ),
    part!(
        "daily-work",
        "Daily work",
        [
            "send-files",
            "scan-with-your-phone",
            "scan-many-papers",
            "file-from-the-inbox",
            "find-a-document",
            "add-a-new-version",
            "change-or-move",
        ]
    ),
    part!(
        "approval-and-dates",
        "Approval, dates and reports",
        [
            "mark-official",
            "withdraw-a-version",
            "ask-for-approval",
            "approve-a-version",
            "set-up-approval",
            "expiry-and-review-dates",
            "notifications",
            "missing-papers",
            "reports",
        ]
    ),
    part!(
        "people-outside",
        "People outside your company",
        [
            "turn-on-sharing",
            "share-a-document",
            "get-files-by-link",
            "ask-for-a-document",
            "invite-a-client",
            "open-a-folder-to-a-client",
            "if-you-got-a-link",
            "use-a-client-portal",
        ]
    ),
    part!(
        "records",
        "Keeping and deleting records",
        [
            "activity-log",
            "legal-hold",
            "how-long-to-keep",
            "dispose",
            "delete-for-good",
            "personal-data",
            "export-everything",
        ]
    ),
    part!(
        "short-answers",
        "Short answers",
        [
            "why-cant-i-see-this",
            "cannot-sign-in",
            "a-file-is-not-taken",
            "i-made-a-mistake",
        ]
    ),
];

impl Page {
    /// What the page is called: its first line.
    #[must_use]
    pub fn title(&self) -> &'static str {
        let first = self.text.lines().next().unwrap_or_default();
        first.trim_start_matches("# ")
    }
}

/// The page at `part/page`, if there is one.
#[must_use]
pub fn page(part: &str, page: &str) -> Option<&'static Page> {
    let part = PARTS.iter().find(|one| one.slug == part)?;
    part.pages.iter().find(|one| one.slug == page)
}

#[derive(Serialize)]
pub struct Listed {
    slug: &'static str,
    title: &'static str,
    pages: Vec<ListedPage>,
}

#[derive(Serialize)]
struct ListedPage {
    slug: &'static str,
    title: &'static str,
}

/// Every part with the names of its pages.
#[must_use]
pub fn contents() -> Vec<Listed> {
    let pages = |part: &Part| {
        let listed = |page: &Page| ListedPage {
            slug: page.slug,
            title: page.title(),
        };
        part.pages.iter().map(listed).collect()
    };
    PARTS
        .iter()
        .map(|part| Listed {
            slug: part.slug,
            title: part.title,
            pages: pages(part),
        })
        .collect()
}

//! W1.11 (F1.14, D-052): the route sweep. Every route is listed in `ROUTES`
//! with how it is swept, and `every_route_is_in_the_sweep` fails when a route
//! is added without a line here. The sweep signs in a person who works for two
//! look-alike companies, working in the first, and gives every route the
//! second company's ids: each must answer 404, no page may show the second
//! company's data, and nothing of the second company may change.
//!
//! Each route also names the ability it needs (W1.8). A second sweep signs in
//! someone of the first company whose role has no abilities and gives every
//! route that needs one that company's own ids: each must answer 403 from the
//! ability check, and nothing may change.
//!
//! A third sweep goes by the level on the Folder (Q6, D-053): every route
//! that takes something in a Folder is in `LEVELS` with the level it needs,
//! and people with less, admins included, are refused.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Mutex;

use app::abilities::Ability;
use app::access::Level;
use app::activity::{self, Access, Origin};
use app::models::User;
use app::packs::Content;
use app::testing::fixtures;
use app::testing::look_alike::{self, Pair, Side};
use laravel::db;
use laravel::http::client::Attachment;
use laravel::http::{Next, Request, Response, middleware};
use laravel::queue;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use laravel::testing::{TestRequest, TestResponse};
use serde_json::json;
use support::reading::copied_scan;
use support::storage::storage_running;
use support::trash::{filed, trash_document, trash_version};

#[derive(Clone, Copy, Debug)]
enum Sweep {
    /// Takes a record id: with any of the other company's ids it answers 404.
    ForeignIds,
    /// Shows the signed-in company's data: it shows none of the other's, even
    /// when given the other company's ids in the query string.
    OnlyOwn,
    /// Reads and writes no company data. The reason says why.
    NoCompanyData(&'static str),
    /// Takes one of the person's own company ids, whatever their role there,
    /// so it names no ability: switching company (W1.5, D-146). Swept like
    /// `ForeignIds`: any of the other company's record ids answers 404. The
    /// reason says where the rest is tested.
    OwnCompanies(&'static str),
    /// Our staff console (W1.1): to anyone who is not staff it does not
    /// exist. With either company's id it answers 404 and changes nothing.
    StaffOnly,
}

/// The lines `support::findings::found` puts there, as an answer names them.
const LINES_FOUND: &str = "1796083200000000";

/// Why the routes of the client portal name no ability (W12.2).
const PORTAL: &str = "for someone outside the company, who has no role: \
    a 404 to everyone else (someone_outside_reaches_only_the_portal, tests/portal.rs)";

/// Every route, as `route:list` shows it (methods without HEAD), how it is
/// swept, and the ability it needs in the signed-in company (`None` for
/// routes outside any company: sign-in, the welcome page).
const ROUTES: &[(&str, &str, Sweep, Option<Ability>)] = &[
    (
        "GET",
        "/people/outside",
        Sweep::OnlyOwn,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/people/outside",
        Sweep::NoCompanyData(
            "invites someone outside the signed-in company; takes no id (tests/portal.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/people/outside/{person}/invite",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/people/outside/{person}/end",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/folders/{folder}/outside",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/folders/{folder}/outside/{person}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "GET",
        "/portal/invitations/{token}",
        Sweep::NoCompanyData(
            "a link to the client portal: the token names one company's invitation (tests/portal.rs)",
        ),
        None,
    ),
    (
        "POST",
        "/portal/invitations/{token}",
        Sweep::NoCompanyData(
            "a new person accepts it; only its own company's portal opens (tests/portal.rs)",
        ),
        None,
    ),
    (
        "GET",
        "/portal/invitations/{token}/join",
        Sweep::NoCompanyData("sends whoever signed in back to their link (tests/portal.rs)"),
        None,
    ),
    (
        "POST",
        "/portal/invitations/{token}/join",
        Sweep::NoCompanyData("takes a link for one's own address alone (tests/portal.rs)"),
        None,
    ),
    (
        "GET",
        "/portal",
        Sweep::NoCompanyData("names the companies whose portal the person has (tests/portal.rs)"),
        None,
    ),
    (
        "GET",
        "/portal/{company}",
        Sweep::OwnCompanies(PORTAL),
        None,
    ),
    (
        "GET",
        "/portal/{company}/folders/{folder}",
        Sweep::OwnCompanies(PORTAL),
        None,
    ),
    (
        "GET",
        "/portal/{company}/documents/{document}",
        Sweep::OwnCompanies(PORTAL),
        None,
    ),
    (
        "GET",
        "/portal/{company}/documents/{document}/versions/{number}/pages/{page}",
        Sweep::OwnCompanies(PORTAL),
        None,
    ),
    (
        "GET",
        "/portal/{company}/documents/{document}/versions/{number}/file",
        Sweep::OwnCompanies(PORTAL),
        None,
    ),
    (
        "POST",
        "/portal/{company}/requests/{request}/files",
        Sweep::OwnCompanies(PORTAL),
        None,
    ),
    (
        "GET",
        "/portal/{company}/uploads/{upload}",
        Sweep::OwnCompanies(PORTAL),
        None,
    ),
    (
        "POST",
        "/portal/{company}/uploads/{upload}/parts",
        Sweep::OwnCompanies(PORTAL),
        None,
    ),
    (
        "POST",
        "/portal/{company}/uploads/{upload}/complete",
        Sweep::OwnCompanies(PORTAL),
        None,
    ),
    (
        "DELETE",
        "/portal/{company}/uploads/{upload}",
        Sweep::OwnCompanies(PORTAL),
        None,
    ),
    (
        "GET",
        "/invitations/{token}",
        Sweep::NoCompanyData(
            "an invitation link: the token names one company's invitation (tests/invitations.rs)",
        ),
        None,
    ),
    (
        "POST",
        "/invitations/{token}",
        Sweep::NoCompanyData(
            "a new person accepts a link; only its own company is joined (tests/invitations.rs)",
        ),
        None,
    ),
    (
        "GET",
        "/invitations/{token}/join",
        Sweep::NoCompanyData("sends a guest to sign in, then back to the link (W1.4)"),
        None,
    ),
    (
        "POST",
        "/invitations/{token}/join",
        Sweep::NoCompanyData(
            "someone signed in joins with a link for their own address (tests/invitations.rs)",
        ),
        None,
    ),
    (
        "GET",
        "/shared/{token}",
        Sweep::NoCompanyData(
            "a share link: the token names one Version of one company (tests/sharing.rs)",
        ),
        None,
    ),
    (
        "POST",
        "/shared/{token}",
        Sweep::NoCompanyData(
            "the password of a share link; it opens that link alone (tests/sharing.rs)",
        ),
        None,
    ),
    (
        "GET",
        "/shared/{token}/download",
        Sweep::NoCompanyData("the file of a share link that gives it (tests/sharing.rs)"),
        None,
    ),
    (
        "GET",
        "/shared/{token}/pages/{page}",
        Sweep::NoCompanyData("a page of what a share link is for (tests/sharing.rs)"),
        None,
    ),
    (
        "GET",
        "/send/{token}",
        Sweep::NoCompanyData(
            "an upload link: the token names one of one company (tests/upload_links.rs)",
        ),
        None,
    ),
    (
        "POST",
        "/send/{token}/files",
        Sweep::NoCompanyData("begins a file through an upload link (tests/upload_links.rs)"),
        None,
    ),
    (
        "POST",
        "/send/{token}/finish",
        Sweep::NoCompanyData("ends the upload link of its token (tests/upload_links.rs)"),
        None,
    ),
    (
        "GET",
        "/send/{token}/uploads/{upload}",
        Sweep::NoCompanyData("a file that came through that link alone (tests/upload_links.rs)"),
        None,
    ),
    (
        "POST",
        "/send/{token}/uploads/{upload}/parts",
        Sweep::NoCompanyData("a file that came through that link alone (tests/upload_links.rs)"),
        None,
    ),
    (
        "POST",
        "/send/{token}/uploads/{upload}/complete",
        Sweep::NoCompanyData("a file that came through that link alone (tests/upload_links.rs)"),
        None,
    ),
    (
        "DELETE",
        "/send/{token}/uploads/{upload}",
        Sweep::NoCompanyData("a file that came through that link alone (tests/upload_links.rs)"),
        None,
    ),
    (
        "GET",
        "/health",
        Sweep::NoCompanyData("a yes or no for the outside monitor (tests/servers.rs)"),
        None,
    ),
    (
        "GET",
        "/",
        Sweep::NoCompanyData("the public welcome page"),
        None,
    ),
    (
        "GET",
        "/login",
        Sweep::NoCompanyData("the sign-in form"),
        None,
    ),
    (
        "POST",
        "/login",
        Sweep::NoCompanyData("checks a password; runs before any company is chosen"),
        None,
    ),
    (
        "GET",
        "/auth/{provider}/redirect",
        Sweep::NoCompanyData("to Google or Microsoft (W15.8)"),
        None,
    ),
    (
        "GET",
        "/auth/{provider}/callback",
        Sweep::NoCompanyData("the person's own account there (tests/single_sign_on.rs)"),
        None,
    ),
    (
        "GET",
        "/login/mfa",
        Sweep::NoCompanyData("the code form"),
        None,
    ),
    (
        "POST",
        "/login/mfa",
        Sweep::NoCompanyData("checks the person's own code"),
        None,
    ),
    (
        "POST",
        "/login/recovery",
        Sweep::NoCompanyData("checks one of the person's own recovery codes (W1.6)"),
        None,
    ),
    (
        "POST",
        "/login/passkey/options",
        Sweep::NoCompanyData("options for the person's own passkeys (W1.6)"),
        None,
    ),
    (
        "POST",
        "/login/passkey",
        Sweep::NoCompanyData("checks one of the person's own passkeys (W1.6)"),
        None,
    ),
    (
        "GET",
        "/mfa/setup",
        Sweep::NoCompanyData("the person's own authenticator enrolment"),
        None,
    ),
    (
        "POST",
        "/mfa/setup",
        Sweep::NoCompanyData("confirms the person's own authenticator"),
        None,
    ),
    (
        "POST",
        "/mfa/setup/passkey/options",
        Sweep::NoCompanyData("options for the person's own first passkey (W1.6)"),
        None,
    ),
    (
        "POST",
        "/mfa/setup/passkey",
        Sweep::NoCompanyData("keeps the person's own first passkey (W1.6)"),
        None,
    ),
    (
        "GET",
        "/mfa/recovery-codes",
        Sweep::NoCompanyData("the person's own new recovery codes, shown once (W1.6)"),
        None,
    ),
    (
        "POST",
        "/mfa/recovery-codes",
        Sweep::NoCompanyData("saves the person's own new recovery codes (W1.6)"),
        None,
    ),
    (
        "GET",
        "/forgot-password",
        Sweep::NoCompanyData("the form that asks for a reset link"),
        None,
    ),
    (
        "POST",
        "/forgot-password",
        Sweep::NoCompanyData("emails a reset link; runs before any company is chosen"),
        None,
    ),
    (
        "GET",
        "/reset-password/{token}",
        Sweep::NoCompanyData("the new-password form for an emailed token"),
        None,
    ),
    (
        "POST",
        "/reset-password",
        Sweep::NoCompanyData("sets the person's own password from an emailed token"),
        None,
    ),
    (
        "GET",
        "/verify-email",
        Sweep::NoCompanyData("the person's own verification notice"),
        None,
    ),
    (
        "POST",
        "/verify-email",
        Sweep::NoCompanyData("emails the person their own verification link"),
        None,
    ),
    (
        "GET",
        "/verify-email/{id}/{hash}",
        Sweep::NoCompanyData("a signed link for the signed-in person's own address"),
        None,
    ),
    ("GET", "/inbox", Sweep::OnlyOwn, Some(Ability::Use)),
    ("GET", "/upload-links", Sweep::OnlyOwn, Some(Ability::Use)),
    (
        "GET",
        "/scan-to-email",
        Sweep::OnlyOwn,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/scan-to-email/address",
        Sweep::NoCompanyData(
            "an address of the signed-in company; takes no id (tests/scan_mail.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/scan-to-email/address",
        Sweep::NoCompanyData(
            "ends the signed-in company's address; takes no id (tests/scan_mail.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/scan-to-email/senders",
        Sweep::NoCompanyData(
            "a sender for someone of the signed-in company; one of another is nobody (tests/scan_mail.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/scan-to-email/senders/{mail_sender}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/scan-to-email/messages/{mail}/let-in",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/scan-to-email/messages/{mail}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/upload-links",
        Sweep::NoCompanyData(
            "makes a link in the signed-in company; takes no id (tests/upload_links.rs)",
        ),
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/upload-links/{upload_link}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "GET",
        "/scanning",
        Sweep::NoCompanyData("how to scan paper: the same page for everyone (W3.9)"),
        Some(Ability::Use),
    ),
    (
        "GET",
        "/scanning/separator-sheet",
        Sweep::NoCompanyData("the sheet to put between two papers: the same for everyone (W14.4)"),
        Some(Ability::Use),
    ),
    ("GET", "/people", Sweep::OnlyOwn, Some(Ability::Admin)),
    // The members, the roles and the company's settings (W7.1, D-165).
    (
        "POST",
        "/people/{member}/role",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/people/{member}/deactivated",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/people/{member}/two-step-reset",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    ("GET", "/roles", Sweep::OnlyOwn, Some(Ability::Admin)),
    (
        "POST",
        "/roles",
        Sweep::NoCompanyData(
            "adds a role to the signed-in company; takes no id (tests/roles_page.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/roles/{role}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/roles/{role}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "GET",
        "/company-settings",
        Sweep::OnlyOwn,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/company-settings",
        Sweep::NoCompanyData(
            "sets the signed-in company's idle time; takes no id (tests/company_settings.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/company-settings/fingerprints",
        Sweep::NoCompanyData(
            "whether the signed-in company's admins get its log's fingerprint; takes no id (tests/digests.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/company-settings/sharing",
        Sweep::NoCompanyData(
            "who may share the signed-in company's Documents outside; takes no id (tests/sharing.rs)",
        ),
        Some(Ability::Admin),
    ),
    // W14.1, D-259.
    ("GET", "/ai-help", Sweep::OnlyOwn, Some(Ability::Admin)),
    (
        "POST",
        "/ai-help",
        Sweep::NoCompanyData("whether the signed-in company uses AI; takes no id (tests/ai.rs)"),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/company-settings/upload-links",
        Sweep::NoCompanyData(
            "whether the signed-in company's people make upload links; takes no id (tests/upload_links.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/company-settings/sign-in",
        Sweep::NoCompanyData(
            "what the signed-in company requires people to sign in with; takes no id (tests/single_sign_on.rs)",
        ),
        Some(Ability::Admin),
    ),
    // Each also needs `export` (tests/company_export_page.rs).
    (
        "GET",
        "/company-export",
        Sweep::OnlyOwn,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/company-export",
        Sweep::NoCompanyData(
            "exports the signed-in company; takes no id (tests/company_export_page.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/company-export/{export}/open",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "GET",
        "/company-export/{export}/download",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    // Each also needs `export` (tests/personal_data.rs).
    (
        "GET",
        "/personal-data",
        Sweep::NoCompanyData("an empty form (tests/personal_data.rs)"),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/personal-data",
        Sweep::NoCompanyData(
            "looks in the signed-in company; takes no id (tests/personal_data.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/personal-data/download",
        Sweep::NoCompanyData(
            "looks in the signed-in company; takes no id (tests/personal_data.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/personal-data/facts/{fact}/erase",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/personal-data/erase",
        Sweep::NoCompanyData(
            "takes entries of the log, another company's being a 404 (tests/personal_data.rs)",
        ),
        Some(Ability::Admin),
    ),
    ("GET", "/activity", Sweep::OnlyOwn, Some(Ability::Admin)),
    ("GET", "/usage", Sweep::OnlyOwn, Some(Ability::Admin)),
    // A page of numbers; the other reports are in tests/reports.rs.
    ("GET", "/reports", Sweep::OnlyOwn, Some(Ability::Use)),
    (
        "POST",
        "/reports/export",
        Sweep::NoCompanyData(
            "a file of one of the signed-in company's reports; it takes no id (tests/reports.rs)",
        ),
        Some(Ability::Export),
    ),
    ("GET", "/notifications", Sweep::OnlyOwn, Some(Ability::Use)),
    (
        "POST",
        "/notifications/emails",
        Sweep::NoCompanyData(
            "a choice of the person's own in the signed-in company; takes no id (tests/notifications.rs)",
        ),
        Some(Ability::Use),
    ),
    (
        "POST",
        "/activity/export",
        Sweep::NoCompanyData(
            "a file of the signed-in company's log; the ids it takes only narrow it (tests/activity_page.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/people/invitations",
        Sweep::NoCompanyData(
            "invites someone into the signed-in company; takes no id (tests/invitations.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/people/invitations/{invitation}/resend",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/people/invitations/{invitation}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "GET",
        "/companies/{company}/switch",
        Sweep::OwnCompanies("the switch page; other companies are 404 (tests/switching.rs)"),
        None,
    ),
    (
        "POST",
        "/companies/{company}/switch",
        Sweep::OwnCompanies("switches with a code; other companies are 404 (tests/switching.rs)"),
        None,
    ),
    (
        "POST",
        "/companies/{company}/switch/passkey/options",
        Sweep::OwnCompanies(
            "passkey options for a switch; other companies are 404 (tests/switching.rs)",
        ),
        None,
    ),
    (
        "POST",
        "/companies/{company}/switch/passkey",
        Sweep::OwnCompanies(
            "switches with a passkey; other companies are 404 (tests/switching.rs)",
        ),
        None,
    ),
    (
        "POST",
        "/inbox/{document}/file",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/inbox/{document}/use-existing",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/inbox/{document}/take-out",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/inbox/{document}/put-back",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/inbox/{document}/read-details",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/inbox/{document}/split",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "GET",
        "/inbox/{document}/pages/{page}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "GET",
        "/document-types",
        Sweep::OnlyOwn,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/document-types",
        Sweep::NoCompanyData(
            "adds a type to the signed-in company; takes no id (tests/document_type_changes.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/suggested-folders",
        Sweep::NoCompanyData(
            "sets a label's suggestion in the signed-in company; its form refuses another company's Folder (tests/sensitivity.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/document-types/{type}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/document-types/{type}/retired",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/document-types/{type}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/document-types/{type}/folder",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/document-types/{type}/fields",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/document-types/{type}/field-order",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/document-types/{type}/fields/{field}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/document-types/{type}/fields/{field}/retired",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/document-types/{type}/fields/{field}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/document-types/{type}/steps",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/document-types/{type}/retention",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/document-types/{type}/retention",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/document-types/{type}/facts",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/document-types/{type}/facts/{fact}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/document-types/{type}/facts/{fact}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    ("GET", "/link-types", Sweep::OnlyOwn, Some(Ability::Admin)),
    (
        "POST",
        "/link-types",
        Sweep::NoCompanyData(
            "adds a Link type to the signed-in company; takes no id (tests/links.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/link-types/{type}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/link-types/{type}/retired",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    ("GET", "/contacts", Sweep::OnlyOwn, Some(Ability::Use)),
    (
        "POST",
        "/contacts",
        Sweep::NoCompanyData(
            "adds a Contact to the signed-in company; takes no id (tests/contacts.rs)",
        ),
        Some(Ability::Use),
    ),
    ("GET", "/contacts/find", Sweep::OnlyOwn, Some(Ability::Use)),
    (
        "GET",
        "/contacts/deleted",
        Sweep::OnlyOwn,
        Some(Ability::Admin),
    ),
    (
        "GET",
        "/contacts/import",
        Sweep::NoCompanyData("the headings a CSV file may have (W6.1)"),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/contacts/import",
        Sweep::NoCompanyData(
            "adds Contacts to the signed-in company; takes no id (tests/contact_import.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/contacts/import/check",
        Sweep::NoCompanyData(
            "compares a file with the signed-in company's Contacts; takes no id (tests/contact_import.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "GET",
        "/contacts/{contact}/facts",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "GET",
        "/contacts/{contact}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/contacts/{contact}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/contacts/{contact}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/contacts/{contact}/restore",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/contacts/{contact}/merge",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/contacts/{contact}/merged/{merged}/undo",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/contacts/{contact}/erase",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/contacts/{contact}/files",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    // Importing many files (W15.4, D-220).
    ("GET", "/imports", Sweep::OnlyOwn, Some(Ability::Admin)),
    ("GET", "/imports/new", Sweep::OnlyOwn, Some(Ability::Admin)),
    (
        "POST",
        "/imports/check",
        Sweep::NoCompanyData(
            "imports into the signed-in company; its Folder and type are tested in tests/imports.rs",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/imports",
        Sweep::NoCompanyData(
            "imports into the signed-in company; its Folder and type are tested in tests/imports.rs",
        ),
        Some(Ability::Admin),
    ),
    (
        "GET",
        "/imports/{import}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "GET",
        "/imports/{import}/files",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/imports/{import}/files/{number}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "GET",
        "/imports/{import}/report",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/imports/{import}/stop",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    ("GET", "/projects", Sweep::OnlyOwn, Some(Ability::Use)),
    (
        "POST",
        "/projects",
        Sweep::NoCompanyData(
            "adds a Project to the signed-in company; its Contact is tested in tests/projects.rs",
        ),
        Some(Ability::Use),
    ),
    ("GET", "/projects/find", Sweep::OnlyOwn, Some(Ability::Use)),
    (
        "POST",
        "/search/suggestions",
        Sweep::NoCompanyData(
            "changes nothing; another company's words find nothing (tests/suggestions.rs)",
        ),
        Some(Ability::Use),
    ),
    // It lists the Folders and Document types to choose from.
    ("GET", "/search", Sweep::OnlyOwn, Some(Ability::Use)),
    (
        "POST",
        "/search",
        Sweep::NoCompanyData(
            "changes nothing; another company's words and ids find nothing (tests/search.rs, tests/search_page.rs)",
        ),
        Some(Ability::Use),
    ),
    (
        "GET",
        "/projects/deleted",
        Sweep::OnlyOwn,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/projects/word",
        Sweep::NoCompanyData(
            "changes the signed-in company's word for Projects; takes no id (tests/projects.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "GET",
        "/projects/{project}/facts",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "GET",
        "/projects/{project}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/projects/{project}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/projects/{project}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/projects/{project}/restore",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/projects/{project}/merge",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/projects/{project}/merged/{merged}/undo",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/projects/{project}/files",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/contacts/{contact}/requests",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/contacts/{contact}/checklist",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/projects/{project}/requests",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/projects/{project}/checklist",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    ("GET", "/requests", Sweep::OnlyOwn, Some(Ability::Use)),
    (
        "DELETE",
        "/requests/{request}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    ("GET", "/checklists", Sweep::OnlyOwn, Some(Ability::Admin)),
    (
        "POST",
        "/checklists",
        Sweep::NoCompanyData(
            "adds one in the signed-in company; a Document type of another is refused (tests/checklists.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/checklists/{checklist}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/checklists/{checklist}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    ("GET", "/folders", Sweep::OnlyOwn, Some(Ability::Use)),
    (
        "POST",
        "/saved-filters",
        Sweep::NoCompanyData(
            "saves a filter in the signed-in company for the person; takes no id (tests/saved_filters.rs)",
        ),
        Some(Ability::Use),
    ),
    (
        "POST",
        "/saved-filters/{filter}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/saved-filters/{filter}/shared",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/saved-filters/{filter}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/folders",
        Sweep::NoCompanyData(
            "creates a top-level Folder in the signed-in company; takes no id (tests/folder_changes.rs)",
        ),
        Some(Ability::Use),
    ),
    (
        "POST",
        "/folders/{folder}/folders",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/folders/{folder}/rename",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/folders/{folder}/move",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/folders/{folder}/restricted",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/folders/{folder}/confidential",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/folders/{folder}/admins",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/folders/{folder}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/folders/{folder}/grants",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/folders/{folder}/grants/{grant}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "GET",
        "/documents/{document}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/move",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/details",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "GET",
        "/documents/{document}/related",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/related",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/documents/{document}/related/{relation}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/links",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/documents/{document}/links/{link}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/comments",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/documents/{document}/comments/{comment}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/share-links",
        Sweep::ForeignIds,
        Some(Ability::Download),
    ),
    (
        "DELETE",
        "/documents/{document}/share-links/{share_link}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/facts",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/read-facts",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/proposed-facts/{proposal}/refuse",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/facts/{fact}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/documents/{document}/facts/{fact}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/facts/{fact}/end",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/versions/{version}/official",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/versions/{version}/withdraw",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/versions/{version}/approval",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/versions/{version}/approval",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/versions/{version}/approval/approve",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/versions/{version}/approval/reject",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/versions/{version}/labels",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/versions/{version}/read-again",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "GET",
        "/documents/{document}/versions/{number}/download",
        Sweep::ForeignIds,
        Some(Ability::Download),
    ),
    (
        "GET",
        "/documents/{document}/versions/{number}/pages/{page}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/versions/{number}/searchable-copy",
        Sweep::ForeignIds,
        Some(Ability::Download),
    ),
    (
        "GET",
        "/documents/{document}/versions/{number}/searchable-copy/download",
        Sweep::ForeignIds,
        Some(Ability::Download),
    ),
    (
        "POST",
        "/documents/{document}/versions/{number}/line-items",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/versions/{number}/unlocked-copy",
        Sweep::ForeignIds,
        Some(Ability::Download),
    ),
    (
        "DELETE",
        "/documents/{document}/versions/{number}/unlocked-copy",
        Sweep::ForeignIds,
        Some(Ability::Download),
    ),
    (
        "GET",
        "/documents/{document}/versions/{number}/unlocked-copy/download",
        Sweep::ForeignIds,
        Some(Ability::Download),
    ),
    (
        "GET",
        "/documents/{document}/versions/{number}/line-items/download",
        Sweep::ForeignIds,
        Some(Ability::Download),
    ),
    // It needs `export` too: tests/evidence.rs.
    (
        "POST",
        "/documents/{document}/versions/{number}/evidence-pack",
        Sweep::ForeignIds,
        Some(Ability::Download),
    ),
    (
        "GET",
        "/documents/{document}/versions/{number}/evidence-pack/download",
        Sweep::ForeignIds,
        Some(Ability::Download),
    ),
    ("GET", "/templates", Sweep::OnlyOwn, Some(Ability::Download)),
    (
        "GET",
        "/templates/{document}",
        Sweep::ForeignIds,
        Some(Ability::Download),
    ),
    (
        "POST",
        "/templates/{document}",
        Sweep::ForeignIds,
        Some(Ability::Download),
    ),
    ("GET", "/trash", Sweep::OnlyOwn, Some(Ability::Use)),
    // Nothing is asked for, so it lists what the page itself does.
    ("POST", "/trash", Sweep::OnlyOwn, Some(Ability::Use)),
    (
        "POST",
        "/documents/{document}/trash",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/versions/{version}/trash",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/trash/documents/{document}/restore",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/trash/versions/{version}/restore",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/trash/documents/{document}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/trash/versions/{version}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/logout",
        Sweep::NoCompanyData("ends the session"),
        None,
    ),
    (
        "GET",
        "/account",
        Sweep::NoCompanyData("the person's own devices; shows nothing of any company (W1.7)"),
        None,
    ),
    (
        "POST",
        "/account/password",
        Sweep::NoCompanyData("changes the person's own password (W1.7)"),
        None,
    ),
    (
        "POST",
        "/account/devices/sign-out",
        Sweep::NoCompanyData("signs out the person's own other devices (W1.7)"),
        None,
    ),
    (
        "POST",
        "/account/recovery-codes",
        Sweep::NoCompanyData("makes the person's own new recovery codes (W1.6)"),
        None,
    ),
    (
        "POST",
        "/account/authenticator",
        Sweep::NoCompanyData("starts replacing the person's own authenticator app (W1.6)"),
        None,
    ),
    (
        "POST",
        "/account/authenticator/confirm",
        Sweep::NoCompanyData("confirms the person's own new authenticator app (W1.6)"),
        None,
    ),
    (
        "POST",
        "/account/authenticator/cancel",
        Sweep::NoCompanyData("forgets the person's own unfinished replacement (W1.6)"),
        None,
    ),
    (
        "DELETE",
        "/account/authenticator",
        Sweep::NoCompanyData("removes the person's own authenticator app (W1.6)"),
        None,
    ),
    (
        "POST",
        "/account/passkeys/options",
        Sweep::NoCompanyData("options for another passkey of the person's own (W1.6)"),
        None,
    ),
    (
        "POST",
        "/account/passkeys",
        Sweep::NoCompanyData("keeps another passkey of the person's own (W1.6)"),
        None,
    ),
    (
        "DELETE",
        "/account/passkeys/{passkey}",
        Sweep::NoCompanyData("removes one of the person's own passkeys; another's is a 404 (W1.6)"),
        None,
    ),
    (
        "DELETE",
        "/account/sign-in/{provider}",
        Sweep::NoCompanyData("removes the person's own Google or Microsoft account (W15.8)"),
        None,
    ),
    (
        "POST",
        "/confirm-password",
        Sweep::NoCompanyData("checks the person's own password before a dangerous action (W1.9)"),
        None,
    ),
    (
        "POST",
        "/uploads",
        Sweep::NoCompanyData(
            "starts a new upload in the signed-in company; takes no id (tests/uploads.rs)",
        ),
        Some(Ability::Use),
    ),
    (
        "POST",
        "/documents/{document}/versions",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "GET",
        "/uploads/{upload}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/uploads/{upload}/parts",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/uploads/{upload}/complete",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "DELETE",
        "/uploads/{upload}",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "POST",
        "/uploads/{upload}/accept",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/uploads/{upload}/refuse",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/uploads/{upload}/put-away",
        Sweep::ForeignIds,
        Some(Ability::Use),
    ),
    (
        "GET",
        "/api-reference",
        Sweep::NoCompanyData("describes the API, and is the same for everyone (tests/api.rs)"),
        None,
    ),
    (
        "GET",
        "/guide",
        Sweep::NoCompanyData("the guide is the same for everyone (tests/guide.rs)"),
        None,
    ),
    (
        "GET",
        "/guide/{part}/{page}",
        Sweep::NoCompanyData("the guide is the same for everyone (tests/guide.rs)"),
        None,
    ),
    (
        "GET",
        "/scan",
        Sweep::NoCompanyData("a phone keeps this page: it names nobody (tests/scan.rs)"),
        None,
    ),
    ("GET", "/scan/for", Sweep::OnlyOwn, Some(Ability::Use)),
    (
        "POST",
        "/language",
        Sweep::NoCompanyData("a choice of the browser, kept in its cookie (tests/language.rs)"),
        None,
    ),
    // Other software (W15.1): the page, and the API it asks.
    (
        "GET",
        "/connections",
        Sweep::OnlyOwn,
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/connections",
        Sweep::NoCompanyData(
            "makes a connection to the signed-in company; takes no id (tests/connections.rs)",
        ),
        Some(Ability::Connect),
    ),
    (
        "DELETE",
        "/connections/{connection}",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    // What its software is told, and where (W15.2).
    (
        "POST",
        "/connections/{connection}/webhook",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "DELETE",
        "/connections/{connection}/webhook",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/connections/{connection}/webhook/secret",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/connections/{connection}/webhook/test",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "GET",
        "/api/v1/openapi.json",
        Sweep::NoCompanyData("describes the API, and is the same for everyone (tests/api.rs)"),
        None,
    ),
    (
        "GET",
        "/api/v1/{fallback}",
        Sweep::NoCompanyData("answers an address the API does not have (tests/api.rs)"),
        None,
    ),
    ("GET", "/api/v1/me", Sweep::OnlyOwn, Some(Ability::Connect)),
    (
        "GET",
        "/api/v1/folders",
        Sweep::OnlyOwn,
        Some(Ability::Connect),
    ),
    (
        "GET",
        "/api/v1/document-types",
        Sweep::OnlyOwn,
        Some(Ability::Connect),
    ),
    (
        "GET",
        "/api/v1/link-types",
        Sweep::OnlyOwn,
        Some(Ability::Connect),
    ),
    (
        "GET",
        "/api/v1/contacts",
        Sweep::OnlyOwn,
        Some(Ability::Connect),
    ),
    (
        "GET",
        "/api/v1/projects",
        Sweep::OnlyOwn,
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/api/v1/contacts",
        Sweep::NoCompanyData(
            "adds a Contact to the company of the key; takes no id (tests/api.rs)",
        ),
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/api/v1/projects",
        Sweep::NoCompanyData(
            "adds a Project to the company of the key; its Contact is tested in tests/projects.rs",
        ),
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/api/v1/uploads",
        Sweep::NoCompanyData(
            "starts a new upload in the company of the key; takes no id (tests/api.rs)",
        ),
        Some(Ability::Connect),
    ),
    (
        "GET",
        "/api/v1/folders/{folder}/documents",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "GET",
        "/api/v1/documents/{document}",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "GET",
        "/api/v1/documents/{document}/versions/{number}/file",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/api/v1/documents/{document}/links",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "DELETE",
        "/api/v1/documents/{document}/links/{link}",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/api/v1/documents/{document}/uploads",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "GET",
        "/api/v1/contacts/{contact}",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/api/v1/contacts/{contact}",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "GET",
        "/api/v1/contacts/{contact}/documents",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/api/v1/contacts/{contact}/uploads",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "GET",
        "/api/v1/projects/{project}",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/api/v1/projects/{project}",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "GET",
        "/api/v1/projects/{project}/documents",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/api/v1/projects/{project}/uploads",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "GET",
        "/api/v1/uploads/{upload}",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "DELETE",
        "/api/v1/uploads/{upload}",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/api/v1/uploads/{upload}/parts",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    (
        "POST",
        "/api/v1/uploads/{upload}/complete",
        Sweep::ForeignIds,
        Some(Ability::Connect),
    ),
    ("GET", "/console", Sweep::StaffOnly, None),
    ("GET", "/console/search", Sweep::StaffOnly, None),
    ("GET", "/console/support", Sweep::StaffOnly, None),
    ("POST", "/console/support/leave", Sweep::StaffOnly, None),
    (
        "POST",
        "/console/support/{access}/enter",
        Sweep::StaffOnly,
        None,
    ),
    (
        "POST",
        "/console/companies/{company}/support",
        Sweep::StaffOnly,
        None,
    ),
    (
        "POST",
        "/console/companies/{company}/support/{access}/approve",
        Sweep::StaffOnly,
        None,
    ),
    (
        "DELETE",
        "/console/companies/{company}/support/{access}",
        Sweep::StaffOnly,
        None,
    ),
    ("GET", "/retention", Sweep::OnlyOwn, Some(Ability::Admin)),
    (
        "POST",
        "/documents/{document}/keep-longer",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/documents/{document}/keep-longer",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    ("GET", "/packs", Sweep::OnlyOwn, Some(Ability::Admin)),
    // A pack is ours, and its id no company's: another's records are none.
    (
        "GET",
        "/packs/{pack}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/packs/{pack}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/packs/{pack}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    ("GET", "/console/packs", Sweep::StaffOnly, None),
    ("POST", "/console/packs", Sweep::StaffOnly, None),
    ("GET", "/console/packs/{pack}", Sweep::StaffOnly, None),
    ("POST", "/console/packs/{pack}", Sweep::StaffOnly, None),
    ("DELETE", "/console/packs/{pack}", Sweep::StaffOnly, None),
    (
        "POST",
        "/console/packs/{pack}/publish",
        Sweep::StaffOnly,
        None,
    ),
    (
        "POST",
        "/console/packs/{pack}/withdraw",
        Sweep::StaffOnly,
        None,
    ),
    (
        "POST",
        "/console/packs/{pack}/offer",
        Sweep::StaffOnly,
        None,
    ),
    ("GET", "/disposals", Sweep::OnlyOwn, Some(Ability::Admin)),
    (
        "POST",
        "/disposals",
        Sweep::NoCompanyData(
            "prepares one in the signed-in company, of what is its own (tests/disposals.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "GET",
        "/disposals/{disposal}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/disposals/{disposal}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "DELETE",
        "/disposals/{disposal}/documents/{document}",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/disposals/{disposal}/approve",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "GET",
        "/disposals/{disposal}/certificate",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    ("GET", "/legal-holds", Sweep::OnlyOwn, Some(Ability::Admin)),
    (
        "POST",
        "/legal-holds",
        Sweep::NoCompanyData(
            "places one in the signed-in company, on what is its own (tests/legal_holds.rs)",
        ),
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/legal-holds/{hold}/items",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/legal-holds/{hold}/release",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "GET",
        "/support-access",
        Sweep::OnlyOwn,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/support-access/{access}/approve",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/support-access/{access}/refuse",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    (
        "POST",
        "/support-access/{access}/end",
        Sweep::ForeignIds,
        Some(Ability::Admin),
    ),
    ("POST", "/console/companies", Sweep::StaffOnly, None),
    (
        "POST",
        "/console/companies/{company}/correct",
        Sweep::StaffOnly,
        None,
    ),
    (
        "POST",
        "/console/companies/{company}/suspend",
        Sweep::StaffOnly,
        None,
    ),
    (
        "POST",
        "/console/companies/{company}/reactivate",
        Sweep::StaffOnly,
        None,
    ),
    (
        "POST",
        "/console/companies/{company}/end-contract",
        Sweep::StaffOnly,
        None,
    ),
    (
        "POST",
        "/console/companies/{company}/continue-contract",
        Sweep::StaffOnly,
        None,
    ),
    (
        "POST",
        "/console/companies/{company}/admin-invitation",
        Sweep::StaffOnly,
        None,
    ),
    (
        "DELETE",
        "/console/companies/{company}/admin-invitation",
        Sweep::StaffOnly,
        None,
    ),
    (
        "POST",
        "/console/companies/{company}/admin-invitation/resend",
        Sweep::StaffOnly,
        None,
    ),
    (
        "GET",
        "/{fallback}",
        Sweep::NoCompanyData("a 404 for every address that is none, whoever asks"),
        None,
    ),
    (
        "GET|POST",
        "/_workflow/resume",
        Sweep::NoCompanyData("the framework's signed link that resumes a workflow; we have none"),
        None,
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
        .map(|(method, uri, _, _)| ((*method).to_owned(), (*uri).to_owned()))
        .collect();

    let missing: Vec<_> = registered.difference(&swept).collect();
    let stale: Vec<_> = swept.difference(&registered).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "routes not in the isolation sweep (add them to ROUTES in tests/isolation.rs): {missing:?}; \
         swept routes that no longer exist: {stale:?}"
    );
}

/// The form a valid filing sends, into `company`'s General Folder (W2.7), so
/// a refusal is the route's, not validation's.
async fn filing(company: Ulid) -> [(&'static str, String); 4] {
    let general = fixtures::general(company).await.expect("a General Folder");
    let contract = fixtures::preset_type(company, "contract")
        .await
        .expect("a Contract type");
    [
        ("document_type", contract.to_string()),
        ("file_as", "official".to_owned()),
        ("title", "Taken".to_owned()),
        ("folder", general.to_string()),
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
    call_as(app, &pair.both, pair.a.company, method, route, uri).await
}

/// The same through the API (W15.1), with the key `person` has in `company`.
async fn call_the_api(
    app: &Application,
    person: &User,
    company: Ulid,
    method: &str,
    route: &str,
    uri: &str,
) -> TestResponse {
    // The sweep asks more often than a connection may.
    app.travel(1.seconds());
    let request = match method {
        "GET" => app.get(uri),
        "DELETE" => app.delete(uri),
        _ => {
            let body = if route.ends_with("/links") {
                // One of the company's own to link to.
                let row = db::query!(
                    "SELECT (SELECT id FROM contacts WHERE company_id = {company} AND deleted_at IS NULL ORDER BY id LIMIT 1),
                            (SELECT id FROM link_types WHERE company_id = {company} AND for_contacts AND retired_at IS NULL ORDER BY id LIMIT 1)"
                )
                .select_one_as::<(Ulid, Ulid)>()
                .await
                .expect("the company's own");
                let (contact, link_type) = row.expect("the company's own");
                json!({ "to": "contact", "id": contact, "link_type": link_type })
            } else {
                json!({
                    "revision": 1, "name": "Taken over", "kind": "person", "parts": [1],
                    "filename": "a.pdf", "mime_type": "application/pdf", "size": 9
                })
            };
            app.post(uri).json(body)
        }
    };
    request.token(fixtures::key_of(company, person.id)).await
}

/// What `call_as` sends to a Contact, a Project or a list about them; apart
/// for the same reason.
async fn call_on_a_record(
    app: &Application,
    person: &User,
    company: Ulid,
    session: serde_json::Value,
    route: &str,
    uri: &str,
) -> TestResponse {
    let form = match route {
        "/contacts/import" | "/contacts/import/check" => {
            let file = Attachment::from_data("Name,Kind\nTaken over,Person\n", "contacts.csv");
            return app
                .post(uri)
                .acting_as(person)
                .with_session(session)
                .attach("file", file)
                .await;
        }
        "/link-types" | "/link-types/{type}" => {
            json!({ "name": "Taken over", "for_contacts": true })
        }
        "/contacts" | "/contacts/{contact}" => {
            json!({ "revision": 1, "name": "Taken over", "kind": "person" })
        }
        "/projects" | "/projects/{project}" | "/projects/{project}/restore" | "/projects/word" => {
            json!({ "revision": 1, "name": "Taken over", "status": "active", "one": "Job", "many": "Jobs" })
        }
        "/support-access/{access}/approve" | "/console/companies/{company}/support" => {
            json!({ "hours": 1, "ticket": "T-1", "reason": "Taken over" })
        }
        "/disposals" | "/disposals/{disposal}/approve" => json!({ "documents": [company] }),
        "/packs/{pack}" => json!({ "number": 1, "word": true }),
        "/console/packs/{pack}" => {
            json!({ "edits": 0, "name": "Taken over", "about": "Taken over" })
        }
        "/console/packs/{pack}/publish" => json!({ "edits": 0 }),
        "/legal-holds" | "/legal-holds/{hold}/items" | "/legal-holds/{hold}/release" => {
            json!({ "name": "Taken over", "reason": "Taken over", "what": "contact", "id": company })
        }
        _ => json!({ "name": "Taken over", "types": [company], "is_for": "project" }),
    };
    app.post(uri)
        .acting_as(person)
        .with_session(session)
        .json(form)
        .await
}

/// What `call_as` sends to a Document: a function of its own, because one with
/// every form is more than a test's stack holds.
async fn call_on_a_document(
    app: &Application,
    person: &User,
    company: Ulid,
    session: serde_json::Value,
    route: &str,
    uri: &str,
) -> TestResponse {
    match route {
        "/documents/{document}/move" => {
            let general = fixtures::general(company).await.expect("a General Folder");
            app.post(uri)
                .acting_as(person)
                .with_session(session)
                .form([("folder", general.to_string())])
                .await
        }
        "/documents/{document}/related" => {
            // One of the company's own to relate to.
            let other: Option<Ulid> = db::query!(
                "SELECT id FROM documents WHERE company_id = {company} AND title = 'Addendum'"
            )
            .scalar()
            .await
            .expect("the Addendum");
            let other = other.expect("the Addendum").to_string();
            app.post(uri)
                .acting_as(person)
                .with_session(session)
                .form([("relation", "amends"), ("other", other.as_str())])
                .await
        }
        "/documents/{document}/links" => {
            // One of the company's own to link to.
            let contact: Option<Ulid> = db::query!(
                "SELECT id FROM contacts WHERE company_id = {company} AND deleted_at IS NULL ORDER BY id LIMIT 1"
            )
            .scalar()
            .await
            .expect("a Contact");
            let link_type: Option<Ulid> = db::query!(
                "SELECT id FROM link_types WHERE company_id = {company} AND name = 'Report on'"
            )
            .scalar()
            .await
            .expect("a Link type");
            let chosen = [contact, link_type].map(|id| id.expect("one").to_string());
            app.post(uri)
                .acting_as(person)
                .with_session(session)
                .form([
                    ("to", "contact"),
                    ("id", chosen[0].as_str()),
                    ("link_type", chosen[1].as_str()),
                ])
                .await
        }
        "/documents/{document}/facts" | "/documents/{document}/facts/{fact}" => {
            // Of one of the company's own.
            let contact: Option<Ulid> = db::query!(
                "SELECT id FROM contacts WHERE company_id = {company} AND deleted_at IS NULL ORDER BY id LIMIT 1"
            )
            .scalar()
            .await
            .expect("a Contact");
            app.post(uri)
                .acting_as(person)
                .with_session(session)
                .json(json!({ "to": "contact", "id": contact, "name": "Tenant", "kind": "text", "value": "Taken over" }))
                .await
        }
        "/documents/{document}/comments" => {
            app.post(uri)
                .acting_as(person)
                .with_session(session)
                .json(json!({ "comment": "Please check the rent." }))
                .await
        }
        "/documents/{document}/facts/{fact}/end" => {
            app.post(uri)
                .acting_as(person)
                .with_session(session)
                .json(json!({ "until": "2025-01-01" }))
                .await
        }
        "/documents/{document}/details" => {
            let contract = fixtures::preset_type(company, "contract")
                .await
                .expect("a Contract type");
            app.post(uri)
                .acting_as(person)
                .with_session(session)
                .form([
                    ("revision", "1".to_owned()),
                    ("title", "Taken over".to_owned()),
                    ("document_type", contract.to_string()),
                    ("reference", "TAKEN".to_owned()),
                ])
                .await
        }
        _ => panic!("{route} has no form here"),
    }
}

/// `request` as `person`. A function that gives a box, because the sweep has
/// so many requests that together they are more than a test's stack holds.
fn boxed(
    request: TestRequest,
    person: &User,
    session: serde_json::Value,
) -> Pin<Box<dyn Future<Output = TestResponse>>> {
    Box::pin(
        request
            .acting_as(person)
            .with_session(session)
            .into_future(),
    )
}

/// POST `form` to `uri` as `person`.
fn post_form(
    app: &Application,
    person: &User,
    session: serde_json::Value,
    uri: &str,
    form: &(impl serde::Serialize + ?Sized),
) -> Pin<Box<dyn Future<Output = TestResponse>>> {
    boxed(app.post(uri).form(form), person, session)
}

/// The same with a JSON body.
fn post_json(
    app: &Application,
    person: &User,
    session: serde_json::Value,
    uri: &str,
    body: serde_json::Value,
) -> Pin<Box<dyn Future<Output = TestResponse>>> {
    boxed(app.post(uri).json(body), person, session)
}

async fn role_named(company: Ulid, name: &str) -> Ulid {
    let role: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await
            .expect("a role");
    role.expect("a role of that name")
}

/// Call `method uri` as `person`, working in `company`.
async fn call_as(
    app: &Application,
    person: &User,
    company: Ulid,
    method: &str,
    route: &str,
    uri: &str,
) -> TestResponse {
    if route.starts_with("/api/v1/") {
        return Box::pin(call_the_api(app, person, company, method, route, uri)).await;
    }
    // A recent password re-entry (W1.9), so routes that need one reach
    // their company check.
    let mut session = json!({
        "company_id": company.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    });
    // The step before this download has been taken (W11.5).
    if let Some(version) = uri.strip_suffix("/evidence-pack/download") {
        let version: Vec<_> = version.split('/').collect();
        session["evidence_pack_opened"] = json!(format!("{}/{}", version[2], version[4]));
    }
    match (method, route) {
        ("GET", _) => boxed(app.get(uri), person, session).await,
        ("POST", "/connections/{connection}/webhook") => {
            let form = json!({ "url": "https://books.example.com/", "events": ["document.filed"] });
            post_json(app, person, session, uri, form).await
        }
        ("POST", "/connections/{connection}/webhook/test") => {
            // The sweep asks more often than someone may.
            app.travel(6.seconds());
            boxed(app.post(uri), person, session).await
        }
        ("POST", "/connections") => {
            let form = json!({ "name": "Taken over", "scopes": ["read"], "days": 90 });
            post_json(app, person, session, uri, form).await
        }
        (
            "POST",
            "/activity/export"
            | "/reports/export"
            | "/search"
            | "/search/suggestions"
            | "/templates/{document}"
            | "/trash"
            | "/company-export"
            | "/company-export/{export}/open"
            | "/inbox/{document}/take-out"
            | "/inbox/{document}/put-back"
            | "/inbox/{document}/read-details"
            | "/documents/{document}/read-facts"
            | "/documents/{document}/proposed-facts/{proposal}/refuse"
            | "/documents/{document}/versions/{number}/searchable-copy"
            | "/documents/{document}/versions/{number}/evidence-pack",
        ) => boxed(app.post(uri), person, session).await,
        ("POST", "/documents/{document}/versions/{number}/unlocked-copy") => {
            post_form(app, person, session, uri, &[("password", "Blue Lamp 7")]).await
        }
        ("POST", "/documents/{document}/versions/{number}/line-items") => {
            post_form(
                app,
                person,
                session,
                uri,
                &[("answer", "confirmed"), ("found_in", LINES_FOUND)],
            )
            .await
        }
        ("POST", "/inbox/{document}/file") => {
            post_form(app, person, session, uri, &filing(company).await).await
        }
        ("POST", "/inbox/{document}/split") => {
            post_form(
                app,
                person,
                session,
                uri,
                &[("parts[0]", "1"), ("parts[1]", "2")],
            )
            .await
        }
        ("POST", "/inbox/{document}/use-existing") => {
            post_form(
                app,
                person,
                session,
                uri,
                &[("document", str::ulid().to_string())],
            )
            .await
        }
        ("POST", "/document-types" | "/document-types/{type}") => {
            post_form(
                app,
                person,
                session,
                uri,
                &[("name", "Taken over"), ("default_file_as", "official")],
            )
            .await
        }
        (
            "POST",
            "/document-types/{type}/retired"
            | "/document-types/{type}/fields/{field}/retired"
            | "/link-types/{type}/retired",
        ) => post_form(app, person, session, uri, &[("retired", "yes")]).await,
        ("POST", "/document-types/{type}/fields") => {
            post_form(
                app,
                person,
                session,
                uri,
                &[("label", "Taken over"), ("kind", "text")],
            )
            .await
        }
        ("POST", "/document-types/{type}/fields/{field}") => {
            post_form(app, person, session, uri, &[("label", "Taken over")]).await
        }
        ("POST", "/document-types/{type}/facts" | "/document-types/{type}/facts/{fact}") => {
            post_form(
                app,
                person,
                session,
                uri,
                &[("name", "Taken over"), ("kind", "text")],
            )
            .await
        }
        ("POST", "/document-types/{type}/field-order") => {
            // Any well-formed field id: the type's own check comes first.
            post_form(
                app,
                person,
                session,
                uri,
                &[("fields[]", company.to_string())],
            )
            .await
        }
        ("POST", "/notifications/emails") => {
            post_form(app, person, session, uri, &[("emails", "never")]).await
        }
        (
            "POST",
            "/contacts"
            | "/contacts/{contact}"
            | "/contacts/import"
            | "/contacts/import/check"
            | "/contacts/{contact}/requests"
            | "/contacts/{contact}/checklist"
            | "/projects"
            | "/projects/{project}"
            | "/projects/{project}/restore"
            | "/projects/word"
            | "/projects/{project}/requests"
            | "/projects/{project}/checklist"
            | "/checklists"
            | "/checklists/{checklist}"
            | "/link-types"
            | "/link-types/{type}"
            | "/legal-holds"
            | "/legal-holds/{hold}/items"
            | "/legal-holds/{hold}/release"
            | "/packs/{pack}"
            | "/console/packs"
            | "/console/packs/{pack}"
            | "/console/packs/{pack}/publish"
            | "/disposals"
            | "/disposals/{disposal}/approve"
            | "/support-access/{access}/approve"
            | "/console/companies/{company}/support",
        ) => Box::pin(call_on_a_record(app, person, company, session, route, uri)).await,
        ("POST", "/folders" | "/folders/{folder}/folders" | "/folders/{folder}/rename") => {
            post_form(app, person, session, uri, &[("name", "Taken over")]).await
        }
        // What to save is in the query; a filter of B's is not found first.
        ("POST", "/saved-filters") => {
            app.post(format!("{uri}?paper=kept"))
                .acting_as(person)
                .with_session(session)
                .form([("name", "Taken over")])
                .await
        }
        ("POST", "/saved-filters/{filter}") => {
            post_form(app, person, session, uri, &[("name", "Taken over")]).await
        }
        ("POST", "/saved-filters/{filter}/shared") => {
            post_form(app, person, session, uri, &[("shared", "yes")]).await
        }
        ("POST", "/folders/{folder}/move") => {
            // To the top: the shared person is an admin, so only the
            // Folder's own check can refuse.
            post_form(app, person, session, uri, &[("parent", "")]).await
        }
        ("POST", "/folders/{folder}/restricted") => {
            post_form(app, person, session, uri, &[("restricted", "yes")]).await
        }
        ("POST", "/folders/{folder}/confidential") => {
            post_form(app, person, session, uri, &[("confidential", "yes")]).await
        }
        ("POST", "/folders/{folder}/admins") => {
            post_form(app, person, session, uri, &[("level", "view")]).await
        }
        ("POST", "/folders/{folder}/grants") => {
            let role = Box::pin(role_named(company, "Staff")).await;
            let grantee = format!("role:{}", role);
            post_form(
                app,
                person,
                session,
                uri,
                &[("grantee", grantee.as_str()), ("level", "manage")],
            )
            .await
        }
        (
            "POST",
            "/documents/{document}/move"
            | "/documents/{document}/related"
            | "/documents/{document}/links"
            | "/documents/{document}/comments"
            | "/documents/{document}/facts"
            | "/documents/{document}/facts/{fact}"
            | "/documents/{document}/facts/{fact}/end"
            | "/documents/{document}/details",
        ) => {
            Box::pin(call_on_a_document(
                app, person, company, session, route, uri,
            ))
            .await
        }
        ("POST", "/versions/{version}/official") => {
            post_form(
                app,
                person,
                session,
                uri,
                &[("note", "Signed copy received")],
            )
            .await
        }
        ("POST", "/versions/{version}/withdraw" | "/versions/{version}/approval/reject") => {
            post_form(
                app,
                person,
                session,
                uri,
                &[("reason", "Signed in error"), ("note", "See the new one")],
            )
            .await
        }
        ("POST", "/versions/{version}/labels") => {
            post_form(
                app,
                person,
                session,
                uri,
                &[("revision_label", "Taken over")],
            )
            .await
        }
        ("POST", "/document-types/{type}/folder") => {
            // One of the company's own, so only the type is another's.
            let general = fixtures::general(company).await.expect("a General Folder");
            post_form(
                app,
                person,
                session,
                uri,
                &[("folder", general.to_string())],
            )
            .await
        }
        ("POST", "/suggested-folders") => {
            post_form(
                app,
                person,
                session,
                uri,
                &[("sensitivity", "public"), ("folder", "")],
            )
            .await
        }
        ("POST", "/uploads/{upload}/parts") => {
            post_json(app, person, session, uri, json!({ "parts": [1] })).await
        }
        ("POST", "/uploads/{upload}/complete") => {
            post_json(app, person, session, uri, json!({})).await
        }
        (
            "POST",
            "/uploads/{upload}/accept" | "/uploads/{upload}/refuse" | "/imports/{import}/stop",
        ) => boxed(app.post(uri), person, session).await,
        ("DELETE", "/trash/documents/{document}" | "/trash/versions/{version}") => {
            app.delete(uri)
                .acting_as(person)
                .with_session(session)
                .form([("category", "clean_up"), ("reason", "Taken over")])
                .await
        }
        (
            "POST",
            "/personal-data"
            | "/personal-data/download"
            | "/personal-data/erase"
            | "/personal-data/facts/{fact}/erase",
        ) => {
            post_json(
                app,
                person,
                session,
                uri,
                json!({ "names": "Juan dela Cruz", "entries": [str::ulid()] }),
            )
            .await
        }
        ("DELETE", _) => boxed(app.delete(uri), person, session).await,
        (
            "POST",
            "/uploads"
            | "/documents/{document}/versions"
            | "/contacts/{contact}/files"
            | "/projects/{project}/files"
            | "/imports/{import}/files/{number}",
        ) => {
            post_json(
                app,
                person,
                session,
                uri,
                json!({ "filename": "scan.pdf", "mime_type": "application/pdf", "size": 1 }),
            )
            .await
        }
        ("POST", "/imports" | "/imports/check") => {
            post_json(
                app,
                person,
                session,
                uri,
                json!({ "files": [{ "path": "scan.pdf", "size": 1 }] }),
            )
            .await
        }
        ("POST", "/console/companies") => {
            post_form(
                app,
                person,
                session,
                uri,
                &[("name", "Taken Over"), ("legal_name", "Taken Over Inc.")],
            )
            .await
        }
        ("POST", "/companies/{company}/switch") => {
            post_form(app, person, session, uri, &[("code", "123456")]).await
        }
        ("POST", "/companies/{company}/switch/passkey") => {
            post_form(app, person, session, uri, &[("credential", "{}")]).await
        }
        ("POST", "/people/{member}/role") => {
            let role = Box::pin(role_named(company, "Viewer")).await;
            post_form(app, person, session, uri, &[("role", role.to_string())]).await
        }
        ("POST", "/people/{member}/deactivated") => {
            post_json(app, person, session, uri, json!({ "deactivated": true })).await
        }
        ("POST", "/roles" | "/roles/{role}") => {
            post_json(
                app,
                person,
                session,
                uri,
                json!({ "name": "Taken over", "abilities": ["use", "admin"] }),
            )
            .await
        }
        ("POST", "/document-types/{type}/retention") => {
            let rule = json!({ "years": "5", "from": "document_date", "source": "Taken over" });
            post_json(app, person, session, uri, rule).await
        }
        ("POST", "/documents/{document}/keep-longer") => {
            let longer = json!({ "until": "2100-01-01", "reason": "Taken over" });
            post_json(app, person, session, uri, longer).await
        }
        ("POST", "/document-types/{type}/steps") => {
            post_json(app, person, session, uri, json!({ "steps": [] })).await
        }
        ("POST", "/company-settings") => {
            post_json(app, person, session, uri, json!({ "idle_minutes": 15 })).await
        }
        ("POST", "/company-settings/sharing") => {
            post_json(app, person, session, uri, json!({ "by": "nobody" })).await
        }
        ("POST", "/documents/{document}/share-links") => {
            let link = json!({ "version": 1, "for_whom": "Anyone", "days": 7, "download": true });
            post_json(app, person, session, uri, link).await
        }
        ("POST", "/upload-links") => {
            let link = json!({ "for_whom": "Anyone", "needed": "Anything", "files": 5, "megabytes": 10, "days": 7 });
            post_json(app, person, session, uri, link).await
        }
        ("POST", "/scan-to-email/senders") => {
            let sender = json!({ "email": "other@reyes.test", "user": 0 });
            post_json(app, person, session, uri, sender).await
        }
        ("POST", "/scan-to-email/messages/{mail}/let-in") => {
            let letting = json!({ "user": person.id, "approve": false });
            post_json(app, person, session, uri, letting).await
        }
        (
            "POST",
            "/company-settings/fingerprints" | "/company-settings/upload-links" | "/ai-help",
        ) => post_json(app, person, session, uri, json!({ "on": false })).await,
        ("POST", "/company-settings/sign-in") => {
            post_json(app, person, session, uri, json!({ "required": false })).await
        }
        ("POST", "/people/invitations") => {
            // Any well-formed role id: the ability check comes first.
            post_form(
                app,
                person,
                session,
                uri,
                &[
                    ("name", "Ana Reyes"),
                    ("email", "ana.reyes@example.test"),
                    ("role", company.to_string().as_str()),
                ],
            )
            .await
        }
        ("POST", "/people/outside") => {
            let form = [("name", "Ana Reyes"), ("email", "ana.reyes@example.test")];
            post_form(app, person, session, uri, &form).await
        }
        ("POST", "/folders/{folder}/outside") => {
            post_form(app, person, session, uri, &[("may", "look")]).await
        }
        ("POST", "/portal/{company}/requests/{request}/files") => {
            let file = json!({ "filename": "a.pdf", "mime_type": "application/pdf", "size": 9 });
            post_json(app, person, session, uri, file).await
        }
        ("POST", "/portal/{company}/uploads/{upload}/parts") => {
            post_json(app, person, session, uri, json!({ "parts": [1] })).await
        }
        ("POST", "/console/companies/{company}/correct") => {
            let form = [
                ("name", "Taken"),
                ("legal_name", "Taken"),
                ("reason", "None"),
            ];
            post_form(app, person, session, uri, &form).await
        }
        (
            "POST",
            "/console/companies/{company}/suspend"
            | "/uploads/{upload}/put-away"
            | "/console/companies/{company}/reactivate"
            | "/console/companies/{company}/end-contract"
            | "/console/companies/{company}/continue-contract"
            | "/console/companies/{company}/admin-invitation"
            | "/console/companies/{company}/admin-invitation/resend"
            | "/people/invitations/{invitation}/resend"
            | "/people/{member}/two-step-reset"
            | "/contacts/{contact}/restore"
            | "/contacts/{contact}/erase"
            | "/contacts/{contact}/merge"
            | "/contacts/{contact}/merged/{merged}/undo"
            | "/projects/{project}/merge"
            | "/projects/{project}/merged/{merged}/undo"
            | "/documents/{document}/trash"
            | "/versions/{version}/read-again"
            | "/versions/{version}/trash"
            | "/versions/{version}/approval"
            | "/versions/{version}/approval/approve"
            | "/trash/documents/{document}/restore"
            | "/trash/versions/{version}/restore"
            | "/companies/{company}/switch/passkey/options"
            | "/support-access/{access}/refuse"
            | "/support-access/{access}/end"
            | "/connections/{connection}/webhook/secret"
            | "/scan-to-email/address"
            | "/console/packs/{pack}/withdraw"
            | "/console/packs/{pack}/offer"
            | "/console/support/leave"
            | "/people/outside/{person}/invite"
            | "/people/outside/{person}/end"
            | "/portal/invitations/{token}/join"
            | "/portal/{company}/uploads/{upload}/complete"
            | "/console/support/{access}/enter"
            | "/console/companies/{company}/support/{access}/approve",
        ) => boxed(app.post(uri), person, session).await,
        _ => panic!("the sweep does not know how to call {method} {route}: add it to `call`"),
    }
}

/// Fill every `{parameter}` of a route with `id`, but a Version's number,
/// which every Document has a first of.
/// Passkey options allow 20 a minute per person (W1.5) and the password of a
/// file 10 (W14.7), and reading with AI 20 (W14.2), and the sweep sends one
/// per id: with a minute between them the answer is the route's own.
fn let_a_minute_pass(app: &Application, method: &str, route: &str) {
    if route == "/companies/{company}/switch/passkey/options"
        || (method == "POST" && route.ends_with("/unlocked-copy"))
        || route.ends_with("/read-details")
        || route.ends_with("/read-facts")
    {
        app.travel(61.seconds());
    }
}

fn with_id(route: &str, id: Ulid) -> String {
    let route = route.replace("{number}", "1").replace("{page}", "1");
    let mut uri = String::new();
    let mut rest = route.as_str();
    while let Some(start) = rest.find('{') {
        let end = rest[start..].find('}').expect("closing brace") + start;
        uri.push_str(&rest[..start]);
        uri.push_str(&id.to_string());
        rest = &rest[end + 1..];
    }
    uri.push_str(rest);
    uri
}

/// `route` with each of a company's `ids`, or, for one that takes a person,
/// with its colleague, who works there and nowhere else (W7.1).
async fn filled(route: &str, ids: &[Ulid], side: &Side) -> laravel::Result<Vec<String>> {
    if !route.contains("{member}") {
        return Ok(ids.iter().map(|id| with_id(route, *id)).collect());
    }
    let email = side.colleague_email;
    let colleague: Option<i64> = db::query!("SELECT id FROM users WHERE email = {email}")
        .scalar()
        .await?;
    let colleague = colleague.expect("the colleague").to_string();
    Ok(vec![route.replace("{member}", &colleague)])
}

/// A Document in each company's Trash (W2.10), and a Draft of its Lease
/// contract there on its own, so a route that takes only what is in Trash is
/// swept with something it would otherwise accept. Returns each company's.
async fn trash_in_both(pair: &Pair) -> laravel::Result<[Vec<Ulid>; 2]> {
    let mut ids = Vec::new();
    for side in [&pair.a, &pair.b] {
        let (company, admin) = (side.company, pair.both.id);
        let document = filed(company, side.folders[1], "Old lease", admin).await?;
        trash_document(company, document, admin).await?;
        let lease = *side.documents.last().expect("the Lease contract");
        let draft = fixtures::version(company, lease, admin).await?;
        trash_version(company, draft, admin).await?;
        ids.push(vec![document, draft]);
    }
    let b = ids.pop().expect("B's");
    let a = ids.pop().expect("A's");
    Ok([a, b])
}

/// How many pages a company had read this month (W7.2): each its own number.
const fn many_pages(side: &Side) -> usize {
    side.name.len() * 1111
}

/// Where the person outside is among the ids of `invite_in_both`.
const OUTSIDE: usize = 9;
/// And the upload link.
const UPLOAD_LINK: usize = 10;
/// Of an approved sender, and next to it of an email that is held (W10.4).
const MAIL_SENDER: usize = 11;

/// One open invitation in each company (W1.4), to the same address, so only
/// the company filter tells them apart, something in each Trash, and a role
/// of each company's own (W7.1), and pages read. Returns each company's ids with these: the
/// role first, the invitation last.
async fn invite_in_both(pair: &Pair) -> laravel::Result<(Vec<Ulid>, Vec<Ulid>)> {
    let client = fixtures::user("Nestor Ang", "nestor@ang.test").await?;
    let mut ids = Vec::new();
    let trashed = trash_in_both(pair).await?;
    let staff = fixtures::staff("Sam Cruz", "sam@recordant.test").await?;
    // Both took the first version of an industry pack (W13.1).
    let content: Content = serde_json::from_value(json!({
        "name": "Firms", "about": "", "word": { "one": "Case", "many": "Cases" }, "types": [], "folders": []
    }))?;
    let pack = fixtures::pack(&content, staff.id).await?;
    fixtures::publish(pack, &content, staff.id).await?;
    fixtures::publish(pack, &content, staff.id).await?;
    for (side, trashed) in [&pair.a, &pair.b].into_iter().zip(trashed) {
        let company = side.company;
        fixtures::has_pack(
            company,
            pack,
            ("letter", fixtures::preset_type(company, "contract").await?),
        )
        .await?;
        let pages = i64::try_from(many_pages(side))?;
        db::query!(
            "INSERT INTO pages_read (company_id, month, pages)
             VALUES ({company}, date_trunc('month', now() AT TIME ZONE 'Asia/Manila')::date, {pages})"
        )
        .insert()
        .await?;
        // On in both, so that what is refused is another company's item.
        db::query!("UPDATE companies SET ai = true WHERE id = {company}")
            .update()
            .await?;
        let nanos = pages * 10_000_000;
        db::query!(
            "INSERT INTO ai_months (company_id, month, nanos)
             VALUES ({company}, date_trunc('month', now() AT TIME ZONE 'Asia/Manila')::date, {nanos})"
        )
        .insert()
        .await?;
        let id = laravel::str::ulid();
        let token = app::invitations::hash(&laravel::str::random(40));
        let admin = pair.both.id;
        db::query!(
            "INSERT INTO invitations (company_id, id, email, name, role_id, token_hash, invited_by, sent_at, expires_at)
             SELECT {company}, {id}, 'ana.reyes@example.test', 'Ana Reyes', r.id, {token}, {admin},
                    now(), now() + interval '7 days'
             FROM roles r WHERE r.company_id = {company} AND r.name = 'Staff'"
        )
        .insert()
        .await?;
        // The Activity page (W5.4) has an entry of each company's.
        let filed = *side.documents.last().expect("a filed Document");
        // Its time to be kept is over, by the rule of its type (W11.1).
        db::query!(
            "WITH dated AS (UPDATE documents SET document_date = '2001-01-01'
                            WHERE company_id = {company} AND id = {filed} RETURNING document_type_id)
             UPDATE document_types SET keep_years = 5, keep_from = 'document_date', keep_source = 'Our adviser'
             WHERE company_id = {company} AND id = (SELECT document_type_id FROM dated)"
        )
        .update()
        .await?;
        // The Notifications page (W10.5) has one about it.
        let news = laravel::str::ulid();
        db::query!(
            "INSERT INTO notifications (company_id, id, user_id, kind, document_id)
             VALUES ({company}, {news}, {admin}, 'filed', {filed})"
        )
        .insert()
        .await?;
        let origin = Origin::new([203, 0, 113, 7].into(), "");
        let _receipt =
            activity::record_access(company, admin, Access::Viewed, filed, 1, &origin).await?;
        // A Document related to it (W9.2), with the relation's own key.
        let addendum = related_to(company, side.folders[1], filed, admin).await?;
        // It is a template too (W14.10).
        a_template(company, addendum[0]).await?;
        let mut side_ids = side.ids();
        side_ids.extend(addendum);
        // Its Link to a Contact (W6.3), and a Link type of the company's.
        side_ids.extend(linked(company, filed, admin).await?);
        side_ids.extend(trashed);
        side_ids.push(id);
        side_ids.insert(0, fixtures::role(company, "Clerk", &["use"]).await?);
        side_ids.insert(1, import_of_one(company, side.folders[1], admin).await?);
        // What its Lease contract says of a Contact (W14.12).
        let contact = side.contacts[0];
        side_ids.insert(
            2,
            fixtures::fact(company, filed, contact, "R. Ang", admin).await?,
        );
        side_ids.insert(
            3,
            fixtures::comment(company, filed, "Is the rent right?", admin).await?,
        );
        // Someone of our staff waits to be let in (W9.1).
        side_ids.insert(4, fixtures::support(company, staff.id, None).await?);
        // A legal hold on one of its Contacts (W11.2).
        side_ids.insert(
            5,
            fixtures::hold(company, "Ang case", "contact", contact, admin).await?,
        );
        // A disposal that waits for another admin (W11.3).
        side_ids.insert(6, fixtures::disposal(company, filed, admin).await?);
        // The shared person's software (W15.1), with a key in each.
        let connection = fixtures::connection(company, admin, "read,download,write,send").await?;
        fixtures::webhook(company, connection).await?;
        side_ids.insert(7, connection);
        // A share link to one of its Documents (W12.1), as the company allows.
        fixtures::sharing(company, "contribute").await?;
        let shared = side.versions[side.versions.len() - 2];
        side_ids.insert(
            8,
            fixtures::share_link(company, shared, "Atty. Reyes", admin).await?,
        );
        // Someone outside both, to whom each opened Contracts (W12.2).
        let nestor = fixtures::outside(company, &client, admin).await?;
        fixtures::open_outside(company, side.folders[1], nestor, (true, admin)).await?;
        side_ids.insert(OUTSIDE, nestor);
        // A link through which someone sends files (W12.3).
        fixtures::receiving(company, true).await?;
        side_ids.insert(
            UPLOAD_LINK,
            fixtures::upload_link(company, "Atty. Reyes", admin).await?,
        );
        // Mail to an address of the company (W10.4).
        fixtures::mail_address(company, admin).await?;
        side_ids.insert(
            MAIL_SENDER,
            fixtures::mail_sender(company, "copier@reyes.test", admin, admin).await?,
        );
        side_ids.insert(
            MAIL_SENDER + 1,
            fixtures::held_mail(company, "new@reyes.test").await?,
        );
        // What AI proposes from its Lease contract (W14.15).
        let lease = side.versions[side.versions.len() - 2];
        side_ids.insert(
            MAIL_SENDER + 2,
            fixtures::proposal(company, lease, "Lessee", "R. Ang").await?,
        );
        ids.push(side_ids);
    }
    let b = ids.pop().expect("B's ids");
    let a = ids.pop().expect("A's ids");
    Ok((a, b))
}

/// An import of one file into `folder` that is still to be sent (W15.4).
async fn import_of_one(company: Ulid, folder: Ulid, admin: i64) -> laravel::Result<Ulid> {
    let import = laravel::str::ulid();
    db::query!(
        "INSERT INTO imports (company_id, id, started_by, folder_id) VALUES ({company}, {import}, {admin}, {folder})"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO import_files (company_id, import_id, number, path, size_bytes, folder_id)
         VALUES ({company}, {import}, 1, 'scan.pdf', 1, {folder})"
    )
    .insert()
    .await?;
    Ok(import)
}

/// An Addendum in `folder` that amends `document`; gives its id and the
/// relation's.
async fn related_to(
    company: Ulid,
    folder: Ulid,
    document: Ulid,
    admin: i64,
) -> laravel::Result<[Ulid; 2]> {
    let addendum = filed(company, folder, "Addendum", admin).await?;
    let relation = laravel::str::ulid();
    db::query!(
        "INSERT INTO document_relations (company_id, id, kind, from_id, to_id, created_by)
         VALUES ({company}, {relation}, 'amends', {addendum}, {document}, {admin})"
    )
    .insert()
    .await?;
    Ok([addendum, relation])
}

/// A Link of `document` to a Contact; gives its id and its type's.
async fn linked(company: Ulid, document: Ulid, admin: i64) -> laravel::Result<[Ulid; 2]> {
    let contact = fixtures::contact(company, "Ang Realty", None, admin).await?;
    let link_type: Option<Ulid> =
        db::query!("SELECT id FROM link_types WHERE company_id = {company} AND name = 'About'")
            .scalar()
            .await?;
    let link_type = link_type.expect("the About type");
    let link = laravel::str::ulid();
    db::query!(
        "INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, created_by)
         VALUES ({company}, {link}, {document}, {link_type}, {contact}, {admin})"
    )
    .insert()
    .await?;
    Ok([link, link_type])
}

/// As its Usage page has them.
fn pages_read(side: &Side) -> String {
    format!("\"pages\":{}", many_pages(side))
}

/// As its AI help page has it: as many cents.
fn used_of_ai(side: &Side) -> String {
    format!("\"used_cents\":{}", many_pages(side))
}

/// Something only company A's page shows, so "nothing of B" means something.
fn own_marker(route: &str, pair: &Pair, a_ids: &[Ulid]) -> String {
    match route.strip_prefix("/api/v1").unwrap_or(route) {
        // The name of its company.
        "/me" => format!("\"company\":\"{}\"", pair.a.name),
        "/scan/for" => format!("\"company_name\":\"{}\"", pair.a.name),
        "/connections" => a_ids[7].to_string(),
        "/inbox" => pair.a.ready_upload.to_string(),
        "/upload-links" => a_ids[UPLOAD_LINK].to_string(),
        "/scan-to-email" => a_ids[MAIL_SENDER].to_string(),
        // The People page lists A's open invitation (the last id).
        "/people/outside" => a_ids[OUTSIDE].to_string(),
        "/people" => a_ids.last().expect("A's invitation").to_string(),
        "/roles" => a_ids[0].to_string(),
        "/usage" => pages_read(&pair.a),
        "/ai-help" => used_of_ai(&pair.a),
        "/support-access" => a_ids[4].to_string(),
        "/legal-holds" => a_ids[5].to_string(),
        "/disposals" => a_ids[6].to_string(),
        // It has an older version of the pack.
        "/packs" => "\"news\":true".to_owned(),
        "/retention" => pair.a.documents.last().expect("the Lease").to_string(),
        // The type of A's filed Documents, which has no id in the pair.
        "/reports" => "\"name\":\"Supporting Document\",\"retired\":false".to_owned(),
        "/company-export" => pair.a.export.to_string(),
        "/company-settings" => format!("\"settings\":{{\"name\":\"{}\"", pair.a.name),
        // The Folders page lists A's Contracts Folder.
        "/folders" | "/search" => pair.a.folders[1].to_string(),
        "/imports" => a_ids[1].to_string(),
        // The Folders to import into.
        "/imports/new" => pair.a.folders[1].to_string(),
        "/contacts" | "/contacts/find" => pair.a.contacts[0].to_string(),
        "/projects" | "/projects/find" => pair.a.projects[0].to_string(),
        // The Link types page lists A's About type (the invitation and what
        // is in Trash come after it).
        "/link-types" => a_ids[a_ids.len() - 4].to_string(),
        // A's Addendum, before its relation, the Link and what is in Trash.
        "/templates" => a_ids[a_ids.len() - 7].to_string(),
        "/requests" => pair.a.request.to_string(),
        "/checklists" => pair.a.checklist.to_string(),
        "/projects/deleted" => pair.a.projects[1].to_string(),
        "/contacts/deleted" => pair.a.contacts[1].to_string(),
        // The Trash page lists A's Document in Trash (before the invitation
        // and the Version).
        "/trash" => a_ids[a_ids.len() - 3].to_string(),
        // The Document types page lists A's own Waybill type.
        "/document-types" => pair.a.document_types[0].to_string(),
        // The Activity page links to A's filed Document.
        // The Notifications page links to it too.
        "/activity" | "/notifications" => pair.a.documents.last().expect("A's").to_string(),
        _ => panic!("no marker of company A's data for {route}: add one to `own_marker`"),
    }
}

/// The query parameter a page selects a record with.
fn selection_key(route: &str) -> &'static str {
    match route {
        "/folders" => "folder",
        "/document-types" => "type",
        "/activity" => "about",
        _ => "item",
    }
}

/// Everything company B holds, as text, to show the sweep changed nothing.
async fn snapshot(company: Ulid) -> laravel::Result<String> {
    let state: Option<String> = db::query!(
        "SELECT json_build_object(
            'documents', (SELECT json_agg(d ORDER BY d.id) FROM documents d WHERE d.company_id = {company}),
            'versions', (SELECT json_agg(v ORDER BY v.id) FROM versions v WHERE v.company_id = {company}),
            'states', (SELECT json_agg(s ORDER BY s.version_id) FROM version_states s WHERE s.company_id = {company}),
            'originals', (SELECT json_agg(o ORDER BY o.version_id) FROM original_files o WHERE o.company_id = {company}),
            'derived', (SELECT json_agg(f ORDER BY f.id) FROM derived_files f WHERE f.company_id = {company}),
            'folders', (SELECT json_agg(f ORDER BY f.id) FROM folders f WHERE f.company_id = {company}),
            'types', (SELECT json_agg(t ORDER BY t.id) FROM document_types t WHERE t.company_id = {company}),
            'fields', (SELECT json_agg(f ORDER BY f.id) FROM document_type_fields f WHERE f.company_id = {company}),
            'usual_facts', (SELECT json_agg(f ORDER BY f.id) FROM document_type_facts f WHERE f.company_id = {company}),
            'steps', (SELECT json_agg(s ORDER BY s.type_id, s.position) FROM document_type_steps s WHERE s.company_id = {company}),
            'approvals', (SELECT json_agg(p ORDER BY p.id) FROM approvals p WHERE p.company_id = {company}),
            'approval_steps', (SELECT json_agg(p ORDER BY p.approval_id, p.position) FROM approval_steps p WHERE p.company_id = {company}),
            'suggestions', (SELECT json_agg(s ORDER BY s.sensitivity) FROM sensitivity_folders s WHERE s.company_id = {company}),
            'type_folders', (SELECT json_agg(f ORDER BY f.type_id) FROM document_type_folders f WHERE f.company_id = {company}),
            'imports', (SELECT json_agg(i ORDER BY i.id) FROM imports i WHERE i.company_id = {company}),
            'import_files', (SELECT json_agg(f ORDER BY f.import_id, f.number) FROM import_files f WHERE f.company_id = {company}),
            'attachments', (SELECT json_agg(t ORDER BY t.upload_id) FROM upload_attachments t WHERE t.company_id = {company}),
            'made_from_templates', (SELECT json_agg(t ORDER BY t.upload_id) FROM upload_templates t WHERE t.company_id = {company}),
            'notifications', (SELECT json_agg(n ORDER BY n.id) FROM notifications n WHERE n.company_id = {company}),
            'requests', (SELECT json_agg(q ORDER BY q.id) FROM document_requests q WHERE q.company_id = {company}),
            'checklists', (SELECT json_agg(c ORDER BY c.id) FROM checklists c WHERE c.company_id = {company}),
            'checklist_types', (SELECT json_agg(t ORDER BY t.checklist_id, t.document_type_id) FROM checklist_types t WHERE t.company_id = {company}),
            'record_checklists', (SELECT json_agg(r ORDER BY r.checklist_id) FROM record_checklists r WHERE r.company_id = {company}),
            'comments', (SELECT json_agg(c ORDER BY c.id) FROM comments c WHERE c.company_id = {company}),
            'holds', json_build_array(
                (SELECT json_agg(h ORDER BY h.id) FROM holds h WHERE h.company_id = {company}),
                (SELECT json_agg(i ORDER BY i.id) FROM hold_items i WHERE i.company_id = {company}),
                (SELECT json_agg(d ORDER BY d.document_id, d.hold_id) FROM held_documents d WHERE d.company_id = {company}),
                (SELECT json_agg(s ORDER BY s.id) FROM disposals s WHERE s.company_id = {company}),
                (SELECT json_agg(i ORDER BY i.disposal_id, i.document_id) FROM disposal_items i WHERE i.company_id = {company}),
                (SELECT json_agg(to_jsonb(k) - 'last_used_at' ORDER BY k.id) FROM connections k WHERE k.company_id = {company}),
                (SELECT json_agg(w ORDER BY w.connection_id) FROM webhooks w WHERE w.company_id = {company}),
                (SELECT json_agg(w ORDER BY w.id) FROM webhook_events w WHERE w.company_id = {company}),
                (SELECT json_agg(p ORDER BY p.pack_id) FROM company_packs p WHERE p.company_id = {company}),
                (SELECT json_agg(k ORDER BY k.id) FROM share_links k WHERE k.company_id = {company}),
                (SELECT json_agg(o ORDER BY o.link_id, o.visitor, o.bucket) FROM share_link_openings o WHERE o.company_id = {company}),
                (SELECT json_agg(k ORDER BY k.id) FROM upload_links k WHERE k.company_id = {company}),
                (SELECT json_agg(m ORDER BY m.id) FROM mail_addresses m WHERE m.company_id = {company}),
                (SELECT json_agg(m ORDER BY m.id) FROM mail_senders m WHERE m.company_id = {company}),
                (SELECT json_agg(m ORDER BY m.id) FROM mail_messages m WHERE m.company_id = {company}),
                (SELECT json_agg(o ORDER BY o.id) FROM outside_people o WHERE o.company_id = {company}),
                (SELECT json_agg(o ORDER BY o.folder_id, o.person_id) FROM outside_folders o WHERE o.company_id = {company}),
                (SELECT json_agg(m ORDER BY m.fact_id) FROM fact_meanings m WHERE m.company_id = {company}),
                (SELECT json_agg(p ORDER BY p.pack_id, p.kind, p.key) FROM pack_parts p WHERE p.company_id = {company})),
            'support', (SELECT json_agg(a ORDER BY a.id) FROM support_accesses a WHERE a.company_id = {company}),
            'support_folders', (SELECT json_agg(f ORDER BY f.access_id, f.folder_id) FROM support_access_folders f WHERE f.company_id = {company}),
            'filters', (SELECT json_agg(f ORDER BY f.id) FROM saved_filters f WHERE f.company_id = {company}),
            'links', (SELECT json_agg(l ORDER BY l.id) FROM document_links l WHERE l.company_id = {company}),
            'facts', (SELECT json_agg(f ORDER BY f.id) FROM facts f WHERE f.company_id = {company}),
            'fact_sources', (SELECT json_agg(s ORDER BY s.fact_id) FROM fact_sources s WHERE s.company_id = {company}),
            'link_types', (SELECT json_agg(t ORDER BY t.id) FROM link_types t WHERE t.company_id = {company}),
            'relations', (SELECT json_agg(r ORDER BY r.id) FROM document_relations r WHERE r.company_id = {company}),
            'contacts', (SELECT json_agg(c ORDER BY c.id) FROM contacts c WHERE c.company_id = {company}),
            'contact_people', (SELECT json_agg(p ORDER BY p.id) FROM contact_people p WHERE p.company_id = {company}),
            'projects', (SELECT json_agg(p ORDER BY p.id) FROM projects p WHERE p.company_id = {company}),
            'copies', json_build_array(
                (SELECT json_agg(r ORDER BY r.version_id, r.feature) FROM ai_readings r WHERE r.company_id = {company}),
                (SELECT json_agg(p ORDER BY p.id) FROM fact_proposals p WHERE p.company_id = {company}),
                (SELECT json_agg(p ORDER BY p.id) FROM scan_parts p WHERE p.company_id = {company}),
                (SELECT json_agg(c ORDER BY c.version_id) FROM searchable_copies c WHERE c.company_id = {company}),
                (SELECT json_agg(p ORDER BY p.version_id) FROM previews p WHERE p.company_id = {company})),
            'unlocked', (SELECT json_agg(u ORDER BY u.version_id) FROM unlockings u WHERE u.company_id = {company}),
            'found', (SELECT json_agg(f ORDER BY f.version_id) FROM version_findings f WHERE f.company_id = {company}),
            'exports', (SELECT json_agg(e ORDER BY e.id) FROM company_exports e WHERE e.company_id = {company}),
            'grants', (SELECT json_agg(g ORDER BY g.id) FROM folder_grants g WHERE g.company_id = {company}),
            'uploads', (SELECT json_agg(u ORDER BY u.id) FROM uploads u WHERE u.company_id = {company}),
            'log', (SELECT json_agg(l ORDER BY l.id) FROM activity_log l WHERE l.company_id = {company}),
            'payloads', (SELECT json_agg(p ORDER BY p.entry_id) FROM activity_payloads p WHERE p.company_id = {company}),
            'chain', (SELECT json_agg(h ORDER BY h.position) FROM activity_chain h WHERE h.company_id = {company}),
            'roles', (SELECT json_agg(r ORDER BY r.id) FROM roles r WHERE r.company_id = {company}),
            'members', (SELECT json_agg(m ORDER BY m.user_id) FROM memberships m WHERE m.company_id = {company}),
            'invitations', (SELECT json_agg(i ORDER BY i.id) FROM invitations i WHERE i.company_id = {company}),
            'company', (SELECT row_to_json(c) FROM companies c WHERE c.id = {company}),
            'companies', (SELECT count(*) FROM companies)
         )::text"
    )
    .scalar()
    .await?;
    Ok(state.expect("a snapshot"))
}

/// Nothing of company B appears in the response to `uri` for someone working
/// in A. Two things are removed first, and nothing else:
///
/// - the page echoes the requested URI (Inertia's `url`), which may carry a
///   foreign id the person typed;
/// - the shared person works for B too, so the switcher names it among her
///   other companies (W1.5, D-146): B's id and name, exactly as that list
///   holds them.
#[track_caller]
fn shows_nothing_of_b(response: &TestResponse, pair: &Pair, foreign: &[Ulid], uri: &str) {
    let echo = format!(
        "\"url\":\"{}\"",
        uri.replace('/', "\\/").replace('&', "\\u0026")
    );
    let switcher = format!(
        "\"others\":[{{\"id\":\"{}\",\"name\":\"{}\"}}]",
        pair.b.company, pair.b.name
    );
    let body = response.text().replace(&echo, "").replace(&switcher, "");
    let mut markers: Vec<String> = foreign.iter().map(ToString::to_string).collect();
    markers.push(pages_read(&pair.b));
    markers.push(used_of_ai(&pair.b));
    markers.push(pair.b.name.to_owned());
    markers.push(pair.b.colleague_email.to_owned());
    for marker in markers {
        assert!(
            !body.contains(&marker),
            "{uri} showed company B's {marker:?} to someone working in company A"
        );
    }
}

#[laravel::test(app = with_support)]
async fn company_a_never_reaches_company_b(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    with_a_page_each().await?;
    let (a_ids, foreign) = invite_in_both(&pair).await?;
    let before = snapshot(pair.b.company).await?;

    for (method, route, sweep, _) in ROUTES {
        match sweep {
            Sweep::ForeignIds | Sweep::OwnCompanies(_) => {
                if let Sweep::OwnCompanies(reason) = sweep {
                    assert!(
                        reason.split_whitespace().count() >= 3,
                        "{method} {route} names no ability without a written reason"
                    );
                }
                for uri in filled(route, &foreign, &pair.b).await? {
                    let_a_minute_pass(&app, method, route);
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
                page.assert_see(&own_marker(route, &pair, &a_ids));
                shows_nothing_of_b(&page, &pair, &foreign, route);
                for id in &foreign {
                    let uri = format!("{route}?{}={id}", selection_key(route));
                    let page = call(&app, &pair, method, route, &uri).await;
                    page.assert_ok();
                    shows_nothing_of_b(&page, &pair, &foreign, &uri);
                    // The Folders page's other tab has data of its own (W2.13).
                    if *route == "/folders" {
                        let uri = format!("{uri}&tab=access");
                        let page = call(&app, &pair, method, route, &uri).await;
                        page.assert_ok();
                        shows_nothing_of_b(&page, &pair, &foreign, &uri);
                    }
                }
            }
            Sweep::StaffOnly => {
                let uris: Vec<String> = if route.contains('{') {
                    [pair.a.company, pair.b.company]
                        .into_iter()
                        .map(|id| with_id(route, id))
                        .collect()
                } else {
                    vec![(*route).to_owned()]
                };
                for uri in uris {
                    let response = call(&app, &pair, method, route, &uri).await;
                    assert_eq!(
                        response.status().as_u16(),
                        404,
                        "{method} {uri} answered {} to a company admin who is not staff, not 404",
                        response.status()
                    );
                }
            }
            Sweep::NoCompanyData(reason) => {
                assert!(
                    reason.split_whitespace().count() >= 3,
                    "{method} {route} is exempt from the sweep without a written reason"
                );
                if method.split('|').any(|m| m == "GET") && !route.contains('{') {
                    let page = call(&app, &pair, "GET", route, route).await;
                    shows_nothing_of_b(&page, &pair, &foreign, route);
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

/// The app where our staff can ask to be let in (W9.1): turned off, their
/// routes would answer 404 for that alone.
fn with_support() -> Application {
    app::testing::configure()
        .with_envs([("SUPPORT_ACCESS", "true")])
        .create()
}

/// `call_as` for someone of our staff whose session names company A, and, with
/// `access`, uses the support access they have.
async fn call_as_staff(
    app: &Application,
    staff: &User,
    company: Ulid,
    access: Option<Ulid>,
    (method, route, uri): (&str, &str, &str),
) -> TestResponse {
    let session = json!({
        "company_id": company.to_string(),
        "support_access": access.map(|id| id.to_string()),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    });
    let ask = match method {
        "GET" => app.get(uri),
        "DELETE" => app.delete(uri),
        "PUT" => app.put(uri),
        "PATCH" => app.patch(uri),
        "POST" => app.post(uri),
        _ => panic!("{method} {route}: how is it asked?"),
    };
    // No form: whoever is stopped here never gets as far as what it says.
    ask.acting_as(staff).with_session(session).await
}

/// W9.1 (D-095, D-234): of our own staff, whoever was not let in by an admin
/// reaches no page of any company, whatever their session says; and whoever
/// was, reads the few pages meant for it and changes nothing.
#[laravel::test(app = with_support)]
async fn our_staff_reach_nothing_of_a_company(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a_ids, foreign) = invite_in_both(&pair).await?;
    let sam = User::with_email("sam@recordant.test").await?.expect("Sam");
    let a = pair.a.company;
    let over = fixtures::support(a, sam.id, Some((&pair.a.folders, -1))).await?;
    let before = snapshot(a).await?;
    // The API knows a key and no session: theirs is none (tests/api.rs).
    let company_routes = || {
        ROUTES
            .iter()
            .filter(|(_, route, _, needs)| needs.is_some() && !route.starts_with("/api/v1/"))
    };
    let mut asked = 0;
    for (method, route, ..) in company_routes() {
        let uris = if route.contains('{') {
            filled(route, &a_ids, &pair.a).await?
        } else {
            vec![(*route).to_owned()]
        };
        for uri in uris {
            // Nobody let them in here: a request that waits is no access.
            let answer = call_as_staff(&app, &sam, a, None, (method, route, &uri)).await;
            assert_eq!(answer.status(), 404, "{method} {uri} without access");
            asked += 1;
        }
        // One that is over sends them back to their own page, or answers 404.
        let uri = with_id(route, a_ids[0]);
        let answer = call_as_staff(&app, &sam, a, Some(over), (method, route, &uri)).await;
        let sent_back = *method == "GET" && answer.status().is_redirection();
        if sent_back {
            answer.assert_redirect_to("/console/support");
        } else {
            assert_eq!(
                answer.status(),
                404,
                "{method} {uri} with access that is over"
            );
        }
    }
    assert!(asked > 500, "only {asked} requests were made");
    assert_eq!(
        snapshot(a).await?,
        before,
        "our staff changed company A without access"
    );

    // Let in, to every Folder there is.
    let access = fixtures::support(a, sam.id, Some((&pair.a.folders, 60))).await?;
    let records = async |company: Ulid| -> laravel::Result<serde_json::Value> {
        let mut all: serde_json::Value = serde_json::from_str(&snapshot(company).await?)
            .map_err(|e| laravel::Error::msg(e.to_string()))?;
        // The pages they open are in the log, and nothing else of it changes.
        for log in ["log", "payloads", "chain"] {
            all[log] = json!(null);
        }
        Ok(all)
    };
    let (before, other) = (records(a).await?, snapshot(pair.b.company).await?);
    for (method, route, _, needs) in company_routes() {
        let open = app::support::opens(
            &method.parse().expect("a method"),
            &with_id(route, a_ids[0]),
        )
        .is_some();
        let ids: Vec<_> = a_ids.iter().map(|&id| (id, false)).collect();
        let theirs = foreign.iter().map(|&id| (id, true));
        for (id, foreign_id) in ids.into_iter().chain(theirs) {
            let uri = with_id(route, id);
            let answer = call_as_staff(&app, &sam, a, Some(access), (method, route, &uri)).await;
            let status = answer.status().as_u16();
            let right = match (open, *method) {
                // The admin did not say that they may download.
                (true, _) if *needs == Some(Ability::Download) => status == 403,
                // A record they may see, or none such; a page that is there.
                (true, _) if route.contains('{') && !foreign_id => [200, 404].contains(&status),
                (true, _) if !route.contains('{') => [200, 422, 302, 303].contains(&status),
                (true, _) | (false, "GET") => status == 404,
                (false, _) => status == 403,
            };
            assert!(
                right,
                "{method} {uri} answered {status} to support (foreign: {foreign_id})"
            );
            shows_nothing_of_b(&answer, &pair, &foreign, &uri);
            if !route.contains('{') {
                break;
            }
        }
    }
    assert_eq!(
        records(a).await?,
        before,
        "support changed company A's data"
    );
    assert_eq!(snapshot(pair.b.company).await?, other, "or company B's");

    Ok(())
}

/// W12.2, the roadmap's first criterion: someone outside both companies, to
/// whom each opened a Folder, reaches no route but the portal's, whatever
/// their session says and whatever ids they send; and in the portal of A
/// nothing of B.
#[laravel::test(app = with_support)]
async fn someone_outside_reaches_only_the_portal(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    with_a_page_each().await?;
    let (a_ids, foreign) = invite_in_both(&pair).await?;
    let a = pair.a.company;
    let client = User::with_email("nestor@ang.test").await?.expect("Nestor");
    let client = &client;
    let before = [snapshot(a).await?, snapshot(pair.b.company).await?];
    let mut asked = 0;
    for (method, route, sweep, needs) in ROUTES {
        if route.starts_with("/portal/{company}") {
            // In the portal they have, with an id of B's, and in one that is
            // named by any id but a company's.
            for id in &foreign {
                let there = route.replace("{company}", &a.to_string());
                let mut uris = vec![with_id(route, *id)];
                if there.contains('{') {
                    uris.push(with_id(&there, *id));
                }
                for uri in uris {
                    let answer = Box::pin(call_as(&app, client, a, method, route, &uri)).await;
                    assert_eq!(answer.status(), 404, "{method} {uri} with an id of B's");
                    asked += 1;
                }
            }
            continue;
        }
        // The API knows a key and no session, and they can make none.
        let company_route = needs.is_some() && !route.starts_with("/api/v1/");
        if !company_route && !matches!(sweep, Sweep::OwnCompanies(_) | Sweep::StaffOnly) {
            continue;
        }
        let uris = if route.contains('{') {
            filled(route, &a_ids, &pair.a).await?
        } else {
            vec![(*route).to_owned()]
        };
        for uri in uris {
            let_a_minute_pass(&app, method, route);
            let answer = Box::pin(call_as(&app, client, a, method, route, &uri)).await;
            asked += 1;
            if *route == "/inbox" {
                answer.assert_redirect_to("/portal");
                continue;
            }
            let expected = if needs.is_some() { 403 } else { 404 };
            assert_eq!(
                answer.status().as_u16(),
                expected,
                "{method} {uri} answered {} to someone outside the company",
                answer.status()
            );
        }
    }
    assert!(asked > 500, "only {asked} requests were made");
    assert_eq!(
        [snapshot(a).await?, snapshot(pair.b.company).await?],
        before,
        "someone outside changed something"
    );

    // What was opened to them is there, so the 404s above mean something.
    let lease = *pair.a.documents.last().expect("the Lease contract");
    for page in [
        String::new(),
        format!("/folders/{}", pair.a.folders[1]),
        format!("/documents/{lease}"),
    ] {
        let uri = format!("/portal/{a}{page}");
        let answer = app.get(&uri).acting_as(client).await;
        answer.assert_ok();
        shows_nothing_of_b(&answer, &pair, &foreign, &uri);
    }
    Ok(())
}

/// What the ability check says when `ability` is missing
/// (`app::abilities`), as it appears in a page or JSON body.
fn refusal(ability: Ability) -> &'static str {
    match ability {
        Ability::Use => "does not let you work here",
        Ability::Download => "does not allow downloads",
        Ability::Export => "does not allow exports",
        Ability::Admin => "Only company admins",
        Ability::InboxReview => "Only Inbox reviewers",
        Ability::Connect => "does not allow connecting other software",
    }
}

/// W1.8: a company route answers 403 to someone whose role lacks the ability
/// it needs, even with their own company's ids, and changes nothing. A route
/// that works on company data and names no ability fails here, so a new route
/// cannot forget the check.
#[laravel::test(app = with_support)]
async fn a_role_without_the_ability_reaches_nothing(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    with_a_page_each().await?;
    fixtures::role(pair.a.company, "No abilities", &[]).await?;
    let ana = fixtures::user("Ana Lim", "ana@delacruz.test").await?;
    fixtures::member(pair.a.company, ana.id, "No abilities").await?;
    fixtures::connection(pair.a.company, ana.id, "read,download,write,send").await?;
    let (a_ids, _) = invite_in_both(&pair).await?;
    let before = snapshot(pair.a.company).await?;

    for (method, route, sweep, needs) in ROUTES {
        if matches!(sweep, Sweep::ForeignIds | Sweep::OnlyOwn) {
            assert!(
                needs.is_some(),
                "{method} {route} works on company data but names no ability in ROUTES"
            );
        }
        let Some(ability) = needs else { continue };
        let uris: Vec<String> = if route.contains('{') {
            filled(route, &a_ids, &pair.a).await?
        } else {
            vec![(*route).to_owned()]
        };
        for uri in uris {
            let_a_minute_pass(&app, method, route);
            let response = call_as(&app, &ana, pair.a.company, method, route, &uri).await;
            assert_eq!(
                response.status().as_u16(),
                403,
                "{method} {uri} answered {} to a role without {:?}, not 403",
                response.status(),
                ability
            );
            // The refusal is the ability check's, not some other 403.
            assert!(
                response.text().contains(refusal(*ability)),
                "{method} {uri} refused, but not with the ability check's message: {}",
                response.text()
            );
        }
    }

    assert_eq!(
        snapshot(pair.a.company).await?,
        before,
        "a role without abilities changed company A's data"
    );

    Ok(())
}

/// W1.3: someone who has not verified their email address reaches no company
/// route, even as an admin with every ability and with their company's own
/// ids. Pages send them to the verification notice; JSON gets 403.
#[laravel::test]
async fn an_unverified_person_reaches_no_company_route(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    with_a_page_each().await?;
    let new = fixtures::unverified_user("Nora Cruz", "nora@delacruz.test").await?;
    fixtures::member(pair.a.company, new.id, "Admin").await?;
    fixtures::connection(pair.a.company, new.id, "read,download,write,send").await?;
    let (a_ids, _) = invite_in_both(&pair).await?;
    let before = snapshot(pair.a.company).await?;

    for (method, route, _, ability) in ROUTES {
        if ability.is_none() {
            continue;
        }
        let uris: Vec<String> = if route.contains('{') {
            filled(route, &a_ids, &pair.a).await?
        } else {
            vec![(*route).to_owned()]
        };
        for uri in uris {
            let response = call_as(&app, &new, pair.a.company, method, route, &uri).await;
            let to_notice = response.status().is_redirection()
                && response
                    .headers()
                    .get("location")
                    .and_then(|to| to.to_str().ok())
                    .is_some_and(|to| to.ends_with("/verify-email"));
            // Their key is as good as none.
            let no_key = route.starts_with("/api/v1/") && response.status() == 401;
            assert!(
                to_notice || no_key || response.status() == 403,
                "{method} {uri} answered {} to an unverified person, not the notice or 403",
                response.status()
            );
        }
    }

    assert_eq!(
        snapshot(pair.a.company).await?,
        before,
        "an unverified person changed company A's data"
    );

    Ok(())
}

/// Every route that takes something in a Folder, and the level on that Folder
/// it needs (D-053): what the sweep below sends it is somebody else's Draft,
/// so Contribute is not enough where it covers only one's own.
const LEVELS: &[(&str, &str, Level)] = &[
    ("POST", "/folders/{folder}/folders", Level::Manage),
    ("POST", "/folders/{folder}/rename", Level::Manage),
    ("POST", "/folders/{folder}/move", Level::Manage),
    ("POST", "/folders/{folder}/restricted", Level::Manage),
    ("POST", "/folders/{folder}/confidential", Level::Manage),
    ("DELETE", "/folders/{folder}", Level::Manage),
    ("POST", "/folders/{folder}/grants", Level::Manage),
    ("DELETE", "/folders/{folder}/grants/{grant}", Level::Manage),
    ("GET", "/documents/{document}", Level::View),
    ("POST", "/documents/{document}/move", Level::Manage),
    ("POST", "/documents/{document}/details", Level::Contribute),
    ("GET", "/documents/{document}/related", Level::View),
    ("POST", "/documents/{document}/related", Level::Contribute),
    (
        "DELETE",
        "/documents/{document}/related/{relation}",
        Level::Contribute,
    ),
    ("POST", "/documents/{document}/links", Level::Contribute),
    (
        "DELETE",
        "/documents/{document}/links/{link}",
        Level::Contribute,
    ),
    ("POST", "/documents/{document}/keep-longer", Level::Manage),
    ("DELETE", "/documents/{document}/keep-longer", Level::Manage),
    ("POST", "/documents/{document}/comments", Level::Contribute),
    (
        "DELETE",
        // One's own takes less (tests/comments.rs).
        "/documents/{document}/comments/{comment}",
        Level::Manage,
    ),
    // What it sends is in a Confidential folder, where only whoever manages it
    // shares (tests/sharing.rs has the others).
    ("POST", "/documents/{document}/share-links", Level::Manage),
    // To someone outside, who can open nothing in it: it is Confidential
    // (tests/portal.rs has the others).
    ("POST", "/folders/{folder}/outside", Level::Manage),
    ("POST", "/documents/{document}/facts", Level::Contribute),
    (
        "POST",
        "/documents/{document}/read-facts",
        Level::Contribute,
    ),
    (
        "POST",
        "/documents/{document}/proposed-facts/{proposal}/refuse",
        Level::Contribute,
    ),
    (
        "POST",
        "/documents/{document}/facts/{fact}",
        Level::Contribute,
    ),
    (
        "DELETE",
        "/documents/{document}/facts/{fact}",
        Level::Contribute,
    ),
    (
        "POST",
        "/documents/{document}/facts/{fact}/end",
        Level::Contribute,
    ),
    ("POST", "/documents/{document}/versions", Level::Contribute),
    ("POST", "/documents/{document}/trash", Level::Manage),
    ("POST", "/versions/{version}/official", Level::Manage),
    ("POST", "/versions/{version}/approval", Level::Contribute),
    ("DELETE", "/versions/{version}/approval", Level::Contribute),
    (
        "POST",
        "/versions/{version}/approval/approve",
        Level::Contribute,
    ),
    (
        "POST",
        "/versions/{version}/approval/reject",
        Level::Contribute,
    ),
    ("POST", "/versions/{version}/withdraw", Level::Manage),
    ("POST", "/versions/{version}/labels", Level::Contribute),
    ("POST", "/versions/{version}/read-again", Level::Manage),
    (
        "GET",
        "/documents/{document}/versions/{number}/download",
        Level::View,
    ),
    (
        "GET",
        "/documents/{document}/versions/{number}/pages/{page}",
        Level::View,
    ),
    (
        "POST",
        "/documents/{document}/versions/{number}/searchable-copy",
        Level::View,
    ),
    (
        "GET",
        "/documents/{document}/versions/{number}/searchable-copy/download",
        Level::View,
    ),
    (
        "POST",
        "/documents/{document}/versions/{number}/line-items",
        Level::Contribute,
    ),
    (
        "POST",
        "/documents/{document}/versions/{number}/unlocked-copy",
        Level::Contribute,
    ),
    (
        "DELETE",
        "/documents/{document}/versions/{number}/unlocked-copy",
        Level::Contribute,
    ),
    (
        "GET",
        "/documents/{document}/versions/{number}/unlocked-copy/download",
        Level::View,
    ),
    (
        "GET",
        "/documents/{document}/versions/{number}/line-items/download",
        Level::View,
    ),
    (
        "POST",
        "/documents/{document}/versions/{number}/evidence-pack",
        Level::Manage,
    ),
    (
        "GET",
        "/documents/{document}/versions/{number}/evidence-pack/download",
        Level::Manage,
    ),
    ("GET", "/templates/{document}", Level::View),
    ("POST", "/templates/{document}", Level::View),
    ("POST", "/versions/{version}/trash", Level::Manage),
    ("POST", "/trash/documents/{document}/restore", Level::Manage),
    ("POST", "/trash/versions/{version}/restore", Level::Manage),
    ("DELETE", "/trash/documents/{document}", Level::Manage),
    ("DELETE", "/trash/versions/{version}", Level::Manage),
    ("GET", "/api/v1/folders/{folder}/documents", Level::View),
    ("GET", "/api/v1/documents/{document}", Level::View),
    (
        "GET",
        "/api/v1/documents/{document}/versions/{number}/file",
        Level::View,
    ),
    (
        "POST",
        "/api/v1/documents/{document}/links",
        Level::Contribute,
    ),
    (
        "DELETE",
        "/api/v1/documents/{document}/links/{link}",
        Level::Contribute,
    ),
    (
        "POST",
        "/api/v1/documents/{document}/uploads",
        Level::Contribute,
    ),
];

/// Routes with such an id that go by something else, and what.
const NO_LEVEL: &[(&str, &str, &str)] = &[
    (
        "DELETE",
        "/folders/{folder}/outside/{person}",
        "a Confidential folder, which is what is sent here, is open to nobody outside (tests/portal.rs)",
    ),
    ("GET", "/portal/{company}/folders/{folder}", PORTAL),
    ("GET", "/portal/{company}/documents/{document}", PORTAL),
    (
        "GET",
        "/portal/{company}/documents/{document}/versions/{number}/pages/{page}",
        PORTAL,
    ),
    (
        "GET",
        "/portal/{company}/documents/{document}/versions/{number}/file",
        PORTAL,
    ),
    (
        "DELETE",
        "/disposals/{disposal}/documents/{document}",
        "a disposal is a 404 to an admin who may not manage all in it (tests/disposals.rs)",
    ),
    (
        "POST",
        "/document-types/{type}/facts/{fact}",
        "one on a type's list, which only admins keep (tests/usual_facts.rs)",
    ),
    (
        "DELETE",
        "/document-types/{type}/facts/{fact}",
        "one on a type's list, which only admins keep (tests/usual_facts.rs)",
    ),
    (
        "DELETE",
        "/documents/{document}/share-links/{share_link}",
        "one's own, or any for whoever manages the Folder: a 404 to everyone else (tests/sharing.rs)",
    ),
    (
        "POST",
        "/inbox/{document}/file",
        "an Inbox item is in no Folder yet (tests/inbox.rs)",
    ),
    (
        "POST",
        "/inbox/{document}/take-out",
        "an Inbox item is in no Folder yet (tests/inbox_items.rs)",
    ),
    (
        "POST",
        "/inbox/{document}/put-back",
        "an Inbox item is in no Folder yet (tests/inbox_items.rs)",
    ),
    (
        "POST",
        "/inbox/{document}/read-details",
        "an Inbox item is in no Folder yet (tests/proposals.rs)",
    ),
    (
        "POST",
        "/inbox/{document}/split",
        "an Inbox item is in no Folder yet (tests/splitting.rs)",
    ),
    (
        "GET",
        "/inbox/{document}/pages/{page}",
        "an Inbox item is in no Folder yet (tests/pictures.rs)",
    ),
    (
        "POST",
        "/personal-data/facts/{fact}/erase",
        "an admin erases any they can open, whatever their level (tests/facts.rs)",
    ),
    (
        "POST",
        "/inbox/{document}/use-existing",
        "an Inbox item is in no Folder yet, and the other Document is looked for among those the \
         person can open (tests/same_file.rs)",
    ),
    (
        "POST",
        "/folders/{folder}/admins",
        "for an admin who is not on a Confidential folder's list (tests/confidential_pages.rs)",
    ),
];

/// Whether `route` takes the id of something in a Folder.
fn is_in_a_folder(route: &str) -> bool {
    [
        "{folder}",
        "{grant}",
        "{document}",
        "{version}",
        "{relation}",
        "{fact}",
        "{proposal}",
        "{comment}",
        "{share_link}",
    ]
    .iter()
    .any(|id| route.contains(id))
}

/// Every route that takes something in a Folder has its level here once, or
/// says why it has none.
#[test]
fn every_route_into_a_folder_has_its_level() {
    let listed: Vec<_> = LEVELS
        .iter()
        .map(|(method, route, _)| (*method, *route))
        .chain(NO_LEVEL.iter().map(|(method, route, _)| (*method, *route)))
        .collect();
    let taking: Vec<_> = ROUTES
        .iter()
        .map(|(method, route, ..)| (*method, *route))
        .filter(|(_, route)| is_in_a_folder(route))
        .collect();
    for route in &taking {
        let times = listed.iter().filter(|listed| *listed == route).count();
        assert_eq!(times, 1, "{route:?} is in LEVELS or NO_LEVEL {times} times");
    }
    assert_eq!(listed.len(), taking.len(), "a listed route is gone");
}

/// What a Confidential folder of company A holds, to send to `LEVELS`.
struct Vault {
    folder: Ulid,
    grant: Ulid,
    document: Ulid,
    /// Another, with a place to fill (W14.10).
    template: Ulid,
    relation: Ulid,
    link: Ulid,
    fact: Ulid,
    proposal: Ulid,
    comment: Ulid,
    draft: Ulid,
    trashed_document: Ulid,
    trashed_version: Ulid,
}

impl Vault {
    /// Filled in with things that exist and that the route would accept.
    fn uri(&self, route: &str) -> String {
        let (document, version) = if route.starts_with("/trash") {
            (self.trashed_document, self.trashed_version)
        } else if route.starts_with("/templates") {
            (self.template, self.draft)
        } else {
            (self.document, self.draft)
        };
        route
            .replace("{folder}", &self.folder.to_string())
            .replace("{grant}", &self.grant.to_string())
            .replace("{relation}", &self.relation.to_string())
            .replace("{link}", &self.link.to_string())
            .replace("{fact}", &self.fact.to_string())
            .replace("{proposal}", &self.proposal.to_string())
            .replace("{comment}", &self.comment.to_string())
            .replace("{document}", &document.to_string())
            .replace("{version}", &version.to_string())
            // The Official one, which someone with View may have.
            .replace("{number}", "1")
            .replace("{page}", "1")
    }
}

/// Every Version so far gets one page to look at, so that a 404 for one says
/// that it is not theirs, not that there is none.
async fn with_a_page_each() -> laravel::Result<()> {
    db::query!(
        "INSERT INTO derived_files (company_id, id, version_id, kind, page, storage_key, sha256, size_bytes, media_type)
         SELECT v.company_id, new_ulid(), v.id, 'preview', 1, c.storage_folder || '/page/' || v.id, repeat('b', 64), 10, 'image/jpeg'
         FROM versions v JOIN companies c ON c.id = v.company_id
         WHERE NOT EXISTS (SELECT FROM derived_files d WHERE d.version_id = v.id AND d.kind = 'preview')"
    )
    .insert()
    .await?;
    Ok(())
}

/// A Confidential folder that Jose manages, where being an admin opens
/// nothing (D-152), with a Document, a Draft and something in Trash.
async fn vault(pair: &Pair, name: &str) -> laravel::Result<Vault> {
    let company = pair.a.company;
    let jose = User::with_email(pair.a.colleague_email)
        .await?
        .expect("the colleague")
        .id;
    let folder = fixtures::folder(company, None, name, false).await?;
    fixtures::grant_person(company, folder, jose, "manage").await?;
    fixtures::confidential(company, folder).await?;
    let grant = fixtures::grant_role(company, folder, "Viewer", "view").await?;
    let document = fixtures::document(company, "Pay scale", jose).await?;
    fixtures::file(company, document, folder).await?;
    let official = copied_scan(company, document, jose).await?;
    fixtures::state(company, official, "official").await?;
    let lines = support::findings::lines();
    support::findings::found(company, official, Some("OR-1"), Some(&lines)).await?;
    db::query!("UPDATE version_findings SET lines_state = 'confirmed', decided_by = {jose}, decided_at = now() WHERE version_id = {official}")
        .update()
        .await?;
    let draft = fixtures::version(company, document, jose).await?;
    let trashed_version = fixtures::version(company, document, jose).await?;
    trash_version(company, trashed_version, jose).await?;
    let trashed_document = filed(company, folder, "Old pay scale", jose).await?;
    trash_document(company, trashed_document, jose).await?;
    let template = filed(company, folder, "Contract of employment", jose).await?;
    a_template(company, template).await?;
    with_a_page_each().await?;
    let [_, relation] = related_to(company, folder, document, jose).await?;
    let [link, _] = linked(company, document, jose).await?;
    let contact = fixtures::contact(company, "Ana Cruz", None, jose).await?;
    let fact = fixtures::fact(company, document, contact, "Clerk", jose).await?;
    // AI is on, and proposes one more.
    db::query!("UPDATE companies SET ai = true WHERE id = {company}")
        .update()
        .await?;
    let proposal = fixtures::proposal(company, official, "Position", "Head clerk").await?;
    // Of someone whose own level is asked, as one's own could be deleted.
    let comment = fixtures::comment(company, document, "Pay in cash?", jose).await?;
    fixtures::sharing(company, "contribute").await?;
    Ok(Vault {
        folder,
        grant,
        document,
        template,
        relation,
        link,
        fact,
        proposal,
        comment,
        draft,
        trashed_document,
        trashed_version,
    })
}

/// Make the first Version of `document` Official, a Word file whose text has
/// a place to fill.
async fn a_template(company: Ulid, document: Ulid) -> laravel::Result<()> {
    let version: Option<Ulid> =
        db::query!("SELECT id FROM versions WHERE document_id = {document}")
            .scalar()
            .await?;
    let version = version.expect("a Version");
    fixtures::state(company, version, "official").await?;
    for sql in [
        "UPDATE original_files SET media_type = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document', filename = 'contract.docx', digitally_signed = NULL WHERE version_id = '{version}'",
        "INSERT INTO version_texts (company_id, version_id, state, pages, pages_done) VALUES ('{company}', '{version}', 'read', 1, 1)",
        "INSERT INTO page_texts (company_id, version_id, page, body, read_from) VALUES ('{company}', '{version}', 1, 'For {{contact.name}}', 'file')",
    ] {
        let sql = sql
            .replace("'{version}'", &format!("'{version}'"))
            .replace("'{company}'", &format!("'{company}'"));
        db::transaction(async |tx| {
            tx.query("SET LOCAL session_replication_role = replica")
                .unprepared()
                .await?;
            tx.query(db::AssertSqlSafe(sql)).unprepared().await?;
            // The test itself is a transaction, which this would go on in.
            tx.query("SET LOCAL session_replication_role = origin")
                .unprepared()
                .await
        })
        .await?;
    }
    Ok(())
}

/// What `method route` should answer to someone with `level` on the Folder,
/// `role` being Admin or, with only `use`, Clerk: the refusal's status, or
/// `None` when the check lets them through.
fn refused_with(method: &str, route: &str, role: &str, level: Option<Level>) -> Option<u16> {
    let needs_more = ROUTES
        .iter()
        .any(|(m, r, _, ability)| (*m, *r) == (method, route) && *ability != Some(Ability::Use))
        // The sweep moves it to the top, where only an admin puts Folders.
        || route == "/folders/{folder}/move";
    if needs_more && role == "Clerk" {
        return Some(403);
    }
    let (.., needs) = LEVELS
        .iter()
        .find(|(m, r, _)| (*m, *r) == (method, route))
        .expect("a listed route");
    match level {
        None => Some(404),
        Some(level) if level < *needs => Some(403),
        Some(_) => None,
    }
}

/// Q6: each of those routes, called by someone with no access to the Folder,
/// View, Contribute and Manage, once as an admin and once with only `use`.
/// Without View it is a 404 and with too little a 403, and nothing changes;
/// with enough, the check lets them through. Where a route also needs an
/// ability, someone with only `use` is refused whatever their level.
#[laravel::test]
async fn each_level_reaches_what_it_allows_and_no_more(app: Application) -> laravel::Result<()> {
    // Who gets an answer is asked here, not what the jobs do after it, which
    // would run inside the request and need more stack than a test has.
    let _jobs = queue::fake();
    let pair = look_alike::create().await?;
    with_a_page_each().await?;
    let company = pair.a.company;
    fixtures::role(company, "Clerk", &["use"]).await?;
    let kept = Box::pin(vault(&pair, "Vault")).await?;

    let mut people = Vec::new();
    for role in ["Admin", "Clerk"] {
        for level in [
            None,
            Some(Level::View),
            Some(Level::Contribute),
            Some(Level::Manage),
        ] {
            let name = level.map_or("nothing", Level::name);
            let email = format!("{role}-{name}@delacruz.test").to_lowercase();
            let person = fixtures::user("Ana Lim", &email).await?;
            fixtures::member(company, person.id, role).await?;
            fixtures::connection(company, person.id, "read,download,write,send").await?;
            if level.is_some() {
                fixtures::grant_person(company, kept.folder, person.id, name).await?;
            }
            people.push((role, level, person));
        }
    }

    // Everyone who is refused, at one Folder that stays as it is.
    let mut wrong = Vec::new();
    let before = snapshot(company).await?;
    for (method, route, _) in LEVELS {
        for (role, level, person) in &people {
            let Some(expected) = refused_with(method, route, role, *level) else {
                continue;
            };
            let uri = kept.uri(route);
            let response = Box::pin(call_as(&app, person, company, method, route, &uri)).await;
            if response.status() != expected {
                wrong.push(format!(
                    "{method} {route}: {role} with {level:?} got {}, not {expected}",
                    response.status()
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(
        snapshot(company).await?,
        before,
        "someone who was refused changed something"
    );

    // Everyone who is not, each at a Folder of their own.
    for (at, (method, route, _)) in LEVELS.iter().enumerate() {
        for (role, level, person) in &people {
            if refused_with(method, route, role, *level).is_some() {
                continue;
            }
            // Starting a Version asks storage for its parts.
            let starts = route.ends_with("/versions") || route.ends_with("/uploads");
            if starts && !storage_running() {
                continue;
            }
            let name = level.map_or("nothing", Level::name);
            let own = Box::pin(vault(&pair, &format!("Vault {at} {role} {name}"))).await?;
            fixtures::grant_person(company, own.folder, person.id, name).await?;
            if route.contains("/unlocked-copy") {
                support::reading::unlocked(own.document).await?;
            }
            // Only what is kept longer can be put back (W11.1).
            if *method == "DELETE" && route.ends_with("/keep-longer") {
                let (document, by) = (own.document, person.id);
                db::query!(
                    "INSERT INTO kept_longer (company_id, document_id, keep_until, reason, kept_by)
                     VALUES ({company}, {document}, '2099-01-01', 'An audit', {by})"
                )
                .insert()
                .await?;
            }
            // The worker takes a copy away (tests/unlocking.rs), not this app,
            // which has no storage.
            let _worker = (*method == "DELETE" && route.ends_with("/unlocked-copy"))
                .then(laravel::queue::fake);
            let uri = own.uri(route);
            let response = Box::pin(call_as(&app, person, company, method, route, &uri)).await;
            let status = response.status().as_u16();
            let to = response.headers().get("location");
            let sent_away = to
                .and_then(|to| to.to_str().ok())
                .is_some_and(|to| to.contains("login") || to.contains("verify-email"));
            // A 503 is storage's: these Versions have no file there. It
            // comes after the check (tests/downloads.rs has the file).
            let of_a_file = ["/download", "/file", "/pages/{page}"]
                .iter()
                .any(|end| route.ends_with(end));
            let no_file = of_a_file && status == 503;
            if !((200..400).contains(&status) || no_file) || sent_away {
                wrong.push(format!(
                    "{method} {route}: {role} with {level:?} was not let through: {status}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}

/// Routes that are not sent junk, and why.
const NOT_SENT_JUNK: &[(&str, &str)] = &[
    (
        "/connections/{connection}/webhook/test",
        "it would write to the address typed, outside this machine",
    ),
    ("/_workflow/resume", "the framework's own, and we have none"),
];

/// What the code says a form or an address may hold: the fields of each
/// struct and the choices of each enum, by the file they are in and their
/// name.
struct Fields {
    structs: BTreeMap<(String, String), Vec<(String, String)>>,
    choices: BTreeMap<(String, String), Vec<String>>,
}

impl Fields {
    fn read() -> Self {
        let mut fields = Self {
            structs: BTreeMap::new(),
            choices: BTreeMap::new(),
        };
        let mut folders = vec![PathBuf::from("src")];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).expect("a folder") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let source = std::fs::read_to_string(&path).expect("a source file");
                    fields.add(&path.display().to_string(), &source);
                }
            }
        }
        fields
    }

    fn add(&mut self, file: &str, source: &str) {
        let mut open: Option<(String, String)> = None;
        for line in source.lines() {
            let plain = line.trim().trim_start_matches("pub ");
            let (first, rest) = plain.split_once(' ').unwrap_or((plain, ""));
            let name = rest.split([' ', '<', '(', ';']).next().unwrap_or_default();
            let here = (file.to_owned(), name.to_owned());
            if line.starts_with('}') {
                open = None;
            } else if !line.starts_with(' ') && line.ends_with('{') && first == "struct" {
                self.structs.insert(here.clone(), Vec::new());
                open = Some(here);
            } else if !line.starts_with(' ') && line.ends_with('{') && first == "enum" {
                self.choices.insert(here.clone(), Vec::new());
                open = Some(here);
            } else if let Some(open) = &open
                && let Some(plain) = plain.strip_suffix(',')
            {
                if let Some((name, kind)) = plain.split_once(": ")
                    && let Some(of) = self.structs.get_mut(open)
                {
                    of.push((name.to_owned(), kind.to_owned()));
                } else if let Some(of) = self.choices.get_mut(open)
                    && plain.bytes().all(|b| b.is_ascii_alphanumeric())
                {
                    of.push(str::snake(plain));
                }
            }
        }
    }

    /// The one that `name` means in `file`: its own, or one of a module it
    /// takes things from.
    fn find<'a, T>(
        of: &'a BTreeMap<(String, String), T>,
        file: &str,
        name: &str,
    ) -> Option<(&'a (String, String), &'a T)> {
        let (module, name) = name.rsplit_once("::").unwrap_or(("", name));
        let named = || of.iter().filter(|((_, one), _)| one == name);
        let own = named().find(|((from, _), _)| from == file);
        own.filter(|_| module.is_empty()).or_else(|| {
            let source = std::fs::read_to_string(file).expect("a source file");
            named().find(|((from, _), _)| {
                let from = from.trim_start_matches("src/").trim_end_matches(".rs");
                let from = from.trim_end_matches("/mod").replace('/', "::");
                if module.is_empty() {
                    source.contains(&format!("crate::{from}::"))
                } else {
                    from.ends_with(module)
                }
            })
        })
    }

    /// What the handler at `path` takes: each field, its kind and its file.
    fn of_handler(&self, path: &str) -> Vec<Field> {
        let mut parts: Vec<&str> = path.split("::").skip(1).collect();
        let Some(function) = parts.pop() else {
            return Vec::new();
        };
        let file = format!("src/{}.rs", parts.join("/"));
        let Ok(source) = std::fs::read_to_string(&file) else {
            return Vec::new();
        };
        let begins = format!("pub async fn {function}(");
        let Some((_, after)) = source.split_once(&begins) else {
            return Vec::new();
        };
        let taken = after.split(") -> ").next().unwrap_or_default();
        let mut all = Vec::new();
        for around in ["Query<", "Valid<", "ValidRequest<"] {
            for name in taken.split(around).skip(1) {
                let name = name.split('>').next().unwrap_or_default();
                self.fields_of(&file, name, &mut all);
            }
        }
        all
    }

    /// With those of the structs in it, which may be sent beside the rest.
    fn fields_of(&self, file: &str, name: &str, all: &mut Vec<Field>) {
        if let Some(((from, _), fields)) = Self::find(&self.structs, file, name) {
            for (name, kind) in fields {
                all.push(Field {
                    name: name.clone(),
                    kind: kind.clone(),
                    file: from.clone(),
                });
                if !kind.contains('<') {
                    self.fields_of(from, kind, all);
                }
            }
        }
    }
}

struct Field {
    name: String,
    kind: String,
    file: String,
}

/// What `spoiled` does to the next request, set by the test below.
static SPOIL: Mutex<Option<Spoil>> = Mutex::new(None);

struct Spoil {
    dice: Dice,
    fields: Fields,
    ids: Vec<Ulid>,
    /// What the route takes.
    takes: Vec<Field>,
    /// How many fields of each request.
    how_many: usize,
}

/// Puts something else in a few fields of what is sent, whatever sends it, so
/// that a form the sweep above knows to be right is right in all the rest.
#[middleware]
async fn spoiled(mut request: Request, next: Next) -> Response {
    request.transform_input(|input| {
        let mut spoil = SPOIL.lock().expect("no panic while it was held");
        let Some(spoil) = spoil.as_mut() else { return };
        for _ in 0..spoil.how_many.min(spoil.takes.len()) {
            let field = &spoil.takes[spoil.dice.below(spoil.takes.len())];
            if spoil.dice.below(6) == 0 {
                input.remove(&field.name);
            } else {
                let other = junk(&mut spoil.dice, &spoil.fields, &spoil.ids, field);
                input.insert(field.name.clone(), other);
            }
        }
    });
    next.run(request).await
}

fn with_spoiled_forms() -> Application {
    app::testing::configure()
        .with_envs([("SUPPORT_ACCESS", "true")])
        .with_middleware(|middleware, _| {
            middleware.prepend(spoiled);
        })
        .create()
}

/// A number that follows from the one before it: the same junk every time,
/// unless `CASES_SEED` says otherwise (`support::cases`).
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % most as u64).expect("small")
    }
}

/// What someone may write in a field of text, of a date or of an amount.
const WRITTEN: [&str; 27] = [
    "",
    " ",
    "x",
    "Taken over",
    "a\0b",
    "\u{202e}\u{a0}'\"\\",
    "%_:*&!()<->",
    "{{contact.name}}",
    "2026-12-31",
    "2026-02-30",
    "9999-12-31",
    "-009999-01-01",
    "+262142-12-31",
    "1900-01-01",
    "1e400",
    "NaN",
    "-1",
    "0.001",
    "99999999999999.99",
    "PHP",
    "123-456-789-000",
    "ana@acme.test",
    "https://books.example.com/",
    "1-2",
    "1",
    "4294967296",
    "application/pdf",
];

const NUMBERS: [i64; 9] = [0, 1, 2, 30, 90, -1, 2_147_483_648, i64::MAX, i64::MIN];

/// What someone may send as `field`: most of the time something of its kind,
/// and otherwise anything at all.
fn junk(dice: &mut Dice, fields: &Fields, ids: &[Ulid], field: &Field) -> serde_json::Value {
    if dice.below(4) > 0 {
        return of_kind(dice, fields, ids, (&field.file, &field.kind), 0);
    }
    let long = ["ñ".repeat(300), "9".repeat(400), "a ".repeat(20_000)];
    match dice.below(8) {
        0 => serde_json::Value::Null,
        1 => json!(dice.below(2) == 0),
        2 => json!(NUMBERS[dice.below(NUMBERS.len())]),
        3 => json!(ids[dice.below(ids.len())]),
        4 => json!([WRITTEN[dice.below(WRITTEN.len())], 7, null]),
        5 => json!({ "0": "x", "name": ids[0] }),
        6 => json!(long[dice.below(long.len())]),
        _ => json!(WRITTEN[dice.below(WRITTEN.len())]),
    }
}

fn of_kind(
    dice: &mut Dice,
    fields: &Fields,
    ids: &[Ulid],
    (file, kind): (&str, &str),
    deep: usize,
) -> serde_json::Value {
    if let Some((around, inside)) = kind.split_once('<') {
        let inside = inside.strip_suffix('>').unwrap_or(inside);
        let mut one = || of_kind(dice, fields, ids, (file, inside), deep);
        return match around {
            "Vec" | "BTreeSet" => json!([one(), one()]),
            "BTreeMap" | "HashMap" => {
                let (key, value) = (dice.below(ids.len()), dice.below(WRITTEN.len()));
                json!({ ids[key].to_string(): WRITTEN[value] })
            }
            _ => one(),
        };
    }
    if let Some((_, choices)) = Fields::find(&fields.choices, file, kind)
        && !choices.is_empty()
    {
        return json!(choices[dice.below(choices.len())]);
    }
    if deep < 3
        && let Some(((from, _), inside)) = Fields::find(&fields.structs, file, kind)
    {
        let inside = inside.iter().map(|(name, kind)| {
            let value = of_kind(dice, fields, ids, (from, kind), deep + 1);
            (name.clone(), value)
        });
        return serde_json::Value::Object(inside.collect());
    }
    match kind {
        "bool" => json!(dice.below(2) == 0),
        "Ulid" => json!(ids[dice.below(ids.len())]),
        "i16" | "i32" | "i64" | "u16" | "u32" | "u64" | "usize" => {
            json!(NUMBERS[dice.below(NUMBERS.len())])
        }
        // An id that is read by hand.
        _ if dice.below(4) == 0 => json!(ids[dice.below(ids.len())]),
        _ => json!(WRITTEN[dice.below(WRITTEN.len())]),
    }
}

/// Q4: whatever is sent to any route, it answers: a page, a refusal or what
/// is wrong with it, and never an error of ours. Each form is first sent as
/// it should be, and then with a few of its fields spoiled, other ones each
/// time. What a route does not find at all needs no more than one look.
#[laravel::test(app = with_spoiled_forms)]
async fn whatever_a_route_is_sent_it_answers(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let _queue = queue::fake();
    let _mail = laravel::mail::fake();
    let pair = look_alike::create().await?;
    with_a_page_each().await?;
    let (a_ids, foreign) = invite_in_both(&pair).await?;
    let sam = User::with_email("sam@recordant.test").await?.expect("Sam");
    let set = |name: &str, otherwise: u64| {
        std::env::var(name).map_or(otherwise, |text| text.parse().expect("a number"))
    };
    let seed = set("CASES_SEED", 20_261_230);
    let times = usize::try_from(set("CASES_TIMES", 1)).expect("small");
    let fields = Fields::read();
    let handlers: BTreeMap<_, _> = (app.routes().iter())
        .flat_map(|route| {
            let methods = route.methods.iter();
            methods.map(|method| ((method.clone(), route.uri.clone()), route.handler.clone()))
        })
        .collect();
    let handler = |method: &str, route: &str| {
        let which = (method.to_owned(), route.to_owned());
        handlers.get(&which).cloned().unwrap_or_default()
    };
    let mut ids = a_ids.clone();
    ids.push(foreign[0]);
    *SPOIL.lock().expect("nobody has it") = Some(Spoil {
        dice: Dice(seed),
        fields,
        ids,
        takes: Vec::new(),
        how_many: 0,
    });
    let spoil = |how_many: usize| {
        let mut spoil = SPOIL.lock().expect("no panic while it was held");
        spoil.as_mut().expect("just put there").how_many = how_many;
    };

    // What takes something away comes last, so that there is something for
    // the others.
    let takes_away = |(method, route, ..): &&(&str, &str, Sweep, Option<Ability>)| {
        *method == "DELETE"
            || [
                "trash",
                "delete",
                "erase",
                "dispos",
                "deactivate",
                "leave",
                "switch",
                "suspend",
                "end-contract",
                "rename",
                "logout",
            ]
            .iter()
            .any(|word| route.contains(word))
    };
    let mut routes: Vec<_> = ROUTES.iter().collect();
    routes.sort_by_key(takes_away);
    let mut broken = BTreeSet::new();
    let (mut asked, mut there, mut forms) = (0, 0, 0);
    // Which ids were there for each kind of parameter.
    let mut right: BTreeMap<String, Vec<Ulid>> = BTreeMap::new();
    for (methods, route, sweep, _) in &routes {
        if NOT_SENT_JUNK.iter().any(|(not, _)| not == route) {
            continue;
        }
        let person = if route.starts_with("/console") {
            &sam
        } else {
            &pair.both
        };
        for method in methods.split('|') {
            let takes = {
                let mut spoil = SPOIL.lock().expect("no panic while it was held");
                let spoil = spoil.as_mut().expect("just put there");
                spoil.takes = spoil.fields.of_handler(&handler(method, route));
                spoil.takes.len()
            };
            forms += usize::from(takes > 0);
            let first = route
                .split_once('{')
                .and_then(|(_, rest)| rest.split_once('}'));
            let (first, rest) = first.unwrap_or_default();
            let known = right.get(first).cloned().unwrap_or_default();
            let mut uris: Vec<(Option<Ulid>, String)> = if first == "company" {
                vec![(None, with_id(route, pair.a.company))]
            } else if first == "member" || first.is_empty() {
                let uris = filled(route, &a_ids, &pair.a).await?;
                uris.into_iter().take(1).map(|uri| (None, uri)).collect()
            } else if rest
                .replace("{number}", "")
                .replace("{page}", "")
                .contains('{')
            {
                // One thing of another: each that it may be, of a few.
                let of = |id: &Ulid| route.replacen(&format!("{{{first}}}"), &id.to_string(), 1);
                let of: Vec<String> = known.iter().take(4).map(of).collect();
                let all = of
                    .iter()
                    .flat_map(|route| a_ids.iter().map(|id| with_id(route, *id)));
                all.map(|uri| (None, uri)).collect()
            } else {
                let mut ids = known.clone();
                ids.extend(a_ids.iter().filter(|id| !known.contains(id)));
                ids.into_iter()
                    .map(|id| (Some(id), with_id(route, id)))
                    .collect()
            };
            if route.contains('{') {
                let odd = with_id(route, foreign[0]).replace("/1", "/99999999999");
                uris.push((None, odd));
            }
            let mut found = 0;
            // Once as it should be, and then more often the more it takes.
            let rounds = 1 + takes * times;
            'uris: for (id, uri) in uris {
                for round in 0..rounds {
                    spoil(if round == 0 { 0 } else { 1 + round % 2 });
                    app.travel(61.seconds());
                    asked += 1;
                    let answer = if matches!(sweep, Sweep::NoCompanyData(_)) {
                        sent(&app, person, pair.a.company, (method, &uri)).await
                    } else {
                        call_as(&app, person, pair.a.company, method, route, &uri).await
                    };
                    // One that says to try again later (503) is an answer.
                    if answer.status() == 500 {
                        let said: String = answer.text().chars().take(400).collect();
                        broken.insert(format!("{method} {route}: {said}"));
                        break 'uris;
                    }
                    if answer.status() == 404 {
                        if round == 0 {
                            continue 'uris;
                        }
                        // It was taken away.
                        break;
                    }
                }
                if let Some(id) = id
                    && !known.contains(&id)
                {
                    right.entry(first.to_owned()).or_default().push(id);
                }
                found += 1;
                if found > usize::from(times > 1) {
                    break;
                }
            }
            there += usize::from(found > 0);
        }
    }
    println!(
        "{asked} requests; {there} of {} routes were there, {forms} take something",
        routes.len()
    );
    assert!(broken.is_empty(), "seed {seed}: {broken:#?}");
    assert!(there * 4 > routes.len() * 3, "only {there} were there");
    Ok(())
}

/// A request without a form, which `spoiled` then gives one, to a route that
/// `call_as` does not know.
async fn sent(
    app: &Application,
    person: &User,
    company: Ulid,
    (method, uri): (&str, &str),
) -> TestResponse {
    let session = json!({
        "company_id": company.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    });
    let request = match method {
        "GET" => app.get(uri),
        "POST" => app.post(uri).json(json!({ "name": "Taken over" })),
        "DELETE" => app.delete(uri),
        _ => panic!("{method} {uri}: how is it asked?"),
    };
    boxed(request, person, session).await
}

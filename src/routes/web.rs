use laravel::auth::{Authenticate, RedirectIfAuthenticated, RequireVerifiedEmail};
use laravel::http::middleware::{LimitBody, Throttle};
use laravel::prelude::*;

use crate::http::handlers::{
    account, activity, ai, api, approvals, auth, authenticator, checklists, comments,
    company_export, company_settings, connections, console, console_packs, contacts, disposals,
    document_types, documents, facts, folders, guide, holds, home, imports, inbox, invitations,
    language, line_items, link_types, links, merges, notifications, packs, passkeys, passwords,
    people, personal_data, portal, projects, reentry, relations, reports, requests, retention,
    roles, saved_filters, scan, scan_mail, scanning, search, shared, single_sign_on,
    support_access, switching, templates, trash, upload_links, uploads, usage, verification,
    versions,
};
use crate::http::middleware::{
    as_support, end_long_sessions, read_only_while_leaving, refuse_other_companies_tabs,
    require_staff,
};

pub fn routes(route: &mut Router) {
    route.get("/", home::show);
    // What the API has, for whoever builds on it (W15.1, D-240).
    route.get("/api-reference", api::reference);

    // How to use Recordant, for anyone (W8.8, D-260).
    route.get("/guide", guide::index);
    route.get("/guide/{part}/{page}", guide::show);

    // Photographing papers with a phone (W15.5, D-252). It opens without a
    // connection too, so it is the same page for everyone.
    route.get("/scan", scan::show);

    // The language of the pages (W15.9, D-253), also before signing in.
    route
        .post("/language", language::update)
        .middleware(Throttle::per_minute(30).bucket("language"));

    // An invitation link (W1.4, D-145), for a guest or someone signed in.
    // The token is long and random; the throttles stop one client trying
    // many.
    route
        .get("/invitations/{token}", invitations::show)
        .middleware(Throttle::per_minute(30).bucket("invitation-link"));
    route
        .post("/invitations/{token}", invitations::accept)
        .middleware(Throttle::per_minute(10).bucket("invitation-accept"));

    // The same for someone outside a company, to its portal (W12.2, D-250).
    route
        .get("/portal/invitations/{token}", portal::show_invitation)
        .middleware(Throttle::per_minute(30).bucket("invitation-link"));
    route
        .post("/portal/invitations/{token}", portal::accept)
        .middleware(Throttle::per_minute(10).bucket("invitation-accept"));

    // A share link (W12.1, D-248), for whoever has it. Its token is as long
    // as an invitation's. A page of a file is one request each.
    route
        .get("/shared/{token}", shared::show)
        .middleware(Throttle::per_minute(30).bucket("share-link"));
    route
        .post("/shared/{token}", shared::unlock)
        .middleware(Throttle::per_minute(10).bucket("share-link-password"));
    route
        .get("/shared/{token}/download", shared::download)
        .middleware(Throttle::per_minute(10).bucket("share-link-download"));
    route
        .get("/shared/{token}/pages/{page}", shared::show_page)
        .middleware(Throttle::per_minute(120).bucket("share-link-page"));

    // An upload link (W12.3, D-254), for whoever has it: a file takes a few
    // requests, and one for each hundred of its parts.
    route
        .get("/send/{token}", upload_links::show)
        .middleware(Throttle::per_minute(30).bucket("upload-link"));
    route
        .post("/send/{token}/files", upload_links::send)
        .middleware(Throttle::per_minute(30).bucket("upload-link-file"));
    route
        .post("/send/{token}/finish", upload_links::finish)
        .middleware(Throttle::per_minute(10).bucket("upload-link-finish"));
    route
        .get(
            "/send/{token}/uploads/{upload}",
            upload_links::upload_status,
        )
        .middleware(Throttle::per_minute(120).bucket("upload-link-parts"));
    route
        .post(
            "/send/{token}/uploads/{upload}/parts",
            upload_links::sign_parts,
        )
        .middleware(Throttle::per_minute(120).bucket("upload-link-parts"));
    route
        .post(
            "/send/{token}/uploads/{upload}/complete",
            upload_links::complete,
        )
        .middleware(Throttle::per_minute(120).bucket("upload-link-parts"));
    route
        .delete("/send/{token}/uploads/{upload}", upload_links::abort)
        .middleware(Throttle::per_minute(120).bucket("upload-link-parts"));

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", auth::show_login);
        route.post("/login", auth::login);
        // A Google or Microsoft account in place of the password (W15.8).
        route
            .get("/auth/{provider}/redirect", single_sign_on::redirect)
            .middleware(Throttle::per_minute(20).bucket("sign-in-account"));
        route
            .get("/auth/{provider}/callback", single_sign_on::callback)
            .middleware(Throttle::per_minute(20).bucket("sign-in-account"));
        route.get("/login/mfa", auth::show_challenge);
        route.post("/login/mfa", auth::verify_challenge);
        route.post("/login/recovery", auth::verify_recovery);
        // Passkeys (W1.6): options for the browser, then its answer.
        route
            .post("/login/passkey/options", auth::passkey_options)
            .middleware(Throttle::per_minute(20).bucket("passkey-options"));
        route.post("/login/passkey", auth::verify_passkey);
        route.get("/mfa/setup", auth::show_setup);
        route.post("/mfa/setup", auth::confirm_setup);
        route
            .post("/mfa/setup/passkey/options", auth::passkey_setup_options)
            .middleware(Throttle::per_minute(20).bucket("passkey-options"));
        route.post("/mfa/setup/passkey", auth::confirm_passkey_setup);
        route.get("/mfa/recovery-codes", auth::show_recovery_codes);
        route.post("/mfa/recovery-codes", auth::save_recovery_codes);

        // Password reset (W1.3). Each address gets one link a minute from the
        // framework; these throttles stop one client trying many addresses
        // or tokens.
        route.get("/forgot-password", passwords::show_forgot_password);
        route
            .post("/forgot-password", passwords::send_reset_link)
            .middleware(Throttle::per_minute(5).bucket("password-reset-link"));
        route.get("/reset-password/{token}", passwords::show_reset_password);
        route
            .post("/reset-password", passwords::reset_password)
            .middleware(Throttle::per_minute(10).bucket("password-reset"));
    });

    // Signed-in pages; a session ends 12 hours after sign-in (W1.7). A
    // request from a tab of another company is refused (W1.5, D-146).
    route
        .middleware((Authenticate, end_long_sessions, refuse_other_companies_tabs))
        .group(|route| {
            route.post("/logout", auth::logout);

            // "Sign in to join": a guest signs in and comes back (W1.4).
            route
                .get("/invitations/{token}/join", invitations::sign_in_to_join)
                .middleware(Throttle::per_minute(30).bucket("invitation-link"));
            route
                .post("/invitations/{token}/join", invitations::join)
                .middleware(Throttle::per_minute(10).bucket("invitation-accept"));

            route
                .get("/portal/invitations/{token}/join", portal::sign_in_to_join)
                .middleware(Throttle::per_minute(30).bucket("invitation-link"));
            route
                .post("/portal/invitations/{token}/join", portal::join)
                .middleware(Throttle::per_minute(10).bucket("invitation-accept"));

            // The Account page (W1.7, D-141), for company users and staff
            // alike. Wrong passwords also count toward the sign-in lockout.
            route.get("/account", account::show);
            route
                .post("/account/password", account::update_password)
                .middleware(Throttle::per_minute(10).bucket("account-password"));
            route
                .post("/account/devices/sign-out", account::sign_out_other_devices)
                .middleware(Throttle::per_minute(10).bucket("account-password"));

            // Two-step sign-in on the Account page (W1.6, D-144); each change
            // needs a password re-entry.
            route
                .post("/account/recovery-codes", account::replace_recovery_codes)
                .middleware(Throttle::per_minute(10).bucket("account-two-step"));
            route
                .post("/account/authenticator", authenticator::start)
                .middleware(Throttle::per_minute(10).bucket("account-two-step"));
            route
                .post("/account/authenticator/confirm", authenticator::confirm)
                .middleware(Throttle::per_minute(10).bucket("account-two-step"));
            route.post("/account/authenticator/cancel", authenticator::cancel);
            route
                .delete("/account/authenticator", authenticator::destroy)
                .middleware(Throttle::per_minute(10).bucket("account-two-step"));
            route
                .post("/account/passkeys/options", passkeys::options)
                .middleware(Throttle::per_minute(10).bucket("account-two-step"));
            route
                .post("/account/passkeys", passkeys::store)
                .middleware(Throttle::per_minute(10).bucket("account-two-step"));
            route
                .delete("/account/passkeys/{passkey}", passkeys::destroy)
                .middleware(Throttle::per_minute(10).bucket("account-two-step"));

            // A Google or Microsoft account that signs them in (W15.8).
            route
                .delete("/account/sign-in/{provider}", single_sign_on::destroy)
                .middleware(Throttle::per_minute(10).bucket("account-two-step"));

            // Password re-entry before dangerous actions (W1.9, D-143).
            route
                .post("/confirm-password", reentry::confirm)
                .middleware(Throttle::per_minute(10).bucket("account-password"));

            // Email verification (W1.3): the notice, another link, and the link.
            route.get("/verify-email", verification::notice);
            route
                .post("/verify-email", verification::resend)
                .middleware(Throttle::per_minute(6).bucket("verification-resend"));
            route
                .get("/verify-email/{id}/{hash}", verification::verify)
                .middleware(Throttle::per_minute(6).bucket("verification-verify"));

            // The portals of companies that let someone in from outside
            // (W12.2, D-250). They are no member there, so no page below
            // opens for them, and `portal::require` names the company.
            route.middleware(RequireVerifiedEmail).group(|route| {
                route.get("/portal", portal::index);
                route.get("/portal/{company}", portal::show);
                route.get("/portal/{company}/folders/{folder}", portal::show_folder);
                route.get(
                    "/portal/{company}/documents/{document}",
                    portal::show_document,
                );
                route.get(
                    "/portal/{company}/documents/{document}/versions/{number}/pages/{page}",
                    portal::show_page,
                );
                route.get(
                    "/portal/{company}/documents/{document}/versions/{number}/file",
                    portal::download,
                );
                route.post("/portal/{company}/requests/{request}/files", portal::send);
                route.get("/portal/{company}/uploads/{upload}", portal::upload_status);
                route.post(
                    "/portal/{company}/uploads/{upload}/parts",
                    portal::sign_parts,
                );
                route.post(
                    "/portal/{company}/uploads/{upload}/complete",
                    portal::complete,
                );
                route.delete("/portal/{company}/uploads/{upload}", portal::abort);
            });

            // Company pages only for a verified address (W1.3), and nothing
            // to change there for a company that is leaving (W7.3). Our staff
            // are there only while an admin lets them in (W9.1).
            route
                .middleware((RequireVerifiedEmail, as_support, read_only_while_leaving))
                .group(|route| {
                    route.get("/scanning", scanning::show);
                    route.get("/scanning/separator-sheet", scanning::separator_sheet);
                    route.get("/scan/for", scan::whose);
                    route.get("/inbox", inbox::show);
                    // Links through which someone outside sends files (W12.3).
                    route.get("/upload-links", upload_links::index);
                    route.post("/upload-links", upload_links::store);
                    route.delete("/upload-links/{upload_link}", upload_links::end);
                    route.post("/inbox/{document}/file", inbox::file);
                    route.post("/inbox/{document}/use-existing", inbox::use_existing);
                    route.post("/inbox/{document}/take-out", inbox::take_out);
                    route.post("/inbox/{document}/split", inbox::split);
                    route.post("/inbox/{document}/put-back", inbox::put_back);
                    route
                        .post("/inbox/{document}/read-details", inbox::read_details)
                        .middleware(Throttle::per_minute(20).bucket("read-details"));
                    route.get("/inbox/{document}/pages/{page}", inbox::page);

                    route.post("/uploads", uploads::start);
                    route.post("/documents/{document}/versions", uploads::start_version);
                    route.get("/uploads/{upload}", uploads::status);
                    route.post("/uploads/{upload}/parts", uploads::sign_parts);
                    route.post("/uploads/{upload}/complete", uploads::complete);
                    route.delete("/uploads/{upload}", uploads::abort);
                    route.post("/uploads/{upload}/accept", uploads::accept);
                    route.post("/uploads/{upload}/refuse", uploads::refuse);
                    route.post("/uploads/{upload}/put-away", uploads::put_away);

                    // Folders (W2.7, D-151): changes to who may open a Folder
                    // (grants, Restricted, moves) need a password re-entry.
                    route.get("/document-types", document_types::index);
                    route.post("/document-types", document_types::store);
                    route.post("/document-types/{type}", document_types::update);
                    route.post("/document-types/{type}/retired", document_types::retire);
                    route.delete("/document-types/{type}", document_types::destroy);
                    route.post(
                        "/document-types/{type}/folder",
                        document_types::default_folder,
                    );
                    route.post("/document-types/{type}/fields", document_types::store_field);
                    route.post(
                        "/document-types/{type}/field-order",
                        document_types::reorder_fields,
                    );
                    route.post(
                        "/document-types/{type}/fields/{field}",
                        document_types::update_field,
                    );
                    route.post(
                        "/document-types/{type}/fields/{field}/retired",
                        document_types::retire_field,
                    );
                    route.delete(
                        "/document-types/{type}/fields/{field}",
                        document_types::destroy_field,
                    );
                    // Who approves its Versions (W10.1, D-233).
                    route.post("/document-types/{type}/steps", document_types::set_steps);
                    // How long its Documents are kept (W11.1, D-236).
                    route.post(
                        "/document-types/{type}/retention",
                        document_types::set_retention,
                    );
                    route.delete(
                        "/document-types/{type}/retention",
                        document_types::remove_retention,
                    );
                    // What each type usually says (W14.13, D-224).
                    route.post("/document-types/{type}/facts", document_types::store_fact);
                    route.post(
                        "/document-types/{type}/facts/{fact}",
                        document_types::update_fact,
                    );
                    route.delete(
                        "/document-types/{type}/facts/{fact}",
                        document_types::destroy_fact,
                    );
                    // The types a Link can have (W6.3, D-179), for admins.
                    route.get("/link-types", link_types::index);
                    route.post("/link-types", link_types::store);
                    route.post("/link-types/{type}", link_types::update);
                    route.post("/link-types/{type}/retired", link_types::retire);
                    // The Folder a sensitivity label suggests (W2.6, D-157).
                    route.post("/suggested-folders", document_types::suggest_folder);
                    route.get("/search", search::index);
                    route.post("/search", search::store);
                    route.post("/search/suggestions", search::suggest);
                    route.get("/contacts", contacts::index);
                    route.post("/contacts", contacts::store);
                    route.get("/contacts/find", contacts::find);
                    route.get("/contacts/deleted", contacts::deleted);
                    route.get("/contacts/import", contacts::import_page);
                    route.post("/contacts/import", contacts::import);
                    route.post("/contacts/import/check", contacts::check_import);
                    route.get("/contacts/{contact}", contacts::show);
                    route.post("/contacts/{contact}", contacts::update);
                    route.delete("/contacts/{contact}", contacts::destroy);
                    route.post("/contacts/{contact}/restore", contacts::restore);
                    route.post("/contacts/{contact}/merge", merges::merge_contact);
                    route.post(
                        "/contacts/{contact}/merged/{merged}/undo",
                        merges::undo_contact,
                    );
                    route.post("/contacts/{contact}/erase", personal_data::erase_contact);
                    route.post("/contacts/{contact}/files", uploads::start_for_contact);
                    route.post("/contacts/{contact}/requests", requests::ask_for_contact);
                    route.post("/contacts/{contact}/checklist", requests::give_contact);
                    route.get("/projects", projects::index);
                    route.post("/projects", projects::store);
                    route.get("/projects/find", projects::find);
                    route.get("/projects/deleted", projects::deleted);
                    route.post("/projects/word", projects::rename);
                    route.get("/projects/{project}", projects::show);
                    route.post("/projects/{project}", projects::update);
                    route.delete("/projects/{project}", projects::destroy);
                    route.post("/projects/{project}/restore", projects::restore);
                    route.post("/projects/{project}/merge", merges::merge_project);
                    route.post(
                        "/projects/{project}/merged/{merged}/undo",
                        merges::undo_project,
                    );
                    route.post("/projects/{project}/files", uploads::start_for_project);
                    route.post("/projects/{project}/requests", requests::ask_for_project);
                    route.post("/projects/{project}/checklist", requests::give_project);
                    // What someone is asked for and asked for (W10.3, D-231),
                    // and the lists of what a Contact or Project should have.
                    route.get("/requests", requests::index);
                    route.delete("/requests/{request}", requests::cancel);
                    route.get("/checklists", checklists::index);
                    route.post("/checklists", checklists::store);
                    route.post("/checklists/{checklist}", checklists::update);
                    route.delete("/checklists/{checklist}", checklists::destroy);
                    // Many files at once (W15.4, D-220). The two that take the
                    // names of 10,000 files take more than a form does.
                    route.get("/imports", imports::index);
                    route.get("/imports/new", imports::create);
                    route
                        .post("/imports/check", imports::check)
                        .middleware(LimitBody::megabytes(16));
                    route
                        .post("/imports", imports::store)
                        .middleware(LimitBody::megabytes(16));
                    route.get("/imports/{import}", imports::show);
                    route.get("/imports/{import}/files", imports::to_send);
                    route.post(
                        "/imports/{import}/files/{number}",
                        uploads::start_for_import,
                    );
                    route.get("/imports/{import}/report", imports::report);
                    route.post("/imports/{import}/stop", imports::stop);
                    route.get("/folders", folders::show);
                    route.post("/folders", folders::store);
                    // Saved filters of the Folder list (W2.12, D-160).
                    route.post("/saved-filters", saved_filters::store);
                    route.post("/saved-filters/{filter}", saved_filters::update);
                    route.post("/saved-filters/{filter}/shared", saved_filters::share);
                    route.delete("/saved-filters/{filter}", saved_filters::destroy);
                    route.post("/folders/{folder}/folders", folders::store_inside);
                    route.post("/folders/{folder}/rename", folders::rename);
                    route.post("/folders/{folder}/move", folders::move_folder);
                    route.post("/folders/{folder}/restricted", folders::restrict);
                    route.post("/folders/{folder}/confidential", folders::confidential);
                    route.post("/folders/{folder}/admins", folders::add_myself);
                    route.delete("/folders/{folder}", folders::destroy);
                    route.post("/folders/{folder}/grants", folders::grant);
                    route.delete("/folders/{folder}/grants/{grant}", folders::revoke);
                    // To someone outside the company (W12.2, D-250).
                    route.post("/folders/{folder}/outside", portal::open_folder);
                    route.delete("/folders/{folder}/outside/{person}", portal::close_folder);

                    // A filed Document (W2.13, D-158): its page, for View on its
                    // Folder, which shows what the person's level allows.
                    route.get("/documents/{document}", documents::show);
                    route.post("/documents/{document}/move", documents::move_to);
                    // Details after filing (W2.5, D-156): Contribute on the Folder.
                    route.post("/documents/{document}/details", documents::update_details);
                    // Related documents (W9.2, D-166): Contribute on one of the
                    // two, and View on the other.
                    route.get("/documents/{document}/related", relations::choices);
                    route.post("/documents/{document}/related", relations::store);
                    route.delete(
                        "/documents/{document}/related/{relation}",
                        relations::destroy,
                    );
                    // Links to Contacts and Projects (W6.3, D-179): Contribute.
                    route.post("/documents/{document}/links", links::store);
                    route.get("/templates", templates::index);
                    route.get("/templates/{document}", templates::show);
                    route.post("/templates/{document}", templates::store);
                    route.delete("/documents/{document}/links/{link}", links::destroy);
                    // Comments (W10.6, D-230): Contribute, and Manage to delete
                    // someone else's.
                    route.post("/documents/{document}/comments", comments::store);
                    route.delete(
                        "/documents/{document}/comments/{comment}",
                        comments::destroy,
                    );

                    // Facts (W14.12, D-222): what a Document says of a
                    // Contact or a Project, recorded and changed on its page.
                    route.post("/documents/{document}/facts", facts::store);
                    // What AI proposes of them (W14.14, D-263).
                    route
                        .post("/documents/{document}/read-facts", facts::read)
                        .middleware(Throttle::per_minute(20).bucket("read-details"));
                    route.post(
                        "/documents/{document}/proposed-facts/{proposal}/refuse",
                        facts::refuse,
                    );
                    route.post("/documents/{document}/facts/{fact}", facts::update);
                    route.post("/documents/{document}/facts/{fact}/end", facts::end);
                    route.delete("/documents/{document}/facts/{fact}", facts::destroy);
                    route.get("/contacts/{contact}/facts", facts::of_contact);
                    route.get("/projects/{project}/facts", facts::of_project);

                    // Version states (W2.2, D-150): Manage on the Document's
                    // Folder marks a Version Official or withdraws the Official.
                    route.post("/versions/{version}/official", versions::mark_official);
                    route.post("/versions/{version}/withdraw", versions::withdraw);
                    // Who approves it first (W10.1, D-233).
                    route.post("/versions/{version}/approval", approvals::ask);
                    route.delete("/versions/{version}/approval", approvals::cancel);
                    route.post("/versions/{version}/approval/approve", approvals::approve);
                    route.post("/versions/{version}/approval/reject", approvals::reject);
                    // Its revision label and issue status (W2.6, D-157).
                    route.post("/versions/{version}/labels", versions::label);
                    route.post("/versions/{version}/read-again", versions::read_again);
                    // The file itself (W3.6, D-192), for a role with `download`.
                    // By the Version's number: someone with View is never told
                    // its key.
                    route.get(
                        "/documents/{document}/versions/{number}/download",
                        versions::download,
                    );
                    // Links to it for people without an account (W12.1).
                    route.post("/documents/{document}/share-links", shared::store);
                    route.delete(
                        "/documents/{document}/share-links/{share_link}",
                        shared::destroy,
                    );
                    // What is shown of it, for whoever can open it (W3.6).
                    route.get(
                        "/documents/{document}/versions/{number}/pages/{page}",
                        versions::page,
                    );
                    route.post(
                        "/documents/{document}/versions/{number}/searchable-copy",
                        versions::make_copy,
                    );
                    route.get(
                        "/documents/{document}/versions/{number}/searchable-copy/download",
                        versions::download_copy,
                    );
                    // A copy of a file that opens with a password, without it
                    // (W14.7, D-219). The password is guessed no faster than
                    // the file allows on anyone's own computer.
                    route
                        .post(
                            "/documents/{document}/versions/{number}/unlocked-copy",
                            versions::unlock,
                        )
                        .middleware(Throttle::per_minute(10).bucket("unlock"));
                    route.delete(
                        "/documents/{document}/versions/{number}/unlocked-copy",
                        versions::lock_again,
                    );
                    route.get(
                        "/documents/{document}/versions/{number}/unlocked-copy/download",
                        versions::download_unlocked,
                    );
                    // Its line items (W14.5, D-218): Contribute answers for
                    // them, and those confirmed can be downloaded.
                    route.post(
                        "/documents/{document}/versions/{number}/line-items",
                        line_items::answer,
                    );
                    route.get(
                        "/documents/{document}/versions/{number}/line-items/download",
                        line_items::download,
                    );
                    // The evidence pack (W11.5, D-214), for whoever manages the
                    // Folder with a role that downloads and exports. The first
                    // takes the proof of their password.
                    route.post(
                        "/documents/{document}/versions/{number}/evidence-pack",
                        versions::open_pack,
                    );
                    route.get(
                        "/documents/{document}/versions/{number}/evidence-pack/download",
                        versions::download_pack,
                    );

                    // Trash (W2.10, D-155): moving a Document or one Version
                    // there and back; deleting it permanently is for admins, with
                    // a re-entry.
                    route.get("/trash", trash::show);
                    route.post("/trash", trash::search);
                    route.post("/documents/{document}/trash", trash::trash_document);
                    route.post("/versions/{version}/trash", trash::trash_version);
                    route.post(
                        "/trash/documents/{document}/restore",
                        trash::restore_document,
                    );
                    route.post("/trash/versions/{version}/restore", trash::restore_version);
                    route.delete("/trash/documents/{document}", trash::destroy_document);
                    route.delete("/trash/versions/{version}", trash::destroy_version);

                    // Reports (W10.7, D-232), for everyone; a CSV also needs
                    // `export` and a password re-entry.
                    route.get("/reports", reports::show);
                    route
                        .post("/reports/export", reports::export)
                        .middleware(Throttle::per_minute(10).bucket("report-export"));

                    // The Activity page (W5.4, D-162), for admins; the export also
                    // needs `export` and a password re-entry.
                    route.get("/activity", activity::show);
                    route
                        .post("/activity/export", activity::export)
                        .middleware(Throttle::per_minute(10).bucket("activity-export"));

                    // People (W1.4, D-145): admins invite. Sending counts toward
                    // 20 an hour per person in the handler, not in a throttle,
                    // so a refused form does not count.
                    route.get("/people", people::show);
                    route.post("/people/invitations", people::invite);
                    route.post("/people/invitations/{invitation}/resend", people::resend);
                    route.delete("/people/invitations/{invitation}", people::cancel);
                    // Those outside the company, for its portal (W12.2, D-250).
                    route.get("/people/outside", portal::people);
                    route.post("/people/outside", portal::invite);
                    route.post("/people/outside/{person}/invite", portal::invite_again);
                    route.post("/people/outside/{person}/end", portal::end);
                    // The members, their roles and the company's settings (W7.1,
                    // D-165): admins, with a password re-entry for each change.
                    route.post("/people/{member}/role", people::change_role);
                    route.post("/people/{member}/deactivated", people::set_deactivated);
                    route.post("/people/{member}/two-step-reset", people::reset_two_step);
                    route.get("/roles", roles::index);
                    route.post("/roles", roles::store);
                    route.post("/roles/{role}", roles::update);
                    route.delete("/roles/{role}", roles::destroy);
                    route.get("/usage", usage::show);

                    // What nobody may delete for now (W11.2, D-235): admins,
                    // with a password re-entry to release.
                    // What is past its retention, and keeping one longer
                    // (W11.1, D-236), for admins.
                    route.get("/retention", retention::show);
                    route.post("/documents/{document}/keep-longer", retention::keep_longer);
                    route.delete(
                        "/documents/{document}/keep-longer",
                        retention::keep_as_usual,
                    );
                    // Disposing of it (W11.3, D-237): one admin prepares,
                    // another approves with a password re-entry.
                    // Industry packs (W13.1, D-238).
                    route.get("/packs", packs::index);
                    route.get("/packs/{pack}", packs::show);
                    route.post("/packs/{pack}", packs::store);
                    route.delete("/packs/{pack}", packs::destroy);
                    route.get("/disposals", disposals::index);
                    route.post("/disposals", disposals::store);
                    route.get("/disposals/{disposal}", disposals::show);
                    route.delete("/disposals/{disposal}", disposals::cancel);
                    route.delete(
                        "/disposals/{disposal}/documents/{document}",
                        disposals::take_out,
                    );
                    route.post("/disposals/{disposal}/approve", disposals::approve);
                    route.get("/disposals/{disposal}/certificate", disposals::certificate);
                    route.get("/legal-holds", holds::show);
                    route.post("/legal-holds", holds::store);
                    route.post("/legal-holds/{hold}/items", holds::extend);
                    route.post("/legal-holds/{hold}/release", holds::release);
                    // Letting our staff in (W9.1, D-234).
                    route.get("/support-access", support_access::show);
                    route.post("/support-access/{access}/approve", support_access::approve);
                    route.post("/support-access/{access}/refuse", support_access::refuse);
                    route.post("/support-access/{access}/end", support_access::end);
                    // What others did with one's Documents (W10.5, D-228).
                    route.get("/notifications", notifications::show);
                    route.post("/notifications/emails", notifications::update);
                    // Every record of the company (W9.6): `admin` and `export`,
                    // with a password re-entry to ask and to fetch.
                    route.get("/company-export", company_export::show);
                    route.post("/company-export", company_export::store);
                    route.post("/company-export/{export}/open", company_export::open);
                    route.get(
                        "/company-export/{export}/download",
                        company_export::download,
                    );
                    // What the company holds about one person (W11.4, D-215):
                    // `admin` and `export`; a password re-entry to take the
                    // report away and to erase.
                    route.get("/personal-data", personal_data::show);
                    route
                        .post("/personal-data", personal_data::find)
                        .middleware(Throttle::per_minute(20).bucket("personal-data"));
                    route
                        .post("/personal-data/download", personal_data::download)
                        .middleware(Throttle::per_minute(10).bucket("activity-export"));
                    route.post("/personal-data/erase", personal_data::erase);
                    route.post(
                        "/personal-data/facts/{fact}/erase",
                        personal_data::erase_fact,
                    );
                    // Other software, with a key of its own (W15.1, D-240):
                    // `connect`; a password re-entry to make one.
                    route.get("/connections", connections::index);
                    route.post("/connections", connections::store);
                    route.delete("/connections/{connection}", connections::end);
                    route.post(
                        "/connections/{connection}/webhook",
                        connections::set_webhook,
                    );
                    route.delete(
                        "/connections/{connection}/webhook",
                        connections::remove_webhook,
                    );
                    route.post(
                        "/connections/{connection}/webhook/secret",
                        connections::another_secret,
                    );
                    // Our server asks theirs, so not as often as someone
                    // can click.
                    route
                        .post(
                            "/connections/{connection}/webhook/test",
                            connections::test_webhook,
                        )
                        .middleware(Throttle::per_minute(10).bucket("webhook-test"));
                    // W10.4, D-256.
                    route.get("/scan-to-email", scan_mail::index);
                    route.post("/scan-to-email/address", scan_mail::make_address);
                    route.delete("/scan-to-email/address", scan_mail::end_address);
                    route.post("/scan-to-email/senders", scan_mail::approve);
                    route.delete(
                        "/scan-to-email/senders/{mail_sender}",
                        scan_mail::remove_sender,
                    );
                    route.post("/scan-to-email/messages/{mail}/let-in", scan_mail::let_in);
                    route.delete("/scan-to-email/messages/{mail}", scan_mail::remove);
                    // W14.1, D-259.
                    route.get("/ai-help", ai::show);
                    route.post("/ai-help", ai::switch);
                    route.get("/company-settings", company_settings::show);
                    route.post("/company-settings", company_settings::update);
                    route.post(
                        "/company-settings/sharing",
                        company_settings::update_sharing,
                    );
                    route.post(
                        "/company-settings/upload-links",
                        company_settings::update_upload_links,
                    );
                    route.post(
                        "/company-settings/fingerprints",
                        company_settings::update_fingerprints,
                    );
                    route.post(
                        "/company-settings/sign-in",
                        company_settings::update_sign_in,
                    );

                    // Switching company (W1.5, D-146): a fresh second step each
                    // time. Wrong answers share sign-in's five a minute and count
                    // toward its lockout.
                    route.get("/companies/{company}/switch", switching::show);
                    route.post("/companies/{company}/switch", switching::verify_code);
                    route
                        .post(
                            "/companies/{company}/switch/passkey/options",
                            switching::passkey_options,
                        )
                        .middleware(Throttle::per_minute(20).bucket("passkey-options"));
                    route.post(
                        "/companies/{company}/switch/passkey",
                        switching::verify_passkey,
                    );
                });

            // Our staff console (W1.1). Staff accounts are verified when they are
            // made (staff:create); 404 for everyone else.
            route.middleware(require_staff).group(|route| {
                route.get("/console", console::companies);
                route.get("/console/search", console::search);
                // The pack builder (W13.1, D-238).
                route.get("/console/packs", console_packs::index);
                route.post("/console/packs", console_packs::store);
                route.get("/console/packs/{pack}", console_packs::show);
                route.post("/console/packs/{pack}", console_packs::update);
                route.delete("/console/packs/{pack}", console_packs::destroy);
                route.post("/console/packs/{pack}/publish", console_packs::publish);
                route.post("/console/packs/{pack}/withdraw", console_packs::withdraw);
                route.post("/console/packs/{pack}/offer", console_packs::offer);
                // Support access (W9.1, D-234).
                route.get("/console/support", support_access::console);
                route.post("/console/companies/{company}/support", support_access::ask);
                route.post(
                    "/console/companies/{company}/support/{access}/approve",
                    support_access::second,
                );
                route.delete(
                    "/console/companies/{company}/support/{access}",
                    support_access::end_own,
                );
                route.post("/console/support/{access}/enter", support_access::enter);
                route.post("/console/support/leave", support_access::leave);
                route.post("/console/companies", console::create_company);
                route.post("/console/companies/{company}/correct", console::correct);
                route.post("/console/companies/{company}/suspend", console::suspend);
                route.post(
                    "/console/companies/{company}/reactivate",
                    console::reactivate,
                );
                // When a company leaves (W7.3, D-200).
                route.post(
                    "/console/companies/{company}/end-contract",
                    console::end_contract,
                );
                route.post(
                    "/console/companies/{company}/continue-contract",
                    console::continue_contract,
                );
                // A new company's first admin (W1.4, D-145).
                route.post(
                    "/console/companies/{company}/admin-invitation",
                    console::invite_admin,
                );
                route.post(
                    "/console/companies/{company}/admin-invitation/resend",
                    console::resend_admin,
                );
                route.delete(
                    "/console/companies/{company}/admin-invitation",
                    console::cancel_admin,
                );
            });
        });

    // An address that is none of ours looks like any other 404 (D-056).
    route.fallback(async || laravel::abort(404));
}

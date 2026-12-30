//! W2.13 and W5.4 (D-158, D-162): an Activity log entry in words, the same on
//! a Document's page, on the Activity page and in its CSV.

use std::collections::BTreeSet;

use app::activity_words::{ACTIONS, Changed, Kind, NOT_WORDED, Names, Telling, Told, Who, tell};
use app::projects::Word;
use laravel::str::{self, Ulid};
use serde_json::{Value, json};

fn told(action: &str, values: &Value, names: &Names) -> Told {
    let maria = Who::Member("Maria".to_owned());
    tell(
        &Telling {
            action,
            by: &maria,
            number: Some(2),
            ip: None,
            device: None,
            subject: Some("Contract"),
            related: None,
            values,
        },
        names,
    )
}

/// The sentence, with who did it.
fn said(action: &str, values: Value) -> String {
    let told = told(action, &values, &Names::default());
    match told.who {
        Some(who) => format!("{who} {}", told.did),
        None => told.did,
    }
}

fn changed(label: &str, from: Option<&str>, to: Option<&str>) -> Changed {
    Changed {
        label: label.to_owned(),
        from: from.map(str::to_owned),
        to: to.map(str::to_owned),
    }
}

/// Two Folders the reader can open, one they cannot, and people.
fn names() -> (Names, [Ulid; 3]) {
    let folders = [str::ulid(), str::ulid(), str::ulid()];
    let names = Names {
        folders: [
            (folders[0], "Contracts".to_owned()),
            (folders[1], "Finance / 2026".to_owned()),
        ]
        .into(),
        people: [
            (1, Who::Member("Jose".to_owned())),
            (2, Who::Former("Pia".to_owned())),
        ]
        .into(),
        support: [(9, "Sam Cruz".to_owned())].into(),
        ..Names::default()
    };
    (names, folders)
}

/// The names of the actions `src/activity.rs` writes, read from its source:
/// a new event cannot be forgotten here or in the words.
#[test]
fn every_action_has_a_kind_and_a_sentence() {
    let source = include_str!("../src/activity.rs");
    let written: BTreeSet<&str> = source
        .split('"')
        .skip(1)
        .step_by(2)
        .chain(source.split('\'').skip(1).step_by(2))
        .chain(source.split('\''))
        .filter(|text| {
            text.split_once('.').is_some_and(|(family, rest)| {
                [family, rest].iter().all(|part| {
                    !part.is_empty() && part.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                })
            })
        })
        .collect();
    let listed: BTreeSet<&str> = ACTIONS.iter().map(|(action, _)| *action).collect();
    assert_eq!(listed.len(), ACTIONS.len(), "an action is listed twice");
    assert!(written.len() > 40, "{written:?}");
    assert_eq!(written, listed);
    for (action, _) in ACTIONS {
        assert_ne!(
            told(action, &Value::Null, &Names::default()).did,
            NOT_WORDED,
            "{action}"
        );
    }
    // Each action is of exactly one kind.
    let by_kind: usize = Kind::ALL.iter().map(|kind| kind.actions().count()).sum();
    assert_eq!(by_kind, ACTIONS.len());
    assert_eq!(said("something.new", json!({})), "Maria made a change");
    assert_eq!(said("document.new", json!({})), "Maria made a change");
}

#[test]
fn what_happens_to_a_document_is_one_plain_sentence() {
    for (action, values, sentence) in [
        (
            "upload.rejected",
            json!({ "filename": "a.exe", "reason": "Not a document" }),
            "Maria uploaded a.exe, which was refused",
        ),
        (
            "upload.infected",
            json!({ "filename": "a.doc", "virus": "Eicar-Test-Signature" }),
            "Maria uploaded a.doc, which had a virus (Eicar-Test-Signature) and was refused",
        ),
        (
            "upload.infected",
            json!({}),
            "Maria uploaded a file, which had a virus and was refused",
        ),
        (
            "upload.held",
            json!({ "filename": "a.pdf", "held_for": "password" }),
            "Maria uploaded a.pdf, which waits for an admin: it opens only with a password",
        ),
        (
            "upload.accepted",
            json!({ "filename": "a.pdf", "held_for": "unfinished" }),
            "Maria accepted a.pdf, though it couldn't be checked completely",
        ),
        (
            "upload.refused",
            json!({ "filename": "a.pdf", "held_for": "password" }),
            "Maria refused a.pdf: it opens only with a password",
        ),
        (
            "upload.released",
            json!({ "filename": "a.doc", "virus": "X", "reason": "Checked" }),
            "Maria let a.doc through, which the scanner took for a virus",
        ),
        (
            "document.uploaded",
            json!({ "filename": "lease.pdf" }),
            "Maria uploaded lease.pdf",
        ),
        (
            "document.filed",
            json!({ "type": "Contract", "file_as": "official" }),
            "Maria filed it as Contract, Official",
        ),
        (
            "document.filed",
            json!({ "type": "Contract", "file_as": "draft" }),
            "Maria filed it as Contract, as a Draft",
        ),
        (
            "document.kept_longer",
            json!({ "old": null, "new": "2031-01-05", "reason": "An audit" }),
            "Maria kept it longer than its type says",
        ),
        (
            "document.kept_as_usual",
            json!({ "old": "2031-01-05" }),
            "Maria put it back to what its type says",
        ),
        ("document.trashed", json!({}), "Maria moved it to Trash"),
        ("document.restored", json!({}), "Maria took it out of Trash"),
        (
            "document.commented",
            json!({ "comment_id": "x" }),
            "Maria commented on it",
        ),
        (
            "document.comment_deleted",
            json!({ "comment_id": "x", "own": true }),
            "Maria deleted their comment on it",
        ),
        (
            "document.comment_deleted",
            json!({ "comment_id": "x", "own": false }),
            "Maria deleted someone’s comment on it",
        ),
        (
            "document.shared",
            json!({ "number": 2, "for": "The bank", "days": 30, "download": false, "password": false }),
            "Maria made a share link for The bank to v2, for 30 days",
        ),
        (
            "document.shared",
            json!({ "number": 2, "days": 1, "download": true, "password": true }),
            "Maria made a share link to v2, for 1 day",
        ),
        (
            "document.link_ended",
            json!({ "number": 2, "for": "The bank" }),
            "Maria ended the share link for The bank to v2",
        ),
        (
            "document.link_ended",
            json!({ "number": 2 }),
            "Maria ended the share link to v2",
        ),
        (
            "document.link_opened",
            json!({ "for": "The bank" }),
            "Someone with the share link for The bank opened v2",
        ),
        (
            "document.link_downloaded",
            Value::Null,
            "Someone with the share link downloaded v2",
        ),
        (
            "version.added",
            json!({ "filename": "rev B.pdf", "size": 10 }),
            "Maria added v2 from rev B.pdf",
        ),
        // Its name was blanked for a data-subject erasure.
        ("version.added", Value::Null, "Maria added v2"),
        (
            "version.marked_official",
            json!({ "old": "draft" }),
            "Maria marked v2 Official",
        ),
        (
            "version.marked_official",
            json!({ "old": "withdrawn" }),
            "Maria restored v2 as Official",
        ),
        (
            "version.marked_official",
            json!({ "old": "superseded" }),
            "Maria restored v2 as Official",
        ),
        (
            "version.marked_official",
            json!({ "old": "draft", "unapproved": true, "reason": "Urgent" }),
            "Maria marked v2 Official, without approval",
        ),
        (
            "version.approval_asked",
            json!({}),
            "Maria asked for approval of v2",
        ),
        (
            "version.approved",
            json!({ "step": 1, "steps": 2 }),
            "Maria approved v2, step 1 of 2",
        ),
        (
            "version.approved",
            json!({ "step": 1, "steps": 1 }),
            "Maria approved v2",
        ),
        ("version.approved", Value::Null, "Maria approved v2"),
        (
            "version.approval_rejected",
            json!({ "reason": "Page 3 is missing" }),
            "Maria rejected v2",
        ),
        (
            "version.approval_cancelled",
            json!({}),
            "Maria stopped asking for approval of v2",
        ),
        (
            "version.superseded",
            json!({ "by": 3 }),
            "v2 became Superseded by v3",
        ),
        ("version.withdrawn", json!({}), "Maria withdrew v2"),
        (
            "version.integrity_failed",
            json!({ "found": "changed" }),
            "A check found that the stored file of v2 has changed",
        ),
        (
            "version.integrity_failed",
            json!({ "found": "missing" }),
            "A check found that the stored file of v2 is gone",
        ),
        (
            "version.integrity_restored",
            json!({ "found": "sound" }),
            "A check found that the stored file of v2 is right again",
        ),
        (
            "version.read_again",
            json!({}),
            "Maria had the text of v2 read again",
        ),
        (
            "version.unlocked",
            json!({}),
            "Maria unlocked v2 with its password",
        ),
        (
            "version.locked_again",
            json!({}),
            "Maria removed the unlocked copy of v2",
        ),
        (
            "version.virus_found",
            json!({ "virus": "Eicar-Test-Signature" }),
            "Maria unlocked v2, in which a virus (Eicar-Test-Signature) was found",
        ),
        (
            "version.virus_stored",
            json!({ "virus": "Eicar-Test-Signature" }),
            "The virus scanner found a virus (Eicar-Test-Signature) in the stored file of v2",
        ),
        (
            "version.virus_gone",
            json!({ "virus": "Eicar-Test-Signature" }),
            "The virus scanner no longer finds a virus in the stored file of v2",
        ),
        (
            "version.lines_confirmed",
            json!({}),
            "Maria confirmed the line items found in v2",
        ),
        (
            "version.lines_refused",
            json!({}),
            "Maria refused the line items found in v2",
        ),
        ("version.trashed", json!({}), "Maria moved v2 to Trash"),
        ("version.restored", json!({}), "Maria took v2 out of Trash"),
        ("document.viewed", Value::Null, "Maria viewed v2"),
        ("document.downloaded", Value::Null, "Maria downloaded v2"),
        (
            "document.copy_downloaded",
            Value::Null,
            "Maria downloaded the searchable copy of v2",
        ),
        (
            "document.unlocked_downloaded",
            Value::Null,
            "Maria downloaded the unlocked copy of v2",
        ),
        (
            "document.lines_downloaded",
            Value::Null,
            "Maria downloaded the line items of v2",
        ),
        (
            "document.evidence_packed",
            Value::Null,
            "Maria made the evidence pack of v2",
        ),
        (
            "document.permanently_deleted",
            json!({ "category": "disposal" }),
            "Maria deleted it permanently",
        ),
        (
            "version.permanently_deleted",
            json!({ "number": 4 }),
            "Maria deleted v4 permanently",
        ),
    ] {
        assert_eq!(said(action, values), sentence);
    }
}

#[test]
fn what_happens_to_people_and_settings_is_one_plain_sentence() {
    for (action, values, sentence) in [
        (
            "role.abilities_changed",
            json!({ "name": "Viewer" }),
            "Maria changed what the role Viewer can do",
        ),
        (
            "invitation.sent",
            json!({ "email": "ana@x.test", "role": "Staff" }),
            "Maria invited ana@x.test as Staff",
        ),
        (
            "invitation.resent",
            json!({ "email": "ana@x.test" }),
            "Maria sent the invitation to ana@x.test again",
        ),
        (
            "invitation.cancelled",
            json!({ "email": "ana@x.test" }),
            "Maria cancelled the invitation to ana@x.test",
        ),
        (
            "invitation.accepted",
            json!({ "role": "Staff" }),
            "Maria joined the company as Staff",
        ),
        (
            "member.role_changed",
            Value::Null,
            "Maria changed someone’s role",
        ),
        (
            "document_type.created",
            json!({ "name": "Permit" }),
            "Maria added the Document type Permit",
        ),
        (
            "document_type.retired",
            json!({ "name": "Permit" }),
            "Maria retired the Document type Permit",
        ),
        (
            "document_type.restored",
            json!({ "name": "Permit" }),
            "Maria brought back the Document type Permit",
        ),
        (
            "document_type.deleted",
            json!({ "name": "Permit" }),
            "Maria deleted the Document type Permit",
        ),
        (
            "document_type.field_added",
            json!({ "label": "Due date" }),
            "Maria added the field Due date to the Document type Contract",
        ),
        (
            "document_type.field_retired",
            json!({ "label": "Due date" }),
            "Maria retired the field Due date of the Document type Contract",
        ),
        (
            "document_type.field_restored",
            json!({ "label": "Due date" }),
            "Maria brought back the field Due date of the Document type Contract",
        ),
        (
            "document_type.field_deleted",
            json!({ "label": "Due date" }),
            "Maria deleted the field Due date of the Document type Contract",
        ),
        (
            "document_type.approval_changed",
            json!({ "old": [], "new": [{ "role": "Finance" }] }),
            "Maria changed who approves Versions of the Document type Contract",
        ),
        (
            "document_type.retention_changed",
            json!({ "old": null, "new": { "years": 1, "from": "event_date", "source": "R.A. 1" } }),
            "Maria changed how long Documents of the Document type Contract are kept",
        ),
        (
            "document_type.fact_added",
            json!({ "name": "Monthly rent" }),
            "Maria added the usual Fact Monthly rent to the Document type Contract",
        ),
        (
            "document_type.fact_changed",
            json!({ "old": { "name": "Rent" }, "new": { "name": "Monthly rent" } }),
            "Maria changed the usual Fact Monthly rent of the Document type Contract",
        ),
        (
            "document_type.fact_removed",
            json!({ "name": "Monthly rent" }),
            "Maria removed the usual Fact Monthly rent from the Document type Contract",
        ),
        ("filter.saved", Value::Null, "Maria saved a filter"),
        (
            "filter.changed",
            Value::Null,
            "Maria changed a saved filter",
        ),
        (
            "filter.changed",
            json!({ "old": "A", "new": "B" }),
            "Maria changed the shared filter A, now named B",
        ),
        (
            "filter.changed",
            json!({ "old": "A", "new": "A" }),
            "Maria changed the shared filter A",
        ),
        (
            "filter.shared",
            json!({ "name": "A" }),
            "Maria shared the filter A with everyone",
        ),
        (
            "filter.unshared",
            json!({ "name": "A" }),
            "Maria stopped sharing the filter A",
        ),
        (
            "filter.deleted",
            json!({ "name": "A" }),
            "Maria deleted the shared filter A",
        ),
        (
            "filter.deleted",
            Value::Null,
            "Maria deleted a saved filter",
        ),
    ] {
        assert_eq!(said(action, values), sentence);
    }
    let abilities = json!({ "name": "Viewer", "old": ["use"], "new": ["use", "export"] });
    assert_eq!(
        told("role.abilities_changed", &abilities, &Names::default()).changes,
        [changed("Can", Some("Work here"), Some("Work here, Export"))]
    );
    let idle = json!({ "old": 60, "new": 15 });
    assert_eq!(
        told("company.idle_time_changed", &idle, &Names::default()).changes,
        [changed("Idle time", Some("60 minutes"), Some("15 minutes"))]
    );
    let sharing = json!({ "old": "contribute", "new": "manage" });
    assert_eq!(
        told("company.sharing_changed", &sharing, &Names::default()).changes,
        [changed(
            "Who may share",
            Some("Whoever can add to the Folder"),
            Some("Whoever manages the Folder"),
        )]
    );
    let nobody = json!({ "old": "manage", "new": "nobody" });
    assert_eq!(
        told("company.sharing_changed", &nobody, &Names::default()).changes[0].to,
        Some("Nobody".to_owned())
    );
    let google = json!({ "old": null, "new": { "provider": "google", "organisation": "a.test" } });
    assert_eq!(
        told("company.sign_in_changed", &google, &Names::default()).changes,
        [changed(
            "Signing in",
            Some("Password"),
            Some("Google, with an account of a.test")
        )]
    );
    // A tenant means nothing to anyone.
    let back = json!({ "old": { "provider": "microsoft", "organisation": "4f2c" }, "new": null });
    assert_eq!(
        told("company.sign_in_changed", &back, &Names::default()).changes,
        [changed(
            "Signing in",
            Some("Microsoft, with a work account"),
            Some("Password")
        )]
    );
    let clerk = json!({ "name": "Clerk", "abilities": ["use", "inbox_review"] });
    let notes = |action: &str| told(action, &clerk, &Names::default()).notes;
    assert_eq!(
        notes("role.created"),
        ["It can: Work here, Review everyone’s Inbox"]
    );
    assert_eq!(
        notes("role.deleted"),
        ["It could: Work here, Review everyone’s Inbox"]
    );
}

#[test]
fn what_happens_to_projects_is_one_plain_sentence() {
    let words = |many: &str| json!({ "one": "x", "many": many });
    for (action, values, sentence) in [
        (
            "project.added",
            json!({ "name": "Audit" }),
            "Maria added it",
        ),
        ("project.changed", Value::Null, "Maria changed it"),
        ("project.deleted", Value::Null, "Maria deleted it"),
        ("project.restored", Value::Null, "Maria restored it"),
        (
            "project.merged",
            json!({ "other_id": str::ulid() }),
            "Maria merged another into it, as a duplicate",
        ),
        (
            "project.unmerged",
            json!({}),
            "Maria undid that another was merged into it",
        ),
        (
            "projects.renamed",
            json!({ "old": words("Matters"), "new": words("Cases") }),
            "Maria changed what Projects are called from Matters to Cases",
        ),
        (
            "projects.renamed",
            Value::Null,
            "Maria changed what Projects are called",
        ),
    ] {
        assert_eq!(said(action, values), sentence);
    }
    let values = json!({
        "old": { "code": "7", "status": "on_hold", "contact": "Ana", "contact_id": str::ulid(), "ends_on": null },
        "new": { "code": null, "status": "closed", "contact": "Ben", "contact_id": str::ulid(), "ends_on": "2026-12-22" },
    });
    for action in ["project.changed", "project.restored"] {
        assert_eq!(
            told(action, &values, &Names::default()).changes,
            [
                changed("Code", Some("7"), None),
                changed("Contact", Some("Ana"), Some("Ben")),
                changed("Status", Some("On hold"), Some("Closed")),
                changed("End date", None, Some("Dec 22, 2026")),
            ]
        );
    }
}

#[test]
fn what_happens_to_contacts_is_one_plain_sentence() {
    for (action, values, sentence) in [
        ("contact.added", json!({ "name": "Ana" }), "Maria added it"),
        ("contact.changed", Value::Null, "Maria changed it"),
        (
            "contact.deleted",
            json!({ "name": "Ana" }),
            "Maria deleted it",
        ),
        (
            "contact.restored",
            json!({ "name": "Ana" }),
            "Maria restored it",
        ),
        ("contact.erased", json!({}), "Maria erased it for good"),
        (
            "contact.merged",
            json!({ "other_id": str::ulid() }),
            "Maria merged another into it, as a duplicate",
        ),
        (
            "contact.unmerged",
            json!({}),
            "Maria undid that another was merged into it",
        ),
        (
            "contacts.imported",
            json!({ "contacts": 1, "skipped": 0 }),
            "Maria imported 1 Contact from a CSV file",
        ),
        (
            "contacts.imported",
            json!({ "contacts": 1000, "skipped": 0 }),
            "Maria imported 1,000 Contacts from a CSV file",
        ),
        (
            "contacts.imported",
            Value::Null,
            "Maria imported Contacts from a CSV file",
        ),
    ] {
        assert_eq!(said(action, values), sentence);
    }
    let notes = |skipped: i32| {
        let values = json!({ "contacts": 2, "skipped": skipped });
        told("contacts.imported", &values, &Names::default()).notes
    };
    assert_eq!(notes(3), ["Skipped because they were already there: 3"]);
    assert!(notes(0).is_empty());
    let values = json!({
        "old": { "kind": "person", "client": false, "tin": "123456789", "address": null, "people": [] },
        "new": { "kind": "agency", "client": true, "tin": null, "address": "2026-01-01", "people": [
            { "name": "Liza Tan", "job": "Accounts", "email": null, "phone": "0917" }, { "name": "Bo" },
        ] },
    });
    assert_eq!(
        told("contact.changed", &values, &Names::default()).changes,
        [
            changed("Kind", Some("Person"), Some("Government agency")),
            changed("Client", Some("No"), Some("Yes")),
            changed("TIN", Some("123-456-789"), None),
            changed("Address", None, Some("2026-01-01")),
            changed(
                "Contact persons",
                None,
                Some("Liza Tan, Accounts, 0917; Bo")
            ),
        ]
    );
}

/// Who approves a type, from the first step to the last (W10.1).
#[test]
fn who_approves_is_said_in_turn() {
    let values = json!({ "old": [], "new": [{ "role": "Finance" }, { "user_id": 1 }] });
    assert_eq!(
        told("document_type.approval_changed", &values, &names().0).changes,
        [changed("Approval", None, Some("Finance, then Jose"))]
    );
    // How long they are kept (W11.1), in the company's own word.
    let rule = |years: i32, from: &str| json!({ "years": years, "from": from, "source": "R.A. 1" });
    let values = json!({ "old": rule(1, "event_date"), "new": rule(10, "project_closed") });
    let mut names = names().0;
    names.projects.one = "Matter".to_owned();
    assert_eq!(
        told("document_type.retention_changed", &values, &names).changes,
        [changed(
            "Kept",
            Some("1 year from the event date (R.A. 1)"),
            Some("10 years from the day its Matter closed (R.A. 1)")
        )]
    );
    for (from, said) in [
        ("document_date", "the document date"),
        ("expiry_date", "the expiry date"),
    ] {
        let values = json!({ "old": rule(2, from), "new": null });
        let was = format!("2 years from {said} (R.A. 1)");
        assert_eq!(
            told("document_type.retention_changed", &values, &names).changes,
            [changed("Kept", Some(&was), None)]
        );
    }
}

#[test]
fn what_is_asked_for_and_which_checklists_there_are_is_one_plain_sentence() {
    let (names, _) = names();
    let asked =
        json!({ "request_id": "x", "type": "Permit", "user_id": 1, "due_on": "2027-01-31" });
    let anytime = json!({ "request_id": "x", "type": "Permit", "user_id": 2, "due_on": null });
    let list = |name: &str, types: &str| json!({ "name": name, "types": types });
    for of in ["contact", "project"] {
        let did = |action: &str, values: &Value| told(&format!("{of}.{action}"), values, &names);
        for (action, values, sentence) in [
            (
                "document_requested",
                &asked,
                "asked Jose for its “Permit”, needed by Jan 31, 2027",
            ),
            (
                "document_requested",
                &anytime,
                "asked Pia (no longer in the company) for its “Permit”",
            ),
            ("document_requested", &Value::Null, "asked for a Document"),
            (
                "request_cancelled",
                &asked,
                "cancelled the request to Jose for its “Permit”",
            ),
            (
                "request_cancelled",
                &Value::Null,
                "cancelled the request for a Document",
            ),
        ] {
            assert_eq!(did(action, values).did, sentence);
        }
        let given = json!({ "old": { "checklist": null }, "new": { "checklist": "Supplier" } });
        let given = did("checklist_changed", &given);
        assert_eq!(given.did, "changed its checklist");
        assert_eq!(
            given.changes,
            [changed("Checklist", None, Some("Supplier"))]
        );
    }
    assert_eq!(
        said("document.request_filled", json!({ "request_id": "x" })),
        "Maria filled a request with it"
    );
    let added = json!({ "old": null, "new": list("Supplier", "Permit, Contract") });
    let added = told("checklist.added", &added, &names);
    assert_eq!(added.did, "added the checklist “Supplier”");
    assert_eq!(
        added.changes,
        [changed("Document types", None, Some("Permit, Contract"))]
    );
    let to = json!({ "old": list("Supplier", "Permit"), "new": list("Vendor", "Permit") });
    let to = told("checklist.changed", &to, &names);
    assert_eq!(to.did, "changed the checklist “Supplier”");
    assert_eq!(
        to.changes,
        [changed("Name", Some("Supplier"), Some("Vendor"))]
    );
    let gone = json!({ "old": list("Vendor", "Permit"), "new": null });
    assert_eq!(
        said("checklist.deleted", gone),
        "Maria deleted the checklist “Vendor”"
    );
    assert_eq!(
        said("checklist.deleted", Value::Null),
        "Maria deleted a checklist"
    );
}

#[test]
fn a_folder_the_reader_cannot_open_is_left_out_and_nothing_says_so() {
    let (names, [contracts, finance, hidden]) = names();
    let did = |action: &str, values: Value| told(action, &values, &names).did;
    let moved = |from: Ulid, to: Ulid| json!({ "old_folder_id": from, "new_folder_id": to });
    assert_eq!(
        did("document.moved", moved(contracts, finance)),
        "moved it from Contracts to Finance / 2026"
    );
    assert_eq!(
        did("document.moved", moved(hidden, finance)),
        "moved it to Finance / 2026"
    );
    assert_eq!(did("document.moved", moved(hidden, hidden)), "moved it");
    assert_eq!(
        did("document.filed", json!({ "folder_id": contracts })),
        "filed it in Contracts"
    );
    assert_eq!(
        did("document.filed", json!({ "folder_id": hidden })),
        "filed it"
    );
    // A move to the top is not a move somewhere the reader cannot see.
    let parents = |old: Value, new: Value| json!({ "old_parent_id": old, "new_parent_id": new });
    assert_eq!(
        did("folder.moved", parents(json!(contracts), Value::Null)),
        "moved it from Contracts to the top"
    );
    assert_eq!(
        did("folder.moved", parents(json!(hidden), json!(finance))),
        "moved it to Finance / 2026"
    );
    assert_eq!(
        did(
            "folder.created",
            json!({ "name": "Leases", "parent_id": hidden })
        ),
        "created it as Leases"
    );
    let import = json!({ "import_id": str::ulid(), "files": 1200, "folders": 3 });
    assert_eq!(
        did("import.started", import.clone()),
        "started to import 1,200 files into it"
    );
    assert_eq!(
        told("import.started", &import, &names).notes,
        ["Folders made for them: 3"]
    );
    assert_eq!(
        did("import.started", json!({ "files": 1, "folders": 0 })),
        "started to import 1 file into it"
    );
    let stopped = json!({ "import_id": str::ulid(), "not_sent": 7 });
    assert_eq!(
        did("import.stopped", stopped.clone()),
        "stopped an import into it"
    );
    assert_eq!(
        told("import.stopped", &stopped, &names).notes,
        ["Files not sent: 7"]
    );
    let suggested =
        json!({ "sensitivity": "internal", "old_folder_id": contracts, "new_folder_id": hidden });
    assert_eq!(
        did("sensitivity.suggested_folder_changed", suggested),
        "changed the Folder suggested for Internal from Contracts"
    );
    let default = json!({ "name": "Permit", "old_folder_id": contracts, "new_folder_id": hidden });
    assert_eq!(
        did("document_type.default_folder_changed", default),
        "changed the default Folder of the Document type Permit from Contracts"
    );
    // Nor does an id slip through anywhere.
    for (action, _) in ACTIONS {
        let values = json!({
            "folder_id": hidden, "old_folder_id": hidden, "new_folder_id": hidden,
            "parent_id": hidden, "old_parent_id": hidden, "new_parent_id": hidden,
            "document_id": hidden, "field_id": hidden, "type_id": hidden, "about": hidden,
            "old": { "type_id": hidden, "role_id": hidden }, "new": { "type_id": hidden },
        });
        let told = format!("{:?}", told(action, &values, &names));
        assert!(!told.contains(&hidden.to_string()), "{action}: {told}");
    }
}

#[test]
fn who_can_open_a_folder_is_said_by_name() {
    let (names, _) = names();
    let grant = |grantee: Value, old: Option<&str>, new: Option<&str>| {
        told(
            "folder.grant_changed",
            &json!({ "grantee": grantee, "old": old, "new": new }),
            &names,
        )
        .did
    };
    let staff = json!({ "role_id": str::ulid(), "name": "Staff" });
    assert_eq!(
        grant(staff.clone(), None, Some("view")),
        "gave everyone with the role Staff View on it"
    );
    assert_eq!(
        grant(json!({ "user_id": 1 }), Some("view"), Some("manage")),
        "changed what Jose has on it from View to Manage"
    );
    assert_eq!(
        grant(json!({ "user_id": 2 }), Some("contribute"), None),
        "took Contribute on it from Pia (no longer in the company)"
    );
    assert_eq!(
        grant(json!({ "user_id": 3 }), None, Some("view")),
        "gave Someone who has left View on it"
    );
    let did = |action: &str, values: Value| told(action, &values, &names).did;
    let turned = |on: bool| json!({ "old": !on, "new": on });
    for (action, values, sentence) in [
        (
            "folder.grant_changed",
            Value::Null,
            "changed who can open it",
        ),
        (
            "folder.restricted_changed",
            turned(true),
            "marked it Restricted",
        ),
        (
            "folder.restricted_changed",
            turned(false),
            "removed its Restricted mark",
        ),
        (
            "folder.restricted_changed",
            Value::Null,
            "changed whether it is Restricted",
        ),
        (
            "folder.confidential_changed",
            turned(true),
            "marked it Confidential",
        ),
        (
            "folder.confidential_changed",
            turned(false),
            "removed its Confidential mark",
        ),
        (
            "folder.confidential_changed",
            Value::Null,
            "changed whether it is Confidential",
        ),
        (
            "folder.renamed",
            json!({ "old": "A", "new": "B" }),
            "renamed it from A to B",
        ),
        ("folder.deleted", json!({ "name": "A" }), "deleted it"),
        (
            "folder.admin_added_themselves",
            json!({ "old": null, "new": "view" }),
            "added themselves as an admin, with View",
        ),
        (
            "member.role_changed",
            json!({ "user_id": 1, "old": { "name": "Staff" }, "new": { "name": "Admin" } }),
            "changed the role of Jose from Staff to Admin",
        ),
        (
            "member.two_step_reset",
            json!({ "user_id": 1 }),
            "reset the two-step sign-in of Jose",
        ),
        // Our export of all their records (W7.3, D-181).
        (
            "company.corrected",
            json!({ "old": { "legal_name": "Acme" }, "new": { "legal_name": "Acme Inc." }, "reason": "A slip" }),
            "corrected the company’s record",
        ),
        (
            "company.passwords_allowed",
            json!({ "old": { "provider": "google", "organisation": "a.test" }, "user_id": 1, "reason": "Moved" }),
            "let everyone sign in with a password again, as Jose asked",
        ),
        (
            "company.exported",
            json!({ "user_id": 1, "reason": "Leaving" }),
            "exported every record of the company, as Jose asked",
        ),
        (
            "company.exported",
            Value::Null,
            "exported every record of the company",
        ),
        // Their own (W9.6, D-212).
        (
            "company.export_asked",
            Value::Null,
            "asked for an export of every record of the company",
        ),
        (
            "company.export_downloaded",
            Value::Null,
            "downloaded the export of every record of the company",
        ),
        // What a person asked for (W11.4, D-215).
        (
            "personal_data.exported",
            Value::Null,
            "downloaded a report of what the company holds about a person",
        ),
        // The reports that can be taken away (W10.7, D-232).
        (
            "report.exported",
            json!({ "report": "types" }),
            "downloaded the report on Documents by type",
        ),
        (
            "report.exported",
            json!({ "report": "expiring" }),
            "downloaded the report on what expires",
        ),
        (
            "report.exported",
            json!({ "report": "inbox" }),
            "downloaded the report on what waits in the Inbox",
        ),
        (
            "report.exported",
            json!({ "report": "missing" }),
            "downloaded the report on missing Documents",
        ),
        ("report.exported", Value::Null, "downloaded a report"),
        (
            "activity.details_erased",
            json!({ "entries": 1200 }),
            "erased the details of 1,200 entries of this log",
        ),
        (
            "activity.details_erased",
            json!({ "entries": 1 }),
            "erased the details of 1 entry of this log",
        ),
        // People and roles (W7.1, D-165).
        (
            "member.deactivated",
            json!({ "user_id": 1, "role": "Staff" }),
            "deactivated Jose (Staff)",
        ),
        ("member.deactivated", Value::Null, "deactivated someone"),
        (
            "member.reactivated",
            json!({ "user_id": 1, "role": "Staff" }),
            "reactivated Jose (Staff)",
        ),
        ("member.reactivated", Value::Null, "reactivated someone"),
        (
            "role.created",
            json!({ "name": "Clerk", "abilities": ["use"] }),
            "added the role Clerk",
        ),
        ("role.created", Value::Null, "added a role"),
        (
            "role.deleted",
            json!({ "name": "Clerk", "abilities": ["use"] }),
            "deleted the role Clerk",
        ),
        ("role.deleted", Value::Null, "deleted a role"),
        (
            "role.renamed",
            json!({ "old": "Viewer", "new": "Guest" }),
            "renamed the role Viewer to Guest",
        ),
        ("role.renamed", Value::Null, "renamed a role"),
        (
            "company.restored_from_backup",
            json!({ "to": "2026-12-26T20:05:00Z", "reason": "A disk failed", "entries": 9, "lost": 0 }),
            "was restored from a backup of Dec 27, 2026, 04:05, and what happened after it is not here",
        ),
        (
            "company.restored_from_backup",
            Value::Null,
            "was restored from a backup, and what happened after it is not here",
        ),
        (
            "company.fingerprint_emails_changed",
            json!({ "old": false, "new": true }),
            "turned on the weekly email with this log’s fingerprint",
        ),
        (
            "company.fingerprint_emails_changed",
            json!({ "old": true, "new": false }),
            "turned off the weekly email with this log’s fingerprint",
        ),
        (
            "company.fingerprint_emails_changed",
            Value::Null,
            "changed the weekly email with this log’s fingerprint",
        ),
        (
            "company.idle_time_changed",
            json!({ "old": 60, "new": 15 }),
            "changed how long people may be idle before they are signed out",
        ),
        (
            "company.sign_in_changed",
            json!({ "old": null, "new": { "provider": "google", "organisation": "a.test" } }),
            "changed how everyone signs in",
        ),
        (
            "company.sharing_changed",
            json!({ "old": "nobody", "new": "manage" }),
            "changed who may share Documents outside the company",
        ),
        (
            "company.share_links_ended",
            json!({ "links": 1 }),
            "ended the one share link, because the records were restored from a backup",
        ),
        (
            "company.share_links_ended",
            json!({ "links": 3 }),
            "ended all 3 share links, because the records were restored from a backup",
        ),
        // Scans by email (W10.4, D-256).
        (
            "company.mail_address_made",
            json!({ "again": false }),
            "gave the company an address to which scans can be sent by email",
        ),
        (
            "company.mail_address_made",
            json!({ "again": true }),
            "gave the company another address for scans, and the old one stopped",
        ),
        (
            "company.mail_address_ended",
            json!({}),
            "stopped the company’s address for scans",
        ),
        (
            "upload.sender_removed",
            json!({ "email": "copier@reyes.ph", "person_id": 1 }),
            "removed copier@reyes.ph from who may send files by email",
        ),
        // Its details were erased.
        (
            "upload.sender_removed",
            Value::Null,
            "removed a sender from who may send files by email",
        ),
        // AI help (W14.1, D-259).
        (
            "company.ai_switched",
            json!({ "on": true }),
            "turned AI help on for the company",
        ),
        (
            "company.ai_switched",
            json!({ "on": false }),
            "turned AI help off for the company",
        ),
        (
            "version.sent_to_ai",
            json!({ "number": 2, "feature": "details", "pages": 1 }),
            "sent the text of page 1 of v2 to AI, to find its details",
        ),
        (
            "version.sent_to_ai",
            json!({ "number": 2, "feature": "facts", "pages": 14 }),
            "sent the text of pages 1 to 14 of v2 to AI, to find its Facts",
        ),
        // Upload links (W12.3, D-254).
        (
            "company.upload_links_changed",
            json!({ "on": true }),
            "let people make links through which someone outside sends files",
        ),
        (
            "company.upload_links_changed",
            json!({ "on": false }),
            "stopped upload links for the whole company",
        ),
        (
            "company.upload_links_ended",
            json!({ "links": 1 }),
            "ended the one upload link, because the records were restored from a backup",
        ),
        (
            "company.upload_links_ended",
            json!({ "links": 3 }),
            "ended all 3 upload links, because the records were restored from a backup",
        ),
        // Our staff, let in (W9.1, D-234).
        (
            "support.asked",
            json!({ "emergency": false, "ticket": "T-1", "reason": "Why", "hours": 4, "downloads": false }),
            "asked to look at records here for 4 hours",
        ),
        (
            "support.asked",
            json!({ "emergency": false, "hours": 1, "downloads": true }),
            "asked to look at records here for 1 hour, and to download",
        ),
        (
            "support.asked",
            json!({ "emergency": true, "hours": 1 }),
            "asked to be let in without an admin, as an emergency",
        ),
        (
            "support.approved",
            json!({ "user_id": 9, "hours": 2, "downloads": false, "folders": [] }),
            "let Recordant Support – Sam Cruz in for 2 hours",
        ),
        (
            "support.refused",
            json!({ "user_id": 9 }),
            "did not let Recordant Support – Sam Cruz in",
        ),
        (
            "support.withdrawn",
            Value::Null,
            "no longer asks to be let in",
        ),
        (
            "support.emergency",
            json!({ "user_id": 9, "ticket": "T-1", "reason": "Why" }),
            "let Recordant Support – Sam Cruz in for 1 hour without an admin, as an emergency",
        ),
        (
            "support.ended",
            json!({ "user_id": 9 }),
            "ended the access of Recordant Support – Sam Cruz",
        ),
        (
            "support.opened",
            json!({ "page": "folders" }),
            "opened the Folders page as support",
        ),
        (
            "support.opened",
            json!({ "page": "search" }),
            "opened the Search page as support",
        ),
        (
            "support.opened",
            json!({ "page": "searched" }),
            "searched as support",
        ),
        (
            "support.opened",
            json!({ "page": "contacts" }),
            "opened the Contacts page as support",
        ),
        (
            "support.opened",
            json!({ "page": "projects" }),
            "opened the Projects page as support",
        ),
        (
            "support.opened",
            json!({ "page": "document" }),
            "opened the page of a Document as support",
        ),
        (
            "support.opened",
            json!({ "page": "download" }),
            "asked for a file as support",
        ),
        (
            "support.opened",
            json!({ "page": "contact" }),
            "opened the page of a Contact as support",
        ),
        (
            "support.opened",
            json!({ "page": "project" }),
            "opened the page of a Project as support",
        ),
        (
            "support.opened",
            json!({ "page": "facts" }),
            "opened a page of Facts as support",
        ),
    ] {
        assert_eq!(did(action, values), sentence);
    }
}

#[test]
fn notes_follow_the_sentence() {
    let notes = |action: &str, values: Value| told(action, &values, &names().0).notes;
    for (lost, said) in [
        (1, "At least 1 entry of this log went with it."),
        (4, "At least 4 entries of this log went with it."),
    ] {
        assert_eq!(
            notes(
                "company.restored_from_backup",
                json!({ "reason": "A disk failed", "lost": lost })
            ),
            [said, "Reason: A disk failed"]
        );
    }
    assert_eq!(
        notes(
            "version.withdrawn",
            json!({ "reason": "Wrong page", "note": "See Ana" })
        ),
        ["Reason: Wrong page", "Note: See Ana"]
    );
    assert_eq!(
        notes(
            "version.approval_rejected",
            json!({ "reason": "Page 3 is missing" })
        ),
        ["Reason: Page 3 is missing"]
    );
    assert_eq!(
        notes(
            "support.asked",
            json!({ "ticket": "T-1", "reason": "A lease does not open." })
        ),
        ["Ticket T-1.", "Reason: A lease does not open."]
    );
    // One the reader may not know of is left out, and nothing says so.
    let (_, [contracts, _, closed]) = names();
    assert!(
        notes("support.approved", json!({ "folders": [closed] })).is_empty(),
        "{contracts}"
    );
    assert!(
        notes(
            "version.marked_official",
            json!({ "old": "draft", "note": null })
        )
        .is_empty()
    );
    assert_eq!(
        notes(
            "document.permanently_deleted",
            json!({ "category": "erasure", "reason": "Asked" })
        ),
        ["Category: Data-subject erasure", "Reason: Asked"]
    );
    let from = |ip| {
        tell(
            &Telling {
                action: "document.viewed",
                by: &Who::System,
                number: Some(1),
                ip,
                device: Some("Chrome on Windows"),
                subject: None,
                related: None,
                values: &Value::Null,
            },
            &Names::default(),
        )
        .notes
    };
    assert_eq!(
        from(Some("203.0.113.7")),
        ["Chrome on Windows · 203.0.113.7"]
    );
    assert_eq!(from(None), ["Chrome on Windows"]);
    let export = json!({ "rows": 1204, "person": 2, "kind": "people", "about": str::ulid(), "from": "2026-12-01", "to": "2026-12-22" });
    assert_eq!(
        said("activity.exported", export.clone()),
        "Maria exported the Activity log (1,204 entries)"
    );
    assert_eq!(
        notes("activity.exported", export),
        [
            "Person: Pia (no longer in the company)",
            "Kind: People and roles",
            "Only about one record",
            "From: Dec 1, 2026",
            "To: Dec 22, 2026",
        ]
    );
    assert_eq!(
        said("activity.exported", json!({ "rows": 1 })),
        "Maria exported the Activity log (1 entry)"
    );
}

#[test]
fn a_change_shows_the_old_and_new_values_each_in_words() {
    let change = |action: &str, values: Value| told(action, &values, &Names::default()).changes;
    assert_eq!(
        change(
            "document.details_changed",
            json!({
                "old": { "title": "2026-01-01", "amount": null, "sensitivity": "internal", "type_id": "X", "details": { "F": "2026-03-01", "G": true } },
                "new": { "title": "Lease", "amount": { "amount": "-1234567.5", "currency": "PHP" }, "sensitivity": "sensitive_personal", "type_id": "Y", "details": { "F": null, "G": false } },
                "labels": { "F": "Due date" },
            })
        ),
        [
            changed("Title", Some("2026-01-01"), Some("Lease")),
            changed("Amount", None, Some("PHP -1,234,567.50")),
            changed(
                "Sensitivity label",
                Some("Internal"),
                Some("Sensitive personal information")
            ),
            changed("Due date", Some("Mar 1, 2026"), None),
            changed("A field", Some("Yes"), Some("No")),
        ]
    );
    assert_eq!(
        change(
            "version.labels_changed",
            json!({
                "old": { "revision_label": null, "issue_status": "As-Built" },
                "new": { "revision_label": "Rev B", "issue_status": "As-Built" },
            })
        ),
        [changed("Revision label", None, Some("Rev B"))]
    );
    assert_eq!(
        change(
            "document.details_changed",
            json!({ "old": { "paper_original": null, "document_date": "2026-01-02" }, "new": { "paper_original": "kept", "document_date": "2026-01-02" } })
        ),
        [changed("Paper original", None, Some("We keep it"))]
    );
    assert_eq!(
        change(
            "document_type.changed",
            json!({
                "old": { "name": "Permit", "aliases": [], "default_file_as": "draft", "usually_expires": false, "default_sensitivity": null },
                "new": { "name": "Permit", "aliases": ["Licence", "License"], "default_file_as": "official", "usually_expires": true, "default_sensitivity": "public" },
            })
        ),
        [
            changed("Aliases", None, Some("Licence, License")),
            changed("Usually filed as", Some("Draft"), Some("Official")),
            changed("Usual sensitivity label", None, Some("Public")),
            changed("Usually expires", Some("No"), Some("Yes")),
        ]
    );
    assert_eq!(
        change(
            "document_type.field_changed",
            json!({ "old": { "label": "Kind", "options": ["A"] }, "new": { "label": "Class", "options": ["A", "B"] } })
        ),
        [
            changed("Label", Some("Kind"), Some("Class")),
            changed("Options", Some("A"), Some("A, B"))
        ]
    );
    assert_eq!(
        change(
            "document_type.fact_changed",
            json!({
                "old": { "name": "Area", "value_kind": "Text", "unit": null, "several": false },
                "new": { "name": "Floor area", "value_kind": "Number", "unit": "sq m", "several": true },
            })
        ),
        [
            changed("Name", Some("Area"), Some("Floor area")),
            changed("Kind of value", Some("Text"), Some("Number")),
            changed("Unit", None, Some("sq m")),
            changed("Several true at once", Some("No"), Some("Yes")),
        ]
    );
    assert_eq!(
        change(
            "document_type.fields_reordered",
            json!({ "old": ["A", "B"], "new": ["B", "A"] })
        ),
        [changed("Order", Some("A, B"), Some("B, A"))]
    );
    assert!(change("document.details_changed", Value::Null).is_empty());
}

/// W14.12: what was done to a Fact says what it said, and since when.
#[test]
fn what_happens_to_a_fact_is_one_plain_sentence() {
    let did = |action: &str, values: &Value, related: Option<&str>| {
        tell(
            &Telling {
                action,
                by: &Who::System,
                number: Some(2),
                ip: None,
                device: None,
                subject: None,
                related,
                values,
            },
            &Names::default(),
        )
        .did
    };
    let rent = json!({
        "number": 2, "fact_id": "01", "to": "contact", "other_id": "02", "name": "Monthly rent",
        "value": { "amount": "55000.00", "currency": "PHP" }, "from": "2025-06-01", "until": null, "page": 3,
    });
    for (action, done, which) in [
        ("version.fact_recorded", "recorded", ""),
        ("version.fact_restated", "recorded again", ""),
        ("version.fact_ended", "ended", ""),
        ("version.fact_corrected", "corrected", "which said "),
        ("version.fact_retracted", "took back", ""),
    ] {
        assert_eq!(
            did(action, &rent, Some("Ang Realty")),
            format!(
                "{done} the Fact “Monthly rent” of Ang Realty, {which}PHP 55,000.00 from Jun 1, 2025, on page 3 of v2"
            )
        );
        // It was erased, or its Contact is not the reader's to know.
        assert_eq!(
            did(action, &Value::Null, None),
            format!("{done} a Fact in v2")
        );
    }
    // From what AI proposed, or refused of it (W14.15): that says no value.
    let mut proposed = rent.clone();
    proposed["proposed"] = json!(true);
    assert_eq!(
        did("version.fact_recorded", &proposed, Some("Ang Realty")),
        "recorded the Fact “Monthly rent” of Ang Realty, PHP 55,000.00 from Jun 1, 2025, on page 3 of v2, from what AI proposed"
    );
    let refused = json!({ "number": 2, "name": "Tenant", "page": 3 });
    assert_eq!(
        did("version.fact_refused", &refused, None),
        "refused the Fact “Tenant” that AI proposed from page 3 of v2"
    );
    assert_eq!(
        did("version.fact_refused", &Value::Null, None),
        "refused the Fact that AI proposed from v2"
    );
    let owner = json!({ "name": "Owner", "value": "R. Ang", "from": null, "until": "2025-05-31", "page": null });
    assert_eq!(
        did("version.fact_recorded", &owner, None),
        "recorded the Fact “Owner”, R. Ang until May 31, 2025, on v2"
    );
    assert_eq!(did("facts.viewed", &json!({}), None), "looked at its Facts");
}

/// W13.1: an industry pack is named as it was then.
#[test]
fn an_industry_pack_is_named() {
    let on = || json!({ "name": "Accounting firms", "number": 2 });
    for (action, values, sentence) in [
        (
            "pack.switched_on",
            on(),
            "Maria switched on the industry pack “Accounting firms”",
        ),
        (
            "pack.updated",
            on(),
            "Maria looked at what is new in the industry pack “Accounting firms”, and took what they chose",
        ),
        (
            "pack.switched_off",
            on(),
            "Maria switched off the industry pack “Accounting firms”",
        ),
        (
            "pack.switched_off",
            Value::Null,
            "Maria switched off an industry pack",
        ),
    ] {
        assert_eq!(said(action, values), sentence);
    }
}

/// W11.3: a disposal says how many went, and when nobody else looked at it.
#[test]
fn a_disposal_says_how_many_went() {
    for (action, values, sentence) in [
        ("disposal.prepared", json!({}), "Maria prepared a disposal"),
        (
            "disposal.cancelled",
            json!({}),
            "Maria cancelled a disposal",
        ),
        (
            "disposal.done",
            json!({ "documents": 1, "alone": true }),
            "Maria approved the disposal of 1 Document, with no other admin who could",
        ),
        (
            "disposal.done",
            json!({ "documents": 12, "alone": false }),
            "Maria approved the disposal of 12 Documents",
        ),
        (
            "disposal.done",
            Value::Null,
            "Maria approved the disposal of Documents",
        ),
    ] {
        assert_eq!(said(action, values), sentence);
    }
}

/// W11.2: a legal hold is named with what it is on, and that only to an admin
/// who can open it.
#[test]
fn a_legal_hold_says_what_it_is_on() {
    let (names, [contracts, _, hidden]) = names();
    let did = |action: &str, on: Value, related: Option<&str>| {
        let mut values = json!({ "name": "Cruz case", "reason": "They sued us" });
        if let (Some(values), Some(on)) = (values.as_object_mut(), on.as_object()) {
            values.extend(on.clone());
        }
        let said = tell(
            &Telling {
                action,
                by: &Who::System,
                number: None,
                ip: None,
                device: None,
                subject: None,
                related,
                values: &values,
            },
            &names,
        );
        said.did
    };
    let on = |what: &str, id: Ulid| json!({ "on": what, "other_id": id });
    for (what, related, named, unnamed) in [
        ("document", Some("Lease"), "Lease", "a Document"),
        (
            "contact",
            Some("Ang Realty"),
            "everything of Ang Realty",
            "everything of a Contact",
        ),
        (
            "project",
            Some("Unit 3B"),
            "everything of Unit 3B",
            "everything of a Project",
        ),
    ] {
        for (related, named) in [(related, named), (None, unnamed)] {
            assert_eq!(
                did("hold.placed", on(what, contracts), related),
                format!("placed the legal hold “Cruz case” on {named}")
            );
            assert_eq!(
                did("hold.extended", on(what, contracts), related),
                format!("put {named} on the legal hold “Cruz case”")
            );
        }
    }
    for (folder, named) in [(contracts, "the Folder Contracts"), (hidden, "a Folder")] {
        assert_eq!(
            did("hold.placed", on("folder", folder), None),
            format!("placed the legal hold “Cruz case” on {named}")
        );
    }
    assert_eq!(
        did("hold.released", Value::Null, None),
        "released the legal hold “Cruz case”"
    );
}

#[test]
fn who_did_it_is_a_member_someone_who_left_or_recordant_itself() {
    assert_eq!(
        [
            Who::Member("Ana".to_owned()).words(),
            Who::Former("Ana".to_owned()).words(),
            Who::Left.words(),
            Who::System.words(),
        ],
        [
            "Ana",
            "Ana (no longer in the company)",
            "Someone who has left",
            "Recordant"
        ]
    );
}

/// A related Document is named by its title, from the side of the one the
/// entry is about (W9.2, D-166).
#[laravel::test]
fn a_related_document_reads_from_its_own_side() {
    let did = |action, values: &Value, related| {
        tell(
            &Telling {
                action,
                by: &Who::System,
                number: None,
                ip: None,
                device: None,
                subject: None,
                related,
                values,
            },
            &Names::default(),
        )
        .did
    };
    let values = |relation: &str| json!({ "relation": relation, "other_id": str::ulid() });
    for (relation, words) in [
        ("amends", "amends"),
        ("amended_by", "is amended by"),
        ("replaces", "replaces"),
        ("replaced_by", "is replaced by"),
        ("attachment_of", "is an attachment of"),
        ("has_attachment", "has the attachment"),
    ] {
        assert_eq!(
            did("document.related", &values(relation), Some("Lease")),
            format!("added that it {words} “Lease”")
        );
        assert_eq!(
            did("document.unrelated", &values(relation), Some("Lease")),
            format!("removed that it {words} “Lease”")
        );
    }
    // Never a key, whatever is missing.
    assert_eq!(
        did("document.related", &values("amends"), None),
        "added a related Document"
    );
    // The same file, filed again (W3.8): in what, only for who can open it.
    let again = |related| did("document.same_file_filed", &Value::Null, related);
    assert_eq!(
        again(Some("Lease")),
        "filed the same file again, in “Lease”"
    );
    assert_eq!(again(None), "filed the same file again");
    assert_eq!(
        did("document.put_aside", &json!({ "why": "same_file" }), None),
        "took it out of the Inbox, as the same file was in Recordant already"
    );
    // One nobody needs (W3.7).
    assert_eq!(
        did("document.put_aside", &json!({ "why": "not_needed" }), None),
        "took it out of the Inbox, as it is not needed"
    );
    assert_eq!(
        did("document.put_back", &Value::Null, None),
        "put it back in the Inbox"
    );
    for (action, values, said) in [
        (
            "document.inbox_deleted",
            json!({ "title": "Blurred scan.pdf" }),
            "Blurred scan.pdf was deleted for good, 30 days after it was taken out of the Inbox",
        ),
        (
            "document.inbox_deleted",
            Value::Null,
            "A file was deleted for good, 30 days after it was taken out of the Inbox",
        ),
        // A scan with several papers (W14.4).
        (
            "document.split",
            json!({ "parts": ["1-4", "6-8", "10"] }),
            "split it into 3 Documents. The scan is kept",
        ),
        (
            "document.inbox_deleted",
            json!({ "title": "Monday.pdf", "why": "split" }),
            "Monday.pdf, which had been split, was deleted for good",
        ),
        (
            "document.inbox_deleted",
            json!({ "title": null, "why": "split" }),
            "A scan, which had been split, was deleted for good",
        ),
        (
            "upload.cleared",
            json!({ "filename": "Invoice.pdf" }),
            "Invoice.pdf was deleted, 30 days after it was refused",
        ),
        (
            "upload.cleared",
            Value::Null,
            "A file was deleted, 30 days after it was refused",
        ),
    ] {
        assert_eq!(did(action, &values, None), said);
    }
    // A template (W14.10), too.
    let values = json!({ "filename": "Offer.docx", "other_id": "01" });
    let made = |related| did("document.uploaded", &values, related);
    assert_eq!(
        made(Some("Offer letter")),
        "made Offer.docx from the template “Offer letter”"
    );
    assert_eq!(made(None), "made Offer.docx from a template");
}

/// Links (W6.3): what it was linked to is named by the reader's own list.
#[laravel::test]
fn a_link_says_its_type_and_what_it_points_to() {
    let did = |action: &str, values: &Value, related: Option<&str>| {
        tell(
            &Telling {
                action,
                by: &Who::System,
                number: None,
                ip: None,
                device: None,
                subject: None,
                related,
                values,
            },
            &Names::default(),
        )
        .did
    };
    let values = json!({ "link_type": "Contract of", "to": "contact", "other_id": "01" });
    for (action, done) in [
        ("document.linked", "added"),
        ("document.unlinked", "removed"),
    ] {
        assert_eq!(
            did(action, &values, Some("Ang Realty")),
            format!("{done} the Link “Contract of” to Ang Realty")
        );
        // Never a key, whatever is missing.
        assert_eq!(
            did(action, &values, None),
            format!("{done} the Link “Contract of”")
        );
        // Its payload was blanked.
        assert_eq!(did(action, &Value::Null, None), format!("{done} a Link"));
    }
    let named = json!({ "name": "Contract of" });
    for (action, sentence) in [
        ("link_type.added", "added the Link type Contract of"),
        ("link_type.retired", "retired the Link type Contract of"),
        (
            "link_type.restored",
            "brought back the Link type Contract of",
        ),
    ] {
        assert_eq!(did(action, &named, None), sentence);
    }
    let renamed = json!({ "old": "Contract of", "new": "Lease of" });
    assert_eq!(
        did("link_type.renamed", &renamed, None),
        "renamed the Link type Contract of to Lease of"
    );
    assert_eq!(
        did("link_type.renamed", &Value::Null, None),
        "renamed a Link type"
    );
}

/// Those outside the company are named as that (W12.2, D-250), and by nothing
/// when nobody knows them any more.
#[test]
fn someone_outside_is_named_as_such() {
    let nina = str::ulid();
    let names = Names {
        outside: [(nina, "Nina".to_owned())].into(),
        ..Names::default()
    };
    let who = json!({ "outside_id": nina });
    let opened = |old: Value, new: Value| {
        (
            "folder.outside_changed",
            json!({ "outside_id": nina, "old": old, "new": new }),
        )
    };
    for ((action, values), expected) in [
        (
            ("portal.invited", who.clone()),
            "Maria invited Nina (outside the company) to the client portal",
        ),
        (
            ("portal.invited_again", who.clone()),
            "Maria sent Nina (outside the company) a new link to the client portal",
        ),
        (
            ("portal.joined", who.clone()),
            "Maria accepted the invitation to the client portal",
        ),
        (
            ("portal.ended", who.clone()),
            "Maria ended the portal access of Nina (outside the company)",
        ),
        (
            ("portal.ended", json!({ "outside_id": str::ulid() })),
            "Maria ended the portal access of someone outside the company",
        ),
        (
            ("portal.all_ended", json!({ "people": 1 })),
            "Maria ended the portal access of one person, because the records were restored from a backup",
        ),
        (
            ("portal.all_ended", json!({ "people": 4 })),
            "Maria ended the portal access of all 4 people outside the company, because the records were restored from a backup",
        ),
        (
            opened(Value::Null, json!(true)),
            "Maria opened it to Nina (outside the company), to look at and to download",
        ),
        (
            opened(Value::Null, json!(false)),
            "Maria opened it to Nina (outside the company), to look at only",
        ),
        (
            opened(json!(false), json!(true)),
            "Maria let Nina (outside the company) download from it",
        ),
        (
            opened(json!(true), json!(false)),
            "Maria stopped Nina (outside the company) downloading from it",
        ),
        (
            opened(json!(true), Value::Null),
            "Maria closed it to Nina (outside the company)",
        ),
        (
            (
                "contact.document_requested",
                json!({ "outside_id": nina, "type": "Permit", "due_on": "2027-01-31" }),
            ),
            "Maria asked Nina (outside the company) for its “Permit”, needed by Jan 31, 2027",
        ),
        (
            (
                "contact.request_cancelled",
                json!({ "outside_id": nina, "type": "Permit" }),
            ),
            "Maria cancelled the request to Nina (outside the company) for its “Permit”",
        ),
    ] {
        let told = told(action, &values, &names);
        let who = told.who.as_deref().unwrap_or_default();
        assert_eq!(format!("{who} {}", told.did), expected, "{action}");
    }
}

/// Whoever sends through an upload link has no account: the entry is by
/// nobody, and says whom the link was for (W12.3, D-254).
#[test]
fn whoever_sends_through_a_link_is_named_as_outside() {
    let ana = str::ulid();
    let names = Names {
        outside: [(ana, "Ana Reyes".to_owned())].into(),
        ..Names::default()
    };
    let telling = |action: &str, values: Value, by: Who| {
        let told = tell(
            &Telling {
                action,
                by: &by,
                number: None,
                ip: None,
                device: None,
                subject: None,
                related: None,
                values: &values,
            },
            &names,
        );
        let mut said = vec![format!("{} {}", told.who.unwrap_or_default(), told.did)];
        said.extend(told.notes);
        said.join(" | ")
    };
    let maria = || Who::Member("Maria".to_owned());
    let link = json!({ "link_id": ana });
    for (action, values, by, expected) in [
        (
            "upload.link_made",
            json!({ "link_id": ana, "needed": "Bank statements", "files": 5, "megabytes": 50, "days": 7 }),
            maria(),
            "Maria made a link through which Ana Reyes (outside the company) can send files | Asked for: Bank statements | Up to 5 files of 50 MB, for 7 days",
        ),
        (
            "upload.link_made",
            json!({ "link_id": ana, "files": 1, "megabytes": 10, "days": 1 }),
            maria(),
            "Maria made a link through which Ana Reyes (outside the company) can send files | Up to 1 file of 10 MB, for 1 day",
        ),
        // Its details were erased.
        (
            "upload.link_made",
            Value::Null,
            maria(),
            "Maria made a link through which someone outside the company can send files",
        ),
        (
            "upload.link_used",
            link.clone(),
            Who::System,
            "Ana Reyes (outside the company) began to send files through an upload link",
        ),
        (
            "upload.link_ended",
            link.clone(),
            Who::System,
            "Ana Reyes (outside the company) was done sending files, which ended the upload link",
        ),
        (
            "upload.link_ended",
            link,
            maria(),
            "Maria ended the upload link for Ana Reyes (outside the company)",
        ),
        (
            "document.uploaded",
            json!({ "link_id": ana, "filename": "a.pdf" }),
            Who::System,
            "Ana Reyes (outside the company) uploaded a.pdf",
        ),
        (
            "document.uploaded",
            json!({ "link_id": str::ulid(), "filename": "a.pdf" }),
            Who::System,
            "Someone outside the company uploaded a.pdf",
        ),
    ] {
        assert_eq!(telling(action, values, by), expected, "{action}");
    }
}

/// A copier has no account either: the entry says from which address a file
/// came, and what became of an email is an admin's doing or ours (W10.4).
#[test]
fn whoever_sends_by_email_is_named_by_their_address() {
    let mail = str::ulid();
    let names = Names {
        outside: [(mail, "copier@reyes.ph".to_owned())].into(),
        people: [(7, Who::Member("Jose".to_owned()))].into(),
        ..Names::default()
    };
    let maria = || Who::Member("Maria".to_owned());
    let of = json!({ "mail_id": mail });
    for (action, values, by, expected) in [
        (
            "document.uploaded",
            json!({ "mail_id": mail, "filename": "a.pdf" }),
            Who::System,
            "copier@reyes.ph (by email) uploaded a.pdf",
        ),
        (
            "document.uploaded",
            json!({ "mail_id": str::ulid(), "filename": "a.pdf" }),
            Who::System,
            "an address that is not known (by email) uploaded a.pdf",
        ),
        (
            "upload.mail_held",
            of.clone(),
            Who::System,
            "Recordant held an email from copier@reyes.ph",
        ),
        (
            "upload.mail_let_in",
            json!({ "mail_id": mail, "person_id": 7 }),
            maria(),
            "Maria let in an email from copier@reyes.ph, with its files for Jose",
        ),
        (
            "upload.mail_removed",
            of.clone(),
            maria(),
            "Maria removed an email from copier@reyes.ph, which was held",
        ),
        (
            "upload.mail_removed",
            of,
            Who::System,
            "Recordant removed an email from copier@reyes.ph, which was held for 30 days",
        ),
        // Its details were erased.
        (
            "upload.mail_removed",
            Value::Null,
            maria(),
            "Maria removed an email from an address that is not known, which was held",
        ),
        (
            "upload.sender_approved",
            json!({ "email": "copier@reyes.ph", "person_id": 7 }),
            maria(),
            "Maria let copier@reyes.ph send files by email to Jose",
        ),
    ] {
        let told = tell(
            &Telling {
                action,
                by: &by,
                number: None,
                ip: None,
                device: None,
                subject: None,
                related: None,
                values: &values,
            },
            &names,
        );
        assert_eq!(
            format!("{} {}", told.who.unwrap_or_default(), told.did),
            expected,
            "{action}"
        );
    }
}

/// D-164: a company's own word for a Project has the article it needs.
#[test]
fn a_companys_own_word_has_its_article() {
    for (one, with_article) in [
        ("Project", "a Project"),
        ("Matter", "a Matter"),
        ("Engagement", "an Engagement"),
        ("Audit", "an Audit"),
    ] {
        let word = Word {
            one: one.to_owned(),
            many: format!("{one}s"),
        };
        assert_eq!(word.with_article(), with_article);
        let names = Names {
            projects: word,
            ..Names::default()
        };
        let opened = tell(
            &Telling {
                action: "support.opened",
                by: &Who::System,
                number: None,
                ip: None,
                device: None,
                subject: None,
                related: None,
                values: &json!({ "page": "project" }),
            },
            &names,
        );
        assert_eq!(
            opened.did,
            format!("opened the page of {with_article} as support")
        );
    }
}

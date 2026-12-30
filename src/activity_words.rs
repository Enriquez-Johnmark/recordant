//! The words of an Activity log entry (W2.13, W5.4, D-158, D-162): what was
//! done, in one plain sentence after the name of who did it, then its notes
//! and the old and new values. A Document's page, the Activity page and the
//! Activity page's CSV all read them here, so an event reads the same in
//! each.
//!
//! This is also where an entry's payload stops. The words name only what the
//! reader may know, from [`Names`]: a Folder they cannot open is left out of
//! the sentence, with nothing said about it, and no id ever leaves here
//! (D-056).
//!
//! A new `activity::Event` needs its [`Kind`] and its sentence;
//! tests/activity_words.rs fails while either is missing.

use std::collections::{BTreeSet, HashMap};

use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::abilities::Ability;
use crate::access::Level;
use crate::projects::Word;
use crate::relations::Relation;
use crate::retention::CountFrom;
use crate::sharing::By;
use crate::single_sign_on::Provider;
use crate::splitting::Pages;
use crate::trash::Category;
use crate::{contacts, projects, tin};

/// What the Activity page can be narrowed to (D-162).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Changes to Documents and Versions, and refused uploads.
    Documents,
    /// Views, downloads and exports.
    Access,
    /// Folders and who can open them.
    Folders,
    /// Members, roles and invitations.
    People,
    /// Contacts (W6.1).
    Contacts,
    /// Projects, by the company's own word for them (W6.2).
    Projects,
    /// Company settings, Document types, labels and filters.
    Setup,
}

/// Every action the log holds, by kind.
pub const ACTIONS: &[(&str, Kind)] = &[
    ("upload.rejected", Kind::Documents),
    ("upload.infected", Kind::Documents),
    ("upload.held", Kind::Documents),
    ("upload.accepted", Kind::Documents),
    ("upload.refused", Kind::Documents),
    ("upload.released", Kind::Documents),
    ("document.uploaded", Kind::Documents),
    ("document.filed", Kind::Documents),
    ("document.details_changed", Kind::Documents),
    ("document.moved", Kind::Documents),
    ("upload.cleared", Kind::Documents),
    ("upload.link_made", Kind::Documents),
    ("upload.link_used", Kind::Documents),
    ("upload.link_ended", Kind::Documents),
    ("upload.mail_held", Kind::Documents),
    ("upload.mail_let_in", Kind::Documents),
    ("upload.mail_removed", Kind::Documents),
    ("upload.sender_approved", Kind::Setup),
    ("upload.sender_removed", Kind::Setup),
    ("document.put_aside", Kind::Documents),
    ("document.split", Kind::Documents),
    ("document.put_back", Kind::Documents),
    ("document.inbox_deleted", Kind::Documents),
    ("document.same_file_filed", Kind::Documents),
    ("document.related", Kind::Documents),
    ("document.unrelated", Kind::Documents),
    ("document.linked", Kind::Documents),
    ("document.unlinked", Kind::Documents),
    ("document.request_filled", Kind::Documents),
    ("document.commented", Kind::Documents),
    ("document.comment_deleted", Kind::Documents),
    ("document.kept_longer", Kind::Documents),
    ("document.kept_as_usual", Kind::Documents),
    ("document.shared", Kind::Access),
    ("document.link_ended", Kind::Access),
    ("document.link_opened", Kind::Access),
    ("document.link_downloaded", Kind::Access),
    ("document.trashed", Kind::Documents),
    ("document.restored", Kind::Documents),
    ("document.permanently_deleted", Kind::Documents),
    ("version.added", Kind::Documents),
    ("version.marked_official", Kind::Documents),
    ("version.approval_asked", Kind::Documents),
    ("version.approved", Kind::Documents),
    ("version.approval_rejected", Kind::Documents),
    ("version.approval_cancelled", Kind::Documents),
    ("version.superseded", Kind::Documents),
    ("version.withdrawn", Kind::Documents),
    ("version.labels_changed", Kind::Documents),
    ("version.integrity_failed", Kind::Documents),
    ("version.integrity_restored", Kind::Documents),
    ("version.read_again", Kind::Documents),
    ("version.sent_to_ai", Kind::Documents),
    ("version.unlocked", Kind::Documents),
    ("version.locked_again", Kind::Documents),
    ("version.virus_found", Kind::Documents),
    ("version.virus_stored", Kind::Documents),
    ("version.virus_gone", Kind::Documents),
    ("version.lines_confirmed", Kind::Documents),
    ("version.lines_refused", Kind::Documents),
    ("version.fact_recorded", Kind::Documents),
    ("version.fact_restated", Kind::Documents),
    ("version.fact_ended", Kind::Documents),
    ("version.fact_corrected", Kind::Documents),
    ("version.fact_retracted", Kind::Documents),
    ("version.fact_refused", Kind::Documents),
    ("version.trashed", Kind::Documents),
    ("version.restored", Kind::Documents),
    ("version.permanently_deleted", Kind::Documents),
    ("document.viewed", Kind::Access),
    ("document.downloaded", Kind::Access),
    ("document.copy_downloaded", Kind::Access),
    ("document.evidence_packed", Kind::Access),
    ("document.lines_downloaded", Kind::Access),
    ("document.unlocked_downloaded", Kind::Access),
    ("facts.viewed", Kind::Access),
    ("activity.exported", Kind::Access),
    ("company.exported", Kind::Access),
    ("company.export_asked", Kind::Access),
    ("company.export_downloaded", Kind::Access),
    ("personal_data.exported", Kind::Access),
    ("support.asked", Kind::Access),
    ("support.approved", Kind::Access),
    ("support.refused", Kind::Access),
    ("support.withdrawn", Kind::Access),
    ("support.emergency", Kind::Access),
    ("support.ended", Kind::Access),
    ("support.opened", Kind::Access),
    ("report.exported", Kind::Access),
    ("folder.created", Kind::Folders),
    ("import.started", Kind::Folders),
    ("import.stopped", Kind::Folders),
    ("folder.renamed", Kind::Folders),
    ("folder.moved", Kind::Folders),
    ("folder.restricted_changed", Kind::Folders),
    ("folder.confidential_changed", Kind::Folders),
    ("folder.deleted", Kind::Folders),
    ("folder.grant_changed", Kind::Folders),
    ("folder.admin_added_themselves", Kind::Folders),
    ("folder.outside_changed", Kind::Folders),
    ("member.role_changed", Kind::People),
    ("member.two_step_reset", Kind::People),
    ("member.deactivated", Kind::People),
    ("member.reactivated", Kind::People),
    ("role.abilities_changed", Kind::People),
    ("role.created", Kind::People),
    ("role.renamed", Kind::People),
    ("role.deleted", Kind::People),
    ("invitation.sent", Kind::People),
    ("invitation.resent", Kind::People),
    ("invitation.cancelled", Kind::People),
    ("invitation.accepted", Kind::People),
    ("portal.invited", Kind::People),
    ("portal.invited_again", Kind::People),
    ("portal.joined", Kind::People),
    ("portal.ended", Kind::People),
    ("portal.all_ended", Kind::People),
    ("contact.added", Kind::Contacts),
    ("contact.changed", Kind::Contacts),
    ("contact.deleted", Kind::Contacts),
    ("contact.restored", Kind::Contacts),
    ("contact.merged", Kind::Contacts),
    ("contact.unmerged", Kind::Contacts),
    ("contact.erased", Kind::Contacts),
    ("contact.document_requested", Kind::Contacts),
    ("contact.request_cancelled", Kind::Contacts),
    ("contact.checklist_changed", Kind::Contacts),
    ("contacts.imported", Kind::Contacts),
    ("project.added", Kind::Projects),
    ("project.changed", Kind::Projects),
    ("project.deleted", Kind::Projects),
    ("project.restored", Kind::Projects),
    ("project.merged", Kind::Projects),
    ("project.unmerged", Kind::Projects),
    ("project.document_requested", Kind::Projects),
    ("project.request_cancelled", Kind::Projects),
    ("project.checklist_changed", Kind::Projects),
    ("projects.renamed", Kind::Projects),
    ("pack.switched_on", Kind::Setup),
    ("pack.updated", Kind::Setup),
    ("pack.switched_off", Kind::Setup),
    ("connection.made", Kind::Setup),
    ("connection.ended", Kind::Setup),
    ("connection.webhook_set", Kind::Setup),
    ("connection.webhook_secret_changed", Kind::Setup),
    ("connection.webhook_removed", Kind::Setup),
    ("connection.webhook_stopped", Kind::Setup),
    ("document_type.created", Kind::Setup),
    ("document_type.changed", Kind::Setup),
    ("document_type.retired", Kind::Setup),
    ("document_type.restored", Kind::Setup),
    ("document_type.deleted", Kind::Setup),
    ("document_type.default_folder_changed", Kind::Setup),
    ("document_type.field_added", Kind::Setup),
    ("document_type.field_changed", Kind::Setup),
    ("document_type.field_retired", Kind::Setup),
    ("document_type.field_restored", Kind::Setup),
    ("document_type.field_deleted", Kind::Setup),
    ("document_type.fields_reordered", Kind::Setup),
    ("document_type.approval_changed", Kind::Setup),
    ("document_type.retention_changed", Kind::Setup),
    ("document_type.fact_added", Kind::Setup),
    ("document_type.fact_changed", Kind::Setup),
    ("document_type.fact_removed", Kind::Setup),
    ("sensitivity.suggested_folder_changed", Kind::Setup),
    ("filter.saved", Kind::Setup),
    ("filter.changed", Kind::Setup),
    ("filter.shared", Kind::Setup),
    ("filter.unshared", Kind::Setup),
    ("filter.deleted", Kind::Setup),
    ("company.fingerprint_emails_changed", Kind::Setup),
    ("company.idle_time_changed", Kind::Setup),
    ("company.sharing_changed", Kind::Setup),
    ("company.share_links_ended", Kind::Setup),
    ("company.ai_switched", Kind::Setup),
    ("company.upload_links_changed", Kind::Setup),
    ("company.upload_links_ended", Kind::Setup),
    ("company.mail_address_made", Kind::Setup),
    ("company.mail_address_ended", Kind::Setup),
    ("company.sign_in_changed", Kind::Setup),
    ("company.passwords_allowed", Kind::Setup),
    ("company.corrected", Kind::Setup),
    ("company.restored_from_backup", Kind::Setup),
    ("disposal.prepared", Kind::Documents),
    ("disposal.cancelled", Kind::Documents),
    ("disposal.done", Kind::Documents),
    ("hold.placed", Kind::Setup),
    ("hold.extended", Kind::Setup),
    ("hold.released", Kind::Setup),
    ("activity.details_erased", Kind::Setup),
    ("checklist.added", Kind::Setup),
    ("checklist.changed", Kind::Setup),
    ("checklist.deleted", Kind::Setup),
    ("link_type.added", Kind::Setup),
    ("link_type.renamed", Kind::Setup),
    ("link_type.retired", Kind::Setup),
    ("link_type.restored", Kind::Setup),
];

impl Kind {
    /// Every kind, in the order the page offers them.
    pub const ALL: [Self; 7] = [
        Self::Documents,
        Self::Access,
        Self::Folders,
        Self::People,
        Self::Contacts,
        Self::Projects,
        Self::Setup,
    ];

    /// What it is called where Projects are `projects`.
    #[must_use]
    pub fn label(self, projects: &Word) -> String {
        match self {
            Self::Projects => return projects.many.clone(),
            Self::Documents => "Changes to Documents",
            Self::Access => "Views, downloads and exports",
            Self::Folders => "Folders and who can open them",
            Self::People => "People and roles",
            Self::Contacts => "Contacts",
            Self::Setup => "Settings, types and filters",
        }
        .to_owned()
    }

    /// The actions of this kind.
    pub fn actions(self) -> impl Iterator<Item = &'static str> {
        ACTIONS
            .iter()
            .filter(move |(_, kind)| *kind == self)
            .map(|(action, _)| *action)
    }
}

/// Who did something, or whom it was done to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "name", rename_all = "snake_case")]
pub enum Who {
    Member(String),
    /// They have left the company; an admin still sees who it was (D-162).
    Former(String),
    /// They have left the company, so its members no longer see their name.
    Left,
    /// Someone of our staff, where an admin let them in (W9.1, D-234): the
    /// one place where a company is told our names.
    Support(String),
    /// Someone outside the company, in its portal (W12.2, D-250).
    Outside(String),
    /// Recordant itself: the system, or our staff.
    System,
}

impl Who {
    pub(crate) fn new(id: Option<i64>, name: Option<String>) -> Self {
        match (id, name) {
            (_, Some(name)) => Self::Member(name),
            (Some(_), None) => Self::Left,
            (None, None) => Self::System,
        }
    }

    /// As the sentence begins.
    #[must_use]
    pub fn words(&self) -> String {
        match self {
            Self::Member(name) => name.clone(),
            Self::Former(name) => format!("{name} (no longer in the company)"),
            Self::Left => "Someone who has left".to_owned(),
            Self::Support(name) => format!("Recordant Support – {name}"),
            Self::Outside(name) => format!("{name} (outside the company)"),
            Self::System => "Recordant".to_owned(),
        }
    }
}

/// The names the reader may know.
#[derive(Debug, Default)]
pub struct Names {
    /// The path of each Folder they can open.
    pub folders: HashMap<Ulid, String>,
    /// The people an entry can be about; none for a Document's page, whose
    /// entries are about nobody.
    pub people: HashMap<i64, Who>,
    /// Those of our staff the company let in, or was asked to (W9.1).
    pub support: HashMap<i64, String>,
    /// Those outside the company who have or had its portal (W12.2).
    pub outside: HashMap<Ulid, String>,
    /// What the company calls its Projects (W6.2).
    pub projects: Word,
}

/// Someone outside the company whose name is not kept any more.
const NOT_KNOWN: &str = "someone outside the company";

impl Names {
    fn folder(&self, value: &Value) -> Option<&str> {
        let id = value.as_str()?.parse::<Ulid>().ok()?;
        self.folders.get(&id).map(String::as_str)
    }

    /// One of our staff whom the company let in.
    fn staff(&self, value: &Value) -> String {
        value
            .as_i64()
            .and_then(|id| self.support.get(&id))
            .map_or(Who::System, |name| Who::Support(name.clone()))
            .words()
    }

    /// Someone outside the company.
    fn outside(&self, value: &Value) -> String {
        value
            .as_str()
            .and_then(|id| id.parse::<Ulid>().ok())
            .and_then(|id| self.outside.get(&id))
            .map_or_else(
                || NOT_KNOWN.to_owned(),
                |name| Who::Outside(name.clone()).words(),
            )
    }

    /// Whom the email in `values` is from (W10.4).
    fn email(&self, values: &Value) -> &str {
        text(&values["mail_id"])
            .and_then(|id| id.parse::<Ulid>().ok())
            .and_then(|id| self.outside.get(&id))
            .map_or("an address that is not known", String::as_str)
    }

    fn person(&self, value: &Value) -> String {
        value
            .as_i64()
            .and_then(|id| self.people.get(&id))
            .unwrap_or(&Who::Left)
            .words()
    }
}

/// An entry to put in words.
#[derive(Clone, Copy, Debug)]
pub struct Telling<'a> {
    pub action: &'a str,
    pub by: &'a Who,
    /// The Version it is about, or that was opened.
    pub number: Option<i32>,
    pub ip: Option<&'a str>,
    pub device: Option<&'a str>,
    /// The name its subject has now, for a Document type.
    pub subject: Option<&'a str>,
    /// The title of the other Document, for one related to it (W9.2).
    pub related: Option<&'a str>,
    /// The entry's payload; null when it has none or it was blanked.
    pub values: &'a Value,
}

/// One value that changed; none is nothing recorded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Changed {
    pub label: String,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// An entry in words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Told {
    /// Who did it; none when the sentence says it all.
    pub who: Option<String>,
    pub did: String,
    pub notes: Vec<String>,
    pub changes: Vec<Changed>,
}

/// What an action nobody wrote a sentence for says.
pub const NOT_WORDED: &str = "made a change";

/// `entry` in words. What the reader may not know, or what the client had
/// blanked, is left out of the sentence, and nothing here says so.
#[must_use]
pub fn tell(entry: &Telling<'_>, names: &Names) -> Told {
    let values = entry.values;
    let (family, _) = entry.action.split_once('.').unwrap_or_default();
    let mut said = match family {
        "document" | "version" | "upload" => of_document(entry, names),
        "folder" | "import" => of_folder(entry, names),
        "member" | "role" | "invitation" => of_people(entry, names),
        "contact" | "contacts" => of_contact(entry, names),
        "project" | "projects" => of_project(entry, names),
        "checklist" | "document_type" | "link_type" | "sensitivity" | "filter" | "company" => {
            of_setup(entry, names)
        }
        "support" => support(entry.action, values, names),
        "portal" => portal(entry.action, values, names),
        "hold" => hold(entry, names),
        "disposal" => disposal(entry.action, values),
        "pack" => pack(entry.action, values),
        "connection" => connection(entry.action, values),
        "activity" if entry.action == "activity.details_erased" => {
            let many = entry.values["entries"].as_u64().unwrap_or_default();
            Said::did(format!(
                "erased the details of {} {} of this log",
                thousands(&many.to_string()),
                if many == 1 { "entry" } else { "entries" }
            ))
        }
        "activity" => exported(entry, names),
        "facts" => Said::did("looked at its Facts"),
        "report" => Said::did(match text(&values["report"]) {
            Some("types") => "downloaded the report on Documents by type",
            Some("expiring") => "downloaded the report on what expires",
            Some("inbox") => "downloaded the report on what waits in the Inbox",
            Some("missing") => "downloaded the report on missing Documents",
            _ => "downloaded a report",
        }),
        "personal_data" => {
            Said::did("downloaded a report of what the company holds about a person")
        }
        _ => Said::did(NOT_WORDED),
    };
    // Other software did it, in their name (W15.1, D-240).
    if let Some(name) = text(&values["through"]) {
        said.notes.push(format!("Through the connection “{name}”"));
    }
    for (label, name) in [("Reason", "reason"), ("Note", "note")] {
        if let Some(text) = text(&values[name]) {
            said.notes.push(format!("{label}: {text}"));
        }
    }
    if let Some(device) = entry.device {
        said.notes.push(match entry.ip {
            Some(ip) => format!("{device} · {ip}"),
            None => device.to_owned(),
        });
    }
    Told {
        who: said
            .by_someone
            .then(|| match (entry.by, &values["link_id"]) {
                // Whoever has an upload link has no account (W12.3, D-254).
                (Who::System, link) if !link.is_null() => match names.outside(link).as_str() {
                    NOT_KNOWN => "Someone outside the company".to_owned(),
                    name => name.to_owned(),
                },
                // Nor has a copier (W10.4, D-256). What becomes of an email
                // is our doing, or an admin's.
                (Who::System, _)
                    if !values["mail_id"].is_null()
                        && !entry.action.starts_with("upload.mail_") =>
                {
                    format!("{} (by email)", names.email(values))
                }
                (by, _) => by.words(),
            }),
        did: said.did,
        notes: said.notes,
        changes: said.changes,
    }
}

struct Said {
    by_someone: bool,
    did: String,
    notes: Vec<String>,
    changes: Vec<Changed>,
}

impl Said {
    fn did(did: impl Into<String>) -> Self {
        Self {
            by_someone: true,
            did: did.into(),
            notes: Vec::new(),
            changes: Vec::new(),
        }
    }

    fn changing(did: impl Into<String>, changes: Vec<Changed>) -> Self {
        Self {
            changes,
            ..Self::did(did)
        }
    }
}

/// A share link for someone outside (W12.1, D-248).
fn shared(values: &Value) -> Said {
    let days = values["days"].as_i64().unwrap_or(1);
    let mut said = Said::did(format!(
        "made a share link {}to v{}, for {days} {}",
        for_whom(values),
        values["number"].as_i64().unwrap_or(1),
        if days == 1 { "day" } else { "days" }
    ));
    said.notes.push(
        match values["download"].as_bool() {
            Some(true) => "They can download the file",
            _ => "They can look at it and get no file",
        }
        .to_owned(),
    );
    if values["password"] == true {
        said.notes.push("With a password".to_owned());
    }
    said
}

/// "for Santos Law " in a sentence about a share link, or nothing once it was
/// blanked.
fn for_whom(values: &Value) -> String {
    text(&values["for"]).map_or_else(String::new, |name| format!("for {name} "))
}

/// Why a file could not be checked completely (W3.3).
fn not_checked(values: &Value) -> &'static str {
    match text(&values["held_for"]) {
        Some("password") => "it opens only with a password",
        _ => "it couldn't be checked completely",
    }
}

fn of_document(entry: &Telling<'_>, names: &Names) -> Said {
    let values = entry.values;
    let version = entry
        .number
        .map_or_else(|| "a Version".to_owned(), |number| format!("v{number}"));
    match entry.action {
        "upload.rejected" => Said::did(format!(
            "uploaded {}, which was refused",
            text(&values["filename"]).unwrap_or("a file")
        )),
        "upload.cleared" => Said {
            by_someone: false,
            ..Said::did(format!(
                "{} was deleted, 30 days after it was refused",
                text(&values["filename"]).unwrap_or("A file")
            ))
        },
        "upload.infected" => Said::did(format!(
            "uploaded {}, which had a virus{} and was refused",
            text(&values["filename"]).unwrap_or("a file"),
            text(&values["virus"]).map_or_else(String::new, |virus| format!(" ({virus})")),
        )),
        "upload.held" => Said::did(format!(
            "uploaded {}, which waits for an admin: {}",
            text(&values["filename"]).unwrap_or("a file"),
            not_checked(values)
        )),
        "upload.link_made" => {
            let count = |value: &Value| value.as_i64().unwrap_or_default();
            let (files, days) = (count(&values["files"]), count(&values["days"]));
            let mut said = Said::did(format!(
                "made a link through which {} can send files",
                names.outside(&values["link_id"])
            ));
            said.notes
                .extend(text(&values["needed"]).map(|needed| format!("Asked for: {needed}")));
            if files > 0 {
                said.notes.push(format!(
                    "Up to {files} {} of {} MB, for {days} {}",
                    if files == 1 { "file" } else { "files" },
                    count(&values["megabytes"]),
                    if days == 1 { "day" } else { "days" },
                ));
            }
            said
        }
        "upload.link_used" => Said::did("began to send files through an upload link"),
        "upload.link_ended" => Said::did(match entry.by {
            Who::System => "was done sending files, which ended the upload link".to_owned(),
            _ => format!(
                "ended the upload link for {}",
                names.outside(&values["link_id"])
            ),
        }),
        "upload.sender_approved" => Said::did(format!(
            "let {} send files by email to {}",
            text(&values["email"]).unwrap_or("a sender"),
            names.person(&values["person_id"])
        )),
        "upload.sender_removed" => Said::did(format!(
            "removed {} from who may send files by email",
            text(&values["email"]).unwrap_or("a sender")
        )),
        "upload.mail_held" => Said::did(format!("held an email from {}", names.email(values))),
        "upload.mail_let_in" => Said::did(format!(
            "let in an email from {}, with its files for {}",
            names.email(values),
            names.person(&values["person_id"])
        )),
        "upload.mail_removed" => Said::did(match entry.by {
            Who::System => format!(
                "removed an email from {}, which was held for 30 days",
                names.email(values)
            ),
            _ => format!(
                "removed an email from {}, which was held",
                names.email(values)
            ),
        }),
        "upload.accepted" => Said::did(format!(
            "accepted {}, though {}",
            text(&values["filename"]).unwrap_or("a file"),
            not_checked(values)
        )),
        "upload.refused" => Said::did(format!(
            "refused {}: {}",
            text(&values["filename"]).unwrap_or("a file"),
            not_checked(values)
        )),
        "upload.released" => {
            let mut said = Said::did(format!(
                "let {} through, which the scanner took for a virus",
                text(&values["filename"]).unwrap_or("a file")
            ));
            for (label, value) in [("Virus", &values["virus"]), ("Reason", &values["reason"])] {
                said.notes
                    .extend(text(value).map(|value| format!("{label}: {value}")));
            }
            said
        }
        "document.uploaded" => {
            let file = text(&values["filename"]).unwrap_or("the file");
            if let Some(pages) = text(&values["pages"]).and_then(Pages::read) {
                return Said::did(format!("split {file} off a scan: {}", pages.said()));
            }
            Said::did(match (&values["other_id"], entry.related) {
                (Value::Null, _) => format!("uploaded {file}"),
                (_, Some(template)) => format!("made {file} from the template “{template}”"),
                (_, None) => format!("made {file} from a template"),
            })
        }
        "document.filed" => Said::did(format!(
            "filed it{}{}{}",
            place("in", names.folder(&values["folder_id"])),
            place("as", text(&values["type"])),
            match text(&values["file_as"]) {
                Some("official") => ", Official",
                Some("draft") => ", as a Draft",
                _ => "",
            }
        )),
        "document.details_changed" => Said::changing(
            "changed the details",
            changes(&values["old"], &values["new"], &values["labels"]),
        ),
        "document.moved" => Said::did(format!(
            "moved it{}{}",
            place("from", names.folder(&values["old_folder_id"])),
            place("to", names.folder(&values["new_folder_id"])),
        )),
        "document.put_aside" => Said::did(match text(&values["why"]) {
            Some("not_needed") => "took it out of the Inbox, as it is not needed",
            _ => "took it out of the Inbox, as the same file was in Recordant already",
        }),
        "document.split" => Said::did(format!(
            "split it into {} Documents. The scan is kept",
            values["parts"].as_array().map_or(0, Vec::len)
        )),
        "document.put_back" => Said::did("put it back in the Inbox"),
        "document.inbox_deleted" => Said {
            by_someone: false,
            ..Said::did(if text(&values["why"]) == Some("split") {
                format!(
                    "{}, which had been split, was deleted for good",
                    text(&values["title"]).unwrap_or("A scan")
                )
            } else {
                format!(
                    "{} was deleted for good, 30 days after it was taken out of the Inbox",
                    text(&values["title"]).unwrap_or("A file")
                )
            })
        },
        "document.same_file_filed" => Said::did(match entry.related {
            Some(other) => format!("filed the same file again, in “{other}”"),
            None => "filed the same file again".to_owned(),
        }),
        "document.related" => Said::did(related("added", entry)),
        "document.unrelated" => Said::did(related("removed", entry)),
        "document.linked" => Said::did(linked("added", entry)),
        "document.unlinked" => Said::did(linked("removed", entry)),
        "document.request_filled" => Said::did("filled a request with it"),
        "document.shared" => shared(values),
        "document.link_ended" => Said::did(format!(
            "ended the share link {}to v{}",
            for_whom(values),
            values["number"].as_i64().unwrap_or(1)
        )),
        "document.link_opened" | "document.link_downloaded" => Said {
            by_someone: false,
            ..Said::did(format!(
                "Someone with the share link {}{} {version}",
                for_whom(values),
                if entry.action == "document.link_opened" {
                    "opened"
                } else {
                    "downloaded"
                }
            ))
        },
        "document.commented" => Said::did("commented on it"),
        "document.comment_deleted" => Said::did(if values["own"] == true {
            "deleted their comment on it"
        } else {
            "deleted someone’s comment on it"
        }),
        "document.kept_longer" => Said::changing(
            "kept it longer than its type says",
            between(
                "Kept until",
                value_text(&values["old"]),
                value_text(&values["new"]),
            ),
        ),
        "document.kept_as_usual" => Said::changing(
            "put it back to what its type says",
            between("Kept until", value_text(&values["old"]), None),
        ),
        "document.trashed" => Said::did("moved it to Trash"),
        "document.restored" => Said::did("took it out of Trash"),
        "document.permanently_deleted" => deleted("deleted it permanently", values),
        "document.viewed" => Said::did(format!("viewed {version}")),
        "document.downloaded" => Said::did(format!("downloaded {version}")),
        "document.copy_downloaded" => {
            Said::did(format!("downloaded the searchable copy of {version}"))
        }
        "document.evidence_packed" => Said::did(format!("made the evidence pack of {version}")),
        "document.lines_downloaded" => Said::did(format!("downloaded the line items of {version}")),
        "document.unlocked_downloaded" => {
            Said::did(format!("downloaded the unlocked copy of {version}"))
        }
        "version.added" => Said::did(format!(
            "added {version}{}",
            place("from", text(&values["filename"]))
        )),
        "version.marked_official" => Said::did(
            match text(&values["old"]) {
                Some("superseded" | "withdrawn") => format!("restored {version} as Official"),
                _ => format!("marked {version} Official"),
            } + if values["unapproved"] == true {
                ", without approval"
            } else {
                ""
            },
        ),
        "version.approval_asked" => Said::did(format!("asked for approval of {version}")),
        "version.approved" => Said::did(match (&values["step"], &values["steps"]) {
            (step, steps) if steps.is_number() && *steps != 1 => {
                format!("approved {version}, step {step} of {steps}")
            }
            _ => format!("approved {version}"),
        }),
        "version.approval_rejected" => Said::did(format!("rejected {version}")),
        "version.approval_cancelled" => {
            Said::did(format!("stopped asking for approval of {version}"))
        }
        "version.superseded" => Said {
            by_someone: false,
            ..Said::did(match values["by"].as_i64() {
                Some(by) => format!("{version} became Superseded by v{by}"),
                None => format!("{version} became Superseded"),
            })
        },
        "version.withdrawn" => Said::did(format!("withdrew {version}")),
        "version.labels_changed" => Said::changing(
            format!("changed the labels of {version}"),
            changes(&values["old"], &values["new"], &Value::Null),
        ),
        "version.integrity_failed" => Said {
            by_someone: false,
            ..Said::did(match text(&values["found"]) {
                Some("missing") => {
                    format!("A check found that the stored file of {version} is gone")
                }
                _ => format!("A check found that the stored file of {version} has changed"),
            })
        },
        "version.integrity_restored" => Said {
            by_someone: false,
            ..Said::did(format!(
                "A check found that the stored file of {version} is right again"
            ))
        },
        "version.read_again" => Said::did(format!("had the text of {version} read again")),
        "version.sent_to_ai" => {
            let pages = match values["pages"].as_i64() {
                Some(1) => "the text of page 1".to_owned(),
                Some(pages) => format!("the text of pages 1 to {pages}"),
                None => "the text".to_owned(),
            };
            Said::did(format!(
                "sent {pages} of {version} to AI, to find {}",
                match text(&values["feature"]) {
                    Some("facts") => "its Facts",
                    _ => "its details",
                }
            ))
        }
        "version.unlocked" => Said::did(format!("unlocked {version} with its password")),
        "version.locked_again" => Said::did(format!("removed the unlocked copy of {version}")),
        "version.virus_found" => Said::did(format!(
            "unlocked {version}, in which a virus{} was found",
            text(&values["virus"]).map_or_else(String::new, |virus| format!(" ({virus})")),
        )),
        "version.virus_stored" => Said {
            by_someone: false,
            ..Said::did(format!(
                "The virus scanner found a virus{} in the stored file of {version}",
                text(&values["virus"]).map_or_else(String::new, |virus| format!(" ({virus})")),
            ))
        },
        "version.virus_gone" => Said {
            by_someone: false,
            ..Said::did(format!(
                "The virus scanner no longer finds a virus in the stored file of {version}"
            ))
        },
        "version.lines_confirmed" => {
            Said::did(format!("confirmed the line items found in {version}"))
        }
        "version.lines_refused" => Said::did(format!("refused the line items found in {version}")),
        "version.fact_recorded" => Said::did(fact("recorded", &version, entry)),
        "version.fact_restated" => Said::did(fact("recorded again", &version, entry)),
        "version.fact_ended" => Said::did(fact("ended", &version, entry)),
        "version.fact_corrected" => Said::did(fact("corrected", &version, entry)),
        "version.fact_retracted" => Said::did(fact("took back", &version, entry)),
        "version.fact_refused" => Said::did(format!(
            "refused the Fact{} that AI proposed from {}{version}",
            text(&values["name"]).map_or_else(String::new, |name| format!(" “{name}”")),
            values["page"]
                .as_i64()
                .map_or_else(String::new, |page| format!("page {page} of ")),
        )),
        "version.trashed" => Said::did(format!("moved {version} to Trash")),
        "version.restored" => Said::did(format!("took {version} out of Trash")),
        "version.permanently_deleted" => deleted(
            &match values["number"].as_i64() {
                Some(number) => format!("deleted v{number} permanently"),
                None => "deleted a Version permanently".to_owned(),
            },
            values,
        ),
        _ => Said::did(NOT_WORDED),
    }
}

/// "added that it amends “Lease 2024”".
fn related(done: &str, entry: &Telling<'_>) -> String {
    match (
        text(&entry.values["relation"]).and_then(Relation::from_name),
        entry.related,
    ) {
        (Some(relation), Some(other)) => {
            format!("{done} that it {} “{other}”", relation.words())
        }
        _ => format!("{done} a related Document"),
    }
}

/// A Fact (W14.12), such as "recorded the Fact “Monthly rent” of Ang Realty,
/// PHP 55,000.00 from Jun 1, 2025, on page 2 of v1".
fn fact(done: &str, version: &str, entry: &Telling<'_>) -> String {
    let values = entry.values;
    let Some(name) = text(&values["name"]) else {
        return format!("{done} a Fact in {version}");
    };
    let of = entry.related.map(|name| format!(" of {name}"));
    let mut says = value_text(&values["value"]).unwrap_or_default();
    for (word, day) in [("from", "from"), ("until", "until")] {
        if let Some(day) = value_text(&values[day]) {
            says = format!("{says} {word} {day}");
        }
    }
    let page = values["page"]
        .as_i64()
        .map(|page| format!("page {page} of "));
    // What is corrected was never so.
    let which = if done == "corrected" {
        "which said "
    } else {
        ""
    };
    let by = if values["proposed"] == json!(true) {
        ", from what AI proposed"
    } else {
        ""
    };
    format!(
        "{done} the Fact “{name}”{}, {which}{}, on {}{version}{by}",
        of.unwrap_or_default(),
        says.trim(),
        page.unwrap_or_default(),
    )
}

fn linked(done: &str, entry: &Telling<'_>) -> String {
    let Some(link_type) = text(&entry.values["link_type"]) else {
        return format!("{done} a Link");
    };
    let to = entry.related.map(|name| format!(" to {name}"));
    format!("{done} the Link “{link_type}”{}", to.unwrap_or_default())
}

/// A moment as the company reads it: in Manila (D-063).
fn moment(value: &Value) -> Option<String> {
    let moment = value.as_str()?.parse::<Timestamp>().ok()?;
    let there = moment.in_tz("Asia/Manila").ok()?;
    Some(there.strftime("%b %-d, %Y, %H:%M").to_string())
}

fn deleted(did: &str, values: &Value) -> Said {
    let mut said = Said::did(did);
    if let Some(category) = text(&values["category"]).and_then(Category::from_name) {
        said.notes.push(format!("Category: {}", category.label()));
    }
    said
}

fn of_folder(entry: &Telling<'_>, names: &Names) -> Said {
    let values = entry.values;
    let on = values["new"].as_bool() == Some(true);
    match entry.action {
        "folder.created" => Said::did(format!(
            "created it{}{}",
            place("as", text(&values["name"])),
            place("inside", names.folder(&values["parent_id"])),
        )),
        "import.started" => {
            let mut said = Said::did(match values["files"].as_u64() {
                Some(1) => "started to import 1 file into it".to_owned(),
                Some(files) => format!(
                    "started to import {} files into it",
                    thousands(&files.to_string())
                ),
                None => "started to import files into it".to_owned(),
            });
            if let Some(made) = values["folders"].as_u64().filter(|made| *made > 0) {
                said.notes.push(format!(
                    "Folders made for them: {}",
                    thousands(&made.to_string())
                ));
            }
            said
        }
        "import.stopped" => {
            let mut said = Said::did("stopped an import into it");
            if let Some(left) = values["not_sent"].as_u64().filter(|left| *left > 0) {
                said.notes
                    .push(format!("Files not sent: {}", thousands(&left.to_string())));
            }
            said
        }
        "folder.renamed" => Said::did(format!(
            "renamed it{}{}",
            place("from", text(&values["old"])),
            place("to", text(&values["new"])),
        )),
        "folder.moved" => {
            // At the top there is no Folder to name, but a Folder the reader
            // cannot open is left out: that is not the top.
            let end = |word: &str, name: &str| match values.get(name) {
                Some(Value::Null) => format!(" {word} the top"),
                Some(id) => place(word, names.folder(id)),
                None => String::new(),
            };
            Said::did(format!(
                "moved it{}{}",
                end("from", "old_parent_id"),
                end("to", "new_parent_id"),
            ))
        }
        "folder.restricted_changed" if values.is_null() => {
            Said::did("changed whether it is Restricted")
        }
        "folder.restricted_changed" if on => Said::did("marked it Restricted"),
        "folder.restricted_changed" => Said::did("removed its Restricted mark"),
        "folder.confidential_changed" if values.is_null() => {
            Said::did("changed whether it is Confidential")
        }
        "folder.confidential_changed" if on => Said::did("marked it Confidential"),
        "folder.confidential_changed" => Said::did("removed its Confidential mark"),
        "folder.deleted" => Said::did("deleted it"),
        "folder.grant_changed" => {
            let grantee = &values["grantee"];
            let to = match (text(&grantee["name"]), &grantee["user_id"]) {
                (Some(role), _) => format!("everyone with the role {role}"),
                (None, Value::Null) => return Said::did("changed who can open it"),
                (None, person) => names.person(person),
            };
            let level = |name: &str| text(&values[name]).and_then(Level::from_name);
            Said::did(match (level("old"), level("new")) {
                (None, Some(new)) => format!("gave {to} {} on it", new.label()),
                (Some(old), None) => format!("took {} on it from {to}", old.label()),
                (Some(old), Some(new)) => {
                    format!(
                        "changed what {to} has on it from {} to {}",
                        old.label(),
                        new.label()
                    )
                }
                (None, None) => format!("changed what {to} has on it"),
            })
        }
        "folder.outside_changed" => {
            let person = names.outside(&values["outside_id"]);
            Said::did(match (values["old"].as_bool(), values["new"].as_bool()) {
                (None, Some(true)) => {
                    format!("opened it to {person}, to look at and to download")
                }
                (None, Some(false)) => format!("opened it to {person}, to look at only"),
                (Some(_), Some(true)) => format!("let {person} download from it"),
                (Some(_), Some(false)) => format!("stopped {person} downloading from it"),
                (_, None) => format!("closed it to {person}"),
            })
        }
        "folder.admin_added_themselves" => {
            Said::did(match text(&values["new"]).and_then(Level::from_name) {
                Some(level) => format!("added themselves as an admin, with {}", level.label()),
                None => "added themselves as an admin".to_owned(),
            })
        }
        _ => Said::did(NOT_WORDED),
    }
}

fn of_people(entry: &Telling<'_>, names: &Names) -> Said {
    let values = entry.values;
    let email = text(&values["email"]);
    match entry.action {
        "member.role_changed" if values.is_null() => Said::did("changed someone’s role"),
        "member.role_changed" => Said::did(format!(
            "changed the role of {}{}{}",
            names.person(&values["user_id"]),
            place("from", text(&values["old"]["name"])),
            place("to", text(&values["new"]["name"])),
        )),
        "member.two_step_reset" if values.is_null() => {
            Said::did("reset someone’s two-step sign-in")
        }
        "member.two_step_reset" => Said::did(format!(
            "reset the two-step sign-in of {}",
            names.person(&values["user_id"])
        )),
        "member.deactivated" if values.is_null() => Said::did("deactivated someone"),
        "member.deactivated" => Said::did(format!(
            "deactivated {}{}",
            names.person(&values["user_id"]),
            role_held(values),
        )),
        "member.reactivated" if values.is_null() => Said::did("reactivated someone"),
        "member.reactivated" => Said::did(format!(
            "reactivated {}{}",
            names.person(&values["user_id"]),
            role_held(values),
        )),
        "role.created" | "role.deleted" => {
            let (done, can) = if entry.action == "role.created" {
                ("added", "can")
            } else {
                ("deleted", "could")
            };
            let mut said = Said::did(match text(&values["name"]) {
                Some(role) => format!("{done} the role {role}"),
                None => format!("{done} a role"),
            });
            if let Some(list) = abilities(&values["abilities"]) {
                said.notes.push(format!("It {can}: {list}"));
            }
            said
        }
        "role.renamed" => Said::did(match (text(&values["old"]), text(&values["new"])) {
            (Some(old), Some(new)) => format!("renamed the role {old} to {new}"),
            _ => "renamed a role".to_owned(),
        }),
        "role.abilities_changed" => Said::changing(
            match text(&values["name"]) {
                Some(role) => format!("changed what the role {role} can do"),
                None => "changed what a role can do".to_owned(),
            },
            between("Can", abilities(&values["old"]), abilities(&values["new"])),
        ),
        "invitation.sent" => Said::did(format!(
            "invited {}{}",
            email.unwrap_or("someone"),
            place("as", text(&values["role"]))
        )),
        "invitation.resent" => {
            Said::did(format!("sent the invitation{} again", place("to", email)))
        }
        "invitation.cancelled" => {
            Said::did(format!("cancelled the invitation{}", place("to", email)))
        }
        "invitation.accepted" => Said::did(format!(
            "joined the company{}",
            place("as", text(&values["role"]))
        )),
        _ => Said::did(NOT_WORDED),
    }
}

/// " (Staff)": the role the person had when it happened.
fn role_held(values: &Value) -> String {
    text(&values["role"]).map_or_else(String::new, |role| format!(" ({role})"))
}

/// What a role allows, as its page lists it.
fn abilities(value: &Value) -> Option<String> {
    joined(value.as_array().into_iter().flatten().map(|ability| {
        let name = ability.as_str().unwrap_or_default();
        match Ability::from_name(name) {
            Some(ability) => ability.label(),
            None => name,
        }
    }))
}

fn of_setup(entry: &Telling<'_>, names: &Names) -> Said {
    let values = entry.values;
    let named = |what: &str, name: Option<&str>| {
        name.map_or_else(|| format!("a {what}"), |name| format!("the {what} {name}"))
    };
    let this_type = || named("Document type", text(&values["name"]).or(entry.subject));
    let of_type = || named("Document type", entry.subject);
    let field = || named("field", text(&values["label"]));
    let usual = |name: &Value| named("usual Fact", text(name));
    let (old, new) = (&values["old"], &values["new"]);
    let link_type = |name: &Value| named("Link type", text(name));
    match entry.action {
        "company.exported" if values.is_null() => Said::did("exported every record of the company"),
        "company.exported" => Said::did(format!(
            "exported every record of the company, as {} asked",
            names.person(&values["user_id"])
        )),
        "company.export_asked" => Said::did("asked for an export of every record of the company"),
        "company.export_downloaded" => {
            Said::did("downloaded the export of every record of the company")
        }
        "company.restored_from_backup" => {
            let mut said = Said::did(format!(
                "was restored from a backup{}, and what happened after it is not here",
                place("of", moment(&values["to"]).as_deref())
            ));
            if let Some(lost) = values["lost"].as_i64().filter(|lost| *lost > 0) {
                said.notes.push(format!(
                    "At least {lost} {} of this log went with it.",
                    if lost == 1 { "entry" } else { "entries" }
                ));
            }
            said
        }
        "company.fingerprint_emails_changed" => Said::did(match new.as_bool() {
            Some(true) => "turned on the weekly email with this log’s fingerprint",
            Some(false) => "turned off the weekly email with this log’s fingerprint",
            None => "changed the weekly email with this log’s fingerprint",
        }),
        "company.idle_time_changed" => {
            let minutes =
                |value: &Value| value.as_i64().map(|minutes| format!("{minutes} minutes"));
            Said::changing(
                "changed how long people may be idle before they are signed out",
                between("Idle time", minutes(old), minutes(new)),
            )
        }
        "company.sharing_changed" => {
            let by = |value: &Value| text(value).map(|name| By::words(name).to_owned());
            Said::changing(
                "changed who may share Documents outside the company",
                between("Who may share", by(old), by(new)),
            )
        }
        "company.ai_switched" => Said::did(if values["on"] == true {
            "turned AI help on for the company"
        } else {
            "turned AI help off for the company"
        }),
        "company.upload_links_changed" => Said::did(if values["on"] == true {
            "let people make links through which someone outside sends files"
        } else {
            "stopped upload links for the whole company"
        }),
        "company.upload_links_ended" => {
            let links = values["links"].as_u64().unwrap_or_default();
            Said::did(if links == 1 {
                "ended the one upload link, because the records were restored from a backup"
                    .to_owned()
            } else {
                format!(
                    "ended all {links} upload links, because the records were restored from a backup"
                )
            })
        }
        "company.mail_address_made" => Said::did(if values["again"] == true {
            "gave the company another address for scans, and the old one stopped"
        } else {
            "gave the company an address to which scans can be sent by email"
        }),
        "company.mail_address_ended" => Said::did("stopped the company’s address for scans"),
        "company.share_links_ended" => {
            let links = values["links"].as_u64().unwrap_or_default();
            Said::did(if links == 1 {
                "ended the one share link, because the records were restored from a backup"
                    .to_owned()
            } else {
                format!(
                    "ended all {links} share links, because the records were restored from a backup"
                )
            })
        }
        "company.corrected" => Said::changing(
            "corrected the company’s record",
            changes(&values["old"], &values["new"], &Value::Null),
        ),
        "company.passwords_allowed" => Said::did(format!(
            "let everyone sign in with a password again, as {} asked",
            names.person(&values["user_id"])
        )),
        "company.sign_in_changed" => {
            let asked = |value: &Value| {
                let provider = Provider::from_name(value["provider"].as_str()?)?;
                Some(match provider {
                    Provider::Google => {
                        format!(
                            "Google, with an account of {}",
                            value["organisation"].as_str()?
                        )
                    }
                    Provider::Microsoft => "Microsoft, with a work account".to_owned(),
                })
            };
            let password = || Some("Password".to_owned());
            Said::changing(
                "changed how everyone signs in",
                between(
                    "Signing in",
                    asked(old).or_else(password),
                    asked(new).or_else(password),
                ),
            )
        }
        "document_type.created" => Said::did(format!("added {}", this_type())),
        "document_type.changed" => {
            let name = text(&new["name"]).or(entry.subject);
            Said::changing(
                format!("changed {}", named("Document type", name)),
                changes(old, new, &Value::Null),
            )
        }
        "document_type.retired" => Said::did(format!("retired {}", this_type())),
        "document_type.restored" => Said::did(format!("brought back {}", this_type())),
        "document_type.deleted" => Said::did(format!("deleted {}", this_type())),
        "document_type.default_folder_changed" => Said::did(format!(
            "changed the default Folder of {}{}{}",
            this_type(),
            place("from", names.folder(&values["old_folder_id"])),
            place("to", names.folder(&values["new_folder_id"])),
        )),
        "document_type.field_added" => Said::did(format!("added {} to {}", field(), of_type())),
        "document_type.field_changed" => Said::changing(
            format!(
                "changed {} of {}",
                named("field", text(&new["label"])),
                of_type()
            ),
            changes(old, new, &Value::Null),
        ),
        "document_type.field_retired" => Said::did(format!("retired {} of {}", field(), of_type())),
        "document_type.field_restored" => {
            Said::did(format!("brought back {} of {}", field(), of_type()))
        }
        "document_type.field_deleted" => Said::did(format!("deleted {} of {}", field(), of_type())),
        "document_type.fields_reordered" => Said::changing(
            format!("put the fields of {} in another order", of_type()),
            between("Order", list(old), list(new)),
        ),
        "document_type.approval_changed" => {
            let steps = |value: &Value| {
                let named = value
                    .as_array()?
                    .iter()
                    .map(|step| match text(&step["role"]) {
                        Some(role) => role.to_owned(),
                        None => names.person(&step["user_id"]),
                    });
                Some(named.collect::<Vec<_>>().join(", then ")).filter(|said| !said.is_empty())
            };
            Said::changing(
                format!("changed who approves Versions of {}", of_type()),
                between("Approval", steps(old), steps(new)),
            )
        }
        "document_type.retention_changed" => {
            let kept = |rule: &Value| {
                let years = rule["years"].as_i64()?;
                let from = CountFrom::from_name(text(&rule["from"])?)?;
                Some(format!(
                    "{years} {} from {} ({})",
                    if years == 1 { "year" } else { "years" },
                    from.said(&names.projects.one),
                    text(&rule["source"])?
                ))
            };
            Said::changing(
                format!("changed how long Documents of {} are kept", of_type()),
                between("Kept", kept(old), kept(new)),
            )
        }
        "document_type.fact_added" => {
            Said::did(format!("added {} to {}", usual(&values["name"]), of_type()))
        }
        "document_type.fact_changed" => Said::changing(
            format!("changed {} of {}", usual(&new["name"]), of_type()),
            changes(old, new, &Value::Null),
        ),
        "document_type.fact_removed" => Said::did(format!(
            "removed {} from {}",
            usual(&values["name"]),
            of_type()
        )),
        "sensitivity.suggested_folder_changed" => Said::did(format!(
            "changed the Folder suggested{}{}{}",
            place("for", sensitivity(&values["sensitivity"])),
            place("from", names.folder(&values["old_folder_id"])),
            place("to", names.folder(&values["new_folder_id"])),
        )),
        "checklist.added" => Said::changing(
            named_list("added", new),
            changes(&json!({}), &json!({ "types": new["types"] }), &Value::Null),
        ),
        "checklist.changed" => {
            Said::changing(named_list("changed", old), changes(old, new, &Value::Null))
        }
        "checklist.deleted" => Said::did(named_list("deleted", old)),
        "link_type.added" => Said::did(format!("added {}", link_type(&values["name"]))),
        "link_type.renamed" => Said::did(match (text(old), text(new)) {
            (Some(old), Some(new)) => format!("renamed the Link type {old} to {new}"),
            _ => "renamed a Link type".to_owned(),
        }),
        "link_type.retired" => Said::did(format!("retired {}", link_type(&values["name"]))),
        "link_type.restored" => Said::did(format!("brought back {}", link_type(&values["name"]))),
        "filter.saved" => Said::did("saved a filter"),
        // Named only while it was shared (D-160).
        "filter.changed" => Said::did(match (text(old), text(new)) {
            (Some(old), Some(new)) if old != new => {
                format!("changed the shared filter {old}, now named {new}")
            }
            (_, Some(name)) => format!("changed the shared filter {name}"),
            _ => "changed a saved filter".to_owned(),
        }),
        "filter.shared" => Said::did(format!(
            "shared {} with everyone",
            named("filter", text(&values["name"]))
        )),
        "filter.unshared" => Said::did(format!(
            "stopped sharing {}",
            named("filter", text(&values["name"]))
        )),
        "filter.deleted" => Said::did(match text(&values["name"]) {
            Some(name) => format!("deleted the shared filter {name}"),
            None => "deleted a saved filter".to_owned(),
        }),
        _ => Said::did(NOT_WORDED),
    }
}

/// People outside the company (W12.2, D-250).
fn portal(action: &str, values: &Value, names: &Names) -> Said {
    let person = names.outside(&values["outside_id"]);
    Said::did(match action {
        "portal.invited" => format!("invited {person} to the client portal"),
        "portal.invited_again" => format!("sent {person} a new link to the client portal"),
        "portal.joined" => "accepted the invitation to the client portal".to_owned(),
        "portal.ended" => format!("ended the portal access of {person}"),
        "portal.all_ended" => match values["people"].as_u64() {
            Some(1) => "ended the portal access of one person, because the records were restored from a backup".to_owned(),
            people => format!(
                "ended the portal access of all {} people outside the company, because the records were restored from a backup",
                people.unwrap_or_default()
            ),
        },
        _ => NOT_WORDED.to_owned(),
    })
}

/// Someone was asked for a Document, or not any more (W10.3, D-231).
fn requested(entry: &Telling<'_>, names: &Names) -> Said {
    let values = entry.values;
    let what = text(&values["type"])
        .map_or_else(|| "a Document".to_owned(), |name| format!("its “{name}”"));
    // One whose details were erased names nobody.
    let person = if values["outside_id"].is_null() {
        (!values["user_id"].is_null()).then(|| names.person(&values["user_id"]))
    } else {
        Some(names.outside(&values["outside_id"]))
    };
    Said::did(if entry.action.ends_with("request_cancelled") {
        let to = place("to", person.as_deref());
        format!("cancelled the request{to} for {what}")
    } else {
        let person = person.map_or_else(String::new, |name| format!(" {name}"));
        let by = value_text(&values["due_on"])
            .map_or_else(String::new, |day| format!(", needed by {day}"));
        format!("asked{person} for {what}{by}")
    })
}

fn named_list(did: &str, list: &Value) -> String {
    match text(&list["name"]) {
        Some(name) => format!("{did} the checklist “{name}”"),
        None => format!("{did} a checklist"),
    }
}

fn given_a_checklist(values: &Value) -> Said {
    Said::changing(
        "changed its checklist",
        changes(&values["old"], &values["new"], &Value::Null),
    )
}

/// Contacts (W6.1, D-163). Every value is for someone who may change them.
fn of_contact(entry: &Telling<'_>, names: &Names) -> Said {
    let values = entry.values;
    match entry.action {
        "contact.added" => Said::did("added it"),
        "contact.changed" => Said::changing(
            "changed it",
            changes(&values["old"], &values["new"], &Value::Null),
        ),
        "contact.deleted" => Said::did("deleted it"),
        "contact.restored" => Said::did("restored it"),
        "contact.merged" | "contact.unmerged" => merged(entry),
        "contact.erased" => Said::did("erased it for good"),
        "contact.document_requested" | "contact.request_cancelled" => requested(entry, names),
        "contact.checklist_changed" => given_a_checklist(values),
        "contacts.imported" => {
            let mut said = Said::did(match values["contacts"].as_u64() {
                Some(1) => "imported 1 Contact from a CSV file".to_owned(),
                Some(contacts) => format!(
                    "imported {} Contacts from a CSV file",
                    thousands(&contacts.to_string())
                ),
                None => "imported Contacts from a CSV file".to_owned(),
            });
            if let Some(skipped) = values["skipped"].as_u64().filter(|skipped| *skipped > 0) {
                said.notes.push(format!(
                    "Skipped because they were already there: {}",
                    thousands(&skipped.to_string())
                ));
            }
            said
        }
        _ => Said::did(NOT_WORDED),
    }
}

/// Projects (W6.2, D-164), and what the company calls them.
fn of_project(entry: &Telling<'_>, names: &Names) -> Said {
    let (old, new) = (&entry.values["old"], &entry.values["new"]);
    match entry.action {
        "project.added" => Said::did("added it"),
        "project.changed" => Said::changing("changed it", changes(old, new, &Value::Null)),
        "project.deleted" => Said::did("deleted it"),
        "project.restored" => Said::changing("restored it", changes(old, new, &Value::Null)),
        "project.merged" | "project.unmerged" => merged(entry),
        "project.document_requested" | "project.request_cancelled" => requested(entry, names),
        "project.checklist_changed" => given_a_checklist(entry.values),
        "projects.renamed" => Said::did(format!(
            "changed what Projects are called{}{}",
            place("from", text(&old["many"])),
            place("to", text(&new["many"])),
        )),
        _ => Said::did(NOT_WORDED),
    }
}

/// Two that are one and the same (W14.13, D-225).
fn merged(entry: &Telling<'_>) -> Said {
    let other = entry
        .related
        .map_or_else(|| "another".to_owned(), |other| format!("“{other}”"));
    Said::did(if entry.action.ends_with(".merged") {
        format!("merged {other} into it, as a duplicate")
    } else {
        format!("undid that {other} was merged into it")
    })
}

/// An export of the log (D-162): how much, and by which filters.
fn exported(entry: &Telling<'_>, names: &Names) -> Said {
    let values = entry.values;
    let mut said = Said::did("exported the Activity log");
    if let Some(rows) = values["rows"].as_u64() {
        said.did = format!(
            "exported the Activity log ({} {})",
            thousands(&rows.to_string()),
            if rows == 1 { "entry" } else { "entries" }
        );
    }
    if !values["person"].is_null() {
        said.notes
            .push(format!("Person: {}", names.person(&values["person"])));
    }
    if let Ok(kind) = Kind::deserialize(&values["kind"]) {
        said.notes
            .push(format!("Kind: {}", kind.label(&names.projects)));
    }
    if !values["about"].is_null() {
        said.notes.push("Only about one record".to_owned());
    }
    for (label, name) in [("From", "from"), ("To", "to")] {
        if let Some(day) = value_text(&values[name]) {
            said.notes.push(format!("{label}: {day}"));
        }
    }
    said
}

/// " in Contracts"; nothing when there is no name.
fn place(word: &str, name: Option<&str>) -> String {
    name.map_or_else(String::new, |name| format!(" {word} {name}"))
}

/// Text that says something.
fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.is_empty())
}

fn joined<'a>(items: impl Iterator<Item = &'a str>) -> Option<String> {
    let items: Vec<_> = items.collect();
    (!items.is_empty()).then(|| items.join(", "))
}

fn list(value: &Value) -> Option<String> {
    let items: Vec<String> = value
        .as_array()?
        .iter()
        .map(|item| {
            item.as_str()
                .map_or_else(|| item.to_string(), str::to_owned)
        })
        .collect();
    joined(items.iter().map(String::as_str))
}

fn between(label: &str, from: Option<String>, to: Option<String>) -> Vec<Changed> {
    if from == to {
        return Vec::new();
    }
    vec![Changed {
        label: label.to_owned(),
        from,
        to,
    }]
}

/// How a named value is written.
#[derive(Clone, Copy)]
enum As {
    /// Typed text, even when it looks like a day.
    Typed,
    /// By what it is: a day, an amount, yes or no.
    Value,
    Sensitivity,
    Paper,
    Filing,
    List,
    ContactKind,
    ProjectStatus,
    Tin,
    /// A Contact's contact persons.
    People,
}

/// The values an entry can hold the old and new of, in the order they show.
const VALUES: &[(&str, &str, As)] = &[
    ("title", "Title", As::Typed),
    ("type", "Type", As::Typed),
    ("reference", "Reference", As::Typed),
    ("document_date", "Document date", As::Value),
    ("amount", "Amount", As::Value),
    ("expiry_date", "Expiry date", As::Value),
    ("event_date", "Event date", As::Value),
    ("review_date", "Review date", As::Value),
    ("paper_original", "Paper original", As::Paper),
    ("paper_location", "Where the paper is", As::Typed),
    ("paper_keeper", "Who keeps the paper", As::Typed),
    ("sensitivity", "Sensitivity label", As::Sensitivity),
    ("revision_label", "Revision label", As::Typed),
    ("issue_status", "Issue status", As::Typed),
    // A Document type's and a field's settings (W2.3, W2.6).
    ("name", "Name", As::Typed),
    ("label", "Label", As::Typed),
    ("aliases", "Aliases", As::List),
    ("options", "Options", As::List),
    ("default_file_as", "Usually filed as", As::Filing),
    (
        "default_sensitivity",
        "Usual sensitivity label",
        As::Sensitivity,
    ),
    ("issue_statuses", "Issue statuses", As::List),
    ("usually_on_paper", "Usually on paper", As::Value),
    ("usually_expires", "Usually expires", As::Value),
    ("remind_days", "Reminders, days before", As::List),
    // What a type usually says (W14.13).
    ("value_kind", "Kind of value", As::Typed),
    ("unit", "Unit", As::Typed),
    ("several", "Several true at once", As::Value),
    // A Contact (W6.1).
    ("kind", "Kind", As::ContactKind),
    ("client", "Client", As::Value),
    ("supplier", "Supplier", As::Value),
    ("legal_name", "Legal name", As::Typed),
    ("tin", "TIN", As::Tin),
    ("address", "Address", As::Typed),
    ("email", "Email", As::Typed),
    ("phone", "Phone", As::Typed),
    ("people", "Contact persons", As::People),
    // A Project (W6.2); its Contact by the name it had.
    ("code", "Code", As::Typed),
    ("contact", "Contact", As::Typed),
    ("status", "Status", As::ProjectStatus),
    ("checklist", "Checklist", As::Typed),
    ("types", "Document types", As::Typed),
    ("starts_on", "Start date", As::Value),
    ("ends_on", "End date", As::Value),
];

/// What differs between two sets of values, the standard details first, then
/// the type's own fields by the labels they had.
fn changes(old: &Value, new: &Value, labels: &Value) -> Vec<Changed> {
    let mut changed = Vec::new();
    for (name, label, shown) in VALUES {
        let said = |value: &Value| match shown {
            As::Typed => text(value).map(str::to_owned),
            As::Value => value_text(value),
            As::Sensitivity => sensitivity(value).map(str::to_owned),
            As::Paper => match text(value)? {
                "kept" => Some("We keep it".to_owned()),
                _ => Some("We don’t have one".to_owned()),
            },
            As::Filing => match text(value)? {
                "official" => Some("Official".to_owned()),
                _ => Some("Draft".to_owned()),
            },
            As::List => list(value),
            As::ContactKind => text(value)
                .and_then(contacts::Kind::from_name)
                .map(|kind| kind.label().to_owned()),
            As::ProjectStatus => text(value)
                .and_then(projects::Status::from_name)
                .map(|status| status.label().to_owned()),
            As::Tin => text(value).map(tin::formatted),
            As::People => contact_people(value),
        };
        changed.extend(between(label, said(&old[*name]), said(&new[*name])));
    }
    let (old, new) = (&old["details"], &new["details"]);
    let fields: BTreeSet<_> = [old, new]
        .into_iter()
        .filter_map(Value::as_object)
        .flat_map(serde_json::Map::keys)
        .collect();
    for field in fields {
        changed.extend(between(
            text(&labels[field]).unwrap_or("A field"),
            value_text(&old[field]),
            value_text(&new[field]),
        ));
    }
    changed
}

/// "Liza Tan, Accounts, 0917 555 0100; Ben Cruz".
fn contact_people(value: &Value) -> Option<String> {
    let people: Vec<String> = value
        .as_array()?
        .iter()
        .filter_map(|person| {
            joined(
                ["name", "job", "email", "phone"]
                    .iter()
                    .filter_map(|field| text(&person[*field])),
            )
        })
        .collect();
    (!people.is_empty()).then(|| people.join("; "))
}

fn sensitivity(value: &Value) -> Option<&str> {
    text(value).map(|label| match label {
        "public" => "Public",
        "internal" => "Internal",
        "confidential" => "Confidential",
        "sensitive_personal" => "Sensitive personal information",
        other => other,
    })
}

/// A stored value by what it is; none when there is none.
fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::Bool(true) => Some("Yes".to_owned()),
        Value::Bool(false) => Some("No".to_owned()),
        Value::Number(number) => Some(number.to_string()),
        Value::String(text) if text.is_empty() => None,
        Value::String(text) => Some(match text.parse::<Date>() {
            Ok(day) if text.len() == 10 => day.strftime("%b %-d, %Y").to_string(),
            _ => text.clone(),
        }),
        Value::Object(amount) => Some(format!(
            "{} {}",
            text(amount.get("currency")?)?,
            exact(text(amount.get("amount")?)?)
        )),
        _ => None,
    }
}

/// An exact amount with its thousands grouped and two places, as text: a
/// floating-point number would round a large one.
fn exact(amount: &str) -> String {
    let (sign, digits) = amount
        .strip_prefix('-')
        .map_or(("", amount), |digits| ("-", digits));
    let (whole, places) = digits.split_once('.').unwrap_or((digits, ""));
    format!("{sign}{}.{places:0<2}", thousands(whole))
}

pub(crate) fn thousands(digits: &str) -> String {
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// Other software and its key (W15.1, D-240), and what it is told (W15.2).
fn connection(action: &str, values: &Value) -> Said {
    let name = text(&values["name"]).map_or_else(String::new, |name| format!(" “{name}”"));
    match action {
        "connection.ended" => return Said::did(format!("ended the connection{name}")),
        "connection.webhook_set" => return webhook_set(&name, values),
        "connection.webhook_secret_changed" => {
            return Said::did(format!(
                "made a new secret for what the connection{name} is told"
            ));
        }
        "connection.webhook_removed" => {
            return Said::did(format!("stopped telling the connection{name} of changes"));
        }
        "connection.webhook_stopped" => {
            return Said {
                by_someone: false,
                ..Said::did(format!(
                    "Recordant stopped telling the connection{name} of changes: nothing got through"
                ))
            };
        }
        _ => {}
    }
    let mut said = Said::did(format!("connected other software{name}"));
    let scopes: Vec<&str> = values["scopes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|scope| {
            Some(match scope.as_str()? {
                "read" => "read",
                "download" => "download files",
                "write" => "change Contacts and Projects, and link Documents",
                "send" => "send files",
                _ => return None,
            })
        })
        .collect();
    if !scopes.is_empty() {
        said.notes.push(format!("It can: {}", scopes.join("; ")));
    }
    if let Some(days) = values["days"].as_i64() {
        said.notes.push(format!("For {days} days"));
    }
    said
}

fn webhook_set(name: &str, values: &Value) -> Said {
    let mut said = Said::did(format!("chose what the connection{name} is told of"));
    let events: Vec<&str> = values["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if !events.is_empty() {
        said.notes.push(format!("Told of: {}", events.join(", ")));
    }
    if let Some(url) = text(&values["url"]) {
        said.notes.push(format!("At {url}"));
    }
    said
}

fn pack(action: &str, values: &Value) -> Said {
    let name = text(&values["name"]).map_or_else(
        || "an industry pack".to_owned(),
        |name| format!("the industry pack “{name}”"),
    );
    Said::did(match action {
        "pack.switched_on" => format!("switched on {name}"),
        "pack.updated" => format!("looked at what is new in {name}, and took what they chose"),
        _ => format!("switched off {name}"),
    })
}

/// A disposal (W11.3, D-237), which only an admin who may know of all that
/// was in it reads of.
fn disposal(action: &str, values: &Value) -> Said {
    Said::did(match action {
        "disposal.prepared" => "prepared a disposal".to_owned(),
        "disposal.cancelled" => "cancelled a disposal".to_owned(),
        _ => {
            let documents = match values["documents"].as_i64() {
                Some(1) => "1 Document".to_owned(),
                Some(many) => format!("{many} Documents"),
                None => "Documents".to_owned(),
            };
            let alone = if values["alone"] == true {
                ", with no other admin who could"
            } else {
                ""
            };
            format!("approved the disposal of {documents}{alone}")
        }
    })
}

/// A legal hold (W11.2, D-235), which only an admin reads of. What was put on
/// it is named when they can open that.
fn hold(entry: &Telling<'_>, names: &Names) -> Said {
    let values = entry.values;
    let hold = || {
        text(&values["name"]).map_or_else(
            || "a legal hold".to_owned(),
            |name| format!("the legal hold “{name}”"),
        )
    };
    if entry.action == "hold.released" {
        return Said::did(format!("released {}", hold()));
    }
    let what = match text(&values["on"]) {
        Some("folder") => names.folder(&values["other_id"]).map_or_else(
            || "a Folder".to_owned(),
            |path| format!("the Folder {path}"),
        ),
        Some("contact") => format!("everything of {}", entry.related.unwrap_or("a Contact")),
        Some("project") => format!(
            "everything of {}",
            entry
                .related
                .map_or_else(|| names.projects.with_article(), ToOwned::to_owned)
        ),
        _ => entry.related.unwrap_or("a Document").to_owned(),
    };
    Said::did(if entry.action == "hold.placed" {
        format!("placed {} on {what}", hold())
    } else {
        format!("put {what} on {}", hold())
    })
}

/// What our staff did in a company that let them in, and who did (W9.1,
/// D-234).
fn support(action: &str, values: &Value, names: &Names) -> Said {
    let staff = || names.staff(&values["user_id"]);
    // The reason follows it, as for every entry with one.
    let ticket = || text(&values["ticket"]).map(|ticket| format!("Ticket {ticket}."));
    let hours = || {
        let hours = values["hours"].as_i64().unwrap_or(1);
        format!("{hours} hour{}", if hours == 1 { "" } else { "s" })
    };
    let downloads = values["downloads"] == true;
    match action {
        "support.asked" => {
            let mut said = Said::did(if values["emergency"] == true {
                "asked to be let in without an admin, as an emergency".to_owned()
            } else {
                format!(
                    "asked to look at records here for {}{}",
                    hours(),
                    if downloads { ", and to download" } else { "" }
                )
            });
            said.notes.extend(ticket());
            said
        }
        "support.approved" => {
            let folders = values["folders"].as_array().map_or(&[][..], Vec::as_slice);
            let known: Vec<&str> = folders.iter().filter_map(|id| names.folder(id)).collect();
            let mut said = Said::did(format!("let {} in for {}", staff(), hours()));
            // One without a name here is not told of (D-056).
            if !known.is_empty() {
                said.notes.push(format!("Opened: {}.", known.join(", ")));
            }
            if downloads {
                said.notes.push("Downloads were allowed.".to_owned());
            }
            said
        }
        "support.refused" => Said::did(format!("did not let {} in", staff())),
        "support.withdrawn" => Said::did("no longer asks to be let in"),
        "support.emergency" => {
            let mut said = Said::did(format!(
                "let {} in for 1 hour without an admin, as an emergency",
                staff()
            ));
            said.notes.extend(ticket());
            said
        }
        "support.ended" => Said::did(format!("ended the access of {}", staff())),
        _ => Said::did(match text(&values["page"]) {
            Some("searched") => "searched as support",
            Some("download") => "asked for a file as support",
            Some("document") => "opened the page of a Document as support",
            Some("contact") => "opened the page of a Contact as support",
            Some("project") => {
                return Said::did(format!(
                    "opened the page of {} as support",
                    names.projects.with_article()
                ));
            }
            Some("facts") => "opened a page of Facts as support",
            Some("folders") => "opened the Folders page as support",
            Some("search") => "opened the Search page as support",
            Some("contacts") => "opened the Contacts page as support",
            _ => {
                return Said::did(format!(
                    "opened the {} page as support",
                    names.projects.many
                ));
            }
        }),
    }
}

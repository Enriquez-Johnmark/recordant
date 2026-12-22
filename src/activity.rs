//! The Activity log's writer (W2.4, D-063, D-147).
//!
//! Every entry in a company's Activity log is one of the [`Event`]s below,
//! each with its own fields, written with [`record`] in the caller's company
//! transaction, so a change and its entry commit together or not at all. The
//! database adds the row through its one writing function, `activity_add()`
//! (database/sql/0015_one_log_writer.sql), which the console's functions use
//! too. Semgrep refuses an insert into the log anywhere else in the code.
//!
//! Events for features not built yet (Links) are added by
//! the work items that build them, from the list in Section 09.
//!
//! Opening a Version is an access event, written with [`record_access`]:
//! it commits on its own, records where it came from, and gives the
//! [`Logged`] receipt that serving a file or preview needs ("no log, no
//! access", D-060, D-147).
//!
//! The log is read with [`entries`], which keeps to what the person may see
//! by their level on each Folder (W2.7, D-151) and leaves out entries about
//! Documents they cannot open (D-056). A Document's own entries, for its
//! page, are read with [`of_document`] under the same rule (W2.13, D-158).

use std::collections::HashMap;
use std::net::IpAddr;

use laravel::db::{self, Transaction};
use laravel::http::Request;
use laravel::str::{self, Ulid};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::abilities::{Abilities, Ability};
use crate::access::Level;
use crate::sensitivity::Sensitivity;
use crate::trash::{Category, DeletedVersion};
use crate::versions::{Labels, State};
use crate::{details, document_types, mfa, sessions, tenancy};

/// Who sent or accepted an invitation, as its entry records it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// A company admin.
    Admin,
    /// Our staff, from the console (the first admin, W1.4).
    Staff,
}

impl By {
    const fn name(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Staff => "staff",
        }
    }
}

/// A company role as it was before or after a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleState {
    pub id: Ulid,
    pub name: String,
    /// The stored ability names, in their stored order.
    pub abilities: Vec<String>,
}

/// What resetting a person's two-step sign-in removed (W1.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TwoStepRemoved {
    pub user_id: i64,
    /// They had an authenticator app.
    pub app: bool,
    pub passkeys: i64,
    pub recovery_codes_left: i64,
    pub sessions: i64,
}

/// Who a Folder grant is for, as its entry records it (W2.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grantee<'a> {
    /// Everyone with this company role.
    Role { id: Ulid, name: &'a str },
    /// One member.
    Person { user_id: i64 },
}

/// One thing that happened in a company.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event<'a> {
    /// The scan refused an upload (W0.8).
    UploadRejected {
        upload: Ulid,
        filename: &'a str,
        reason: &'a str,
    },
    /// A clean upload became a Document.
    DocumentUploaded {
        document: Ulid,
        upload: Ulid,
        filename: &'a str,
        sha256: &'a str,
        size: i64,
    },
    /// A clean upload became a new Version of a filed Document (W2.13,
    /// D-158).
    VersionAdded {
        version: Ulid,
        number: i32,
        upload: Ulid,
        filename: &'a str,
        sha256: &'a str,
        size: i64,
    },
    /// An Inbox item was filed in a Folder.
    DocumentFiled {
        document: Ulid,
        /// Its Document type (W2.3), by id and by its name at the time.
        document_type: Ulid,
        type_name: &'a str,
        file_as: &'a str,
        folder: Ulid,
        title: &'a str,
        /// The standard details given at filing, where the details history
        /// starts (W2.5, D-156).
        standard: &'a details::Standard,
        /// The values of the type's fields given at filing (D-153).
        details: &'a Value,
        /// Version 1's labels (W2.6, D-157).
        labels: &'a Labels,
    },
    /// A filed Document's title, details or type changed (W2.5, D-156):
    /// the old and new values of only what changed.
    DetailsChanged {
        document: Ulid,
        change: &'a details::Change,
    },
    /// A filed Document moved to another Folder (W2.7).
    DocumentMoved {
        document: Ulid,
        from: Ulid,
        to: Ulid,
    },
    /// A Version was marked Official (W2.2, D-150): from Draft, or again
    /// from Superseded or Withdrawn (a restore), with an optional note.
    VersionMarkedOfficial {
        version: Ulid,
        number: i32,
        old: State,
        note: Option<&'a str>,
    },
    /// The Official Version became Superseded when Version `by` was marked
    /// Official.
    VersionSuperseded { version: Ulid, number: i32, by: i32 },
    /// The Official Version was withdrawn, with a reason and an optional
    /// note; the Document has no Official until one is marked.
    VersionWithdrawn {
        version: Ulid,
        number: i32,
        reason: &'a str,
        note: Option<&'a str>,
    },
    /// A Version's revision label or issue status changed (W2.6, D-157).
    VersionLabelsChanged {
        version: Ulid,
        number: i32,
        old: &'a Labels,
        new: &'a Labels,
    },
    /// A Document was moved to Trash, or back (W2.10, D-155).
    DocumentTrashed { document: Ulid, trashed: bool },
    /// One Version was moved to Trash, or back.
    VersionTrashed {
        version: Ulid,
        number: i32,
        trashed: bool,
    },
    /// A Document in Trash was deleted permanently. `title` is none for a
    /// data-subject erasure, which keeps no title or filename.
    DocumentPermanentlyDeleted {
        document: Ulid,
        folder: Ulid,
        category: Category,
        reason: &'a str,
        title: Option<&'a str>,
        versions: &'a [DeletedVersion],
    },
    /// A Version in Trash was deleted permanently; `title` is its
    /// Document's, none for a data-subject erasure.
    VersionPermanentlyDeleted {
        version: Ulid,
        document: Ulid,
        folder: Ulid,
        category: Category,
        reason: &'a str,
        title: Option<&'a str>,
        deleted: &'a DeletedVersion,
    },
    /// A company admin added a Document type (W2.3, D-153).
    DocumentTypeCreated {
        document_type: Ulid,
        settings: &'a document_types::Settings,
    },
    /// A Document type's name, aliases or default file-as changed.
    DocumentTypeChanged {
        document_type: Ulid,
        old: &'a document_types::Settings,
        new: &'a document_types::Settings,
    },
    /// A Document type was retired, or restored.
    DocumentTypeRetired {
        document_type: Ulid,
        name: &'a str,
        retired: bool,
    },
    /// A Document type no Document had was deleted.
    DocumentTypeDeleted { document_type: Ulid, name: &'a str },
    /// A field was added to a Document type.
    TypeFieldAdded {
        document_type: Ulid,
        field: Ulid,
        kind: document_types::Kind,
        settings: &'a document_types::FieldSettings,
    },
    /// A field's label, or a choice's options, changed.
    TypeFieldChanged {
        document_type: Ulid,
        field: Ulid,
        old: &'a document_types::FieldSettings,
        new: &'a document_types::FieldSettings,
    },
    /// A field was retired, or restored.
    TypeFieldRetired {
        document_type: Ulid,
        field: Ulid,
        label: &'a str,
        retired: bool,
    },
    /// A field no Document had a value for was deleted.
    TypeFieldDeleted {
        document_type: Ulid,
        field: Ulid,
        label: &'a str,
    },
    /// A type's fields were put in another order (by label).
    TypeFieldsReordered {
        document_type: Ulid,
        old: Vec<String>,
        new: Vec<String>,
    },
    /// The Folder a sensitivity label suggests when filing was chosen,
    /// changed or cleared (W2.6, D-157). By id alone: an admin may not know
    /// the name of a Confidential folder another admin chose.
    SuggestedFolderChanged {
        sensitivity: Sensitivity,
        old: Option<Ulid>,
        new: Option<Ulid>,
    },
    /// A person saved a filter (W2.12, D-160), private at first. What it
    /// looks for is never recorded, because it may be a search term (D-060),
    /// nor the name of one that is private.
    FilterSaved { filter: Ulid },
    /// A saved filter's name, or what it looks for, changed: with both names
    /// when it is shared.
    FilterChanged {
        filter: Ulid,
        shared: Option<(&'a str, &'a str)>,
    },
    /// A saved filter was shared with everyone in the company.
    FilterShared { filter: Ulid, name: &'a str },
    /// A shared filter was made private again.
    FilterUnshared { filter: Ulid, name: &'a str },
    /// A saved filter was deleted; with its name when it was shared.
    FilterDeleted {
        filter: Ulid,
        shared: Option<&'a str>,
    },
    /// A Folder was created (W2.7).
    FolderCreated {
        folder: Ulid,
        parent: Option<Ulid>,
        name: &'a str,
    },
    /// A Folder was renamed.
    FolderRenamed {
        folder: Ulid,
        old: &'a str,
        new: &'a str,
    },
    /// A Folder moved under another, or to the top.
    FolderMoved {
        folder: Ulid,
        old_parent: Option<Ulid>,
        new_parent: Option<Ulid>,
    },
    /// A Folder was marked Restricted, or no longer is.
    FolderRestricted { folder: Ulid, restricted: bool },
    /// A Folder was marked Confidential, or no longer is (W2.8, D-152).
    FolderConfidential { folder: Ulid, confidential: bool },
    /// An empty Folder was deleted. `confidential` says whether it was
    /// Confidential then, so its entries stay hidden from admins (D-152).
    FolderDeleted {
        folder: Ulid,
        name: &'a str,
        confidential: bool,
    },
    /// A grant on a Folder was added (`old` none), changed, or removed
    /// (`new` none).
    FolderGrantChanged {
        folder: Ulid,
        grantee: Grantee<'a>,
        old: Option<Level>,
        new: Option<Level>,
    },
    /// A company admin gave themselves `level` on a Confidential folder they
    /// could not open (`old`: their own grant before, if any; W2.8, D-152).
    FolderAdminAddedThemselves {
        folder: Ulid,
        level: Level,
        old: Option<Level>,
    },
    /// A member moved from one role to another (W1.8).
    MemberRoleChanged {
        member: i64,
        old: RoleState,
        new: RoleState,
    },
    /// What a role allows changed (W1.8).
    RoleAbilitiesChanged {
        role: Ulid,
        name: &'a str,
        old: Vec<String>,
        new: Vec<String>,
    },
    /// A company admin reset a member's two-step sign-in (W1.6).
    TwoStepReset { removed: TwoStepRemoved },
    /// Our operator reset someone's two-step sign-in (`mfa:reset`, W1.6).
    TwoStepResetByOperator { removed: TwoStepRemoved },
    /// An invitation was sent (W1.4).
    InvitationSent {
        invitation: Ulid,
        email: &'a str,
        role: &'a str,
        by: By,
    },
    /// An invitation was sent again, with a new link.
    InvitationResent {
        invitation: Ulid,
        email: &'a str,
        role: &'a str,
        by: By,
    },
    /// An invitation was cancelled.
    InvitationCancelled {
        invitation: Ulid,
        email: &'a str,
        role: &'a str,
        by: By,
    },
    /// Someone joined with an invitation.
    InvitationAccepted {
        invitation: Ulid,
        email: &'a str,
        role: &'a str,
        by: By,
    },
}

/// An event as the log stores it.
struct Parts {
    action: &'static str,
    subject_type: &'static str,
    subject: Option<Ulid>,
    payload: Value,
}

impl Event<'_> {
    fn parts(&self) -> Parts {
        let (action, subject_type, subject, payload) = match self {
            Self::UploadRejected {
                upload,
                filename,
                reason,
            } => (
                "upload.rejected",
                "upload",
                Some(*upload),
                json!({ "filename": filename, "reason": reason }),
            ),
            Self::DocumentUploaded {
                document,
                upload,
                filename,
                sha256,
                size,
            } => (
                "document.uploaded",
                "document",
                Some(*document),
                json!({ "upload": upload, "filename": filename, "sha256": sha256, "size": size }),
            ),
            Self::VersionAdded {
                version,
                number,
                upload,
                filename,
                sha256,
                size,
            } => (
                "version.added",
                "version",
                Some(*version),
                json!({ "number": number, "upload": upload, "filename": filename, "sha256": sha256, "size": size }),
            ),
            Self::DocumentFiled {
                document,
                document_type,
                type_name,
                file_as,
                folder,
                title,
                standard,
                details,
                labels,
            } => (
                "document.filed",
                "document",
                Some(*document),
                json!({
                    "type_id": document_type,
                    "type": type_name,
                    "file_as": file_as,
                    "folder_id": folder,
                    "title": title,
                    "reference": standard.reference,
                    "document_date": standard.document_date,
                    "amount": standard.amount,
                    "expiry_date": standard.expiry_date,
                    "event_date": standard.event_date,
                    "paper_original": standard.paper.original,
                    "paper_location": standard.paper.location,
                    "paper_keeper": standard.paper.keeper,
                    "sensitivity": standard.sensitivity,
                    "revision_label": labels.revision_label,
                    "issue_status": labels.issue_status,
                    "details": details,
                }),
            ),
            Self::DetailsChanged { document, change } => (
                "document.details_changed",
                "document",
                Some(*document),
                json!(change),
            ),
            Self::DocumentMoved { document, from, to } => (
                "document.moved",
                "document",
                Some(*document),
                json!({ "old_folder_id": from, "new_folder_id": to }),
            ),
            Self::VersionMarkedOfficial {
                version,
                number,
                old,
                note,
            } => (
                "version.marked_official",
                "version",
                Some(*version),
                json!({ "number": number, "old": old.name(), "new": "official", "note": note }),
            ),
            Self::VersionSuperseded {
                version,
                number,
                by,
            } => (
                "version.superseded",
                "version",
                Some(*version),
                json!({ "number": number, "old": "official", "new": "superseded", "by": by }),
            ),
            Self::VersionWithdrawn {
                version,
                number,
                reason,
                note,
            } => (
                "version.withdrawn",
                "version",
                Some(*version),
                json!({
                    "number": number,
                    "old": "official",
                    "new": "withdrawn",
                    "reason": reason,
                    "note": note,
                }),
            ),
            Self::VersionLabelsChanged {
                version,
                number,
                old,
                new,
            } => (
                "version.labels_changed",
                "version",
                Some(*version),
                json!({ "number": number, "old": old, "new": new }),
            ),
            Self::DocumentTrashed { document, trashed } => (
                if *trashed {
                    "document.trashed"
                } else {
                    "document.restored"
                },
                "document",
                Some(*document),
                json!({}),
            ),
            Self::VersionTrashed {
                version,
                number,
                trashed,
            } => (
                if *trashed {
                    "version.trashed"
                } else {
                    "version.restored"
                },
                "version",
                Some(*version),
                json!({ "number": number }),
            ),
            Self::DocumentPermanentlyDeleted {
                document,
                folder,
                category,
                reason,
                title,
                versions,
            } => (
                "document.permanently_deleted",
                "document",
                Some(*document),
                json!({
                    "folder_id": folder,
                    "category": category.name(),
                    "reason": reason,
                    "title": title,
                    "versions": versions,
                }),
            ),
            Self::VersionPermanentlyDeleted {
                version,
                document,
                folder,
                category,
                reason,
                title,
                deleted,
            } => (
                "version.permanently_deleted",
                "version",
                Some(*version),
                json!({
                    "document_id": document,
                    "folder_id": folder,
                    "category": category.name(),
                    "reason": reason,
                    "title": title,
                    "number": deleted.number,
                    "sha256": deleted.sha256,
                    "size": deleted.size,
                }),
            ),
            Self::SuggestedFolderChanged {
                sensitivity,
                old,
                new,
            } => (
                "sensitivity.suggested_folder_changed",
                "sensitivity",
                None,
                json!({ "sensitivity": sensitivity, "old_folder_id": old, "new_folder_id": new }),
            ),
            Self::FilterSaved { filter } => ("filter.saved", "filter", Some(*filter), json!({})),
            Self::FilterChanged { filter, shared } => (
                "filter.changed",
                "filter",
                Some(*filter),
                shared.map_or_else(|| json!({}), |(old, new)| json!({ "old": old, "new": new })),
            ),
            Self::FilterShared { filter, name } => (
                "filter.shared",
                "filter",
                Some(*filter),
                json!({ "name": name }),
            ),
            Self::FilterUnshared { filter, name } => (
                "filter.unshared",
                "filter",
                Some(*filter),
                json!({ "name": name }),
            ),
            Self::FilterDeleted { filter, shared } => (
                "filter.deleted",
                "filter",
                Some(*filter),
                shared.map_or_else(|| json!({}), |name| json!({ "name": name })),
            ),
            Self::DocumentTypeCreated {
                document_type,
                settings,
            } => (
                "document_type.created",
                "document_type",
                Some(*document_type),
                json!(settings),
            ),
            Self::DocumentTypeChanged {
                document_type,
                old,
                new,
            } => (
                "document_type.changed",
                "document_type",
                Some(*document_type),
                json!({ "old": old, "new": new }),
            ),
            Self::DocumentTypeRetired {
                document_type,
                name,
                retired,
            } => (
                if *retired {
                    "document_type.retired"
                } else {
                    "document_type.restored"
                },
                "document_type",
                Some(*document_type),
                json!({ "name": name }),
            ),
            Self::DocumentTypeDeleted {
                document_type,
                name,
            } => (
                "document_type.deleted",
                "document_type",
                Some(*document_type),
                json!({ "name": name }),
            ),
            Self::TypeFieldAdded {
                document_type,
                field,
                kind,
                settings,
            } => (
                "document_type.field_added",
                "document_type",
                Some(*document_type),
                json!({
                    "field_id": field,
                    "label": settings.label,
                    "kind": kind.name(),
                    "options": settings.options,
                }),
            ),
            Self::TypeFieldChanged {
                document_type,
                field,
                old,
                new,
            } => (
                "document_type.field_changed",
                "document_type",
                Some(*document_type),
                json!({ "field_id": field, "old": old, "new": new }),
            ),
            Self::TypeFieldRetired {
                document_type,
                field,
                label,
                retired,
            } => (
                if *retired {
                    "document_type.field_retired"
                } else {
                    "document_type.field_restored"
                },
                "document_type",
                Some(*document_type),
                json!({ "field_id": field, "label": label }),
            ),
            Self::TypeFieldDeleted {
                document_type,
                field,
                label,
            } => (
                "document_type.field_deleted",
                "document_type",
                Some(*document_type),
                json!({ "field_id": field, "label": label }),
            ),
            Self::TypeFieldsReordered {
                document_type,
                old,
                new,
            } => (
                "document_type.fields_reordered",
                "document_type",
                Some(*document_type),
                json!({ "old": old, "new": new }),
            ),
            Self::FolderCreated {
                folder,
                parent,
                name,
            } => (
                "folder.created",
                "folder",
                Some(*folder),
                json!({ "parent_id": parent, "name": name }),
            ),
            Self::FolderRenamed { folder, old, new } => (
                "folder.renamed",
                "folder",
                Some(*folder),
                json!({ "old": old, "new": new }),
            ),
            Self::FolderMoved {
                folder,
                old_parent,
                new_parent,
            } => (
                "folder.moved",
                "folder",
                Some(*folder),
                json!({ "old_parent_id": old_parent, "new_parent_id": new_parent }),
            ),
            Self::FolderRestricted { folder, restricted } => (
                "folder.restricted_changed",
                "folder",
                Some(*folder),
                json!({ "old": !restricted, "new": restricted }),
            ),
            Self::FolderConfidential {
                folder,
                confidential,
            } => (
                "folder.confidential_changed",
                "folder",
                Some(*folder),
                json!({ "old": !confidential, "new": confidential }),
            ),
            Self::FolderDeleted {
                folder,
                name,
                confidential,
            } => (
                "folder.deleted",
                "folder",
                Some(*folder),
                json!({ "name": name, "confidential": confidential }),
            ),
            Self::FolderGrantChanged {
                folder,
                grantee,
                old,
                new,
            } => (
                "folder.grant_changed",
                "folder",
                Some(*folder),
                json!({
                    "grantee": grantee_json(grantee),
                    "old": old.map(Level::name),
                    "new": new.map(Level::name),
                }),
            ),
            Self::FolderAdminAddedThemselves { folder, level, old } => (
                "folder.admin_added_themselves",
                "folder",
                Some(*folder),
                json!({ "old": old.map(Level::name), "new": level.name() }),
            ),
            Self::MemberRoleChanged { member, old, new } => (
                "member.role_changed",
                "role",
                Some(new.id),
                json!({ "user_id": member, "old": role(old), "new": role(new) }),
            ),
            Self::RoleAbilitiesChanged {
                role,
                name,
                old,
                new,
            } => (
                "role.abilities_changed",
                "role",
                Some(*role),
                json!({ "name": name, "old": old, "new": new }),
            ),
            Self::TwoStepReset { removed } => (
                "member.two_step_reset",
                "user",
                None,
                two_step(removed, None),
            ),
            Self::TwoStepResetByOperator { removed } => (
                "member.two_step_reset",
                "user",
                None,
                two_step(removed, Some("operator")),
            ),
            Self::InvitationSent {
                invitation,
                email,
                role,
                by,
            } => invitation_parts("invitation.sent", *invitation, email, role, *by),
            Self::InvitationResent {
                invitation,
                email,
                role,
                by,
            } => invitation_parts("invitation.resent", *invitation, email, role, *by),
            Self::InvitationCancelled {
                invitation,
                email,
                role,
                by,
            } => invitation_parts("invitation.cancelled", *invitation, email, role, *by),
            Self::InvitationAccepted {
                invitation,
                email,
                role,
                by,
            } => invitation_parts("invitation.accepted", *invitation, email, role, *by),
        };
        Parts {
            action,
            subject_type,
            subject,
            payload,
        }
    }
}

fn grantee_json(grantee: &Grantee<'_>) -> Value {
    match grantee {
        Grantee::Role { id, name } => json!({ "role_id": id, "name": name }),
        Grantee::Person { user_id } => json!({ "user_id": user_id }),
    }
}

fn role(state: &RoleState) -> Value {
    json!({ "role_id": state.id, "name": state.name, "abilities": state.abilities })
}

fn two_step(removed: &TwoStepRemoved, by: Option<&str>) -> Value {
    let mut payload = json!({
        "user_id": removed.user_id,
        "app": removed.app,
        "passkeys": removed.passkeys,
        "recovery_codes_left": removed.recovery_codes_left,
        "sessions": removed.sessions,
    });
    if let (Some(by), Some(fields)) = (by, payload.as_object_mut()) {
        fields.insert("by".to_owned(), Value::from(by));
    }
    payload
}

fn invitation_parts(
    action: &'static str,
    invitation: Ulid,
    email: &str,
    role: &str,
    by: By,
) -> (&'static str, &'static str, Option<Ulid>, Value) {
    (
        action,
        "invitation",
        Some(invitation),
        json!({ "email": email, "role": role, "by": by.name() }),
    )
}

/// Add `event` to `company`'s Activity log, in the caller's transaction,
/// done by `actor` (`None` for our operator or the system).
///
/// # Errors
///
/// Returns the database's error, so the caller's change rolls back with it.
pub async fn record(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: Option<i64>,
    event: &Event<'_>,
) -> laravel::Result<()> {
    let Parts {
        action,
        subject_type,
        subject,
        payload,
    } = event.parts();
    let id = str::ulid();
    let payload = payload.to_string();
    db::query!(
        tx,
        "SELECT activity_add({company}, {id}, {actor}, {action}, {subject_type}, {subject}, {payload}::jsonb)"
    )
    .statement()
    .await?;
    Ok(())
}

/// How long a group of views lasts: views fall in fixed 10-minute buckets
/// on the clock (D-147).
pub const VIEW_BUCKET_SECONDS: u64 = 10 * 60;

/// What a person is told when their download could not be logged (D-147).
pub const DOWNLOAD_NOT_LOGGED: &str =
    "We couldn't record this download, so it didn't start. Please try again.";

/// What a person is told when their view could not be logged.
pub const VIEW_NOT_LOGGED: &str =
    "We couldn't record this view, so it didn't open. Please try again.";

/// How someone opened a Version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Seen in the app (a preview or the viewer). Grouped: one entry per
    /// person, per Version, per 10-minute bucket.
    Viewed,
    /// Downloaded. Every download is an entry of its own.
    Downloaded,
}

impl Access {
    const fn action(self) -> &'static str {
        match self {
            Self::Viewed => "document.viewed",
            Self::Downloaded => "document.downloaded",
        }
    }

    /// What the person is told when this access could not be logged.
    #[must_use]
    pub const fn refusal(self) -> &'static str {
        match self {
            Self::Viewed => VIEW_NOT_LOGGED,
            Self::Downloaded => DOWNLOAD_NOT_LOGGED,
        }
    }
}

/// Where an access came from: its IP address, and its device described as
/// the Account page describes it ("Chrome on Windows"). Only access entries
/// record these (D-147); the database refuses them on any other entry. The
/// Security log records them for every row written during a request (D-148).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    ip: IpAddr,
    device: String,
}

impl Origin {
    /// From the request's IP address and its `User-Agent` header.
    #[must_use]
    pub fn new(ip: IpAddr, user_agent: &str) -> Self {
        Self {
            ip,
            device: sessions::describe_device(user_agent),
        }
    }

    /// Where `request` came from.
    #[must_use]
    pub fn of(request: &Request) -> Self {
        Self::new(
            request.ip(),
            request.header("user-agent").unwrap_or_default(),
        )
    }

    /// The IP address, for the Security log's writer.
    pub(crate) const fn ip(&self) -> IpAddr {
        self.ip
    }

    /// The device, for the Security log's writer.
    pub(crate) fn device(&self) -> &str {
        &self.device
    }
}

/// Proof that an access is in the Activity log, committed. Serving a file
/// or preview takes one, and only [`record_access`] makes one, so nothing
/// can be served without its entry ("no log, no access", D-060).
///
/// ```compile_fail
/// // Outside this module the receipt cannot be made by hand.
/// let receipt = app::activity::Logged { _private: () };
/// ```
#[derive(Debug)]
#[must_use = "serve the file only with the receipt in hand"]
pub struct Logged {
    _private: (),
}

/// The start of the 10-minute bucket that `seconds` (Unix time) falls in.
const fn bucket_start(seconds: u64) -> u64 {
    seconds - seconds % VIEW_BUCKET_SECONDS
}

/// Log that `actor` opened `version` of `document` in `company`, and give
/// the receipt that serving it needs.
///
/// The entry is written and committed in a transaction of its own, before
/// anything is sent, so call this outside any other transaction. A view
/// already logged in its bucket writes nothing and still gives a receipt.
///
/// # Errors
///
/// When the entry cannot be written, reports the cause and returns a 503
/// with the message for the person ([`Access::refusal`]): nothing may be
/// served.
pub async fn record_access(
    company: Ulid,
    actor: i64,
    access: Access,
    document: Ulid,
    version: i32,
    origin: &Origin,
) -> laravel::Result<Logged> {
    let id = str::ulid();
    let action = access.action();
    let ip = origin.ip.to_string();
    let device = origin.device.as_str();
    // The application clock, so tests can travel across a bucket.
    let bucket = match access {
        Access::Viewed => i64::try_from(bucket_start(mfa::now())).ok(),
        Access::Downloaded => None,
    };
    let written = tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT activity_add({company}, {id}, {actor}, {action}, 'document', {document}, NULL,
                                 {version}, {ip}::inet, {device}, to_timestamp({bucket}))"
        )
        .statement()
        .await
    })
    .await;
    match written {
        Ok(_) => Ok(Logged { _private: () }),
        Err(error) => {
            laravel::report(error);
            Err(laravel::abort_with(503, access.refusal()))
        }
    }
}

/// One entry, as the person reading it may see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub id: Ulid,
    /// When, in UTC (`2026-12-12T09:00:00Z`).
    pub at: String,
    pub actor_id: Option<i64>,
    pub action: String,
    pub subject_type: Option<String>,
    pub subject_id: Option<Ulid>,
    /// The Version an access entry opened.
    pub version: Option<i32>,
    /// Where an access came from.
    pub ip: Option<String>,
    pub device: Option<String>,
    /// The old and new values and names; `None` when there are none or
    /// they were blanked on the client's instruction (D-061).
    pub payload: Option<Value>,
}

#[derive(db::FromRow)]
struct Row {
    id: Ulid,
    at: String,
    actor_id: Option<i64>,
    action: String,
    subject_type: Option<String>,
    subject_id: Option<Ulid>,
    version: Option<i32>,
    ip: Option<String>,
    device: Option<String>,
    payload: Option<String>,
}

/// The newest `limit` entries of `company`'s Activity log that `user_id`,
/// with these abilities there, may see (W2.7, D-151):
///
/// - A filed Document's entries, and its Versions' (W2.2), follow the
///   person's level on its Folder: Contribute sees the changes, Manage also
///   the views and downloads, with their IP addresses and devices.
/// - An Inbox item's entries are for the person who uploaded it and for
///   Inbox reviewers (D-092), changes only unless they are an admin; an
///   upload's too.
/// - A Folder's entries are for those who manage it, and for admins unless
///   it is a Confidential folder they cannot see (W2.8, D-152): one inside
///   a Confidential folder they cannot open, or one deleted while
///   Confidential. Every company-wide entry (roles, people, invitations) is
///   for admins only.
/// - Admins manage every Folder except Confidential ones, where they hold
///   only what a grant gives, so a Confidential folder's Documents and
///   Versions are hidden from them too.
/// - A permanent delete's own entry is for admins who manage the Folder it
///   was in, and once that Folder is gone, for admins unless it was deleted
///   while Confidential (W2.10, D-155). One whose payload was blanked names
///   no Folder, so nobody sees it.
/// - Nobody sees any other entry about a Document or Version that no longer
///   exists (D-056). One in Trash keeps its entries, by Folder level.
///
/// # Errors
///
/// Returns the database's error.
pub async fn entries(
    company: Ulid,
    user_id: i64,
    abilities: Abilities,
    limit: i64,
) -> laravel::Result<Vec<Entry>> {
    let admin = abilities.has(Ability::Admin);
    let reviewer = abilities.has(Ability::InboxReview);
    let rows = tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT l.id,
                    to_char(l.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
                    l.actor_id, l.action, l.subject_type, l.subject_id, l.version,
                    host(l.ip) AS ip, l.device, p.payload::text AS payload
             FROM activity_log l
             LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
             LEFT JOIN versions sv
                    ON l.subject_type = 'version' AND sv.company_id = l.company_id AND sv.id = l.subject_id
             LEFT JOIN documents d
                    ON l.subject_type IN ('document', 'version') AND d.company_id = l.company_id
                   AND d.id = CASE l.subject_type WHEN 'version' THEN sv.document_id ELSE l.subject_id END
             LEFT JOIN uploads u
                    ON l.subject_type = 'upload' AND u.company_id = l.company_id AND u.id = l.subject_id
             LEFT JOIN documents ud ON ud.company_id = u.company_id AND ud.id = u.for_document_id
             LEFT JOIN folder_access({user_id}) seen_upload ON seen_upload.folder_id = ud.folder_id
             LEFT JOIN folders sf
                    ON l.subject_type = 'folder' AND sf.company_id = l.company_id AND sf.id = l.subject_id
             LEFT JOIN folders df
                    ON l.action IN ('document.permanently_deleted', 'version.permanently_deleted')
                   AND df.company_id = l.company_id AND df.id = p.payload ->> 'folder_id'
             LEFT JOIN folder_access({user_id}) seen_deleted ON seen_deleted.folder_id = df.id
             LEFT JOIN folder_access({user_id}) seen_above ON seen_above.folder_id = sf.parent_id
             LEFT JOIN folder_access({user_id}) seen
                    ON seen.folder_id = CASE l.subject_type
                                            WHEN 'document' THEN d.folder_id
                                            WHEN 'version' THEN d.folder_id
                                            WHEN 'folder' THEN l.subject_id
                                        END
             WHERE CASE
                       WHEN l.action IN ('document.permanently_deleted', 'version.permanently_deleted')
                           THEN {admin} AND p.payload ->> 'folder_id' IS NOT NULL AND CASE
                               WHEN df.id IS NOT NULL THEN coalesce(seen_deleted.level_rank = 3, false)
                               ELSE NOT EXISTS (
                                   SELECT 1 FROM activity_log dl
                                   JOIN activity_payloads dp ON dp.company_id = dl.company_id AND dp.entry_id = dl.id
                                   WHERE dl.subject_type = 'folder' AND dl.subject_id = p.payload ->> 'folder_id'
                                     AND dl.action = 'folder.deleted' AND dp.payload ->> 'confidential' = 'true')
                           END
                       WHEN l.subject_type IN ('document', 'version') THEN d.id IS NOT NULL AND CASE
                           WHEN d.status = 'inbox'
                               THEN (d.created_by = {user_id} OR {reviewer}) AND ({admin} OR l.version IS NULL)
                           ELSE seen.level_rank = 3 OR (seen.level_rank = 2 AND l.version IS NULL)
                       END
                       WHEN l.subject_type = 'upload' THEN u.id IS NOT NULL AND (u.user_id = {user_id} OR CASE
                           WHEN u.for_document_id IS NULL THEN {reviewer}
                           ELSE seen_upload.level_rank >= 2
                       END)
                       WHEN l.subject_type = 'folder' THEN seen.level_rank = 3 OR ({admin} AND CASE
                           WHEN sf.id IS NOT NULL
                               THEN NOT sf.confidential OR sf.parent_id IS NULL OR seen_above.level_rank IS NOT NULL
                           ELSE NOT EXISTS (
                               SELECT 1 FROM activity_log dl
                               JOIN activity_payloads dp ON dp.company_id = dl.company_id AND dp.entry_id = dl.id
                               WHERE dl.subject_type = 'folder' AND dl.subject_id = l.subject_id
                                 AND dl.action = 'folder.deleted' AND dp.payload ->> 'confidential' = 'true')
                       END)
                       ELSE {admin}
                   END
             ORDER BY l.occurred_at DESC, l.id DESC
             LIMIT {limit}"
        )
        .select_as::<Row>()
        .await
    })
    .await?;
    rows.into_iter()
        .map(|row| {
            let payload = row
                .payload
                .map(|text| serde_json::from_str(&text))
                .transpose()?;
            Ok(Entry {
                id: row.id,
                at: row.at,
                actor_id: row.actor_id,
                action: row.action,
                subject_type: row.subject_type,
                subject_id: row.subject_id,
                version: row.version,
                ip: row.ip,
                device: row.device,
                payload,
            })
        })
        .collect()
}

/// One entry about a Document or one of its Versions, for the Document's
/// page (W2.13, D-158): who by name, and never an id the person could not
/// have, since only named values leave here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DocumentEntry {
    pub id: Ulid,
    /// When, in UTC (`2026-12-12T09:00:00Z`).
    pub at: String,
    pub by: Who,
    pub action: String,
    /// The Version it is about, or that was opened.
    pub number: Option<i32>,
    /// Where an access came from.
    pub ip: Option<String>,
    pub device: Option<String>,
    /// Old and new values and names, under the names the entry has them.
    pub values: Value,
}

/// Who did something, as a Document's page names them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "name", rename_all = "snake_case")]
pub enum Who {
    Member(String),
    /// They have left the company, so its members no longer see their name.
    Left,
    /// Recordant itself, with nobody signed in.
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
}

#[derive(db::FromRow)]
struct DocumentRow {
    id: Ulid,
    at: String,
    actor_id: Option<i64>,
    actor: Option<String>,
    action: String,
    number: Option<i32>,
    ip: Option<String>,
    device: Option<String>,
    payload: Option<String>,
}

/// The newest `limit` entries about `document` and its Versions, for someone
/// holding `level` on its Folder, by the rule [`entries`] follows: Manage
/// sees them all, Contribute the changes but no views or downloads, and View
/// nothing (`None`), so that nothing tells them there is a log to see.
///
/// `folders` holds the path of each Folder the person can open. A Folder
/// named in an entry is given by that path, or left out: they may not know
/// of it (D-056), and it may be gone.
///
/// A Version deleted permanently is no longer the Document's, so its entries
/// are not here; [`entries`] keeps the delete's own for admins (D-155).
///
/// # Errors
///
/// Returns the database's error.
pub async fn of_document(
    tx: &mut Transaction<'_>,
    document: Ulid,
    level: Level,
    folders: &HashMap<Ulid, String>,
    limit: i64,
) -> laravel::Result<Option<Vec<DocumentEntry>>> {
    if level < Level::Contribute {
        return Ok(None);
    }
    let accesses = level >= Level::Manage;
    let rows = db::query!(
        tx,
        "SELECT l.id,
                to_char(l.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
                l.actor_id, a.name AS actor, l.action, coalesce(sv.number, l.version) AS number,
                host(l.ip) AS ip, l.device, p.payload::text AS payload
         FROM activity_log l
         LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         LEFT JOIN versions sv
                ON l.subject_type = 'version' AND sv.company_id = l.company_id AND sv.id = l.subject_id
         LEFT JOIN users a ON a.id = l.actor_id
         LEFT JOIN activity_chain c ON c.company_id = l.company_id AND c.entry_id = l.id
         WHERE l.subject_id IN (SELECT {document} UNION ALL
                                SELECT v.id FROM versions v WHERE v.document_id = {document})
           AND l.subject_type IN ('document', 'version')
           AND ({accesses} OR l.version IS NULL)
         ORDER BY l.occurred_at DESC, c.position DESC, l.id DESC
         LIMIT {limit}"
    )
    .select_as::<DocumentRow>()
    .await?;
    rows.into_iter()
        .map(|row| {
            let payload = row
                .payload
                .map(|text| serde_json::from_str::<Value>(&text))
                .transpose()?
                .unwrap_or_default();
            Ok(DocumentEntry {
                values: shown(&row.action, &payload, folders),
                id: row.id,
                at: row.at,
                by: Who::new(row.actor_id, row.actor),
                action: row.action,
                number: row.number,
                ip: row.ip,
                device: row.device,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()
        .map(Some)
}

/// What a Document's page is given of an entry's payload: the values its
/// sentence needs, by name. An id is left out or turned into what the person
/// may know, so an event whose values are not listed here shows none.
fn shown(action: &str, payload: &Value, folders: &HashMap<Ulid, String>) -> Value {
    let folder = |name: &str| {
        payload[name]
            .as_str()
            .and_then(|id| id.parse::<Ulid>().ok())
            .and_then(|id| folders.get(&id))
    };
    let named = |names: &[&str]| -> Value {
        names
            .iter()
            .map(|name| ((*name).to_owned(), payload[*name].clone()))
            .collect::<serde_json::Map<_, _>>()
            .into()
    };
    match action {
        "document.uploaded" | "version.added" => named(&["filename", "size"]),
        "document.filed" => {
            let mut values = named(&["type", "file_as", "title"]);
            values["folder"] = json!(folder("folder_id"));
            values
        }
        "document.details_changed" => named(&["old", "new", "labels"]),
        "document.moved" => json!({
            "from": folder("old_folder_id"),
            "to": folder("new_folder_id"),
        }),
        "version.marked_official" => named(&["old", "note"]),
        "version.superseded" => named(&["by"]),
        "version.withdrawn" => named(&["reason", "note"]),
        "version.labels_changed" => named(&["old", "new"]),
        _ => json!({}),
    }
}

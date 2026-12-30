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
//! The log is read with [`read`], which keeps to what the person may see
//! by their level on each Folder (W2.7, D-151) and leaves out entries about
//! Documents they cannot open (D-056). A Document's own entries, for its
//! page, are read with [`of_document`] under the same rule (W2.13, D-158).
//! `src/activity_words.rs` puts entries in words, and `src/activity_list.rs`
//! makes the Activity page and its export of them (W5.4, D-162).

use std::collections::HashMap;
use std::net::IpAddr;

use laravel::db::{self, Transaction};
use laravel::http::Request;
use laravel::str::{self, Ulid};
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::abilities::{Abilities, Ability};
use crate::access::Level;
use crate::activity_words::{self, Kind, Names, Telling, Told};
use crate::ai::Feature;
use crate::checklists::Checklist;
use crate::facts::{Did as FactDid, Said};
use crate::fixity::Outcome;
use crate::links::To;
use crate::portal::Sender;
use crate::put_aside::PutAsideFor;
use crate::relations::Relation;
use crate::requests::Of;
use crate::retention::Rule;
use crate::sensitivity::Sensitivity;
use crate::single_sign_on::Required;
use crate::trash::{Category, DeletedVersion};
use crate::versions::{Labels, State};
use crate::{
    connections, contacts, details, document_types, forms, mfa, notifications, projects, sessions,
    sharing, tenancy, webhooks,
};

pub use crate::activity_words::Who;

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
    /// The scanner found a virus in an upload (W3.3, D-047).
    UploadInfected {
        upload: Ulid,
        filename: &'a str,
        virus: &'a str,
        sha256: &'a str,
    },
    /// An upload could not be checked completely and waits for an admin
    /// (W3.3, D-048).
    UploadHeld {
        upload: Ulid,
        filename: &'a str,
        /// `password` or `unfinished`.
        held_for: &'a str,
        sha256: &'a str,
    },
    /// An admin accepted the risk of a held upload, or refused it.
    HeldUploadDecided {
        upload: Ulid,
        filename: &'a str,
        held_for: &'a str,
        accepted: bool,
        sha256: &'a str,
    },
    /// Our staff let through an upload that the scanner takes for a virus.
    UploadReleased {
        upload: Ulid,
        filename: &'a str,
        virus: &'a str,
        reason: &'a str,
    },
    /// A clean upload became a Document.
    DocumentUploaded {
        document: Ulid,
        upload: Ulid,
        filename: &'a str,
        sha256: &'a str,
        size: i64,
        /// The template we made the file of (W14.10, D-217).
        template: Option<Ulid>,
        /// The scan it was split off, and which of its pages it is (W14.4,
        /// D-249).
        scan: Option<(Ulid, &'a str)>,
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
    /// `document` was given `relation` to `other` (W9.2, D-166). Each of the
    /// two gets such an entry, read from its own side; it names the other by
    /// key, and only someone who can open that one sees the entry.
    DocumentRelated {
        document: Ulid,
        relation: Relation,
        other: Ulid,
    },
    /// Another Document, or a new Version of one, was filed with a file this
    /// one holds too (W3.8, D-056). It is for those who manage this one's
    /// Folder: the person who filed the other may not know of this one.
    SameFileFiled {
        document: Ulid,
        other: Ulid,
    },
    /// It was taken out of the Inbox without being filed: the same file was
    /// in Recordant already (W3.8, D-194), or it is not needed (W3.7, D-247).
    InboxItemPutAside {
        document: Ulid,
        why: PutAsideFor,
    },
    /// A scan in the Inbox was split into the papers in it, each some of its
    /// pages, and kept (W14.4, D-249).
    ScanSplit {
        document: Ulid,
        parts: &'a [String],
    },
    /// It was put back in the Inbox.
    InboxItemPutBack {
        document: Ulid,
    },
    /// It was out of the Inbox for 30 days and is deleted for good.
    InboxItemDeleted {
        document: Ulid,
        title: Option<&'a str>,
        /// Who had sent it, who may still read this.
        sent_by: Option<i64>,
        files: &'a [DeletedVersion],
    },
    /// A scan that was split is deleted for good, as one of its papers is.
    /// After an erasure its name is not kept.
    SplitScanDeleted {
        document: Ulid,
        title: Option<&'a str>,
        sent_by: Option<i64>,
        files: &'a [DeletedVersion],
    },
    /// The file of an upload that was refused 30 days ago is deleted.
    UploadCleared {
        upload: Ulid,
        filename: &'a str,
    },
    /// `asked_of` is asked for a Document of a type for a Contact or a
    /// Project (W10.3, D-231). What is needed in words is with the request,
    /// and not here.
    DocumentRequested {
        request: Ulid,
        to: To,
        record: Ulid,
        type_name: &'a str,
        asked_of: Of,
        due_on: Option<Date>,
    },
    RequestCancelled {
        request: Ulid,
        to: To,
        record: Ulid,
        type_name: &'a str,
        asked_of: Of,
    },
    /// `document` is what `asked_by` had asked for.
    RequestFilled {
        request: Ulid,
        document: Ulid,
        asked_by: i64,
    },
    /// A checklist was added, changed or deleted (W10.3).
    ChecklistChanged {
        old: Option<&'a Checklist>,
        new: Option<&'a Checklist>,
    },
    /// A Contact or a Project got another checklist, or none.
    ChecklistGiven {
        to: To,
        record: Ulid,
        old: Option<&'a str>,
        new: Option<&'a str>,
    },
    /// Someone commented on `document` (W10.6, D-230). What they wrote is
    /// with the Document, and not here.
    Commented {
        document: Ulid,
        comment: Ulid,
    },
    /// The comment was deleted, by who wrote it when it was their `own`.
    CommentDeleted {
        document: Ulid,
        comment: Ulid,
        own: bool,
    },
    /// That relation was removed.
    DocumentUnrelated {
        document: Ulid,
        relation: Relation,
        other: Ulid,
    },
    /// `document` was linked to the Contact or Project `other` (W6.3,
    /// D-179), named by key: its name is read when the entry is.
    DocumentLinked {
        document: Ulid,
        link_type: &'a str,
        to: To,
        other: Ulid,
    },
    /// That Link was removed.
    DocumentUnlinked {
        document: Ulid,
        link_type: &'a str,
        to: To,
        other: Ulid,
    },
    /// A Version was marked Official (W2.2, D-150): from Draft, or again
    /// from Superseded or Withdrawn (a restore), with an optional note.
    VersionMarkedOfficial {
        version: Ulid,
        number: i32,
        old: State,
        note: Option<&'a str>,
        /// Why it became Official without the approval its Document type asks
        /// for, when it did (W10.1, D-233).
        unapproved: Option<&'a str>,
    },
    /// Someone asked for the approval of a Version (W10.1, D-233).
    ApprovalAsked {
        version: Ulid,
        number: i32,
    },
    /// It was approved for one of its steps, of so many.
    VersionApproved {
        version: Ulid,
        number: i32,
        step: i32,
        steps: i32,
    },
    /// Its approval was refused, with a reason.
    ApprovalRejected {
        version: Ulid,
        number: i32,
        reason: &'a str,
    },
    /// It waits for approval no more.
    ApprovalCancelled {
        version: Ulid,
        number: i32,
    },
    /// The Official Version became Superseded when Version `by` was marked
    /// Official.
    VersionSuperseded {
        version: Ulid,
        number: i32,
        by: i32,
    },
    /// The Official Version was withdrawn, with a reason and an optional
    /// note; the Document has no Official until one is marked.
    VersionWithdrawn {
        version: Ulid,
        number: i32,
        reason: &'a str,
        note: Option<&'a str>,
    },
    /// A check found a Version's stored file changed or gone, or found it as
    /// it was stored again after that (W5.3, D-196).
    VersionFileChecked {
        version: Ulid,
        number: i32,
        outcome: Outcome,
    },
    /// A Version's revision label or issue status changed (W2.6, D-157).
    VersionLabelsChanged {
        version: Ulid,
        number: i32,
        old: &'a Labels,
        new: &'a Labels,
    },
    /// A Document was moved to Trash, or back (W2.10, D-155).
    DocumentTrashed {
        document: Ulid,
        trashed: bool,
    },
    /// One Version was moved to Trash, or back.
    VersionTrashed {
        version: Ulid,
        number: i32,
        trashed: bool,
    },
    /// An admin had the text of a Version read again (W4.3, D-203).
    VersionReadAgain {
        version: Ulid,
        number: i32,
    },
    /// The text of its pages, up to this one, went to AI for someone (W14.1,
    /// D-259).
    VersionSentToAi {
        version: Ulid,
        number: i32,
        feature: Feature,
        pages: i32,
    },
    /// Someone confirmed the line items found in it, or refused them (W14.5,
    /// D-218). What they say is not here: it is in the file.
    VersionLinesAnswered {
        version: Ulid,
        number: i32,
        confirmed: bool,
    },
    /// What the Version says of a Contact or a Project was recorded as a
    /// Fact, said again, or is no longer held (W14.12, D-222).
    VersionFact {
        version: Ulid,
        number: i32,
        did: FactDid,
        fact: Ulid,
        to: To,
        other: Ulid,
        said: &'a Said,
        page: Option<i32>,
        /// AI proposed it, and whoever did this confirmed it (W14.15).
        proposed: bool,
    },
    /// Someone refused a Fact that AI proposed (W14.15, D-263). What it said
    /// is not here: only the name, which is the company's own.
    VersionFactRefused {
        version: Ulid,
        number: i32,
        name: &'a str,
        page: i32,
    },
    /// Someone looked at the Facts of a Contact or a Project (D-222).
    FactsViewed {
        to: To,
        record: Ulid,
    },
    /// Someone gave the password of its file, and there is a copy that opens
    /// without it (W14.7, D-219).
    VersionUnlocked {
        version: Ulid,
        number: i32,
    },
    /// That copy was taken away again, with its text.
    VersionLockedAgain {
        version: Ulid,
        number: i32,
    },
    /// A virus was found in its file when it was unlocked.
    VersionInfected {
        version: Ulid,
        number: i32,
        /// The virus, as the scanner calls it.
        virus: &'a str,
    },
    /// The scanner found a virus in its file, which had passed when it
    /// arrived (W16.8, D-257).
    VersionVirusStored {
        version: Ulid,
        number: i32,
        /// The virus, as the scanner calls it.
        virus: &'a str,
    },
    /// The scanner no longer finds the virus it found there.
    VersionVirusGone {
        version: Ulid,
        number: i32,
        virus: &'a str,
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
    DocumentTypeDeleted {
        document_type: Ulid,
        name: &'a str,
    },
    /// The Folder a Document type starts with when a file is attached to a
    /// Contact or Project changed (W6.4, D-180); none for no Folder.
    DefaultFolderChanged {
        document_type: Ulid,
        name: &'a str,
        old: Option<Ulid>,
        new: Option<Ulid>,
    },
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
    /// Who approves the Versions of a type, and in which order, changed
    /// (W10.1, D-233): each step a role by its name, or a person by id.
    TypeStepsChanged {
        document_type: Ulid,
        old: Vec<Value>,
        new: Vec<Value>,
    },
    /// How long the Documents of a type are kept changed (W11.1, D-236).
    TypeRetentionChanged {
        document_type: Ulid,
        old: Option<&'a Rule>,
        new: Option<&'a Rule>,
    },
    /// A Fact was put on the list of what a type usually says (W14.13, D-224).
    TypeFactAdded {
        document_type: Ulid,
        fact: Ulid,
        new: Value,
    },
    /// One on that list changed.
    TypeFactChanged {
        document_type: Ulid,
        fact: Ulid,
        old: Value,
        new: Value,
    },
    /// One was taken off that list.
    TypeFactRemoved {
        document_type: Ulid,
        fact: Ulid,
        name: &'a str,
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
    FilterSaved {
        filter: Ulid,
    },
    /// A saved filter's name, or what it looks for, changed: with both names
    /// when it is shared.
    FilterChanged {
        filter: Ulid,
        shared: Option<(&'a str, &'a str)>,
    },
    /// A saved filter was shared with everyone in the company.
    FilterShared {
        filter: Ulid,
        name: &'a str,
    },
    /// A shared filter was made private again.
    FilterUnshared {
        filter: Ulid,
        name: &'a str,
    },
    /// A saved filter was deleted; with its name when it was shared.
    FilterDeleted {
        filter: Ulid,
        shared: Option<&'a str>,
    },
    /// A Contact was added (W6.1, D-163), with what it holds.
    ContactAdded {
        contact: Ulid,
        card: &'a contacts::Card,
    },
    /// A Contact changed: the old and new values of only what changed.
    ContactChanged {
        contact: Ulid,
        change: &'a forms::Change,
    },
    /// A Contact was deleted, or restored.
    ContactDeleted {
        contact: Ulid,
        name: &'a str,
        deleted: bool,
    },
    /// A Contact or a Project was merged into the one that is `kept`, or that
    /// was undone (W14.13, D-225). The entry is `kept`'s.
    Merged {
        to: To,
        kept: Ulid,
        merged: Ulid,
        undone: bool,
    },
    /// A Contact was erased for good, on a person's request (W11.4, D-215).
    /// It says nothing of who it was.
    ContactErased {
        contact: Ulid,
    },
    /// The details of so many entries were blanked, on a person's request.
    DetailsErased {
        entries: usize,
    },
    /// Contacts came in from a CSV file: how many, and how many rows were
    /// skipped because they were already there. Each of them names `batch`.
    ContactsImported {
        batch: Ulid,
        contacts: usize,
        skipped: usize,
    },
    /// Someone began to import many files into this Folder (W15.4, D-220),
    /// and so many Folders were made for them. Each file has its own entries.
    ImportStarted {
        folder: Ulid,
        import: Ulid,
        files: usize,
        folders: usize,
    },
    /// They stopped it before all of it was sent. The Folder may be gone.
    ImportStopped {
        folder: Option<Ulid>,
        import: Ulid,
        not_sent: i64,
    },
    /// A Project was added (W6.2, D-164), with what it holds.
    ProjectAdded {
        project: Ulid,
        card: &'a projects::Card,
    },
    /// A Project changed: the old and new values of only what changed.
    ProjectChanged {
        project: Ulid,
        change: &'a forms::Change,
    },
    /// A Project was deleted.
    ProjectDeleted {
        project: Ulid,
        name: &'a str,
    },
    /// A Project was restored; `change` holds its code when it got another.
    ProjectRestored {
        project: Ulid,
        name: &'a str,
        change: &'a forms::Change,
    },
    /// An admin chose what the company calls its Projects.
    ProjectWordChanged {
        old: &'a projects::Word,
        new: &'a projects::Word,
    },
    /// An admin added a Link type (W6.3, D-179).
    LinkTypeAdded {
        link_type: Ulid,
        name: &'a str,
    },
    LinkTypeRenamed {
        link_type: Ulid,
        old: &'a str,
        new: &'a str,
    },
    /// A Link type was retired, or brought back.
    LinkTypeRetired {
        link_type: Ulid,
        name: &'a str,
        retired: bool,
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
    FolderRestricted {
        folder: Ulid,
        restricted: bool,
    },
    /// A Folder was marked Confidential, or no longer is (W2.8, D-152).
    FolderConfidential {
        folder: Ulid,
        confidential: bool,
    },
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
    /// The company added a role of its own (W7.1).
    RoleCreated {
        role: Ulid,
        name: &'a str,
        abilities: Vec<String>,
    },
    /// A role got another name (W7.1).
    RoleRenamed {
        role: Ulid,
        old: &'a str,
        new: &'a str,
    },
    /// A role nobody had was deleted (W7.1).
    RoleDeleted {
        role: Ulid,
        name: &'a str,
        abilities: Vec<String>,
    },
    /// An admin ended a member's access (W7.1).
    MemberDeactivated {
        member: i64,
        role: &'a str,
    },
    /// An admin gave a deactivated person their access back (W7.1).
    MemberReactivated {
        member: i64,
        role: &'a str,
    },
    /// The company chose another idle time, in minutes (W7.1).
    IdleTimeChanged {
        old: i16,
        new: i16,
    },
    /// The company's admins get this log's fingerprint by email every week, or
    /// no longer (W11.6).
    FingerprintEmailsChanged {
        on: bool,
    },
    /// What the company requires people to sign in with (W15.8, D-221); none
    /// when a password will do.
    SignInChanged {
        old: Option<&'a Required>,
        new: Option<&'a Required>,
    },
    /// Our staff exported every record of the company, because this admin of
    /// theirs asked (W7.3, D-181).
    CompanyExported {
        asked_by: i64,
        reason: &'a str,
    },
    /// We let the company's people sign in with a password again, at an
    /// admin's request: its accounts elsewhere no longer worked (W15.8).
    PasswordsAllowed {
        old: &'a Required,
        asked_by: i64,
        reason: &'a str,
    },
    /// We corrected the company's own record: what it was and is, of what
    /// changed, and why (D-264).
    CompanyCorrected {
        old: &'a Value,
        new: &'a Value,
        reason: &'a str,
    },
    /// An admin asked for an export of every record of the company (W9.6).
    CompanyExportAsked,
    /// Someone of our staff asked to be let in (W9.1, D-234).
    SupportAsked {
        access: Ulid,
        emergency: bool,
        ticket: &'a str,
        reason: &'a str,
        hours: i16,
        downloads: bool,
    },
    /// An admin let that one in, to these Folders and what is in them.
    SupportApproved {
        access: Ulid,
        staff: i64,
        hours: i16,
        downloads: bool,
        folders: &'a [Ulid],
    },
    /// An admin did not let that one in.
    SupportRefused {
        access: Ulid,
        staff: i64,
    },
    /// That one no longer asks.
    SupportWithdrawn {
        access: Ulid,
    },
    /// A second one of our staff let the first in, with no admin.
    SupportEmergency {
        access: Ulid,
        staff: i64,
        ticket: &'a str,
        reason: &'a str,
    },
    /// Someone ended it before its time.
    SupportEnded {
        access: Ulid,
        staff: i64,
    },
    /// Someone of ours opened a page: which one, and what it is about.
    SupportOpened {
        page: &'static str,
        about: Option<(&'static str, Ulid)>,
    },
    /// An admin keeps a Document until a day, longer than its type says
    /// (W11.1, D-236).
    DocumentKeptLonger {
        document: Ulid,
        old: Option<Date>,
        until: Date,
        reason: &'a str,
    },
    /// They no longer do.
    DocumentKeptAsUsual {
        document: Ulid,
        old: Date,
    },
    /// Someone connected other software, which works with their rights, or
    /// its connection was ended (W15.1, D-240).
    ConnectionMade {
        connection: Ulid,
        name: &'a str,
        scopes: &'a [connections::Scope],
        days: i64,
    },
    ConnectionEnded {
        connection: Ulid,
        name: &'a str,
    },
    /// A link to the Official Version for someone outside (W12.1, D-248).
    DocumentShared {
        document: Ulid,
        number: i32,
        for_whom: &'a str,
        days: i64,
        download: bool,
        password: bool,
    },
    ShareLinkEnded {
        document: Ulid,
        number: i32,
        for_whom: &'a str,
    },
    /// An admin invited `person`, who is outside the company, to its portal
    /// (W12.2, D-250), or sent them a new link. Their name is with them, in
    /// `outside_people`, and never here.
    OutsideInvited {
        person: Ulid,
        again: bool,
    },
    /// They used the link.
    OutsideJoined {
        person: Ulid,
    },
    OutsideEnded {
        person: Ulid,
    },
    /// The access of everyone outside ended, after a restore from backup.
    OutsideAllEnded {
        people: u64,
    },
    /// What `person` may do in a Folder: none is nothing, true is to
    /// download as well.
    FolderOutsideChanged {
        folder: Ulid,
        person: Ulid,
        old: Option<bool>,
        new: Option<bool>,
    },
    /// Every link of the company, after a restore from backup.
    ShareLinksEnded {
        links: u64,
    },
    /// Someone made a link through which `link`'s person sends files (W12.3,
    /// D-254). Whom it is for is with the link, in `upload_links`.
    UploadLinkMade {
        link: Ulid,
        needed: &'a str,
        days: i64,
        files: i32,
        megabytes: i64,
    },
    /// Whoever has it began to send.
    UploadLinkUsed {
        link: Ulid,
    },
    /// Someone ended it, or, by nobody, whoever used it was done.
    UploadLinkEnded {
        link: Ulid,
    },
    /// Every upload link of the company, after a restore from backup.
    UploadLinksEnded {
        links: u64,
    },
    /// Whether people may make them.
    UploadLinksChanged {
        on: bool,
    },
    /// An admin turned AI on for the company, or off (W14.1, D-259); nobody
    /// did when a restore from backup turned it off.
    AiSwitched {
        on: bool,
    },
    /// An admin gave the company an address for scans (W10.4, D-256), or
    /// another one in its place. The address itself is what lets mail in, so
    /// it is not here.
    MailAddressMade {
        again: bool,
    },
    MailAddressEnded,
    /// An admin approved a sender, whose files go to the Inbox of `person`.
    MailSenderApproved {
        sender: Ulid,
        email: &'a str,
        person: i64,
    },
    MailSenderRemoved {
        sender: Ulid,
        email: &'a str,
        person: i64,
    },
    /// An email was held for an admin. Whom it is from is with it, in
    /// `mail_messages`.
    MailWasHeld {
        mail: Ulid,
    },
    MailLetIn {
        mail: Ulid,
        person: i64,
    },
    /// By an admin, or by nobody after 30 days.
    MailRemoved {
        mail: Ulid,
    },
    /// Who may make them.
    SharingChanged {
        old: &'a str,
        new: &'a str,
    },
    /// What its software is told of, and where (W15.2, D-241).
    WebhookSet {
        connection: Ulid,
        name: &'a str,
        url: &'a str,
        events: &'a [&'static str],
    },
    WebhookSecretChanged {
        connection: Ulid,
        name: &'a str,
    },
    WebhookRemoved {
        connection: Ulid,
        name: &'a str,
    },
    /// By us, when nothing got through for too long.
    WebhookStopped {
        connection: Ulid,
        name: &'a str,
    },
    /// An admin switched an industry pack on, took what a newer version adds,
    /// or switched it off (W13.1, D-238). Each type and Folder has an entry
    /// of its own.
    PackSwitchedOn {
        pack: Ulid,
        name: &'a str,
        number: i32,
    },
    PackUpdated {
        pack: Ulid,
        name: &'a str,
        number: i32,
    },
    PackSwitchedOff {
        pack: Ulid,
        name: &'a str,
    },
    /// An admin prepared a disposal (W11.3, D-237). Who may know of it is the
    /// database's `disposals_seen_by`, of these three entries too.
    DisposalPrepared {
        disposal: Ulid,
    },
    /// One was cancelled.
    DisposalCancelled {
        disposal: Ulid,
    },
    /// One was approved, and its Documents deleted for good; `alone` when
    /// nobody but who prepared it could.
    DisposalDone {
        disposal: Ulid,
        documents: usize,
        alone: bool,
    },
    /// An admin placed a legal hold (W11.2, D-235), `on` something first.
    HoldPlaced {
        hold: Ulid,
        name: &'a str,
        reason: &'a str,
        on: (&'static str, Ulid),
    },
    /// An admin put something more on it.
    HoldExtended {
        hold: Ulid,
        name: &'a str,
        on: (&'static str, Ulid),
    },
    /// An admin released it, with all that was on it.
    HoldReleased {
        hold: Ulid,
        name: &'a str,
        reason: &'a str,
    },
    /// We restored the database from a backup made at `to`, so what happened
    /// after it is gone (W7.4, D-199). `entries` is how many entries were
    /// left, and `lost` at least how many were not, as far as a digest says.
    RestoredFromBackup {
        to: Timestamp,
        reason: &'a str,
        entries: i64,
        lost: i64,
    },
    /// A company admin reset a member's two-step sign-in (W1.6).
    TwoStepReset {
        removed: TwoStepRemoved,
    },
    /// Our operator reset someone's two-step sign-in (`mfa:reset`, W1.6).
    TwoStepResetByOperator {
        removed: TwoStepRemoved,
    },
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
            Self::UploadInfected {
                upload,
                filename,
                virus,
                sha256,
            } => (
                "upload.infected",
                "upload",
                Some(*upload),
                json!({ "filename": filename, "virus": virus, "sha256": sha256 }),
            ),
            Self::UploadHeld {
                upload,
                filename,
                held_for,
                sha256,
            } => (
                "upload.held",
                "upload",
                Some(*upload),
                json!({ "filename": filename, "held_for": held_for, "sha256": sha256 }),
            ),
            Self::HeldUploadDecided {
                upload,
                filename,
                held_for,
                accepted,
                sha256,
            } => (
                if *accepted {
                    "upload.accepted"
                } else {
                    "upload.refused"
                },
                "upload",
                Some(*upload),
                json!({ "filename": filename, "held_for": held_for, "sha256": sha256 }),
            ),
            Self::UploadReleased {
                upload,
                filename,
                virus,
                reason,
            } => (
                "upload.released",
                "upload",
                Some(*upload),
                json!({ "filename": filename, "virus": virus, "reason": reason }),
            ),
            Self::DocumentUploaded {
                document,
                upload,
                filename,
                sha256,
                size,
                template,
                scan,
            } => ("document.uploaded", "document", Some(*document), {
                let mut kept = json!({ "upload": upload, "filename": filename, "sha256": sha256, "size": size });
                if let Some(template) = template {
                    kept["other_id"] = json!(template);
                }
                if let Some((scan, pages)) = scan {
                    kept["scan_id"] = json!(scan);
                    kept["pages"] = json!(pages);
                }
                kept
            }),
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
            Self::DocumentRelated {
                document,
                relation,
                other,
            } => (
                "document.related",
                "document",
                Some(*document),
                json!({ "relation": relation.name(), "other_id": other }),
            ),
            Self::SameFileFiled { document, other } => (
                "document.same_file_filed",
                "document",
                Some(*document),
                json!({ "other_id": other }),
            ),
            Self::InboxItemPutAside { document, why } => (
                "document.put_aside",
                "document",
                Some(*document),
                json!({ "why": why.name() }),
            ),
            Self::ScanSplit { document, parts } => (
                "document.split",
                "document",
                Some(*document),
                json!({ "parts": parts }),
            ),
            Self::SplitScanDeleted {
                document,
                title,
                sent_by,
                files,
            } => (
                "document.inbox_deleted",
                "document",
                Some(*document),
                json!({ "title": title, "sent_by": sent_by, "versions": files, "why": "split" }),
            ),
            Self::InboxItemPutBack { document } => {
                ("document.put_back", "document", Some(*document), json!({}))
            }
            Self::InboxItemDeleted {
                document,
                title,
                sent_by,
                files,
            } => (
                "document.inbox_deleted",
                "document",
                Some(*document),
                json!({ "title": title, "sent_by": sent_by, "versions": files }),
            ),
            Self::UploadCleared { upload, filename } => (
                "upload.cleared",
                "upload",
                Some(*upload),
                json!({ "filename": filename }),
            ),
            Self::DocumentRequested {
                request,
                to,
                record,
                type_name,
                asked_of,
                due_on,
            } => (
                match to {
                    To::Contact => "contact.document_requested",
                    To::Project => "project.document_requested",
                },
                to.name(),
                Some(*record),
                {
                    let mut details =
                        json!({ "request_id": request, "type": type_name, "due_on": due_on });
                    let (name, id) = asked_of.logged();
                    details[name] = id;
                    details
                },
            ),
            Self::RequestCancelled {
                request,
                to,
                record,
                type_name,
                asked_of,
            } => (
                match to {
                    To::Contact => "contact.request_cancelled",
                    To::Project => "project.request_cancelled",
                },
                to.name(),
                Some(*record),
                {
                    let mut details = json!({ "request_id": request, "type": type_name });
                    let (name, id) = asked_of.logged();
                    details[name] = id;
                    details
                },
            ),
            Self::RequestFilled {
                request,
                document,
                asked_by: _,
            } => (
                "document.request_filled",
                "document",
                Some(*document),
                json!({ "request_id": request }),
            ),
            Self::ChecklistChanged { old, new } => {
                let types = |list: &Checklist| {
                    let names: Vec<_> = list.types.iter().map(|one| one.name.as_str()).collect();
                    json!({ "name": list.name, "types": names.join(", ") })
                };
                (
                    match (old, new) {
                        (None, _) => "checklist.added",
                        (_, None) => "checklist.deleted",
                        _ => "checklist.changed",
                    },
                    "checklist",
                    old.or(*new).map(|list| list.id),
                    json!({ "old": old.map(types), "new": new.map(types) }),
                )
            }
            Self::ChecklistGiven {
                to,
                record,
                old,
                new,
            } => (
                match to {
                    To::Contact => "contact.checklist_changed",
                    To::Project => "project.checklist_changed",
                },
                to.name(),
                Some(*record),
                json!({ "old": { "checklist": old }, "new": { "checklist": new } }),
            ),
            Self::Commented { document, comment } => (
                "document.commented",
                "document",
                Some(*document),
                json!({ "comment_id": comment }),
            ),
            Self::CommentDeleted {
                document,
                comment,
                own,
            } => (
                "document.comment_deleted",
                "document",
                Some(*document),
                json!({ "comment_id": comment, "own": own }),
            ),
            Self::DocumentUnrelated {
                document,
                relation,
                other,
            } => (
                "document.unrelated",
                "document",
                Some(*document),
                json!({ "relation": relation.name(), "other_id": other }),
            ),
            Self::DocumentLinked {
                document,
                link_type,
                to,
                other,
            } => (
                "document.linked",
                "document",
                Some(*document),
                json!({ "link_type": link_type, "to": to, "other_id": other }),
            ),
            Self::DocumentUnlinked {
                document,
                link_type,
                to,
                other,
            } => (
                "document.unlinked",
                "document",
                Some(*document),
                json!({ "link_type": link_type, "to": to, "other_id": other }),
            ),
            Self::VersionMarkedOfficial {
                version,
                number,
                old,
                note,
                unapproved,
            } => {
                let mut values =
                    json!({ "number": number, "old": old.name(), "new": "official", "note": note });
                if let Some(reason) = unapproved {
                    values["unapproved"] = json!(true);
                    values["reason"] = json!(reason);
                }
                ("version.marked_official", "version", Some(*version), values)
            }
            Self::ApprovalAsked { version, number } => (
                "version.approval_asked",
                "version",
                Some(*version),
                json!({ "number": number }),
            ),
            Self::VersionApproved {
                version,
                number,
                step,
                steps,
            } => (
                "version.approved",
                "version",
                Some(*version),
                json!({ "number": number, "step": step, "steps": steps }),
            ),
            Self::ApprovalRejected {
                version,
                number,
                reason,
            } => (
                "version.approval_rejected",
                "version",
                Some(*version),
                json!({ "number": number, "reason": reason }),
            ),
            Self::ApprovalCancelled { version, number } => (
                "version.approval_cancelled",
                "version",
                Some(*version),
                json!({ "number": number }),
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
            Self::VersionFileChecked {
                version,
                number,
                outcome,
            } => (
                if *outcome == Outcome::Sound {
                    "version.integrity_restored"
                } else {
                    "version.integrity_failed"
                },
                "version",
                Some(*version),
                json!({ "number": number, "found": outcome.name() }),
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
            Self::VersionLinesAnswered {
                version,
                number,
                confirmed,
            } => (
                if *confirmed {
                    "version.lines_confirmed"
                } else {
                    "version.lines_refused"
                },
                "version",
                Some(*version),
                json!({ "number": number }),
            ),
            Self::VersionFact {
                version,
                number,
                did,
                fact,
                to,
                other,
                said,
                page,
                proposed,
            } => (
                match did {
                    FactDid::Recorded => "version.fact_recorded",
                    FactDid::Restated => "version.fact_restated",
                    FactDid::Ended => "version.fact_ended",
                    FactDid::Corrected => "version.fact_corrected",
                    FactDid::Retracted => "version.fact_retracted",
                },
                "version",
                Some(*version),
                {
                    let mut says = json!({
                        "number": number, "fact_id": fact, "to": to, "other_id": other, "name": said.name,
                        "value": said.value.logged(), "from": said.from, "until": said.until, "page": page,
                    });
                    if *proposed {
                        says["proposed"] = json!(true);
                    }
                    says
                },
            ),
            Self::VersionFactRefused {
                version,
                number,
                name,
                page,
            } => (
                "version.fact_refused",
                "version",
                Some(*version),
                json!({ "number": number, "name": name, "page": page }),
            ),
            Self::FactsViewed { to, record } => (
                "facts.viewed",
                match to {
                    To::Contact => "contact",
                    To::Project => "project",
                },
                Some(*record),
                json!({}),
            ),
            Self::VersionUnlocked { version, number } => (
                "version.unlocked",
                "version",
                Some(*version),
                json!({ "number": number }),
            ),
            Self::VersionLockedAgain { version, number } => (
                "version.locked_again",
                "version",
                Some(*version),
                json!({ "number": number }),
            ),
            Self::VersionInfected {
                version,
                number,
                virus,
            } => (
                "version.virus_found",
                "version",
                Some(*version),
                json!({ "number": number, "virus": virus }),
            ),
            Self::VersionVirusStored {
                version,
                number,
                virus,
            } => (
                "version.virus_stored",
                "version",
                Some(*version),
                json!({ "number": number, "virus": virus }),
            ),
            Self::VersionVirusGone {
                version,
                number,
                virus,
            } => (
                "version.virus_gone",
                "version",
                Some(*version),
                json!({ "number": number, "virus": virus }),
            ),
            Self::VersionReadAgain { version, number } => (
                "version.read_again",
                "version",
                Some(*version),
                json!({ "number": number }),
            ),
            Self::VersionSentToAi {
                version,
                number,
                feature,
                pages,
            } => (
                "version.sent_to_ai",
                "version",
                Some(*version),
                json!({ "number": number, "feature": feature.name(), "pages": pages }),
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
            Self::ContactAdded { contact, card } => {
                ("contact.added", "contact", Some(*contact), json!(card))
            }
            Self::ContactChanged { contact, change } => {
                ("contact.changed", "contact", Some(*contact), json!(change))
            }
            Self::ContactDeleted {
                contact,
                name,
                deleted,
            } => (
                if *deleted {
                    "contact.deleted"
                } else {
                    "contact.restored"
                },
                "contact",
                Some(*contact),
                json!({ "name": name }),
            ),
            Self::Merged {
                to,
                kept,
                merged,
                undone,
            } => (
                match (to, undone) {
                    (To::Contact, false) => "contact.merged",
                    (To::Contact, true) => "contact.unmerged",
                    (To::Project, false) => "project.merged",
                    (To::Project, true) => "project.unmerged",
                },
                match to {
                    To::Contact => "contact",
                    To::Project => "project",
                },
                Some(*kept),
                json!({ "other_id": merged }),
            ),
            Self::ContactErased { contact } => {
                ("contact.erased", "contact", Some(*contact), json!({}))
            }
            Self::DetailsErased { entries } => (
                "activity.details_erased",
                "activity_log",
                None,
                json!({ "entries": entries }),
            ),
            Self::ContactsImported {
                batch,
                contacts,
                skipped,
            } => (
                "contacts.imported",
                "contact_import",
                Some(*batch),
                json!({ "contacts": contacts, "skipped": skipped }),
            ),
            Self::ImportStarted {
                folder,
                import,
                files,
                folders,
            } => (
                "import.started",
                "folder",
                Some(*folder),
                json!({ "import_id": import, "files": files, "folders": folders }),
            ),
            Self::ImportStopped {
                folder,
                import,
                not_sent,
            } => (
                "import.stopped",
                "folder",
                *folder,
                json!({ "import_id": import, "not_sent": not_sent }),
            ),
            Self::ProjectAdded { project, card } => {
                ("project.added", "project", Some(*project), json!(card))
            }
            Self::ProjectChanged { project, change } => {
                ("project.changed", "project", Some(*project), json!(change))
            }
            Self::ProjectDeleted { project, name } => (
                "project.deleted",
                "project",
                Some(*project),
                json!({ "name": name }),
            ),
            Self::ProjectRestored {
                project,
                name,
                change,
            } => (
                "project.restored",
                "project",
                Some(*project),
                json!({ "name": name, "old": change.old, "new": change.new }),
            ),
            Self::ProjectWordChanged { old, new } => (
                "projects.renamed",
                "project_word",
                None,
                json!({ "old": old, "new": new }),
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
            Self::DefaultFolderChanged {
                document_type,
                name,
                old,
                new,
            } => (
                "document_type.default_folder_changed",
                "document_type",
                Some(*document_type),
                json!({ "name": name, "old_folder_id": old, "new_folder_id": new }),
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
            Self::TypeStepsChanged {
                document_type,
                old,
                new,
            } => (
                "document_type.approval_changed",
                "document_type",
                Some(*document_type),
                json!({ "old": old, "new": new }),
            ),
            Self::TypeRetentionChanged {
                document_type,
                old,
                new,
            } => (
                "document_type.retention_changed",
                "document_type",
                Some(*document_type),
                json!({ "old": old, "new": new }),
            ),
            Self::TypeFactAdded {
                document_type,
                fact,
                new,
            } => (
                "document_type.fact_added",
                "document_type",
                Some(*document_type),
                json!({ "fact_id": fact, "name": new["name"], "new": new }),
            ),
            Self::TypeFactChanged {
                document_type,
                fact,
                old,
                new,
            } => (
                "document_type.fact_changed",
                "document_type",
                Some(*document_type),
                json!({ "fact_id": fact, "old": old, "new": new }),
            ),
            Self::TypeFactRemoved {
                document_type,
                fact,
                name,
            } => (
                "document_type.fact_removed",
                "document_type",
                Some(*document_type),
                json!({ "fact_id": fact, "name": name }),
            ),
            Self::LinkTypeAdded { link_type, name } => (
                "link_type.added",
                "link_type",
                Some(*link_type),
                json!({ "name": name }),
            ),
            Self::LinkTypeRenamed {
                link_type,
                old,
                new,
            } => (
                "link_type.renamed",
                "link_type",
                Some(*link_type),
                json!({ "old": old, "new": new }),
            ),
            Self::LinkTypeRetired {
                link_type,
                name,
                retired,
            } => (
                if *retired {
                    "link_type.retired"
                } else {
                    "link_type.restored"
                },
                "link_type",
                Some(*link_type),
                json!({ "name": name }),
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
            Self::RoleCreated {
                role,
                name,
                abilities,
            } => (
                "role.created",
                "role",
                Some(*role),
                json!({ "name": name, "abilities": abilities }),
            ),
            Self::RoleRenamed { role, old, new } => (
                "role.renamed",
                "role",
                Some(*role),
                json!({ "old": old, "new": new }),
            ),
            Self::RoleDeleted {
                role,
                name,
                abilities,
            } => (
                "role.deleted",
                "role",
                Some(*role),
                json!({ "name": name, "abilities": abilities }),
            ),
            Self::MemberDeactivated { member, role } => (
                "member.deactivated",
                "user",
                None,
                json!({ "user_id": member, "role": role }),
            ),
            Self::MemberReactivated { member, role } => (
                "member.reactivated",
                "user",
                None,
                json!({ "user_id": member, "role": role }),
            ),
            Self::IdleTimeChanged { old, new } => (
                "company.idle_time_changed",
                "company",
                None,
                json!({ "old": old, "new": new }),
            ),
            Self::FingerprintEmailsChanged { on } => (
                "company.fingerprint_emails_changed",
                "company",
                None,
                json!({ "old": !on, "new": on }),
            ),
            Self::SignInChanged { old, new } => (
                "company.sign_in_changed",
                "company",
                None,
                json!({ "old": old, "new": new }),
            ),
            Self::PasswordsAllowed {
                old,
                asked_by,
                reason,
            } => (
                "company.passwords_allowed",
                "company",
                None,
                json!({ "old": old, "user_id": asked_by, "reason": reason }),
            ),
            Self::CompanyCorrected { old, new, reason } => (
                "company.corrected",
                "company",
                None,
                json!({ "old": old, "new": new, "reason": reason }),
            ),
            Self::CompanyExported { asked_by, reason } => (
                "company.exported",
                "company",
                None,
                json!({ "user_id": asked_by, "reason": reason }),
            ),
            Self::CompanyExportAsked => ("company.export_asked", "company", None, json!({})),
            Self::SupportAsked {
                access,
                emergency,
                ticket,
                reason,
                hours,
                downloads,
            } => (
                "support.asked",
                "support_access",
                Some(*access),
                json!({ "emergency": emergency, "ticket": ticket, "reason": reason, "hours": hours,
                        "downloads": downloads }),
            ),
            Self::SupportApproved {
                access,
                staff,
                hours,
                downloads,
                folders,
            } => (
                "support.approved",
                "support_access",
                Some(*access),
                json!({ "user_id": staff, "hours": hours, "downloads": downloads, "folders": folders }),
            ),
            Self::SupportRefused { access, staff } => (
                "support.refused",
                "support_access",
                Some(*access),
                json!({ "user_id": staff }),
            ),
            Self::SupportWithdrawn { access } => (
                "support.withdrawn",
                "support_access",
                Some(*access),
                json!({}),
            ),
            Self::SupportEmergency {
                access,
                staff,
                ticket,
                reason,
            } => (
                "support.emergency",
                "support_access",
                Some(*access),
                json!({ "user_id": staff, "ticket": ticket, "reason": reason }),
            ),
            Self::SupportEnded { access, staff } => (
                "support.ended",
                "support_access",
                Some(*access),
                json!({ "user_id": staff }),
            ),
            Self::SupportOpened { page, about } => (
                "support.opened",
                about.map_or("page", |(subject, _)| subject),
                about.map(|(_, id)| id),
                json!({ "page": page }),
            ),
            Self::DocumentKeptLonger {
                document,
                old,
                until,
                reason,
            } => (
                "document.kept_longer",
                "document",
                Some(*document),
                json!({ "old": old, "new": until, "reason": reason }),
            ),
            Self::DocumentKeptAsUsual { document, old } => (
                "document.kept_as_usual",
                "document",
                Some(*document),
                json!({ "old": old }),
            ),
            Self::ConnectionMade {
                connection,
                name,
                scopes,
                days,
            } => (
                "connection.made",
                "connection",
                Some(*connection),
                json!({ "name": name, "scopes": scopes, "days": days }),
            ),
            Self::DocumentShared {
                document,
                number,
                for_whom,
                days,
                download,
                password,
            } => (
                "document.shared",
                "document",
                Some(*document),
                json!({ "number": number, "for": for_whom, "days": days, "download": download, "password": password }),
            ),
            Self::ShareLinkEnded {
                document,
                number,
                for_whom,
            } => (
                "document.link_ended",
                "document",
                Some(*document),
                json!({ "number": number, "for": for_whom }),
            ),
            Self::OutsideInvited { person, again } => (
                if *again {
                    "portal.invited_again"
                } else {
                    "portal.invited"
                },
                "outside_person",
                Some(*person),
                json!({ "outside_id": person }),
            ),
            Self::OutsideJoined { person } => (
                "portal.joined",
                "outside_person",
                Some(*person),
                json!({ "outside_id": person }),
            ),
            Self::OutsideEnded { person } => (
                "portal.ended",
                "outside_person",
                Some(*person),
                json!({ "outside_id": person }),
            ),
            Self::OutsideAllEnded { people } => (
                "portal.all_ended",
                "company",
                None,
                json!({ "people": people }),
            ),
            Self::FolderOutsideChanged {
                folder,
                person,
                old,
                new,
            } => (
                "folder.outside_changed",
                "folder",
                Some(*folder),
                json!({ "outside_id": person, "old": old, "new": new }),
            ),
            Self::ShareLinksEnded { links } => (
                "company.share_links_ended",
                "company",
                None,
                json!({ "links": links }),
            ),
            Self::UploadLinkMade {
                link,
                needed,
                days,
                files,
                megabytes,
            } => (
                "upload.link_made",
                "upload_link",
                Some(*link),
                json!({ "link_id": link, "needed": needed, "days": days, "files": files, "megabytes": megabytes }),
            ),
            Self::UploadLinkUsed { link } => (
                "upload.link_used",
                "upload_link",
                Some(*link),
                json!({ "link_id": link }),
            ),
            Self::UploadLinkEnded { link } => (
                "upload.link_ended",
                "upload_link",
                Some(*link),
                json!({ "link_id": link }),
            ),
            Self::UploadLinksEnded { links } => (
                "company.upload_links_ended",
                "company",
                None,
                json!({ "links": links }),
            ),
            Self::UploadLinksChanged { on } => (
                "company.upload_links_changed",
                "company",
                None,
                json!({ "on": on }),
            ),
            Self::AiSwitched { on } => {
                ("company.ai_switched", "company", None, json!({ "on": on }))
            }
            Self::MailAddressMade { again } => (
                "company.mail_address_made",
                "company",
                None,
                json!({ "again": again }),
            ),
            Self::MailAddressEnded => ("company.mail_address_ended", "company", None, json!({})),
            Self::MailSenderApproved {
                sender,
                email,
                person,
            } => (
                "upload.sender_approved",
                "mail_sender",
                Some(*sender),
                json!({ "email": email, "person_id": person }),
            ),
            Self::MailSenderRemoved {
                sender,
                email,
                person,
            } => (
                "upload.sender_removed",
                "mail_sender",
                Some(*sender),
                json!({ "email": email, "person_id": person }),
            ),
            Self::MailWasHeld { mail } => (
                "upload.mail_held",
                "mail",
                Some(*mail),
                json!({ "mail_id": mail }),
            ),
            Self::MailLetIn { mail, person } => (
                "upload.mail_let_in",
                "mail",
                Some(*mail),
                json!({ "mail_id": mail, "person_id": person }),
            ),
            Self::MailRemoved { mail } => (
                "upload.mail_removed",
                "mail",
                Some(*mail),
                json!({ "mail_id": mail }),
            ),
            Self::SharingChanged { old, new } => (
                "company.sharing_changed",
                "company",
                None,
                json!({ "old": old, "new": new }),
            ),
            Self::ConnectionEnded { connection, name } => (
                "connection.ended",
                "connection",
                Some(*connection),
                json!({ "name": name }),
            ),
            Self::WebhookSet {
                connection,
                name,
                url,
                events,
            } => (
                "connection.webhook_set",
                "connection",
                Some(*connection),
                json!({ "name": name, "url": url, "events": events }),
            ),
            Self::WebhookSecretChanged { connection, name } => (
                "connection.webhook_secret_changed",
                "connection",
                Some(*connection),
                json!({ "name": name }),
            ),
            Self::WebhookRemoved { connection, name } => (
                "connection.webhook_removed",
                "connection",
                Some(*connection),
                json!({ "name": name }),
            ),
            Self::WebhookStopped { connection, name } => (
                "connection.webhook_stopped",
                "connection",
                Some(*connection),
                json!({ "name": name }),
            ),
            Self::PackSwitchedOn { pack, name, number } => (
                "pack.switched_on",
                "pack",
                Some(*pack),
                json!({ "name": name, "number": number }),
            ),
            Self::PackUpdated { pack, name, number } => (
                "pack.updated",
                "pack",
                Some(*pack),
                json!({ "name": name, "number": number }),
            ),
            Self::PackSwitchedOff { pack, name } => (
                "pack.switched_off",
                "pack",
                Some(*pack),
                json!({ "name": name }),
            ),
            Self::DisposalPrepared { disposal } => {
                ("disposal.prepared", "disposal", Some(*disposal), json!({}))
            }
            Self::DisposalCancelled { disposal } => {
                ("disposal.cancelled", "disposal", Some(*disposal), json!({}))
            }
            Self::DisposalDone {
                disposal,
                documents,
                alone,
            } => (
                "disposal.done",
                "disposal",
                Some(*disposal),
                json!({ "documents": documents, "alone": alone }),
            ),
            Self::HoldPlaced {
                hold,
                name,
                reason,
                on: (what, id),
            } => (
                "hold.placed",
                "hold",
                Some(*hold),
                json!({ "name": name, "reason": reason, "on": what, "other_id": id }),
            ),
            Self::HoldExtended {
                hold,
                name,
                on: (what, id),
            } => (
                "hold.extended",
                "hold",
                Some(*hold),
                json!({ "name": name, "on": what, "other_id": id }),
            ),
            Self::HoldReleased { hold, name, reason } => (
                "hold.released",
                "hold",
                Some(*hold),
                json!({ "name": name, "reason": reason }),
            ),
            Self::RestoredFromBackup {
                to,
                reason,
                entries,
                lost,
            } => (
                "company.restored_from_backup",
                "company",
                None,
                json!({
                    "to": to.to_string(),
                    "reason": reason,
                    "entries": entries,
                    "lost": lost,
                }),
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

/// Say in the log that it was restored from a backup made at `to`; false
/// when it says so already, as for a command that is run again.
///
/// # Errors
///
/// Returns the database's error.
pub async fn mark_restored(
    company: Ulid,
    to: Timestamp,
    reason: &str,
    (entries, lost): (i64, i64),
) -> laravel::Result<bool> {
    let moment = to.to_string();
    tenancy::within(company, async |tx| {
        let there: Option<bool> = db::query!(
            tx,
            "SELECT EXISTS (
                 SELECT 1 FROM activity_log l
                 JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
                 WHERE l.action = 'company.restored_from_backup' AND p.payload ->> 'to' = {moment})"
        )
        .scalar()
        .await?;
        if there == Some(true) {
            return Ok(false);
        }
        let event = Event::RestoredFromBackup {
            to,
            reason,
            entries,
            lost,
        };
        record(tx, company, None, &event).await?;
        Ok(true)
    })
    .await
}

/// Add `event` to `company`'s Activity log, in the caller's transaction,
/// done by `actor` (`None` for our operator or the system), and tell the
/// people it is news for (W10.5).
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
    record_untold(tx, company, actor, event).await?;
    notifications::tell(tx, company, actor, event).await
}

/// [`record`] for what `by` sent: someone without an account is nobody here,
/// so the entry says through which upload link it came (W12.3), or in which
/// email (W10.4).
///
/// # Errors
///
/// Returns the database's error, so the caller's change rolls back with it.
pub(crate) async fn record_sent(
    tx: &mut Transaction<'_>,
    company: Ulid,
    by: Sender,
    event: &Event<'_>,
) -> laravel::Result<()> {
    match by {
        Sender::Person(user) => record(tx, company, Some(user), event).await,
        Sender::Link(link) => {
            write(tx, company, None, event, Some(("link_id", link))).await?;
            notifications::tell(tx, company, None, event).await
        }
        Sender::Email(mail) => {
            write(tx, company, None, event, Some(("mail_id", mail))).await?;
            notifications::tell(tx, company, None, event).await
        }
    }
}

/// [`record`] for what people are told of in another way: nobody is told of
/// `event` by a notification.
///
/// # Errors
///
/// Returns the database's error, so the caller's change rolls back with it.
pub(crate) async fn record_untold(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: Option<i64>,
    event: &Event<'_>,
) -> laravel::Result<()> {
    write(tx, company, actor, event, None).await
}

async fn write(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: Option<i64>,
    event: &Event<'_>,
    came: Option<(&str, Ulid)>,
) -> laravel::Result<()> {
    let Parts {
        action,
        subject_type,
        subject,
        mut payload,
    } = event.parts();
    if let Some((by, id)) = came {
        payload[by] = json!(id);
    }
    let id = str::ulid();
    let payload = said_through(payload).to_string();
    db::query!(
        tx,
        "SELECT activity_add({company}, {id}, {actor}, {action}, {subject_type}, {subject}, {payload}::jsonb)"
    )
    .statement()
    .await?;
    webhooks::wait(tx, company, event).await
}

/// `payload` with the connection this was done through, if it was (W15.1,
/// D-240). Its name was typed, so it is here, where it can be erased.
fn said_through(mut payload: Value) -> Value {
    if let Some(name) = connections::through() {
        if payload.is_null() {
            payload = json!({});
        }
        payload["through"] = json!(name);
    }
    payload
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
    /// Its searchable copy, which we made, was downloaded (W9.5).
    CopyDownloaded,
    /// The evidence pack of it was made (W11.5), with the file in it.
    EvidencePack,
    /// The line items that were found in it and confirmed (W14.5).
    LinesDownloaded,
    /// The copy that opens without its password (W14.7).
    UnlockedDownloaded,
}

impl Access {
    const fn action(self) -> &'static str {
        match self {
            Self::Viewed => "document.viewed",
            Self::Downloaded => "document.downloaded",
            Self::CopyDownloaded => "document.copy_downloaded",
            Self::EvidencePack => "document.evidence_packed",
            Self::LinesDownloaded => "document.lines_downloaded",
            Self::UnlockedDownloaded => "document.unlocked_downloaded",
        }
    }

    /// What the person is told when this access could not be logged.
    #[must_use]
    pub const fn refusal(self) -> &'static str {
        match self {
            Self::Viewed => VIEW_NOT_LOGGED,
            Self::Downloaded
            | Self::CopyDownloaded
            | Self::EvidencePack
            | Self::LinesDownloaded
            | Self::UnlockedDownloaded => DOWNLOAD_NOT_LOGGED,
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
        Access::Downloaded
        | Access::CopyDownloaded
        | Access::EvidencePack
        | Access::LinesDownloaded
        | Access::UnlockedDownloaded => None,
    };
    let payload = Some(said_through(Value::Null))
        .filter(|payload| !payload.is_null())
        .map(|payload| payload.to_string());
    let written = tenancy::within_to_log(company, async |tx| {
        db::query!(
            tx,
            "SELECT activity_add({company}, {id}, {actor}, {action}, 'document', {document}, {payload}::jsonb,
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

/// What someone outside did with a share link (W12.1, D-248).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkUse {
    /// Looked at what is shared. `visitor` is a number made up for their
    /// browser: one entry for each of them, link and 10-minute bucket.
    Opened {
        visitor: Ulid,
    },
    Downloaded,
}

/// Log what someone outside does with share link `link`, which has to work,
/// and give the receipt that serving it needs. As [`record_access`]; nobody
/// is named, and the entry says whom the link is for.
///
/// # Errors
///
/// As [`record_access`].
pub async fn record_link(
    link: &sharing::Opened,
    what: LinkUse,
    origin: &Origin,
) -> laravel::Result<Logged> {
    let (company, document, number) = (link.company, link.document, link.number);
    let id = str::ulid();
    let ip = origin.ip.to_string();
    let device = origin.device.as_str();
    let payload = json!({ "for": link.for_whom }).to_string();
    let (action, refusal) = match what {
        LinkUse::Opened { .. } => ("document.link_opened", VIEW_NOT_LOGGED),
        LinkUse::Downloaded => ("document.link_downloaded", DOWNLOAD_NOT_LOGGED),
    };
    let now = mfa::now();
    let bucket = i64::try_from(bucket_start(now))?;
    let now = i64::try_from(now)?;
    let written = tenancy::within_to_log(company, async |tx| {
        if let LinkUse::Opened { visitor } = what {
            let first = db::query!(
                tx,
                "INSERT INTO share_link_openings (company_id, link_id, visitor, bucket, opened_at)
                 VALUES ({company}, {link.id}, {visitor}, to_timestamp({bucket}), to_timestamp({now}))
                 ON CONFLICT DO NOTHING"
            )
            .update()
            .await?;
            if first == 0 {
                return Ok(());
            }
        }
        db::query!(
            tx,
            "SELECT activity_add({company}, {id}, NULL, {action}, 'document', {document}, {payload}::jsonb,
                                 {number}, {ip}::inet, {device}, NULL)"
        )
        .statement()
        .await?;
        Ok(())
    })
    .await;
    match written {
        Ok(()) => Ok(Logged { _private: () }),
        Err(error) => {
            laravel::report(error);
            Err(laravel::abort_with(503, refusal))
        }
    }
}

/// Log that `actor` fetches the export of every record of `company` (W9.6),
/// and give the receipt that serving it needs. As [`record_access`].
///
/// # Errors
///
/// When the entry cannot be written, reports the cause and returns a 503.
pub async fn record_export_download(
    company: Ulid,
    actor: i64,
    origin: &Origin,
) -> laravel::Result<Logged> {
    record_download(company, actor, "company.export_downloaded", None, origin).await
}

/// The same for a report on one person (W11.4, D-215). It never says whom.
///
/// # Errors
///
/// As [`record_export_download`].
pub async fn record_personal_report(
    company: Ulid,
    actor: i64,
    origin: &Origin,
) -> laravel::Result<Logged> {
    record_download(company, actor, "personal_data.exported", None, origin).await
}

/// The same for a report (W10.7, D-232): which one, and not what was in it.
///
/// # Errors
///
/// As [`record_export_download`].
pub async fn record_report(
    company: Ulid,
    actor: i64,
    report: &str,
    origin: &Origin,
) -> laravel::Result<Logged> {
    let values = json!({ "report": report });
    record_download(company, actor, "report.exported", Some(values), origin).await
}

async fn record_download(
    company: Ulid,
    actor: i64,
    action: &str,
    values: Option<Value>,
    origin: &Origin,
) -> laravel::Result<Logged> {
    let id = str::ulid();
    let values = values.map(|values| values.to_string());
    let (ip, device) = (origin.ip.to_string(), origin.device.as_str());
    let written = tenancy::within_to_log(company, async |tx| {
        db::query!(
            tx,
            "SELECT activity_add({company}, {id}, {actor}, {action}, 'company', NULL, {values}::jsonb,
                                 NULL, {ip}::inet, {device})"
        )
        .statement()
        .await
    })
    .await;
    match written {
        Ok(_) => Ok(Logged { _private: () }),
        Err(error) => {
            laravel::report(error);
            Err(laravel::abort_with(503, DOWNLOAD_NOT_LOGGED))
        }
    }
}

/// Who reads the log.
#[derive(Clone, Copy, Debug)]
pub struct Reader {
    pub user: i64,
    /// What they may do in the company whose log it is.
    pub abilities: Abilities,
}

/// What a person is told when their export could not be logged (D-162).
pub const EXPORT_NOT_LOGGED: &str =
    "We couldn't record this export, so there is no file. Please try again.";

/// What a person is told when an export would hold more than `most` entries.
#[must_use]
pub fn too_many(most: i64) -> String {
    format!(
        "These filters find more than {} entries, the most one file can hold. Choose a shorter period.",
        activity_words::thousands(&most.to_string())
    )
}

/// Every entry `filter` asks for that `reader` may see, for a file they take
/// away, with what `names` reads beside them; and the receipt that the
/// export is in the log, committed (W5.4, D-162). Its entry holds how many
/// rows there are and which filters found them, and is not among them.
///
/// # Errors
///
/// Returns a validation error on `rows` when there are more than `most`,
/// with nothing logged; a 503 when the entry cannot be written; or the
/// database's error. Then there is no receipt, and nothing may be served.
pub async fn export<T>(
    company: Ulid,
    reader: Reader,
    filter: &Filter,
    most: i64,
    origin: &Origin,
    names: impl AsyncFnOnce(&mut Transaction<'_>) -> laravel::Result<T>,
) -> laravel::Result<(Vec<Row>, T, Logged)> {
    let (rows, names) = tenancy::within(company, async |tx| {
        let rows = read(tx, reader, filter, From::Newest, most + 1).await?;
        if i64::try_from(rows.len()).unwrap_or(i64::MAX) > most {
            invalid!(rows => too_many(most));
        }
        let names = names(tx).await?;
        let mut payload = json!({ "rows": rows.len() });
        for (name, value) in [
            ("person", json!(filter.person)),
            ("kind", json!(filter.kind)),
            ("about", json!(filter.about)),
            ("from", json!(filter.from)),
            ("to", json!(filter.to)),
        ] {
            if !value.is_null() {
                payload[name] = value;
            }
        }
        let (id, payload) = (str::ulid(), payload.to_string());
        let (ip, device) = (origin.ip.to_string(), origin.device.as_str());
        let written = db::query!(
            tx,
            "SELECT activity_add({company}, {id}, {reader.user}, 'activity.exported', 'activity_log', NULL,
                                 {payload}::jsonb, NULL, {ip}::inet, {device})"
        )
        .statement()
        .await;
        if let Err(error) = written {
            laravel::report(error);
            return Err(laravel::abort_with(503, EXPORT_NOT_LOGGED));
        }
        Ok((rows, names))
    })
    .await?;
    Ok((rows, names, Logged { _private: () }))
}

/// Which entries to read; every one by default (W5.4, D-162).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// Who did it.
    pub person: Option<i64>,
    pub kind: Option<Kind>,
    /// One Document, with its Versions and uploads, or one Folder.
    pub about: Option<Ulid>,
    /// From the start of this day in Manila.
    pub from: Option<Date>,
    /// To the end of this day in Manila.
    pub to: Option<Date>,
}

/// Where to read from. An entry's id says where, never its place in the
/// chain, which would tell how many entries the reader does not see.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum From {
    #[default]
    Newest,
    /// The next older ones.
    Before(Ulid),
    /// The next newer ones.
    After(Ulid),
}

/// One entry of the log with what its words need, as [`read`] gives it.
#[derive(Clone, Debug, PartialEq, Eq, db::FromRow)]
pub struct Row {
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
    /// The old and new values and names; none when there are none or they
    /// were blanked on the client's instruction (D-061).
    #[db(json)]
    pub payload: Option<Value>,
    /// The payload was blanked.
    pub erased: bool,
    /// The number of the Version it is about.
    pub number: Option<i32>,
    /// The Document it is about, also one deleted permanently.
    pub document_id: Option<Ulid>,
    /// That Document's title, while it exists.
    pub title: Option<String>,
    /// The reader can open that Document's page.
    pub opens: bool,
    /// Its Folder, if it is about one, no longer exists.
    pub folder_gone: bool,
    /// The name of the Document type it is about, while it exists.
    pub type_name: Option<String>,
    /// The name of the Contact or Project it is about (W6.1, W6.2), and
    /// whether it is in the list.
    pub record: Option<String>,
    pub record_listed: bool,
    /// The title of the other Document, for one related to it (W9.2).
    pub related: Option<String>,
}

/// The entries of this company transaction's Activity log that `reader` may
/// see (W2.7, D-151) and that `filter` asks for, at most `limit` from where
/// `from` says, newest first:
///
/// - A filed Document's entries, and its Versions' (W2.2), follow the
///   person's level on its Folder: Contribute sees the changes, Manage also
///   the views and downloads, with their IP addresses and devices.
/// - An Inbox item's entries are for the person who uploaded it and for
///   Inbox reviewers (D-092), changes only unless they are an admin; an
///   upload's too.
/// - A Folder's entries are for those who manage it, and for admins who can
///   open it: every one but a Confidential folder without a grant (W2.8,
///   D-152), even one they see by name (D-162). Those of one deleted while
///   Confidential are for nobody. Every company-wide entry (roles, people,
///   invitations) is for admins only.
/// - Admins manage every Folder except Confidential ones, where they hold
///   only what a grant gives, so a Confidential folder's Documents and
///   Versions are hidden from them too.
/// - A permanent delete's own entry is for admins who manage the Folder it
///   was in, and once that Folder is gone, for admins unless it was deleted
///   while Confidential (W2.10, D-155). One whose payload was blanked names
///   no Folder, so nobody sees it.
/// - An entry about two related Documents is only for someone who can open
///   both now (W9.2, D-166): it would tell of the other one.
/// - Nobody sees any other entry about a Document or Version that no longer
///   exists (D-056). One in Trash keeps its entries, by Folder level.
///
/// # Errors
///
/// Returns the database's error.
pub async fn read(
    tx: &mut Transaction<'_>,
    reader: Reader,
    filter: &Filter,
    from: From,
    limit: i64,
) -> laravel::Result<Vec<Row>> {
    let actions = filter
        .kind
        .map(|kind| kind.actions().collect::<Vec<_>>().join(","));
    let backwards = matches!(from, From::After(_));
    let mut edge = match from {
        From::Newest => None,
        From::Before(entry) | From::After(entry) => {
            let position: Option<i64> = db::query!(
                tx,
                "SELECT position FROM activity_chain WHERE entry_id = {entry}"
            )
            .scalar()
            .await?;
            // Nothing is before or after an entry that is not there.
            if position.is_none() {
                return Ok(Vec::new());
            }
            position
        }
    };
    let about = match filter.about {
        Some(about) => Some(entries_about(tx, about).await?),
        None => None,
    };

    // In two steps, so that a long log is never read to its end for one page
    // (Q5, D-174): the next few entries the filters find, by their place in
    // the chain, then which of those this reader may see. Again, with more
    // at a time, until there are enough.
    let mut rows = Vec::new();
    let mut most = limit.clamp(1, 5000);
    loop {
        let (below, above) = if backwards {
            (None, edge)
        } else {
            (edge, None)
        };
        let found = db::query!(
            tx,
            "SELECT c.position
             FROM activity_chain c
             JOIN activity_log l ON l.company_id = c.company_id AND l.id = c.entry_id
             WHERE ({filter.person}::bigint IS NULL OR l.actor_id = {filter.person})
               AND ({actions}::text IS NULL OR l.action = ANY (string_to_array({actions}, ',')))
               AND ({about}::text IS NULL OR c.entry_id = ANY (string_to_array({about}, ',')))
               AND ({filter.from}::date IS NULL
                    OR l.occurred_at >= {filter.from}::date::timestamp AT TIME ZONE 'Asia/Manila')
               AND ({filter.to}::date IS NULL
                    OR l.occurred_at < ({filter.to}::date + 1)::timestamp AT TIME ZONE 'Asia/Manila')
               AND ({below}::bigint IS NULL OR c.position < {below})
               AND ({above}::bigint IS NULL OR c.position > {above})
             -- The chain keeps the order entries were written in (W5.1), which
             -- entries of one transaction cannot tell by their time.
             ORDER BY CASE WHEN {backwards} THEN c.position END, c.position DESC
             LIMIT {most}"
        )
        .select_as::<(i64,)>()
        .await?;
        let found: Vec<i64> = found.into_iter().map(|(position,)| position).collect();
        let Some(last) = found.last().copied() else {
            break;
        };
        let wanted = limit - i64::try_from(rows.len()).unwrap_or(limit);
        rows.extend(seen_among(tx, reader, &found, backwards, wanted).await?);
        if i64::try_from(rows.len()).unwrap_or(limit) >= limit
            || i64::try_from(found.len()).unwrap_or(most) < most
        {
            break;
        }
        edge = Some(last);
        most = (most * 4).min(5000);
    }
    if backwards {
        rows.reverse();
    }
    Ok(rows)
}

/// Every entry that is about one record: the record's own, those of a
/// Document's Versions, there or gone, and those of the uploads meant for it.
/// Their ids, with commas between; whether the reader may see any of them is
/// [`seen_among`]'s to say.
async fn entries_about(tx: &mut Transaction<'_>, about: Ulid) -> laravel::Result<String> {
    let found = db::query!(
        tx,
        "SELECT l.id::text FROM activity_log l WHERE l.subject_id = {about}
         UNION
         SELECT c.entry_id::text FROM activity_chain c WHERE c.document_id = {about}
         UNION
         SELECT l.id::text FROM uploads u
         JOIN activity_log l ON l.company_id = u.company_id AND l.subject_id = u.id
         WHERE u.for_document_id = {about}"
    )
    .select_as::<(String,)>()
    .await?;
    let ids: Vec<String> = found.into_iter().map(|(id,)| id).collect();
    Ok(ids.join(","))
}

/// The titles that `documents`, deleted for good, had, as the entry of each
/// says; none for one whose details were erased. Callers have asked who may
/// know of them (W11.3).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn titles_of_deleted(
    tx: &mut Transaction<'_>,
    documents: &[Ulid],
) -> laravel::Result<HashMap<Ulid, String>> {
    let ids = listed(documents);
    let titles = db::query!(
        tx,
        "SELECT l.subject_id, p.payload ->> 'title'
         FROM activity_log l
         JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.subject_type = 'document' AND l.subject_id = ANY (string_to_array({ids}, ','))
           AND l.action = 'document.permanently_deleted' AND p.payload ->> 'title' IS NOT NULL"
    )
    .select_as::<(Ulid, String)>()
    .await?;
    Ok(titles.into_iter().collect())
}

/// Of the entries at these places in the chain, the first `limit` this reader
/// may see, by the rules [`read`] lists.
async fn seen_among(
    tx: &mut Transaction<'_>,
    reader: Reader,
    positions: &[i64],
    backwards: bool,
    limit: i64,
) -> laravel::Result<Vec<Row>> {
    let user_id = reader.user;
    let admin = reader.abilities.has(Ability::Admin);
    let reviewer = reader.abilities.has(Ability::InboxReview);
    let positions = positions
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",");
    db::query!(
        tx,
        "WITH entry AS MATERIALIZED (
             -- What a payload names is taken out here: row-level security
             -- lets no index be used with a value still inside one.
             SELECT l.*, c.position, p.payload, p.redacted_at, p.payload ->> 'other_id' AS other_id,
                    p.payload ->> 'folder_id' AS in_folder, p.payload ->> 'document_id' AS of_document,
                    p.payload ->> 'sent_by' AS sent_by
             FROM activity_chain c
             JOIN activity_log l ON l.company_id = c.company_id AND l.id = c.entry_id
             LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
             WHERE c.position = ANY (string_to_array({positions}, ',')::bigint[])
         ), access AS MATERIALIZED (
             SELECT folder_id, level_rank FROM folder_access({user_id})
         )
         SELECT l.id,
                to_char(l.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
                l.actor_id, l.action, l.subject_type, l.subject_id, l.version,
                host(l.ip) AS ip, l.device,
                CASE WHEN l.redacted_at IS NULL THEN l.payload::text END AS payload,
                l.redacted_at IS NOT NULL AS erased, sv.number,
                coalesce(d.id, CASE l.action
                    WHEN 'document.permanently_deleted' THEN l.subject_id
                    WHEN 'version.permanently_deleted' THEN l.of_document
                END) AS document_id,
                d.title, coalesce(d.status = 'filed' AND d.trashed_at IS NULL AND seen.level_rank >= 1, false) AS opens,
                sf.id IS NULL AS folder_gone, dt.name AS type_name,
                coalesce(ct.name, pj.name) AS record,
                (ct.id IS NOT NULL AND ct.deleted_at IS NULL)
                    OR (pj.id IS NOT NULL AND pj.deleted_at IS NULL) AS record_listed,
                CASE WHEN seen_related.level_rank IS NOT NULL THEN ro.title ELSE coalesce(lc.name, lp.name) END AS related
         FROM entry l
         LEFT JOIN contacts lc
                ON (l.action IN ('document.linked', 'document.unlinked', 'contact.merged', 'contact.unmerged',
                                    'project.merged', 'project.unmerged', 'hold.placed', 'hold.extended') OR l.action LIKE 'version.fact%') AND lc.company_id = l.company_id
               AND lc.id = l.other_id
         LEFT JOIN projects lp
                ON (l.action IN ('document.linked', 'document.unlinked', 'contact.merged', 'contact.unmerged',
                                    'project.merged', 'project.unmerged', 'hold.placed', 'hold.extended') OR l.action LIKE 'version.fact%') AND lp.company_id = l.company_id
               AND lp.id = l.other_id
         LEFT JOIN document_types dt
                ON l.subject_type = 'document_type' AND dt.company_id = l.company_id AND dt.id = l.subject_id
         LEFT JOIN contacts ct
                ON l.subject_type = 'contact' AND ct.company_id = l.company_id AND ct.id = l.subject_id
         LEFT JOIN projects pj
                ON l.subject_type = 'project' AND pj.company_id = l.company_id AND pj.id = l.subject_id
         LEFT JOIN versions sv
                ON l.subject_type = 'version' AND sv.company_id = l.company_id AND sv.id = l.subject_id
         LEFT JOIN documents d
                ON l.subject_type IN ('document', 'version') AND d.company_id = l.company_id
               AND d.id = CASE l.subject_type WHEN 'version' THEN sv.document_id ELSE l.subject_id END
         LEFT JOIN uploads u
                ON l.subject_type = 'upload' AND u.company_id = l.company_id AND u.id = l.subject_id
         LEFT JOIN documents ud ON ud.company_id = u.company_id AND ud.id = u.for_document_id
         -- One attached to a Contact or Project is for a Folder too (W6.4).
         LEFT JOIN upload_attachments ua ON ua.company_id = u.company_id AND ua.upload_id = u.id
         LEFT JOIN access seen_upload ON seen_upload.folder_id = coalesce(ud.folder_id, ua.folder_id)
         LEFT JOIN folders sf
                ON l.subject_type = 'folder' AND sf.company_id = l.company_id AND sf.id = l.subject_id
         LEFT JOIN folders df
                ON l.action IN ('document.permanently_deleted', 'version.permanently_deleted')
               AND df.company_id = l.company_id AND df.id = l.in_folder
         LEFT JOIN access seen_deleted ON seen_deleted.folder_id = df.id
         LEFT JOIN documents ro
                ON l.action IN ('document.related', 'document.unrelated', 'document.same_file_filed', 'document.uploaded', 'hold.placed', 'hold.extended') AND ro.company_id = l.company_id
               AND ro.id = l.other_id AND ro.trashed_at IS NULL
         LEFT JOIN access seen_related ON seen_related.folder_id = ro.folder_id
         LEFT JOIN access seen
                ON seen.folder_id = CASE l.subject_type
                                        WHEN 'document' THEN d.folder_id
                                        WHEN 'version' THEN d.folder_id
                                        WHEN 'folder' THEN l.subject_id
                                    END
         WHERE (CASE
                   WHEN l.action IN ('document.permanently_deleted', 'version.permanently_deleted')
                       THEN {admin} AND l.in_folder IS NOT NULL AND CASE
                           WHEN df.id IS NOT NULL THEN coalesce(seen_deleted.level_rank = 3, false)
                           ELSE NOT EXISTS (
                               SELECT 1 FROM activity_log dl
                               JOIN activity_payloads dp ON dp.company_id = dl.company_id AND dp.entry_id = dl.id
                               WHERE dl.subject_type = 'folder' AND dl.subject_id = l.in_folder
                                 AND dl.action = 'folder.deleted'
                                 AND (dp.payload ->> 'confidential' = 'true' OR dp.redacted_at IS NOT NULL))
                       END
                   -- It was in no Folder: who could see it in the Inbox (W3.7).
                   WHEN l.action = 'document.inbox_deleted' THEN {reviewer} OR l.sent_by = {user_id}::text
                   WHEN l.subject_type IN ('document', 'version') THEN d.id IS NOT NULL AND CASE
                       WHEN d.status = 'inbox'
                           THEN (d.created_by = {user_id} OR {reviewer}) AND ({admin} OR l.version IS NULL)
                       ELSE seen.level_rank = 3 OR (seen.level_rank = 2 AND l.version IS NULL)
                   END
                   WHEN l.subject_type = 'upload' THEN u.id IS NOT NULL AND (u.user_id = {user_id} OR CASE
                       WHEN u.for_document_id IS NULL AND ua.upload_id IS NULL THEN {reviewer}
                       ELSE seen_upload.level_rank >= 2
                   END)
                   WHEN l.subject_type = 'folder' THEN seen.level_rank = 3 OR ({admin} AND CASE
                       WHEN sf.id IS NOT NULL THEN seen.level_rank IS NOT NULL
                       ELSE NOT EXISTS (
                           SELECT 1 FROM activity_log dl
                           JOIN activity_payloads dp ON dp.company_id = dl.company_id AND dp.entry_id = dl.id
                           WHERE dl.subject_type = 'folder' AND dl.subject_id = l.subject_id
                             AND dl.action = 'folder.deleted'
                                 AND (dp.payload ->> 'confidential' = 'true' OR dp.redacted_at IS NOT NULL))
                   END)
                   WHEN l.subject_type = 'disposal' THEN {admin} AND l.subject_id IN (SELECT disposal_id FROM disposals_seen_by({user_id}))
                   ELSE {admin}
               END)
           AND (l.action NOT IN ('document.related', 'document.unrelated')
                OR seen_related.level_rank IS NOT NULL)
           AND (l.action <> 'document.same_file_filed' OR seen.level_rank = 3)
         ORDER BY CASE WHEN {backwards} THEN l.position END, l.position DESC
         LIMIT {limit}"
    )
    .select_as::<Row>()
    .await
}

/// The entries whose details hold a person's name, by `naming`
/// (`search::naming`), or that are about one of these Contacts: up to `most`
/// that `reader` may see, newest first (W11.4, D-215). What is kept with an
/// entry names only its own subject, and anything else by its id, so finding
/// one says nothing the reader may not know.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn naming(
    tx: &mut Transaction<'_>,
    reader: Reader,
    naming: &str,
    contacts: &str,
    most: usize,
) -> laravel::Result<Vec<Row>> {
    let found = db::query!(
        tx,
        "WITH asked AS MATERIALIZED (
             SELECT word::tsquery AS word FROM jsonb_array_elements_text({naming}::jsonb) AS a (word)
         )
         SELECT c.position
         FROM entries_with(ARRAY(SELECT word FROM asked)) e
         JOIN activity_chain c ON c.company_id = app_company_id() AND c.entry_id = e.entry_id
         UNION
         SELECT c.position
         FROM activity_log l
         JOIN activity_chain c ON c.company_id = l.company_id AND c.entry_id = l.id
         WHERE l.subject_type = 'contact' AND l.subject_id = ANY (string_to_array({contacts}, ','))
         ORDER BY position DESC"
    )
    .select_as::<(i64,)>()
    .await?;
    let found: Vec<i64> = found.into_iter().map(|(position,)| position).collect();
    let mut rows = Vec::new();
    for some in found.chunks(5000) {
        let wanted = i64::try_from(most - rows.len()).unwrap_or(i64::MAX);
        rows.extend(seen_among(tx, reader, some, false, wanted).await?);
        if rows.len() >= most {
            break;
        }
    }
    Ok(rows)
}

/// Those of `entries` that `reader` may see.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn these(
    tx: &mut Transaction<'_>,
    reader: Reader,
    entries: &[Ulid],
) -> laravel::Result<Vec<Row>> {
    let ids = listed(entries);
    let found = db::query!(
        tx,
        "SELECT position FROM activity_chain WHERE entry_id = ANY (string_to_array({ids}, ','))"
    )
    .select_as::<(i64,)>()
    .await?;
    let found: Vec<i64> = found.into_iter().map(|(position,)| position).collect();
    let most = i64::try_from(found.len()).unwrap_or(i64::MAX);
    seen_among(tx, reader, &found, false, most).await
}

/// `ids` with commas between, as the queries here take them.
pub(crate) fn listed(ids: &[Ulid]) -> String {
    ids.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// When a Document was last opened and last changed, in UTC.
#[derive(Clone, Debug, PartialEq, Eq, db::FromRow)]
pub(crate) struct LastTimes {
    pub document_id: Ulid,
    pub opened_at: Option<String>,
    pub changed_at: Option<String>,
}

/// The same for each of `documents` in a Folder `user` manages: who only
/// contributes is not told who opened what (D-053, D-215).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn last_times(
    tx: &mut Transaction<'_>,
    user: i64,
    documents: &[Ulid],
) -> laravel::Result<Vec<LastTimes>> {
    let (ids, manages) = (listed(documents), Level::Manage.rank());
    let access = Kind::Access.actions().collect::<Vec<_>>().join(",");
    db::query!(
        tx,
        "SELECT t.document_id,
                to_char(t.opened AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS opened_at,
                to_char(t.changed AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS changed_at
         FROM (SELECT c.document_id,
                      max(l.occurred_at) FILTER (WHERE l.action = ANY (string_to_array({access}, ','))) AS opened,
                      max(l.occurred_at) FILTER (WHERE l.action <> ALL (string_to_array({access}, ','))) AS changed
               FROM activity_chain c
               JOIN activity_log l ON l.company_id = c.company_id AND l.id = c.entry_id
               JOIN documents d ON d.company_id = c.company_id AND d.id = c.document_id
               WHERE c.document_id = ANY (string_to_array({ids}, ','))
                 -- Asked so, each Folder is looked up in a hash, and not every
                 -- Document compared with every Folder.
                 AND (d.folder_id IN (SELECT folder_id FROM folder_access({user})
                                      WHERE level_rank = {manages})) IS TRUE
               GROUP BY c.document_id) t"
    )
    .select_as::<LastTimes>()
    .await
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

/// The newest `limit` entries of `company`'s log that `user_id`, with these
/// abilities there, may see, by the rule [`read`] states.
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
    let reader = Reader {
        user: user_id,
        abilities,
    };
    let rows = tenancy::within(company, async |tx| {
        read(tx, reader, &Filter::default(), From::Newest, limit).await
    })
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| Entry {
            id: row.id,
            at: row.at,
            actor_id: row.actor_id,
            action: row.action,
            subject_type: row.subject_type,
            subject_id: row.subject_id,
            version: row.version,
            ip: row.ip,
            device: row.device,
            payload: row.payload,
        })
        .collect())
}

/// Someone whose name the Activity page can show: a member, or someone who
/// has left and acted while they belonged (D-162).
#[derive(Clone, Debug, PartialEq, Eq, db::FromRow)]
pub struct Person {
    pub user_id: i64,
    /// None for our staff, whose names a client is never given.
    pub name: Option<String>,
    pub member: bool,
    pub staff: bool,
}

impl Person {
    #[must_use]
    pub fn who(&self) -> Who {
        match &self.name {
            _ if self.staff => Who::System,
            Some(name) if self.member => Who::Member(name.clone()),
            Some(name) => Who::Former(name.clone()),
            None => Who::Left,
        }
    }
}

/// Everyone in this company transaction's log or company, by name.
///
/// # Errors
///
/// Returns the database's error.
pub async fn people(tx: &mut Transaction<'_>) -> laravel::Result<Vec<Person>> {
    db::query!(
        tx,
        "SELECT user_id, name, member, staff FROM activity_people()
         ORDER BY NOT member, lower(name), user_id"
    )
    .select_as::<Person>()
    .await
}

/// The title of the Document `id`, for someone who can open its Folder, or
/// the name of the Contact or Project `id`, which everyone may know (W6.1,
/// W6.2); none for anything else, whatever the reason.
///
/// # Errors
///
/// Returns the database's error.
pub async fn title_of(
    tx: &mut Transaction<'_>,
    user_id: i64,
    id: Ulid,
) -> laravel::Result<Option<String>> {
    db::query!(
        tx,
        "SELECT d.title FROM documents d
         JOIN folder_access({user_id}) a ON a.folder_id = d.folder_id
         WHERE d.id = {id}
         UNION ALL SELECT c.name FROM contacts c WHERE c.id = {id}
         UNION ALL SELECT p.name FROM projects p WHERE p.id = {id}"
    )
    .scalar()
    .await
}

/// One entry about a Document or one of its Versions, for the Document's
/// page (W2.13, D-158), or about a Contact or Project, for its own (W6.1,
/// W6.2): who by name, and never an id the person could not
/// have, since only its words leave here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DocumentEntry {
    pub id: Ulid,
    /// When, in UTC (`2026-12-12T09:00:00Z`).
    pub at: String,
    pub by: Who,
    pub action: String,
    /// What was done, in words.
    #[serde(flatten)]
    pub told: Told,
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
    related: Option<String>,
}

/// The newest `limit` entries about `document` and its Versions, for someone
/// holding `level` on its Folder, by the rule [`read`] follows: Manage
/// sees them all, Contribute the changes but no views or downloads, and View
/// nothing (`None`), so that nothing tells them there is a log to see.
///
/// An entry about a related Document is only for someone who can open that
/// one too (W9.2, D-166).
///
/// `names` holds the path of each Folder the person can open. A Folder named
/// in an entry is given by that path, or left out: they may not know of it
/// (D-056), and it may be gone.
///
/// A Version deleted permanently is no longer the Document's, so its entries
/// are not here; [`read`] keeps the delete's own for admins (D-155).
///
/// # Errors
///
/// Returns the database's error.
pub async fn of_document(
    tx: &mut Transaction<'_>,
    user: i64,
    document: Ulid,
    level: Level,
    names: &Names,
    limit: i64,
) -> laravel::Result<Option<Vec<DocumentEntry>>> {
    if level < Level::Contribute {
        return Ok(None);
    }
    let accesses = level >= Level::Manage;
    let rows = db::query!(
        tx,
        // The Document's own entries first, with what their payloads name taken
        // out: row-level security lets no index be used with a value still
        // inside one (Q5, D-174).
        "WITH l AS MATERIALIZED (
             SELECT e.*, p.payload, p.payload ->> 'other_id' AS other_id, c.position
             FROM activity_log e
             LEFT JOIN activity_payloads p ON p.company_id = e.company_id AND p.entry_id = e.id
             LEFT JOIN activity_chain c ON c.company_id = e.company_id AND c.entry_id = e.id
             WHERE e.subject_id = ANY (ARRAY(SELECT {document}::text UNION ALL
                                             SELECT v.id FROM versions v WHERE v.document_id = {document}))
               AND e.subject_type IN ('document', 'version')
               AND ({accesses} OR (e.version IS NULL AND e.action NOT IN ('document.same_file_filed', 'support.opened')))
         )
         SELECT l.id,
                to_char(l.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
                l.actor_id,
                -- Ours are named where they were let in (W9.1, D-234).
                coalesce(a.name, (SELECT 'Recordant Support – ' || s.staff_name FROM support_accesses s
                                  WHERE s.staff_id = l.actor_id LIMIT 1),
                         -- And so is someone outside the company (W12.2, D-250).
                         (SELECT o.name || ' (outside the company)' FROM outside_people o
                          WHERE o.user_id = l.actor_id ORDER BY o.id DESC LIMIT 1)) AS actor,
                l.action, coalesce(sv.number, l.version) AS number,
                host(l.ip) AS ip, l.device, l.payload::text AS payload,
                CASE WHEN seen_related.level_rank IS NOT NULL THEN ro.title ELSE coalesce(lc.name, lp.name) END AS related
         FROM l
         LEFT JOIN contacts lc
                ON (l.action IN ('document.linked', 'document.unlinked') OR l.action LIKE 'version.fact%') AND lc.company_id = l.company_id
               AND lc.id = l.other_id
         LEFT JOIN projects lp
                ON (l.action IN ('document.linked', 'document.unlinked') OR l.action LIKE 'version.fact%') AND lp.company_id = l.company_id
               AND lp.id = l.other_id
         LEFT JOIN documents ro
                ON l.action IN ('document.related', 'document.unrelated', 'document.same_file_filed', 'document.uploaded') AND ro.company_id = l.company_id
               AND ro.id = l.other_id AND ro.trashed_at IS NULL
         LEFT JOIN folder_access({user}) seen_related ON seen_related.folder_id = ro.folder_id
         LEFT JOIN versions sv
                ON l.subject_type = 'version' AND sv.company_id = l.company_id AND sv.id = l.subject_id
         LEFT JOIN users a ON a.id = l.actor_id
         WHERE l.action NOT IN ('document.related', 'document.unrelated')
            OR seen_related.level_rank IS NOT NULL
         ORDER BY l.occurred_at DESC, l.position DESC, l.id DESC
         LIMIT {limit}"
    )
    .select_as::<DocumentRow>()
    .await?;
    rows.into_iter()
        .map(|row| row.told(names))
        .collect::<laravel::Result<Vec<_>>>()
        .map(Some)
}

/// The newest `limit` entries about Contact or Project `id`, as `subject`
/// says (W6.1, W6.2), for someone who may change them: the caller has
/// checked that.
///
/// # Errors
///
/// Returns the database's error.
pub async fn of_record(
    tx: &mut Transaction<'_>,
    subject: &'static str,
    id: Ulid,
    limit: i64,
) -> laravel::Result<Vec<DocumentEntry>> {
    let rows = db::query!(
        tx,
        "SELECT l.id,
                to_char(l.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
                l.actor_id, a.name AS actor, l.action, NULL::integer AS number,
                NULL::text AS ip, NULL::text AS device, p.payload::text AS payload,
                coalesce(mc.name, mp.name) AS related
         FROM activity_log l
         LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         LEFT JOIN contacts mc ON mc.company_id = l.company_id AND mc.id = p.payload ->> 'other_id'
         LEFT JOIN projects mp ON mp.company_id = l.company_id AND mp.id = p.payload ->> 'other_id'
         LEFT JOIN users a ON a.id = l.actor_id
         LEFT JOIN activity_chain c ON c.company_id = l.company_id AND c.entry_id = l.id
         WHERE l.subject_id = {id} AND l.subject_type = {subject}
           -- Who looked at what is for admins (D-053).
           AND l.action NOT IN ('facts.viewed', 'support.opened')
           -- One that was asked for and is not open any more would say that
           -- a Document exists (D-231).
           AND l.action NOT LIKE '%.document_requested' AND l.action NOT LIKE '%.request_cancelled'
         ORDER BY l.occurred_at DESC, c.position DESC, l.id DESC
         LIMIT {limit}"
    )
    .select_as::<DocumentRow>()
    .await?;
    // Nothing in them names a Folder or a person of the company.
    let names = Names::default();
    rows.into_iter().map(|row| row.told(&names)).collect()
}

impl DocumentRow {
    fn told(self, names: &Names) -> laravel::Result<DocumentEntry> {
        let payload = self
            .payload
            .map(|text| serde_json::from_str::<Value>(&text))
            .transpose()?
            .unwrap_or_default();
        let by = Who::new(self.actor_id, self.actor);
        let told = activity_words::tell(
            &Telling {
                action: &self.action,
                by: &by,
                number: self.number,
                ip: self.ip.as_deref(),
                device: self.device.as_deref(),
                subject: None,
                related: self.related.as_deref(),
                values: &payload,
            },
            names,
        );
        Ok(DocumentEntry {
            id: self.id,
            at: self.at,
            by,
            action: self.action,
            told,
        })
    }
}

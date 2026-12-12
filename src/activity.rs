//! The Activity log's writer (W2.4, D-063, D-147).
//!
//! Every entry in a company's Activity log is one of the [`Event`]s below,
//! each with its own fields, written with [`record`] in the caller's company
//! transaction, so a change and its entry commit together or not at all. The
//! database adds the row through its one writing function, `activity_add()`
//! (database/sql/0015_one_log_writer.sql), which the console's functions use
//! too. Semgrep refuses an insert into the log anywhere else in the code.
//!
//! Events for features not built yet (Versions, Links, Folders, Trash) are
//! added by the work items that build them, from the list in Section 09.

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use serde_json::{Value, json};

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
    /// An Inbox item was filed.
    DocumentFiled {
        document: Ulid,
        doc_type: &'a str,
        file_as: &'a str,
        folder: &'a str,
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
            Self::DocumentFiled {
                document,
                doc_type,
                file_as,
                folder,
            } => (
                "document.filed",
                "document",
                Some(*document),
                json!({ "doc_type": doc_type, "file_as": file_as, "folder": folder }),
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

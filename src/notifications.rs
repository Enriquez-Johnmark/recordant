//! Notifications (W10.5, D-228): what others did with the Documents a person
//! took part in, which is having sent one or a Version of it, or filed it.
//!
//! [`tell`] is called by the Activity log's writer for every entry, so an
//! event people are told of is told wherever it happens. A row keeps who is
//! told of what, and no title or name: whether they may open the Document is
//! asked each time, by [`access::notifications`], for the page, for its
//! number in the sidebar and for the emails alike. A reminder is one too
//! ([`remind`], from `crate::reminders`).

use laravel::db::{self, Transaction};
use laravel::mail;
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use crate::access;
use crate::activity::{self, Event};
use crate::activity_words::Who;
use crate::approvals;
use crate::mail::NewNotifications;
use crate::tenancy;

/// How many the page shows and the sidebar counts.
const SHOWN: i64 = 100;

/// How many an email counts before it says "or more".
const COUNTED: i64 = 1000;

/// How many days they are kept.
const KEPT_DAYS: i32 = 90;

/// What someone is told of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Filed,
    VersionAdded,
    VersionOfficial,
    VersionWithdrawn,
    /// It expires soon (W10.2).
    Expiry,
    /// The day came to look at it again (W10.2).
    Review,
    /// Someone commented on it (W10.6).
    Commented,
    /// Someone mentioned them in a comment (W10.6).
    Mentioned,
    /// They are asked for a Document (W10.3).
    Requested,
    /// The day comes that it is needed by.
    RequestDue,
    /// What they asked for was filed.
    RequestFilled,
    /// It is their turn to approve a Version (W10.1).
    ApprovalAsked,
    /// The Version they asked to have approved was, by every step.
    Approved,
    ApprovalRejected,
}

impl Kind {
    const ALL: [Self; 14] = [
        Self::ApprovalAsked,
        Self::Approved,
        Self::ApprovalRejected,
        Self::Requested,
        Self::RequestDue,
        Self::RequestFilled,
        Self::Mentioned,
        Self::Commented,
        Self::Expiry,
        Self::Review,
        Self::Filed,
        Self::VersionAdded,
        Self::VersionOfficial,
        Self::VersionWithdrawn,
    ];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Filed => "filed",
            Self::VersionAdded => "version_added",
            Self::VersionOfficial => "version_official",
            Self::VersionWithdrawn => "version_withdrawn",
            Self::Expiry => "expiry",
            Self::Review => "review",
            Self::Commented => "commented",
            Self::Mentioned => "mentioned",
            Self::Requested => "requested",
            Self::RequestDue => "request_due",
            Self::RequestFilled => "request_filled",
            Self::ApprovalAsked => "approval_asked",
            Self::Approved => "approved",
            Self::ApprovalRejected => "approval_rejected",
        }
    }

    /// So many of them, as an email says it.
    fn many(self, many: usize) -> String {
        match (self, many) {
            (Self::Filed, 1) => "1 Document you sent was filed".to_owned(),
            (Self::Filed, _) => format!("{many} Documents you sent were filed"),
            (Self::VersionAdded, 1) => "1 Version was added".to_owned(),
            (Self::VersionAdded, _) => format!("{many} Versions were added"),
            (Self::VersionOfficial, 1) => "1 Version was marked Official".to_owned(),
            (Self::VersionOfficial, _) => format!("{many} Versions were marked Official"),
            (Self::VersionWithdrawn, 1) => "1 Version was withdrawn".to_owned(),
            (Self::VersionWithdrawn, _) => format!("{many} Versions were withdrawn"),
            (Self::Expiry, 1) => "1 Document is expiring".to_owned(),
            (Self::Expiry, _) => format!("{many} Documents are expiring"),
            (Self::Commented, 1) => "There is 1 new comment".to_owned(),
            (Self::Commented, _) => format!("There are {many} new comments"),
            (Self::Mentioned, 1) => "You were mentioned in 1 comment".to_owned(),
            (Self::Mentioned, _) => format!("You were mentioned in {many} comments"),
            (Self::Requested, 1) => "You are asked for 1 Document".to_owned(),
            (Self::Requested, _) => format!("You are asked for {many} Documents"),
            (Self::RequestDue, 1) => "1 Document you are asked for is due".to_owned(),
            (Self::RequestDue, _) => format!("{many} Documents you are asked for are due"),
            (Self::RequestFilled, 1) => "1 Document you asked for was filed".to_owned(),
            (Self::RequestFilled, _) => format!("{many} Documents you asked for were filed"),
            (Self::ApprovalAsked, 1) => "1 Version waits for your approval".to_owned(),
            (Self::ApprovalAsked, _) => format!("{many} Versions wait for your approval"),
            (Self::Approved, 1) => "1 Version was approved".to_owned(),
            (Self::Approved, _) => format!("{many} Versions were approved"),
            (Self::ApprovalRejected, 1) => "1 Version was not approved".to_owned(),
            (Self::ApprovalRejected, _) => format!("{many} Versions were not approved"),
            (Self::Review, 1) => "1 Document is due for review".to_owned(),
            (Self::Review, _) => format!("{many} Documents are due for review"),
        }
    }
}

/// When someone has them by email.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Emails {
    /// Within a minute or so.
    AtOnce,
    Daily,
    Never,
}

impl Emails {
    const fn name(self) -> &'static str {
        match self {
            Self::AtOnce => "at_once",
            Self::Daily => "daily",
            Self::Never => "never",
        }
    }
}

/// Tell whoever took part in the Document of `event`, but for `actor`, when
/// it is one that people are told of.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn tell(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: Option<i64>,
    event: &Event<'_>,
) -> laravel::Result<()> {
    let (kind, document, version) = match event {
        Event::DocumentFiled { document, .. } => (Kind::Filed, Some(*document), None),
        Event::VersionAdded { version, .. } => (Kind::VersionAdded, None, Some(*version)),
        Event::VersionMarkedOfficial { version, .. } => {
            (Kind::VersionOfficial, None, Some(*version))
        }
        Event::VersionWithdrawn { version, .. } => (Kind::VersionWithdrawn, None, Some(*version)),
        Event::Commented { document, comment } => {
            return tell_of_comment(tx, company, actor, *document, *comment).await;
        }
        Event::ApprovalAsked { version, .. } => {
            return tell_whose_turn(tx, company, actor, *version).await;
        }
        Event::VersionApproved {
            version,
            step,
            steps,
            ..
        } => {
            return if step == steps {
                tell_whoever_asked(tx, company, actor, Kind::Approved, *version).await
            } else {
                tell_whose_turn(tx, company, actor, *version).await
            };
        }
        Event::ApprovalRejected { version, .. } => {
            return tell_whoever_asked(tx, company, actor, Kind::ApprovalRejected, *version).await;
        }
        Event::DocumentRequested {
            request, asked_of, ..
        } => {
            // Someone outside is told by email, by whoever asks.
            let Some(member) = asked_of.member() else {
                return Ok(());
            };
            return tell_of_request(tx, company, actor, Kind::Requested, *request, member).await;
        }
        Event::RequestFilled {
            request, asked_by, ..
        } => {
            return tell_of_request(tx, company, actor, Kind::RequestFilled, *request, *asked_by)
                .await;
        }
        _ => return Ok(()),
    };
    let kind = kind.name();
    for (document, person) in access::took_part(tx, document, version, actor).await? {
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO notifications (company_id, id, user_id, kind, document_id, version_id, actor_id)
             VALUES ({company}, {id}, {person}, {kind}, {document}, {version}, {actor})"
        )
        .insert()
        .await?;
    }
    Ok(())
}

async fn tell_of_comment(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: Option<i64>,
    document: Ulid,
    comment: Ulid,
) -> laravel::Result<()> {
    for (person, mentioned) in access::to_tell_of_comment(tx, document, comment, actor).await? {
        let id = str::ulid();
        let kind = if mentioned {
            Kind::Mentioned
        } else {
            Kind::Commented
        };
        let kind = kind.name();
        db::query!(
            tx,
            "INSERT INTO notifications (company_id, id, user_id, kind, document_id, comment_id, actor_id)
             VALUES ({company}, {id}, {person}, {kind}, {document}, {comment}, {actor})"
        )
        .insert()
        .await?;
    }
    Ok(())
}

/// Tell the people of the step whose turn it is (W10.1, D-233). What they were
/// told of the Version before makes room: it is one thing to do.
async fn tell_whose_turn(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: Option<i64>,
    version: Ulid,
) -> laravel::Result<()> {
    let kind = Kind::ApprovalAsked.name();
    db::query!(
        tx,
        "DELETE FROM notifications WHERE version_id = {version} AND kind = {kind}"
    )
    .delete()
    .await?;
    for (document, person) in approvals::whose_turn(tx, version).await? {
        tell_of_version(tx, company, actor, kind, (document, version), person).await?;
    }
    Ok(())
}

async fn tell_whoever_asked(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: Option<i64>,
    kind: Kind,
    version: Ulid,
) -> laravel::Result<()> {
    if let Some((document, person)) = approvals::whoever_asked(tx, version).await? {
        tell_of_version(tx, company, actor, kind.name(), (document, version), person).await?;
    }
    Ok(())
}

async fn tell_of_version(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: Option<i64>,
    kind: &str,
    (document, version): (Ulid, Ulid),
    person: i64,
) -> laravel::Result<()> {
    let id = str::ulid();
    db::query!(
        tx,
        "INSERT INTO notifications (company_id, id, user_id, kind, document_id, version_id, actor_id)
         VALUES ({company}, {id}, {person}, {kind}, {document}, {version}, {actor})"
    )
    .insert()
    .await?;
    Ok(())
}

async fn tell_of_request(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: Option<i64>,
    kind: Kind,
    request: Ulid,
    person: i64,
) -> laravel::Result<()> {
    if actor == Some(person) {
        return Ok(());
    }
    let (id, kind) = (str::ulid(), kind.name());
    db::query!(
        tx,
        "INSERT INTO notifications (company_id, id, user_id, kind, request_id, actor_id)
         VALUES ({company}, {id}, {person}, {kind}, {request}, {actor})"
    )
    .insert()
    .await?;
    Ok(())
}

/// Remind `person` of `day`, by which they are asked for `request` (W10.3,
/// D-231). An earlier reminder of it makes room.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn remind_of_request(
    tx: &mut Transaction<'_>,
    company: Ulid,
    request: Ulid,
    person: i64,
    day: Date,
) -> laravel::Result<()> {
    let (id, kind) = (str::ulid(), Kind::RequestDue.name());
    db::query!(
        tx,
        "DELETE FROM notifications WHERE request_id = {request} AND kind = {kind}"
    )
    .delete()
    .await?;
    db::query!(
        tx,
        "INSERT INTO notifications (company_id, id, user_id, kind, request_id, day)
         VALUES ({company}, {id}, {person}, {kind}, {request}, {day})"
    )
    .insert()
    .await?;
    Ok(())
}

/// Remind `people` of `day`, which is when `document` expires or is to be
/// looked at again (W10.2, D-229). An earlier reminder of the same kind makes
/// room for it.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn remind(
    tx: &mut Transaction<'_>,
    company: Ulid,
    kind: Kind,
    document: Ulid,
    day: Date,
    people: &[i64],
) -> laravel::Result<()> {
    let kind = kind.name();
    db::query!(
        tx,
        "DELETE FROM notifications WHERE document_id = {document} AND kind = {kind}"
    )
    .delete()
    .await?;
    for person in people {
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO notifications (company_id, id, user_id, kind, document_id, day)
             VALUES ({company}, {id}, {person}, {kind}, {document}, {day})"
        )
        .insert()
        .await?;
    }
    Ok(())
}

/// Which of a person's notifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Which {
    All,
    Unread,
    /// Unread, and in no email yet.
    ToSend,
}

/// One as the page shows it.
#[derive(Debug, Serialize)]
pub struct Notification {
    pub id: Ulid,
    pub kind: Kind,
    pub by: Who,
    /// The Document it leads to; none for a request that is open, or that a
    /// Document filled which they cannot open.
    pub document: Option<Ulid>,
    /// The Document's title, or what is asked for.
    pub title: String,
    /// The Contact or Project a request is for.
    pub about: Option<String>,
    /// The number of the Version it is about.
    pub number: Option<i32>,
    /// The day it reminds of.
    pub day: Option<Date>,
    pub at: String,
    /// Not shown before.
    pub new: bool,
}

/// What `user` can be told of now, newest first, which is then read; and when
/// they have it by email.
///
/// # Errors
///
/// Returns the database's error.
pub async fn read(company: Ulid, user: i64) -> laravel::Result<(Vec<Notification>, Emails)> {
    tenancy::within(company, async |tx| {
        let shown = access::notifications(tx, user, Which::All, SHOWN).await?;
        // Those they may not know of stay unread, for the day they may.
        let new: Vec<Ulid> = shown
            .iter()
            .filter(|one| one.new)
            .map(|one| one.id)
            .collect();
        if !new.is_empty() {
            take_turns(tx, user).await?;
            let new = activity::listed(&new);
            db::query!(
                tx,
                "UPDATE notifications SET read_at = now()
                 WHERE id = ANY (string_to_array({new}, ',')) AND read_at IS NULL"
            )
            .update()
            .await?;
        }
        let emails: Option<Emails> = db::query!(
            tx,
            "SELECT notification_emails FROM memberships
             WHERE user_id = {user} AND deactivated_at IS NULL"
        )
        .scalar()
        .await?;
        let emails = emails.ok_or_else(|| laravel::Error::msg("no such member"))?;
        Ok((shown, emails))
    })
    .await
}

/// How many `user` has not read, up to [`SHOWN`]: only of what they can open.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn unread(tx: &mut Transaction<'_>, user: i64) -> laravel::Result<usize> {
    // On every page, and mostly there is none.
    let any: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM notifications WHERE user_id = {user} AND read_at IS NULL)"
    )
    .scalar()
    .await?;
    if any != Some(true) {
        return Ok(0);
    }
    Ok(access::notifications(tx, user, Which::Unread, SHOWN)
        .await?
        .len())
}

/// Have `user` get emails as `when` says from now on. What waited to be sent
/// is in no email any more, or "never" and back would bring old news.
///
/// # Errors
///
/// Returns the database's error.
pub async fn send_when(company: Ulid, user: i64, when: Emails) -> laravel::Result<()> {
    let when = when.name();
    tenancy::within(company, async |tx| {
        let changed = db::query!(
            tx,
            "UPDATE memberships SET notification_emails = {when}
             WHERE user_id = {user} AND deactivated_at IS NULL AND notification_emails <> {when}"
        )
        .update()
        .await?;
        if changed > 0 {
            in_an_email(tx, user).await?;
        }
        Ok(())
    })
    .await
}

/// Whatever marks several of a person's holds their membership first: two
/// that met half-way would each wait for the other.
async fn take_turns(tx: &mut Transaction<'_>, user: i64) -> laravel::Result<()> {
    db::query!(
        tx,
        "SELECT user_id FROM memberships /* deactivated_at: either */
         WHERE user_id = {user} FOR NO KEY UPDATE"
    )
    .select()
    .await?;
    Ok(())
}

async fn in_an_email(tx: &mut Transaction<'_>, user: i64) -> laravel::Result<()> {
    take_turns(tx, user).await?;
    db::query!(
        tx,
        "UPDATE notifications SET emailed_at = now() WHERE user_id = {user} AND emailed_at IS NULL"
    )
    .update()
    .await?;
    Ok(())
}

#[derive(db::FromRow)]
struct Reader {
    id: i64,
    name: String,
    email: String,
}

/// Send whoever chose `when` what they have not read, in every company. One
/// that fails leaves the others be, and is tried again the next time.
///
/// # Errors
///
/// Returns the database's error when it cannot say which companies.
pub async fn send(when: Emails) -> laravel::Result<()> {
    let name = when.name();
    let companies = db::query!("SELECT id FROM companies_to_notify({name}) AS id")
        .select()
        .await?;
    for company in companies {
        let company: Ulid = company.try_get("id")?;
        if let Err(error) = send_in(company, name).await {
            laravel::report(error);
        }
    }
    Ok(())
}

async fn send_in(company: Ulid, when: &str) -> laravel::Result<()> {
    let emails = tenancy::within(company, async |tx| {
        // Nobody works in a company that is suspended or deleted.
        let name: Option<String> = db::query!(
            tx,
            "SELECT name FROM companies
             WHERE id = {company} AND status = 'active' AND deleted_at IS NULL"
        )
        .scalar()
        .await?;
        let Some(name) = name else {
            return Ok(Vec::new());
        };
        let readers = db::query!(
            tx,
            "SELECT u.id, u.name, u.email FROM memberships m JOIN users u ON u.id = m.user_id
             WHERE m.deactivated_at IS NULL AND m.notification_emails = {when}
               AND EXISTS (SELECT 1 FROM notifications n
                           WHERE n.company_id = m.company_id AND n.user_id = m.user_id
                             AND n.read_at IS NULL AND n.emailed_at IS NULL)
             ORDER BY u.id"
        )
        .select_as::<Reader>()
        .await?;
        let mut emails = Vec::new();
        for reader in readers {
            let new = access::notifications(tx, reader.id, Which::ToSend, COUNTED).await?;
            // Those they may not know of too: when they may, it is old news.
            in_an_email(tx, reader.id).await?;
            if !new.is_empty() {
                let kinds: Vec<Kind> = new.iter().map(|one| one.kind).collect();
                emails.push((reader.email, email(&reader.name, &name, &kinds)));
            }
        }
        Ok(emails)
    })
    .await?;
    for (address, email) in emails {
        let name = email.name.clone();
        mail::to((address.as_str(), name.as_str()))
            .queue(email)
            .await?;
    }
    Ok(())
}

/// It says how many there are of each kind, and names nobody and nothing: an
/// inbox is not ours, and keeps what someone may no longer open.
fn email(name: &str, company: &str, kinds: &[Kind]) -> NewNotifications {
    NewNotifications {
        name: name.to_owned(),
        company: company.to_owned(),
        lines: lines(kinds),
        url: format!("{}/notifications", laravel::config().app.url),
    }
}

/// How many there are of each kind, in the order an email lists them.
fn lines(kinds: &[Kind]) -> Vec<String> {
    Kind::ALL
        .into_iter()
        .filter_map(|kind| {
            let many = kinds.iter().filter(|one| **one == kind).count();
            (many > 0).then(|| kind.many(many))
        })
        .collect()
}

/// Remove what `company` kept for longer than it is shown.
///
/// # Errors
///
/// Returns the database's error.
pub async fn forget_old(company: Ulid) -> laravel::Result<u64> {
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "DELETE FROM notifications WHERE created_at < now() - make_interval(days => {KEPT_DAYS})"
        )
        .delete()
        .await
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::{Kind, lines};

    #[test]
    fn an_email_says_how_many_of_what_and_nothing_else() {
        assert_eq!(
            lines(&Kind::ALL),
            [
                "1 Version waits for your approval",
                "1 Version was approved",
                "1 Version was not approved",
                "You are asked for 1 Document",
                "1 Document you are asked for is due",
                "1 Document you asked for was filed",
                "You were mentioned in 1 comment",
                "There is 1 new comment",
                "1 Document is expiring",
                "1 Document is due for review",
                "1 Document you sent was filed",
                "1 Version was added",
                "1 Version was marked Official",
                "1 Version was withdrawn",
            ]
        );
        let twice = [Kind::ALL, Kind::ALL].concat();
        assert_eq!(
            lines(&twice),
            [
                "2 Versions wait for your approval",
                "2 Versions were approved",
                "2 Versions were not approved",
                "You are asked for 2 Documents",
                "2 Documents you are asked for are due",
                "2 Documents you asked for were filed",
                "You were mentioned in 2 comments",
                "There are 2 new comments",
                "2 Documents are expiring",
                "2 Documents are due for review",
                "2 Documents you sent were filed",
                "2 Versions were added",
                "2 Versions were marked Official",
                "2 Versions were withdrawn",
            ]
        );
        assert!(lines(&[]).is_empty());
    }
}

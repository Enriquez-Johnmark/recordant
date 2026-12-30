//! The client portal (W12.2, F12.2, F12.3, D-250): people outside a company
//! who see the Folders it opened to them, and send what it asks them for.
//!
//! - Someone outside is **no member**: no role and no ability, so
//!   `abilities::require` refuses them everywhere. Their pages get the
//!   company from [`require`] alone, which asks at every request whether
//!   their access lasts.
//! - An admin invites them, with the password, by a link that works once, for
//!   the days an invitation does (`src/invitations.rs`), and ends their
//!   access at any time. What ended is not given back: they are invited again.
//! - Whoever manages a Folder opens it to them. That is one more way in of
//!   `folder_access_paths()`, at View, so every check there is holds for them
//!   too; a Confidential Folder is refused by the database, and one marked so
//!   later is closed at once.
//! - They are told little: a Document's title, type and date, and its
//!   Official Version. Nothing here gives a page anything else.
//! - A file they send is an upload in the name of the colleague who asked
//!   for it (`crate::requests`), and is checked before anyone sees it.
//! - Emails say which company, and nothing of what is there.

use laravel::db::{self, Transaction};
use laravel::hash::{self, Password};
use laravel::mail;
use laravel::str::{self, Ulid};
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::Serialize;

use crate::abilities::{self, Ability};
use crate::access::{self, Level};
use crate::activity::{self, Event};
use crate::invitations::{self, Joining, Token};
use crate::mail::{PortalAsked, PortalInvitation, PortalOpened};
use crate::models::User;
use crate::reentry::Reentered;
use crate::tenancy::{self, Named};
use crate::{folders, requests};

/// The most people outside a company who have its portal or are invited.
pub const MOST: i64 = 200;
/// Documents on one page of a Folder.
pub const PER_PAGE: i64 = 50;

pub const WORKS_HERE: &str = "This person works in the company. Give them access on the Folder.";
pub const ALREADY: &str = "This address is in the list already.";
pub const TOO_MANY: &str = "200 people outside the company have access. End someone’s first.";
pub const NOBODY: &str = "Choose someone from the list.";
pub const FOLLOWS_ABOVE: &str =
    "This Folder follows the one above it. Open that one, or mark this one Restricted first.";
pub const CONFIDENTIAL: &str = "A Confidential folder is never opened to anyone outside.";
pub const NO_DOWNLOAD: &str = "You can’t download files yourself, so you can’t let others.";

/// Someone signed in, in the portal of a company that lets them.
#[derive(Clone, Debug)]
pub struct Visit {
    pub company: Ulid,
    /// The company's name.
    pub name: String,
    pub user: i64,
    pub person: Ulid,
}

/// The companies whose portal `user` has now, by name.
///
/// # Errors
///
/// Returns the database's error.
pub async fn companies_of(user: i64) -> laravel::Result<Vec<Named>> {
    db::query!("SELECT company_id AS id, name FROM portal_companies({user})")
        .select_as::<Named>()
        .await
}

/// The visit of `user` to the portal of `company`.
///
/// # Errors
///
/// 404 when they have no portal there, whatever the reason, or the database's
/// error.
pub async fn require(user: i64, company: Ulid) -> laravel::Result<Visit> {
    let Some(found) = companies_of(user)
        .await?
        .into_iter()
        .find(|one| one.id == company)
    else {
        laravel::abort!(404)
    };
    let person: Option<Ulid> = tenancy::within(company, async |tx| {
        db::query!(tx, "SELECT person_id FROM outside_now({user})")
            .scalar()
            .await
    })
    .await?;
    match person {
        Some(person) => Ok(Visit {
            company,
            name: found.name,
            user,
            person,
        }),
        // Ended since.
        None => laravel::abort!(404),
    }
}

/// The name and account of someone outside, ended or not.
#[derive(Clone, Debug, db::FromRow)]
pub(crate) struct Known {
    pub id: Ulid,
    pub user_id: Option<i64>,
    pub name: String,
}

/// Everyone outside who has or had the portal, for the Activity log's words.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn names(tx: &mut Transaction<'_>) -> laravel::Result<Vec<Known>> {
    db::query!(
        tx,
        "SELECT id, user_id, name FROM outside_people ORDER BY id"
    )
    .select_as::<Known>()
    .await
}

/// Whose doing it is that `upload` is here, for the Activity log: whoever sent
/// it in the portal, through an upload link (W12.3) or by email (W10.4), and
/// otherwise `user`, in whose name it is.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn sender(
    tx: &mut Transaction<'_>,
    upload: Ulid,
    user: i64,
) -> laravel::Result<Sender> {
    let outside = db::query!(
        tx,
        "SELECT o.user_id, CASE WHEN u.channel = 'link' THEN u.sent_from END AS link,
                CASE WHEN u.channel = 'email' THEN u.sent_from END AS mail
         FROM uploads u
         LEFT JOIN outside_people o ON u.channel = 'portal' AND o.company_id = u.company_id AND o.id = u.sent_from
         WHERE u.id = {upload}"
    )
    .select_one_as::<(Option<i64>, Option<Ulid>, Option<Ulid>)>()
    .await?;
    Ok(match outside {
        Some((_, Some(link), _)) => Sender::Link(link),
        Some((_, _, Some(mail))) => Sender::Email(mail),
        Some((Some(user), ..)) => Sender::Person(user),
        _ => Sender::Person(user),
    })
}

/// Who sent a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sender {
    Person(i64),
    /// Someone without an account, through this upload link.
    Link(Ulid),
    /// Whoever sent this email.
    Email(Ulid),
}

/// Someone outside with a name that is looked for (W11.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Naming {
    pub id: Ulid,
    pub name: String,
    pub email: String,
}

/// Everyone outside, now or before, with a name or an address by `naming`.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn naming(tx: &mut Transaction<'_>, naming: &str) -> laravel::Result<Vec<Naming>> {
    db::query!(
        tx,
        "WITH w AS MATERIALIZED (
             SELECT p.id, p.name, p.email, words_of(concat_ws(' ', p.name, p.email)) AS words FROM outside_people p
         )
         SELECT w.id, w.name, w.email FROM w
         WHERE EXISTS (SELECT 1 FROM jsonb_array_elements_text({naming}::jsonb) AS a (word)
                       WHERE w.words @@ a.word::tsquery)
         ORDER BY lower(w.name), w.id"
    )
    .select_as::<Naming>()
    .await
}

/// A Folder open to someone outside, on the page that lists them. None of
/// them is Confidential, so an admin may know its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Opened {
    pub id: Ulid,
    pub name: String,
    pub downloads: bool,
}

/// Someone outside, as an admin sees them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Listed {
    pub id: Ulid,
    pub name: String,
    pub email: String,
    /// `invited`, `expired` when their link was not used in time, `active`
    /// or `ended`.
    pub state: String,
    pub invited_at: String,
    pub expires_at: String,
    pub joined_at: Option<String>,
    pub ended_at: Option<String>,
    #[db(json)]
    pub folders: Option<Vec<Opened>>,
}

/// Everyone outside `tx`'s company, those with access first.
///
/// # Errors
///
/// Returns the database's error.
pub async fn list(tx: &mut Transaction<'_>) -> laravel::Result<Vec<Listed>> {
    let now = invitations::now();
    db::query!(
        tx,
        "SELECT p.id, p.name, p.email,
                CASE WHEN p.ended_at IS NOT NULL THEN 'ended' WHEN p.user_id IS NOT NULL THEN 'active'
                     WHEN p.expires_at <= to_timestamp({now}) THEN 'expired' ELSE 'invited' END AS state,
                to_char(p.sent_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS invited_at,
                to_char(p.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS expires_at,
                to_char(p.accepted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS joined_at,
                to_char(p.ended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ended_at,
                (SELECT json_agg(json_build_object('id', f.id, 'name', f.name, 'downloads', o.downloads)
                                 ORDER BY lower(f.name), f.id)::text
                 FROM outside_folders o
                 JOIN folders f ON f.company_id = o.company_id AND f.id = o.folder_id
                 WHERE o.company_id = p.company_id AND o.person_id = p.id) AS folders
         FROM outside_people p
         WHERE p.ended_at IS NULL OR p.ended_at > now() - interval '90 days'
         ORDER BY p.ended_at IS NOT NULL, p.ended_at DESC, lower(p.name), p.id"
    )
    .select_as::<Listed>()
    .await
}

async fn send_link(
    email: &str,
    name: &str,
    inviter: &str,
    company: String,
    expires_at: i64,
    token: &Token,
) -> laravel::Result<()> {
    mail::to((email, name))
        .queue(PortalInvitation {
            name: name.to_owned(),
            inviter: inviter.to_owned(),
            company,
            expires: crate::mail::manila(expires_at),
            url: format!(
                "{}/portal/invitations/{}",
                laravel::config().app.url,
                token.plain
            ),
        })
        .await?;
    Ok(())
}

/// Invite `name` at `email`, who is outside `company`, as its admin `admin`.
/// The address is lower-cased and trimmed by the caller.
///
/// # Errors
///
/// 403 when `admin` is not a company admin; a validation error for an address
/// of someone who works there or is in the list, or at a limit; or the
/// database's error. Nothing is written or sent with any of them.
pub async fn invite(
    _reentered: &Reentered,
    company: Ulid,
    admin: &User,
    email: &str,
    name: &str,
) -> laravel::Result<()> {
    invitations::check_sends(admin.id).await?;
    let token = Token::new();
    let (sent_at, expires_at) = invitations::sent_and_expiry();
    let admin_id = admin.id;
    let company_name =
        abilities::within_requiring(company, admin_id, Ability::Admin, async |tx| {
            // Inside the guard, users shows only this company's members.
            let works_here: Option<i64> = db::query!(
                tx,
                "SELECT m.user_id FROM users u JOIN memberships m ON m.user_id = u.id
                 WHERE u.email = {email} AND m.deactivated_at IS NULL"
            )
            .scalar()
            .await?;
            if works_here.is_some() {
                invalid!(email => WORKS_HERE);
            }
            let there: Option<i64> =
                db::query!(tx, "SELECT count(*) FROM outside_people WHERE ended_at IS NULL")
                    .scalar()
                    .await?;
            if there.unwrap_or_default() >= MOST {
                invalid!(email => TOO_MANY);
            }
            let id = str::ulid();
            let added = db::query!(
                tx,
                "INSERT INTO outside_people (company_id, id, email, name, token_hash, invited_by, sent_at, expires_at)
                 VALUES ({company}, {id}, {email}, {name}, {token.hash}, {admin_id},
                         to_timestamp({sent_at}), to_timestamp({expires_at}))
                 ON CONFLICT (company_id, email) WHERE ended_at IS NULL DO NOTHING"
            )
            .insert()
            .await?;
            if added.rows_affected() == 0 {
                invalid!(email => ALREADY);
            }
            let event = Event::OutsideInvited {
                person: id,
                again: false,
            };
            activity::record(tx, company, Some(admin_id), &event).await?;
            invitations::company_name(tx, company).await
        })
        .await?;
    invitations::count_send(admin_id).await?;
    send_link(email, name, &admin.name, company_name, expires_at, &token).await
}

/// Send `person`, who has not used their link, a new one. The old one stops
/// working.
///
/// # Errors
///
/// 403 when `admin` is not a company admin; 404 for someone who is not
/// waiting; a validation error at the limit of an hour; or the database's
/// error.
pub async fn invite_again(
    _reentered: &Reentered,
    company: Ulid,
    admin: &User,
    person: Ulid,
) -> laravel::Result<()> {
    invitations::check_sends(admin.id).await?;
    let token = Token::new();
    let (sent_at, expires_at) = invitations::sent_and_expiry();
    let admin_id = admin.id;
    let (email, name, company_name) =
        abilities::within_requiring(company, admin_id, Ability::Admin, async |tx| {
            let found = db::query!(
                tx,
                "UPDATE outside_people
                 SET token_hash = {token.hash}, sent_at = to_timestamp({sent_at}), expires_at = to_timestamp({expires_at})
                 WHERE id = {person} AND accepted_at IS NULL AND ended_at IS NULL
                 RETURNING email, name"
            )
            .select_one_as::<(String, String)>()
            .await?;
            let Some((email, name)) = found else {
                laravel::abort!(404)
            };
            let event = Event::OutsideInvited {
                person,
                again: true,
            };
            activity::record(tx, company, Some(admin_id), &event).await?;
            Ok((email, name, invitations::company_name(tx, company).await?))
        })
        .await?;
    invitations::count_send(admin_id).await?;
    send_link(&email, &name, &admin.name, company_name, expires_at, &token).await
}

/// End the access of `person`, or their invitation: every Folder is closed to
/// them, and what they were asked for is cancelled.
///
/// # Errors
///
/// 403 when `actor` is not a company admin; 404 for someone who has none; or
/// the database's error.
pub async fn end(company: Ulid, actor: i64, person: Ulid) -> laravel::Result<()> {
    abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        if close(tx, company, actor, person).await? {
            Ok(())
        } else {
            laravel::abort!(404)
        }
    })
    .await
}

/// `user` works in the company from now on, so they are nobody from outside
/// it any more, and are not again when they leave.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn works_here_now(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    user: i64,
) -> laravel::Result<()> {
    let person: Option<Ulid> = db::query!(
        tx,
        "SELECT id FROM outside_people WHERE user_id = {user} AND ended_at IS NULL"
    )
    .scalar()
    .await?;
    if let Some(person) = person {
        close(tx, company, actor, person).await?;
    }
    Ok(())
}

/// False when they have no access that could end.
async fn close(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    person: Ulid,
) -> laravel::Result<bool> {
    let ended = db::query!(
        tx,
        "UPDATE outside_people SET ended_at = now(), ended_by = {actor}, token_hash = NULL
         WHERE id = {person} AND ended_at IS NULL"
    )
    .update()
    .await?;
    if ended == 0 {
        return Ok(false);
    }
    db::query!(tx, "DELETE FROM outside_folders WHERE person_id = {person}")
        .delete()
        .await?;
    activity::record(tx, company, Some(actor), &Event::OutsideEnded { person }).await?;
    requests::cancel_all_of(tx, company, actor, person).await?;
    Ok(true)
}

/// End the access that anyone outside `company` had at the time of `backup`,
/// after a restore from it: who was shut out since is not known any more.
/// Gives how many had it.
///
/// # Errors
///
/// Returns the database's error.
pub async fn end_all(company: Ulid, backup: Timestamp) -> laravel::Result<u64> {
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "DELETE FROM outside_folders
             WHERE person_id IN (SELECT id FROM outside_people WHERE created_at <= {backup})"
        )
        .delete()
        .await?;
        let people = db::query!(
            tx,
            "UPDATE outside_people SET ended_at = now(), token_hash = NULL
             WHERE ended_at IS NULL AND created_at <= {backup}"
        )
        .update()
        .await?;
        if people > 0 {
            activity::record(tx, company, None, &Event::OutsideAllEnded { people }).await?;
        }
        Ok(people)
    })
    .await
}

/// An invitation to the portal, as its link's page shows it. The page is the
/// one of `src/invitations.rs`, which here has no role to name.
#[derive(Clone, Debug, Serialize)]
pub struct Invited {
    #[serde(skip)]
    pub company_id: Ulid,
    pub company: String,
    pub inviter: Option<String>,
    pub role: Option<String>,
    pub email: String,
    pub name: String,
    pub expires_at: String,
}

/// The invitation a link names, or none when the link does not work: it was
/// used, ended, sent again or has expired, or never was.
///
/// # Errors
///
/// Returns the database's error.
pub async fn open_invitation(token: &str) -> laravel::Result<Option<Invited>> {
    let hash = invitations::hash(token);
    let company = db::query!("SELECT portal_invitation_company({hash})")
        .scalar::<Option<Ulid>>()
        .await?
        .flatten();
    let Some(company) = company else {
        return Ok(None);
    };
    let at = invitations::now();
    let found = tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT c.name, u.name, p.email, p.name,
                    to_char(p.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
             FROM outside_people p
             JOIN companies c ON c.id = p.company_id
             LEFT JOIN users u ON u.id = p.invited_by
             WHERE p.token_hash = {hash} AND p.expires_at > to_timestamp({at})"
        )
        .select_one_as::<(String, Option<String>, String, String, String)>()
        .await
    })
    .await?;
    Ok(
        found.map(|(company_name, inviter, email, name, expires_at)| Invited {
            company_id: company,
            company: company_name,
            inviter,
            role: None,
            email,
            name,
            expires_at,
        }),
    )
}

/// Take the invitation of `hash` for `user`, under the name they gave. False
/// when the link works no more.
async fn take(
    tx: &mut Transaction<'_>,
    company: Ulid,
    hash: &str,
    user: i64,
    name: Option<&str>,
) -> laravel::Result<bool> {
    let at = invitations::now();
    let person: Option<Ulid> = db::query!(
        tx,
        "UPDATE outside_people
         SET accepted_at = to_timestamp({at}), user_id = {user}, token_hash = NULL, name = coalesce({name}, name)
         WHERE token_hash = {hash} AND ended_at IS NULL AND expires_at > to_timestamp({at})
         RETURNING id"
    )
    .scalar()
    .await?;
    let Some(person) = person else {
        return Ok(false);
    };
    activity::record(tx, company, Some(user), &Event::OutsideJoined { person }).await?;
    Ok(true)
}

/// A new person accepts: their account is made with `name` and `password`,
/// their address verified. Gives the account, or none when the link works no
/// more or the address has an account by now.
///
/// # Errors
///
/// Returns the database's error. Nothing is kept with it.
pub async fn accept_as_new_person(
    token: &str,
    name: &str,
    password: &Password,
) -> laravel::Result<Option<i64>> {
    let Some(invited) = open_invitation(token).await? else {
        return Ok(None);
    };
    let hash = invitations::hash(token);
    let password = hash::make(password).await?;
    let accepted = tenancy::before_joining(
        invited.company_id,
        async |tx| User::create_invited(tx, name, &invited.email, &password).await,
        async |tx, created| {
            let Some(user) = created else {
                return Ok(None);
            };
            if !take(tx, invited.company_id, &hash, user, Some(name)).await? {
                // Used or ended since it was read: no account either.
                laravel::abort!(409, invitations::GONE);
            }
            Ok(Some(user))
        },
    )
    .await;
    match accepted {
        Err(error) if error.status().as_u16() == 409 => Ok(None),
        accepted => accepted,
    }
}

/// Someone signed in accepts with a link for their own address, which counts
/// as verified by it.
///
/// # Errors
///
/// Returns the database's error.
pub async fn join(token: &str, user: &User) -> laravel::Result<Joining> {
    if user.is_staff {
        return Ok(Joining::Staff);
    }
    let Some(invited) = open_invitation(token).await? else {
        return Ok(Joining::Gone);
    };
    if invited.email != user.email {
        return Ok(Joining::NotForYou);
    }
    let (company, hash, id) = (invited.company_id, invitations::hash(token), user.id);
    if tenancy::company_ids_for(id).await?.contains(&company) {
        return Ok(Joining::AlreadyMember);
    }
    let joined = tenancy::before_joining(
        company,
        // Outside the company's guard, which shows nobody but its members.
        async |tx| {
            db::query!(
                tx,
                "UPDATE users SET email_verified_at = coalesce(email_verified_at, now()) WHERE id = {id}"
            )
            .update()
            .await
        },
        async |tx, _| take(tx, company, &hash, id, None).await,
    )
    .await?;
    Ok(if joined {
        Joining::Joined {
            company_id: company,
            company: invited.company,
        }
    } else {
        Joining::Gone
    })
}

/// Someone outside whom a Folder can be opened to, or who can be asked for a
/// Document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Choice {
    pub id: Ulid,
    pub name: String,
    pub email: String,
}

/// Whom a request can be sent to: those who accepted their invitation.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn to_ask(tx: &mut Transaction<'_>) -> laravel::Result<Vec<Choice>> {
    db::query!(
        tx,
        "SELECT p.id, p.name, p.email FROM outside_people p
         WHERE p.ended_at IS NULL AND p.user_id IS NOT NULL
           AND EXISTS (SELECT 1 FROM outside_now(p.user_id))
         ORDER BY lower(p.name), p.id"
    )
    .select_as::<Choice>()
    .await
}

/// Hold `person` until the transaction ends: their access does not end before.
/// Look again whether they have it after this.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn keep(tx: &mut Transaction<'_>, person: &str) -> laravel::Result<()> {
    db::query!(
        tx,
        "SELECT id FROM outside_people WHERE id = {person} FOR SHARE"
    )
    .scalar::<Option<Ulid>>()
    .await?;
    Ok(())
}

/// Someone a Folder is open to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Visitor {
    pub id: Ulid,
    pub name: String,
    pub email: String,
    pub downloads: bool,
    /// They have not accepted their invitation yet.
    pub invited: bool,
}

/// The people outside on the Access tab of a Folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OnFolder {
    pub open_to: Vec<Visitor>,
    /// Those it can be opened to; none in a Confidential Folder.
    pub people: Vec<Choice>,
}

/// Whom the list of `folder` is open to outside, for whoever manages it: the
/// caller has checked that. None where there is nobody it could be opened to.
///
/// # Errors
///
/// Returns the database's error.
pub async fn on_folder(
    tx: &mut Transaction<'_>,
    folder: Ulid,
) -> laravel::Result<Option<OnFolder>> {
    let open_to = db::query!(
        tx,
        "SELECT p.id, p.name, p.email, o.downloads, p.user_id IS NULL AS invited
         FROM outside_folders o
         JOIN outside_people p ON p.company_id = o.company_id AND p.id = o.person_id
         WHERE o.folder_id = {folder} AND p.ended_at IS NULL
         ORDER BY lower(p.name), p.id"
    )
    .select_as::<Visitor>()
    .await?;
    let mut people = db::query!(
        tx,
        "SELECT p.id, p.name, p.email FROM outside_people p
         JOIN folders f ON f.company_id = p.company_id AND f.id = {folder} AND NOT f.confidential
         WHERE p.ended_at IS NULL
         ORDER BY lower(p.name), p.id"
    )
    .select_as::<Choice>()
    .await?;
    if people.is_empty() {
        return Ok(None);
    }
    people.retain(|one| !open_to.iter().any(|there| there.id == one.id));
    Ok(Some(OnFolder { open_to, people }))
}

/// Open `folder` to `person`, to look, and to download when `downloads`; or
/// change which. They are told by email that something is there.
///
/// # Errors
///
/// 404 or 403 from the Folder check (Manage); a validation error for a Folder
/// that follows the one above it or is Confidential, or for someone who is
/// not in the list; or the database's error.
pub async fn open_folder(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    folder: Ulid,
    person: Option<Ulid>,
    downloads: bool,
) -> laravel::Result<()> {
    let told = access::within(company, actor, async |tx, gate| {
        gate.folder(tx, folder, Level::Manage).await?;
        let (own_list, confidential) = folders::held_for_list(tx, folder).await?;
        if confidential {
            invalid!(person => CONFIDENTIAL);
        }
        if !own_list {
            invalid!(person => FOLLOWS_ABOVE);
        }
        let found = db::query!(
            tx,
            "SELECT id, name, email, user_id IS NOT NULL FROM outside_people
             WHERE id = {person} AND ended_at IS NULL FOR SHARE"
        )
        .select_one_as::<(Ulid, String, String, bool)>()
        .await?;
        let Some((person, name, email, joined)) = found else {
            invalid!(person => NOBODY);
        };
        let old: Option<bool> = db::query!(
            tx,
            "SELECT downloads FROM outside_folders WHERE folder_id = {folder} AND person_id = {person}"
        )
        .scalar()
        .await?;
        if old == Some(downloads) {
            return Ok(None);
        }
        db::query!(
            tx,
            "INSERT INTO outside_folders (company_id, folder_id, person_id, downloads, opened_by)
             VALUES ({company}, {folder}, {person}, {downloads}, {actor})
             ON CONFLICT (company_id, folder_id, person_id)
             DO UPDATE SET downloads = EXCLUDED.downloads, opened_by = EXCLUDED.opened_by, opened_at = now()"
        )
        .insert()
        .await?;
        let event = Event::FolderOutsideChanged {
            folder,
            person,
            old,
            new: Some(downloads),
        };
        activity::record(tx, company, Some(actor), &event).await?;
        // Whoever has not accepted finds it there when they do.
        if old.is_some() || !joined {
            return Ok(None);
        }
        Ok(Some((name, email, invitations::company_name(tx, company).await?)))
    })
    .await?;
    if let Some((name, email, company_name)) = told {
        mail::to((email.as_str(), name.as_str()))
            .queue(PortalOpened {
                name: name.clone(),
                company: company_name,
                url: address(company),
            })
            .await?;
    }
    Ok(())
}

/// Close `folder` to `person`.
///
/// # Errors
///
/// 404 or 403 from the Folder check (Manage), 404 when it was not open to
/// them, or the database's error.
pub async fn close_folder(
    company: Ulid,
    actor: i64,
    folder: Ulid,
    person: Ulid,
) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        gate.folder(tx, folder, Level::Manage).await?;
        let old: Option<bool> = db::query!(
            tx,
            "DELETE FROM outside_folders WHERE folder_id = {folder} AND person_id = {person} RETURNING downloads"
        )
        .scalar()
        .await?;
        if old.is_none() {
            laravel::abort!(404)
        }
        let event = Event::FolderOutsideChanged {
            folder,
            person,
            old,
            new: None,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// The address of the portal of `company`.
#[must_use]
pub fn address(company: Ulid) -> String {
    format!("{}/portal/{company}", laravel::config().app.url)
}

/// Someone to tell of a request.
#[derive(Clone, Debug)]
pub(crate) struct ToTell {
    pub name: String,
    pub email: String,
    pub company: String,
    pub due_on: Option<Date>,
}

/// Who `person` is and what the company is called, for an email to them.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn to_tell(
    tx: &mut Transaction<'_>,
    company: Ulid,
    person: Ulid,
    due_on: Option<Date>,
) -> laravel::Result<Option<ToTell>> {
    let found = db::query!(
        tx,
        "SELECT name, email FROM outside_people
         WHERE id = {person} AND ended_at IS NULL AND user_id IS NOT NULL"
    )
    .select_one_as::<(String, String)>()
    .await?;
    let Some((name, email)) = found else {
        return Ok(None);
    };
    Ok(Some(ToTell {
        name,
        email,
        company: invitations::company_name(tx, company).await?,
        due_on,
    }))
}

/// Say that something is asked of them, or once more before its day.
///
/// # Errors
///
/// Returns the queue's error.
pub(crate) async fn tell_of_request(
    company: Ulid,
    told: ToTell,
    again: bool,
) -> laravel::Result<()> {
    mail::to((told.email.as_str(), told.name.as_str()))
        .queue(PortalAsked {
            subject: if again {
                format!("{} is waiting for a document from you", told.company)
            } else {
                format!("{} asks you for a document", told.company)
            },
            name: told.name.clone(),
            company: told.company,
            due_on: told
                .due_on
                .map(|day| day.strftime("%B %-d, %Y").to_string()),
            url: address(company),
        })
        .await?;
    Ok(())
}

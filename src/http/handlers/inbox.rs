//! The Inbox: captured files waiting to be filed, with the filing panel
//! beside the list (D-112). After filing, the next item is selected.
//!
//! An item is visible to the person who captured it and to Inbox reviewers
//! (D-092, W1.8), who can also file it. To anyone else in the company it
//! does not exist (404), as for another company's items.
//!
//! Filing puts it in a Folder the person holds Contribute on (W2.7, D-151);
//! the panel offers only those, and any other Folder is refused as an
//! invalid choice, whether it exists or not.

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db::{self, Transaction};
use laravel::inertia::{self, props};
use laravel::prelude::*;
use std::collections::BTreeMap;

use laravel::str::{self, Ulid};
use laravel::validation::{InvalidInput, invalid};
use serde::Serialize;

use super::uploads::Arriving;
use crate::abilities::{self, Ability};
use crate::access::{self, Level};
use crate::activity::{self, Event, Origin};
use crate::details::{self, PaperOriginal};
use crate::duplicates::{self, Copies};
use crate::fact_proposals;
use crate::findings::{self, ForFiling};
use crate::links::{self, Chosen, To};
use crate::models::User;
use crate::previews::{self, Preview};
use crate::sensitivity::{self, Sensitivity};
use crate::splitting;
use crate::storage::Storage;
use crate::versions::{self, Labels};
use crate::{
    document_types, merges, portal, proposals, put_aside, reading, requests, scan_mail, serving,
    tenancy, upload_links,
};

/// What a Folder the person cannot file into is told: the same whether it
/// exists or not.
const FOLDER_REFUSED: &str = "Choose a Folder you can file into.";

enum Filing {
    Filed,
    /// No such Inbox item for this person.
    NotFound,
    FolderRefused,
    /// Not one of the company's types offered for filing.
    TypeRefused,
    /// Not one of the issue statuses the type has (W2.6).
    StatusRefused,
    /// A value of the type's fields does not fit.
    DetailsRefused(InvalidInput),
}

#[derive(Serialize, db::FromRow)]
pub struct InboxItem {
    id: Ulid,
    document_id: Option<Ulid>,
    #[serde(skip)]
    version_id: Option<Ulid>,
    /// Search will miss words of it (W9.4, D-211): said here, where the
    /// paper may still be on the scanner.
    hard_to_read: bool,
    filename: String,
    status: String,
    size_bytes: i64,
    mime_type: String,
    created_at: String,
    /// Why it is held or was refused.
    reject_reason: Option<String>,
    /// Whether it was not accepted and is theirs to put away.
    can_put_away: bool,
    /// Its check takes longer than usual (W3.3).
    slow: bool,
    /// `password` or `unfinished` when it was let in without being checked
    /// completely.
    unchecked: Option<String>,
    /// The virus found in it since it arrived (W16.8, D-257).
    virus: Option<String>,
    uploader: String,
    sha256: Option<String>,
    /// `signed` when the PDF holds a digital signature, `not_checked` when
    /// nobody looked (W2.11, D-159).
    signature: Option<String>,
    /// The Contact or Project whose page it was sent from, while both that
    /// and its type of Link are there (W6.4): what is used instead is linked
    /// to it.
    sent_to: Option<String>,
    /// What someone outside the company was asked for and sent it for
    /// (W12.2, D-250): the filing form starts with it.
    #[db(json)]
    answers: Option<Answers>,
    /// Whom the upload link is for that it came through (W12.3, D-254).
    sent_through: Option<String>,
    /// Whom the email is from that it came in (W10.4, D-256).
    by_email: Option<String>,
}

/// A request that someone outside the company answered.
#[derive(Serialize, serde::Deserialize)]
pub struct Answers {
    /// Who sent it.
    from: String,
    type_id: Option<Ulid>,
    /// `contact` or `project`, and which, while it is there.
    to: String,
    record: Option<Ulid>,
    name: Option<String>,
}

/// An item with what the person may know of the same file elsewhere (W3.8).
#[derive(Serialize)]
struct Shown {
    #[serde(flatten)]
    item: InboxItem,
    #[serde(flatten)]
    copies: Copies,
    /// The number in a code on it, which the filing form starts with (W14.5).
    found: ForFiling,
    /// What is shown of it, so that nobody files blind (W3.7).
    preview: Option<Preview>,
    /// It can be split into several Documents (W14.4).
    can_split: bool,
}

#[laravel::query]
pub struct Selection {
    item: Option<Ulid>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct FileDocument {
    #[validate(required.message("Choose what it is."), max_length(26))]
    document_type: String,
    #[validate(required, one_of("official", "draft"))]
    file_as: String,
    #[validate(required, max_length(255))]
    title: String,
    #[serde(default)]
    #[validate(max_length(255))]
    reference: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    document_date: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    amount: Option<String>,
    #[serde(default)]
    #[validate(max_length(3))]
    currency: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    expiry_date: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    event_date: Option<String>,
    #[validate(required.message("Choose the Folder it goes in."), max_length(26))]
    folder: String,
    /// The paper original (W2.6, D-157): kept, none, or blank when nobody
    /// has said; where it is and who keeps it only when it is kept.
    #[serde(default)]
    paper_original: Option<PaperOriginal>,
    #[serde(default)]
    #[validate(max_length(255))]
    paper_location: Option<String>,
    #[serde(default)]
    #[validate(max_length(255))]
    paper_keeper: Option<String>,
    /// The label as chosen: blank leaves the Document without one, whatever
    /// its type starts with.
    #[serde(default)]
    sensitivity: Option<Sensitivity>,
    /// Version 1's labels.
    #[serde(default)]
    #[validate(max_length(50))]
    revision_label: Option<String>,
    #[serde(default)]
    #[validate(max_length(100))]
    issue_status: Option<String>,
    /// The values of the type's fields, by field id, as typed (D-153).
    #[serde(default)]
    #[validate(each(max_length(1000)))]
    details: BTreeMap<String, Option<String>>,
    /// An amount field's currency, by field id.
    #[serde(default)]
    #[validate(each(max_length(3)))]
    currencies: BTreeMap<String, Option<String>>,
    /// The Contacts and Projects it concerns (W6.3, D-179).
    #[serde(default)]
    #[validate(max_items(10))]
    links: Vec<Chosen>,
}

/// The Inbox items `user_id` may see: their own, or everyone's for a reviewer.
/// A new Version of a filed Document (W2.13) goes to its Document, and comes
/// here only when it is held or refused, for its uploader alone: its name would tell a
/// reviewer of a Document they may not be able to open. So does one attached to
/// a Contact or Project (W6.4), which comes here too when it could not be
/// filed where it was sent.
async fn items(company: Ulid, user_id: i64, reviewer: bool) -> laravel::Result<Vec<InboxItem>> {
    tenancy::within(company, async |tx| {
        let mut items = db::query!(
            tx,
            // What waits, found by what each of the three has of its own: an
            // upload not yet a Document, a Document not yet filed, a refused
            // Version. Asked the other way, this reads every upload ever
            // made (Q5, D-174).
            "WITH waiting AS MATERIALIZED (
                 SELECT u.id FROM uploads u
                 WHERE u.for_document_id IS NULL AND u.document_id IS NULL AND (u.user_id = {user_id} OR {reviewer})
                   AND (u.status <> 'rejected' OR (u.updated_at > now() - interval '30 days' AND u.put_away_at IS NULL))
                   AND NOT EXISTS (SELECT 1 FROM upload_attachments a
                                   WHERE a.company_id = u.company_id AND a.upload_id = u.id)
                 UNION ALL
                 SELECT u.id FROM documents d
                 JOIN uploads u ON u.company_id = d.company_id AND u.document_id = d.id
                 WHERE d.status = 'inbox' AND d.put_aside_at IS NULL AND u.for_document_id IS NULL AND (u.user_id = {user_id} OR {reviewer})
                 UNION ALL
                 SELECT u.id FROM uploads u
                 WHERE u.document_id IS NULL AND u.user_id = {user_id}
                   -- What an import brought and was refused is in its report (W15.4).
                   AND (u.status = 'held' OR (u.status = 'rejected' AND u.updated_at > now() - interval '30 days' AND u.put_away_at IS NULL
                        AND NOT EXISTS (SELECT 1 FROM import_files f
                                        WHERE f.company_id = u.company_id AND f.upload_id = u.id)))
                   AND (u.for_document_id IS NOT NULL
                        OR EXISTS (SELECT 1 FROM upload_attachments a
                                   WHERE a.company_id = u.company_id AND a.upload_id = u.id))
             )
             SELECT u.id, u.document_id, v.id AS version_id, false AS hard_to_read, u.filename, u.status, u.size_bytes,
                    coalesce(o.media_type, u.mime_type) AS mime_type,
                    to_char(u.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                    u.reject_reason, u.status = 'rejected' AND u.user_id = {user_id} AS can_put_away, usr.name AS uploader, u.sha256, o.unchecked, virus_in_file(v.company_id, v.id) AS virus,
                    u.status = 'quarantined' AND u.updated_at < now() - interval '15 minutes' AS slow,
                    CASE WHEN o.digitally_signed THEN coalesce(o.signature_state, 'signed')
                         WHEN o.media_type = 'application/pdf' AND o.digitally_signed IS NULL THEN 'not_checked'
                    END AS signature,
                    CASE WHEN lt.id IS NOT NULL THEN coalesce(c.name, p.name) END AS sent_to,
                    CASE WHEN op.id IS NOT NULL THEN json_build_object(
                        'from', op.name, 'type_id', q.document_type_id,
                        'to', CASE WHEN q.contact_id IS NULL THEN 'project' ELSE 'contact' END,
                        'record', coalesce(qc.id, qp.id), 'name', coalesce(qc.name, qp.name))::text END AS answers,
                    CASE WHEN u.channel = 'link' THEN coalesce(ul.for_whom, 'someone') END AS sent_through,
                    CASE WHEN u.channel = 'email' THEN coalesce(mm.from_email, 'an unknown address') END AS by_email
             FROM waiting w
             JOIN uploads u ON u.id = w.id
             JOIN users usr ON usr.id = u.user_id
             LEFT JOIN upload_links ul ON u.channel = 'link' AND ul.company_id = u.company_id AND ul.id = u.sent_from
             LEFT JOIN mail_messages mm ON u.channel = 'email' AND mm.company_id = u.company_id AND mm.id = u.sent_from
             LEFT JOIN documents d ON d.company_id = u.company_id AND d.id = u.document_id
             LEFT JOIN versions v ON v.company_id = d.company_id AND v.document_id = d.id AND v.number = 1
             LEFT JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
             LEFT JOIN upload_attachments a ON a.company_id = u.company_id AND a.upload_id = u.id
             LEFT JOIN link_types lt ON lt.company_id = a.company_id AND lt.id = a.link_type_id AND lt.retired_at IS NULL
             -- One merged since is filed with the one that was kept (D-225).
             LEFT JOIN contacts ac ON ac.company_id = a.company_id AND ac.id = a.contact_id
             LEFT JOIN contacts c ON c.company_id = ac.company_id AND c.id = coalesce(ac.merged_into, ac.id) AND c.deleted_at IS NULL
             LEFT JOIN projects ap ON ap.company_id = a.company_id AND ap.id = a.project_id
             LEFT JOIN projects p ON p.company_id = ap.company_id AND p.id = coalesce(ap.merged_into, ap.id) AND p.deleted_at IS NULL
             LEFT JOIN outside_people op ON u.channel = 'portal' AND op.company_id = u.company_id AND op.id = u.sent_from
             LEFT JOIN document_requests q ON q.company_id = a.company_id AND q.id = a.request_id
             LEFT JOIN contacts qa ON qa.company_id = q.company_id AND qa.id = q.contact_id
             LEFT JOIN contacts qc ON qc.company_id = qa.company_id AND qc.id = coalesce(qa.merged_into, qa.id) AND qc.deleted_at IS NULL
             LEFT JOIN projects qb ON qb.company_id = q.company_id AND qb.id = q.project_id
             LEFT JOIN projects qp ON qp.company_id = qb.company_id AND qp.id = coalesce(qb.merged_into, qb.id) AND qp.deleted_at IS NULL
             ORDER BY u.created_at, u.id"
        )
        .select_as::<InboxItem>()
        .await?;
        let versions: Vec<Ulid> = items.iter().filter_map(|item| item.version_id).collect();
        let read = reading::how_read(tx, &versions).await?;
        for item in &mut items {
            let read = item.version_id.and_then(|version| read.get(&version));
            item.hard_to_read =
                read.is_some_and(|read| read.no_words || !read.hard_pages.is_empty());
        }
        Ok(items)
    })
    .await
}

/// `user`'s own files on their way to the Contact or Project `record` (W6.4,
/// D-180): those being checked, those refused in the last day, and those that
/// wait in the Inbox, as `inbox` when they could not be filed there and as
/// `same_file` when they can open a Document that holds the file (W3.8).
pub(super) async fn on_the_way(
    tx: &mut Transaction<'_>,
    user: i64,
    (to, record): (To, Ulid),
) -> laravel::Result<Vec<Arriving>> {
    let (contact, project) = to.either(merges::one_subject(tx, (to, record)).await?);
    let mut arriving = db::query!(
        tx,
        "SELECT u.id, u.document_id, u.filename, CASE u.status WHEN 'clean' THEN 'inbox' ELSE u.status END AS status,
                u.reject_reason,
                u.status = 'quarantined' AND u.updated_at < now() - interval '15 minutes' AS slow
         FROM upload_attachments a
         JOIN uploads u ON u.company_id = a.company_id AND u.id = a.upload_id
         LEFT JOIN documents d ON d.company_id = u.company_id AND d.id = u.document_id
         WHERE (a.contact_id = ANY (string_to_array({contact}, ',')) OR a.project_id = ANY (string_to_array({project}, ',')))
           AND u.user_id = {user}
           AND (u.status IN ('quarantined', 'held') OR (d.status = 'inbox' AND d.put_aside_at IS NULL)
                OR (u.status = 'rejected' AND u.updated_at > now() - interval '1 day'))
         ORDER BY u.created_at, u.id"
    )
    .select_as::<Arriving>()
    .await?;
    for file in &mut arriving {
        if file.status == "inbox"
            && let Some(document) = file.document_id
            && access::knows_same_file(tx, user, document).await?
        {
            "same_file".clone_into(&mut file.status);
        }
    }
    Ok(arriving)
}

#[laravel::auth::page(home)]
pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Query(selection): Query<Selection>,
) -> laravel::Result<Response> {
    // Home for our staff is the console; they belong to no company (W1.1).
    if user.is_staff {
        return Ok(Redirect::to("/console").into_response());
    }
    // And for someone who is only outside a company, its portal (W12.2).
    if tenancy::companies_of(user.id).await?.is_empty()
        && !portal::companies_of(user.id).await?.is_empty()
    {
        return Ok(Redirect::to("/portal").into_response());
    }
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let company = access.company;
    let reviewer = access.abilities.has(Ability::InboxReview);
    let admin = access.abilities.has(Ability::Admin);
    let company_name: String = tenancy::within(company, async |tx| {
        db::query!(tx, "SELECT name FROM companies WHERE id = {company}")
            .scalar()
            .await
    })
    .await?
    .unwrap_or_default();

    // What an admin decides about comes first, and not twice (W3.3, D-193).
    let held = if access.abilities.has(Ability::Admin) {
        tenancy::within(company, async |tx| access::held_uploads(tx, user.id).await).await?
    } else {
        Vec::new()
    };
    let mut items = items(company, user.id, reviewer).await?;
    items.retain(|item| !held.iter().any(|file| file.id == item.id));
    let waiting = items
        .iter()
        .filter(|item| !matches!(item.status.as_str(), "rejected" | "held"))
        .count();
    let ready = items.iter().filter(|item| item.status == "clean").count();
    // On a phone the list and an item are each a page of their own: which one
    // it is depends on whether an item was asked for.
    let asked = selection
        .item
        .filter(|id| items.iter().any(|item| item.id == *id));
    let chosen = asked.is_some();
    let selected = asked.or_else(|| {
        items
            .iter()
            .find(|item| item.status == "clean")
            .map(|item| item.id)
    });

    // The same file in Recordant already, where they may know of it (W3.8).
    let documents: Vec<Ulid> = items.iter().filter_map(|item| item.document_id).collect();
    let versions: Vec<Ulid> = items.iter().filter_map(|item| item.version_id).collect();
    let (mut same, mut found, mut shown, aside) = tenancy::within(company, async |tx| {
        Ok((
            duplicates::of_items(tx, user.id, &documents).await?,
            findings::of_items(tx, &versions).await?,
            previews::of(tx, &versions).await?,
            access::put_aside(tx, (user.id, reviewer)).await?,
        ))
    })
    .await?;
    // What AI read of the one whose form is open (W14.2).
    let version = selected
        .and_then(|id| items.iter().find(|item| item.id == id))
        .and_then(|item| item.version_id);
    let reading = match version {
        Some(version) => {
            tenancy::within(company, async |tx| {
                proposals::of_item(tx, version, (user.id, access.abilities)).await
            })
            .await?
        }
        None => None,
    };
    let items: Vec<Shown> = items
        .into_iter()
        .map(|item| Shown {
            can_split: false,
            copies: item
                .document_id
                .and_then(|id| same.remove(&id))
                .unwrap_or_default(),
            found: item
                .version_id
                .and_then(|id| found.remove(&id))
                .unwrap_or_default(),
            preview: item.version_id.and_then(|id| shown.remove(&id)),
            item,
        })
        .map(|item| Shown {
            can_split: can_split(&item),
            ..item
        })
        .collect();

    // Where the person may file (W2.7), and which of those Folders a
    // sensitivity label suggests (W2.6).
    let (folders, suggested) = tenancy::within(company, async |tx| {
        let folders = access::folders(tx, user.id, Level::Contribute).await?;
        let suggested = sensitivity::suggested(tx, &folders).await?;
        Ok((folders, suggested))
    })
    .await?;
    let folders: Vec<_> = folders
        .into_iter()
        .map(|folder| serde_json::json!({ "id": folder.id, "path": folder.path }))
        .collect();

    // The types offered for filing, with their fields (W2.3).
    let (types, link_types, has_links, emails_held) = tenancy::within(company, async |tx| {
        Ok((
            document_types::offered(tx).await?,
            links::offered(tx).await?,
            upload_links::has_page(tx, company, user.id).await?,
            // Admins alone decide of them (W10.4).
            if admin { scan_mail::held(tx).await? } else { 0 },
        ))
    })
    .await?;

    Ok(inertia::render(
        "Inbox",
        props! {
            company => company_name,
            items => items,
            held => held,
            waiting => waiting,
            ready => ready,
            aside => aside,
            selected => selected,
            reading => reading,
            chosen => chosen,
            document_types => types,
            folders => folders,
            suggested_folders => suggested,
            link_types => link_types,
            upload_links => has_links,
            emails_held => emails_held,
        },
    )
    .into_response())
}

#[laravel::input]
#[validate(authenticated)]
pub struct UseExisting {
    /// The Document that holds the same file.
    #[validate(required, max_length(26))]
    document: String,
}

/// Take an item out of the Inbox and use the Document that holds the same
/// file (W3.8, D-194).
pub async fn use_existing(
    user: Authenticated<User>,
    session: Session,
    Params(item): Params<Ulid>,
    Valid(form): Valid<UseExisting>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let reviewer = access.abilities.has(Ability::InboxReview);
    let Ok(existing) = form.document.parse::<Ulid>() else {
        laravel::abort!(404)
    };
    let filed = duplicates::use_existing(access.company, user.id, reviewer, item, existing).await?;
    if !filed {
        inertia::flash(
            "toast",
            "Taken out of the Inbox. The other one is still here.",
        )?;
        return Ok(Redirect::to("/inbox"));
    }
    inertia::flash("status", "This is the same file. Yours left the Inbox.")?;
    Ok(Redirect::to(format!("/documents/{existing}")))
}

/// Take an item out of the Inbox that nobody needs (W3.7, D-247).
pub async fn take_out(
    user: Authenticated<User>,
    session: Session,
    Params(item): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let reviewer = access.abilities.has(Ability::InboxReview);
    put_aside::not_needed(access.company, user.id, reviewer, item).await?;
    inertia::flash("toast", "Taken out of the Inbox.")?;
    on_to_the_next(access.company, user.id, reviewer).await
}

/// Put one back that was taken out.
pub async fn put_back(
    user: Authenticated<User>,
    session: Session,
    Params(item): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let reviewer = access.abilities.has(Ability::InboxReview);
    put_aside::put_back(access.company, user.id, reviewer, item).await?;
    inertia::flash("toast", "Back in the Inbox.")?;
    Ok(Redirect::to("/inbox"))
}

/// What is shown of one page of an item, as `versions::page` does for one
/// that is filed.
pub async fn page(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params((item, page)): Params<(Ulid, i32)>,
    request: Request,
) -> laravel::Result<Response> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let who = (user.id, access.abilities.has(Ability::InboxReview));
    let origin = Origin::of(&request);
    let page = serving::inbox_page(&storage, access.company, who, item, page, &origin).await?;
    Ok(super::versions::shown(page))
}

/// Whether [`splitting::split`] takes it, as far as the page can say.
fn can_split(shown: &Shown) -> bool {
    let item = &shown.item;
    let pages = shown.preview.as_ref().map_or(0, |preview| preview.pages);
    item.mime_type == "application/pdf"
        && item.signature.is_none()
        && item.unchecked.is_none()
        && item.virus.is_none()
        && (2..=splitting::MOST_PAGES.cast_signed()).contains(&pages)
}

#[laravel::input]
#[validate(authenticated)]
pub struct SplitScan {
    /// The pages of each Document, as `1-4,6`.
    #[validate(required, max_items(100), each(max_length(800)))]
    parts: Vec<String>,
}

/// Split a scan that holds several papers (W14.4, D-249).
pub async fn split(
    user: Authenticated<User>,
    session: Session,
    Params(item): Params<Ulid>,
    Valid(form): Valid<SplitScan>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let reviewer = access.abilities.has(Ability::InboxReview);
    splitting::split(access.company, user.id, reviewer, item, &form.parts).await?;
    let made = form.parts.len();
    inertia::flash(
        "toast",
        format!("Split into {made}. Each one is here once it is checked."),
    )?;
    on_to_the_next(access.company, user.id, reviewer).await
}

/// Have AI read the details of an item for whoever files it (W14.2, D-262).
pub async fn read_details(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let reviewer = access.abilities.has(Ability::InboxReview);
    proposals::ask(access.company, (user.id, reviewer), document).await?;
    Ok(Redirect::back())
}

/// D-112: carry on with the next ready item.
async fn on_to_the_next(company: Ulid, user: i64, reviewer: bool) -> laravel::Result<Redirect> {
    let next = items(company, user, reviewer)
        .await?
        .into_iter()
        .find(|item| item.status == "clean");
    Ok(match next {
        Some(item) => Redirect::to(format!("/inbox?item={}", item.id)),
        None => Redirect::to("/inbox"),
    })
}

pub async fn file(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(form): Valid<FileDocument>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let company = access.company;
    let reviewer = access.abilities.has(Ability::InboxReview);
    // The standard details, asked for on every type (W2.5, D-156).
    let mut errors = InvalidInput::new();
    let standard = details::Standard::default().with(
        details::Sent {
            reference: Some(form.reference.as_deref()),
            document_date: Some(form.document_date.as_deref()),
            amount: Some(form.amount.as_deref()),
            currency: form.currency.as_deref(),
            expiry_date: Some(form.expiry_date.as_deref()),
            event_date: Some(form.event_date.as_deref()),
            // Set on the Document's page, once there is a reason to.
            review_date: None,
            paper_original: Some(form.paper_original),
            paper_location: Some(form.paper_location.as_deref()),
            paper_keeper: Some(form.paper_keeper.as_deref()),
            sensitivity: Some(form.sensitivity),
        },
        &mut errors,
    );
    if !errors.is_empty() {
        return Err(errors.into());
    }
    let (amount, currency) = standard
        .amount
        .as_ref()
        .map(|a| (a.amount.as_str(), a.currency.as_str()))
        .unzip();
    let paper = &standard.paper;
    let labels = Labels {
        revision_label: form.revision_label,
        issue_status: form.issue_status,
    };

    let Ok(folder) = form.folder.parse::<Ulid>() else {
        invalid!(folder => FOLDER_REFUSED);
    };

    let filed = tenancy::within(company, async |tx| {
        // Another company's type, a retired one or none is not on the list.
        let chosen = form.document_type.parse::<Ulid>().ok();
        if let Some(chosen) = chosen {
            document_types::keep(tx, chosen).await?;
        }
        let offered = document_types::offered(tx).await?;
        let Some(document_type) = chosen.and_then(|id| document_types::find(&offered, id)) else {
            return Ok(Filing::TypeRefused);
        };
        let details = match document_types::values(document_type, &form.details, &form.currencies) {
            Ok(details) => details,
            Err(errors) => return Ok(Filing::DetailsRefused(errors)),
        };
        if let Some(status) = &labels.issue_status
            && !document_type.issue_statuses.contains(status)
        {
            return Ok(Filing::StatusRefused);
        }
        let file_as = document_type.files_as(&form.file_as);
        access::keep_folder(tx, folder).await?;
        let level = access::level(tx, user.id, folder).await?;
        if level.is_none_or(|level| level < Level::Contribute) {
            return Ok(Filing::FolderRefused);
        }
        let filed = db::query!(
            tx,
            "UPDATE documents
             SET status = 'filed', document_type_id = {document_type.id},
                 type_details = {details}::jsonb, title = {form.title},
                 reference = {standard.reference}, document_date = {standard.document_date},
                 amount = {amount}::text::numeric, currency = {currency},
                 expiry_date = {standard.expiry_date}, event_date = {standard.event_date},
                 folder_id = {folder}, paper_original = {paper.original},
                 paper_location = {paper.location}, paper_keeper = {paper.keeper},
                 sensitivity = {standard.sensitivity},
                 filed_by = {user.id}, filed_at = now(), updated_at = now()
             WHERE id = {document} AND status = 'inbox' AND put_aside_at IS NULL
               AND (created_by = {user.id} OR {reviewer})"
        )
        .update()
        .await?;
        if filed == 1 {
            activity::record(
                tx,
                company,
                Some(user.id),
                &Event::DocumentFiled {
                    document,
                    document_type: document_type.id,
                    type_name: &document_type.name,
                    file_as,
                    folder,
                    title: &form.title,
                    standard: &standard,
                    details: &details,
                    labels: &labels,
                },
            )
            .await?;
            versions::file_with_labels(tx, document, &labels).await?;
            // Filed as Official, Version 1 is the Official one (D-036,
            // D-150); filed as a Draft it stays one.
            if file_as == "official" {
                versions::file_as_official(tx, company, user.id, document).await?;
            }
            links::while_filing(tx, company, user.id, document, &form.links).await?;
            // It may have been sent for a request (W10.3).
            requests::filled(
                tx,
                company,
                user.id,
                document,
                (document, Some(document_type.id)),
            )
            .await?;
            duplicates::tell(tx, company, user.id, document).await?;
        }
        Ok(if filed == 1 {
            Filing::Filed
        } else {
            Filing::NotFound
        })
    })
    .await?;

    match filed {
        Filing::Filed => {}
        Filing::NotFound => laravel::abort!(404),
        Filing::FolderRefused => invalid!(folder => FOLDER_REFUSED),
        Filing::TypeRefused => invalid!(document_type => document_types::NOT_OFFERED),
        Filing::StatusRefused => invalid!(issue_status => versions::NO_SUCH_STATUS),
        Filing::DetailsRefused(errors) => return Err(errors.into()),
    }

    // It is filed whether or not AI can look for its Facts (W14.14).
    if let Err(error) = fact_proposals::read_official(company, user.id, document).await {
        laravel::report(error);
    }

    inertia::flash("toast", format!("Filed “{}”.", form.title))?;

    on_to_the_next(company, user.id, reviewer).await
}

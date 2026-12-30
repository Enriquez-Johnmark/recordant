//! The Folders page (W2.7, D-151): the Folder tree as the person may see
//! it, and for a Folder they manage, who may open it. Every company route
//! needs `use`; what each person may do then follows their level on the
//! Folder (`access`), checked again by every change (`folders`).
//!
//! - Anyone sees the Folders they can open, and nothing hints at the others:
//!   a Folder whose parent they cannot open is shown at the top.
//! - Creating a top-level Folder is for company admins; a subfolder, a
//!   rename and deleting an empty Folder need Manage.
//! - Grants, the Restricted switch and moving a Folder need Manage and a
//!   password re-entry (W1.9).
//! - A company admin also sees the Confidential folders they cannot open
//!   (W2.8, D-152): each one's name and who may open it, never what is
//!   inside, and may add themselves, with a re-entry, which is logged and
//!   emailed to those who manage it.
//! - The chosen Folder's Documents are listed by the filters, order and page
//!   the address asks for (W2.13, D-158); `document_list` reads them.
//!   Built-in and saved filters are offered beside them, each with its count
//!   (W2.12, D-160).
//! - The rest is on its Access and settings tab: everyone sees why they can
//!   open the chosen Folder, and those who manage it, everyone who can (W2.9,
//!   D-154). Each tab's page carries only its own part.
//! - Another company's Folder, or one the person cannot open, is a 404.

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};

use crate::abilities::{self, Abilities, Ability};
use crate::access::{self, Everyone, Gate, Level};
use crate::document_list::{self, Asked, Filter, Order, PER_PAGE};
use crate::document_types::{self, Field};
use crate::folders::{self, GranteeId};
use crate::models::User;
use crate::portal;
use crate::reentry;
use crate::saved_filters::{self, Quick};

/// The two tabs of a Folder, each with its own address (W2.13, D-158).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Tab {
    #[default]
    Documents,
    Access,
}

#[laravel::query]
pub struct Selection {
    folder: Option<Ulid>,
    #[default]
    tab: Tab,
}

/// A Folder's Access and settings tab, where every change to it is made.
pub(super) fn settings_of(folder: Ulid) -> Redirect {
    Redirect::to(format!("/folders?folder={folder}&tab=access"))
}

/// One grant on the list that applies to the selected Folder.
#[derive(Serialize, db::FromRow)]
pub struct GrantRow {
    id: Ulid,
    /// `role:<id>` or `person:<id>`, as the grant form sends it.
    grantee: String,
    kind: String,
    name: String,
    /// A person's email address; none for a role.
    email: Option<String>,
    /// The person is deactivated, so the grant opens nothing (W7.1).
    deactivated: bool,
    level: String,
}

#[derive(Serialize, db::FromRow)]
pub struct RoleChoice {
    id: Ulid,
    name: String,
}

#[derive(Serialize, db::FromRow)]
pub struct PersonChoice {
    id: i64,
    name: String,
    email: String,
}

/// A Confidential folder a company admin cannot open (D-152).
#[derive(Serialize)]
pub struct ClosedFolder {
    id: Ulid,
    name: String,
    grants: Vec<GrantRow>,
}

/// Who may open the selected Folder, for someone who manages it.
#[derive(Serialize)]
pub struct AccessPanel {
    /// The Folder whose list applies: the selected one when it has its own.
    list_id: Ulid,
    list_name: String,
    grants: Vec<GrantRow>,
    roles: Vec<RoleChoice>,
    people: Vec<PersonChoice>,
    /// Everyone who can open it, and how (W2.9, D-154).
    everyone: Everyone,
    /// Those outside the company (W12.2, D-250); none when there is nobody.
    outside: Option<portal::OnFolder>,
}

/// A Document type to filter by. A retired one stays: Documents may have it.
#[derive(Serialize)]
pub struct TypeChoice {
    id: Ulid,
    name: String,
    retired: bool,
}

/// The chosen Folder's Documents (W2.13, D-158).
#[derive(Serialize)]
pub struct DocumentsPanel {
    #[serde(flatten)]
    page: document_list::Page,
    per_page: i64,
    /// The filters applied, under the names the address uses.
    asked: Asked,
    order: Order,
    /// How many Documents the Folder holds for this person, unfiltered.
    all: i64,
    /// The filters offered: the built-in ones, then the saved ones (W2.12,
    /// D-160).
    quick: Vec<Quick>,
    types: Vec<TypeChoice>,
    /// The chosen type's fields, to filter by the value of one.
    fields: Vec<Field>,
}

pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Query(selection): Query<Selection>,
    Query(asked): Query<Asked>,
) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let company = access.company;

    let admin = access.abilities.has(Ability::Admin);
    let by = (user.id, access.abilities);
    let (seen, why, (panel, closed), documents) =
        access::within(company, user.id, async |tx, gate| {
            let seen = access::folders(tx, user.id, Level::View).await?;
            let mut closed = Vec::new();
            if admin {
                for folder in folders::closed(tx, user.id).await? {
                    closed.push(ClosedFolder {
                        grants: grants_of(tx, folder.id).await?,
                        id: folder.id,
                        name: folder.name,
                    });
                }
            }
            // A Folder the person cannot open is passed over, as if not asked for.
            let selected = selection
                .folder
                .and_then(|id| seen.iter().find(|folder| folder.id == id))
                .or_else(|| seen.first());
            let (mut documents, mut why, mut panel) = (None, Vec::new(), None);
            if let Some(folder) = selected {
                match selection.tab {
                    Tab::Documents => {
                        documents = Some(documents_panel(tx, gate, by, folder.id, asked).await?);
                    }
                    Tab::Access => {
                        why = access::why(tx, user.id, folder.id).await?;
                        if folder.level == Level::Manage {
                            panel = Some(access_panel(tx, folder.id).await?);
                        }
                    }
                }
            }
            let selected = selected.map(|folder| folder.id);
            Ok(((seen, selected), why, (panel, closed), documents))
        })
        .await?;
    let (folders, selected) = seen;

    Ok(inertia::render(
        "folders/Index",
        props! {
            folders => folders,
            selected => selected,
            tab => selection.tab,
            documents => documents,
            why => why,
            access => panel,
            closed => closed,
            can_create_top_level => admin,
        },
    ))
}

async fn documents_panel(
    tx: &mut laravel::db::Transaction<'_>,
    gate: &mut Gate,
    by: (i64, Abilities),
    folder: Ulid,
    asked: Asked,
) -> laravel::Result<DocumentsPanel> {
    let mut asked = asked.fitted(tx).await?;
    let order = asked.order();
    let page = document_list::page(tx, gate, folder, &asked.filter(), order, asked.page).await?;
    asked.page = page.page;
    let types = document_types::all(tx).await?;
    let all = document_list::count(tx, gate, folder, &Filter::default()).await?;
    let quick = saved_filters::quick(tx, gate, by, folder, &types, &asked).await?;
    let fields = asked
        .document_type
        .and_then(|id| document_types::find(&types, id))
        .map_or_else(Vec::new, |chosen| chosen.fields.clone());
    Ok(DocumentsPanel {
        page,
        per_page: PER_PAGE,
        asked,
        order,
        all,
        quick,
        types: types
            .into_iter()
            .map(|each| TypeChoice {
                id: each.id,
                name: each.name,
                retired: each.retired,
            })
            .collect(),
        fields,
    })
}

async fn access_panel(
    tx: &mut laravel::db::Transaction<'_>,
    folder: Ulid,
) -> laravel::Result<AccessPanel> {
    let list: Option<(Ulid, String)> = db::query!(
        tx,
        "SELECT l.id, l.name FROM folders f JOIN folders l ON l.company_id = f.company_id AND l.id = f.acl_folder_id
         WHERE f.id = {folder}"
    )
    .select()
    .await?
    .first()
    .map(|row| Ok::<_, laravel::Error>((row.try_get("id")?, row.try_get("name")?)))
    .transpose()?;
    let Some((list_id, list_name)) = list else {
        laravel::abort!(404)
    };
    let grants = grants_of(tx, list_id).await?;
    let roles = db::query!(tx, "SELECT id, name FROM roles ORDER BY lower(name), id")
        .select_as::<RoleChoice>()
        .await?;
    let people = db::query!(
        tx,
        "SELECT u.id, u.name, u.email FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE m.deactivated_at IS NULL
         ORDER BY lower(u.name), u.id"
    )
    .select_as::<PersonChoice>()
    .await?;
    Ok(AccessPanel {
        list_id,
        list_name,
        grants,
        roles,
        people,
        everyone: access::everyone(tx, folder).await?,
        outside: portal::on_folder(tx, list_id).await?,
    })
}

/// The grants on `list`, a Folder with its own list.
async fn grants_of(
    tx: &mut laravel::db::Transaction<'_>,
    list_id: Ulid,
) -> laravel::Result<Vec<GrantRow>> {
    db::query!(
        tx,
        "SELECT g.id,
                CASE WHEN g.role_id IS NOT NULL THEN 'role:' || g.role_id ELSE 'person:' || g.user_id END AS grantee,
                CASE WHEN g.role_id IS NOT NULL THEN 'role' ELSE 'person' END AS kind,
                coalesce(r.name, u.name) AS name,
                u.email,
                m.deactivated_at IS NOT NULL AS deactivated,
                g.level
         FROM folder_grants g
         LEFT JOIN roles r ON r.company_id = g.company_id AND r.id = g.role_id
         LEFT JOIN users u ON u.id = g.user_id
         LEFT JOIN memberships m ON m.company_id = g.company_id AND m.user_id = g.user_id
         WHERE g.folder_id = {list_id}
         ORDER BY g.role_id IS NULL, lower(coalesce(r.name, u.name)), g.id"
    )
    .select_as::<GrantRow>()
    .await
}

#[laravel::input]
#[validate(authenticated)]
pub struct FolderName {
    #[validate(required, max_length(120))]
    name: String,
}

impl FolderName {
    /// The name as stored: the framework trims input already (TrimStrings);
    /// trimming again keeps the database's check from ever seeing spaces.
    fn name(&self) -> &str {
        self.name.trim()
    }
}

/// Create a top-level Folder (company admins).
pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<FolderName>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let id = folders::create(access.company, user.id, access.abilities, None, form.name()).await?;
    inertia::flash("status", format!("Folder “{}” created.", form.name()))?;
    Ok(settings_of(id))
}

/// Create a Folder inside `parent` (Manage there).
pub async fn store_inside(
    user: Authenticated<User>,
    session: Session,
    Params(parent): Params<Ulid>,
    Valid(form): Valid<FolderName>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let id = folders::create(
        access.company,
        user.id,
        access.abilities,
        Some(parent),
        form.name(),
    )
    .await?;
    inertia::flash("status", format!("Folder “{}” created.", form.name()))?;
    Ok(settings_of(id))
}

pub async fn rename(
    user: Authenticated<User>,
    session: Session,
    Params(folder): Params<Ulid>,
    Valid(form): Valid<FolderName>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    folders::rename(access.company, user.id, folder, form.name()).await?;
    inertia::flash("status", format!("Folder renamed to “{}”.", form.name()))?;
    Ok(settings_of(folder))
}

pub async fn destroy(
    user: Authenticated<User>,
    session: Session,
    Params(folder): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    folders::delete(access.company, user.id, folder).await?;
    inertia::flash("status", "Folder deleted.")?;
    Ok(Redirect::to("/folders"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewPlace {
    /// The Folder to move into, or empty for the top.
    #[serde(default)]
    #[validate(max_length(26))]
    parent: Option<String>,
}

pub async fn move_folder(
    user: Authenticated<User>,
    session: Session,
    Params(folder): Params<Ulid>,
    Valid(form): Valid<NewPlace>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let reentered = reentry::require(&session)?;
    let parent = match form
        .parent
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        None => None,
        Some(text) => match text.parse::<Ulid>() {
            Ok(id) => Some(id),
            Err(_) => invalid!(parent => "Choose a Folder from the list."),
        },
    };
    folders::move_folder(
        &reentered,
        access.company,
        user.id,
        access.abilities,
        folder,
        parent,
    )
    .await?;
    inertia::flash("status", "Folder moved. Who can open it may have changed.")?;
    Ok(settings_of(folder))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Restriction {
    #[validate(required, one_of("yes", "no"))]
    restricted: String,
}

pub async fn restrict(
    user: Authenticated<User>,
    session: Session,
    Params(folder): Params<Ulid>,
    Valid(form): Valid<Restriction>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let reentered = reentry::require(&session)?;
    let restricted = form.restricted == "yes";
    folders::set_restricted(&reentered, access.company, user.id, folder, restricted).await?;
    inertia::flash(
        "status",
        if restricted {
            "Folder marked Restricted. It now has its own list, copied from the one it followed."
        } else {
            "Folder no longer Restricted. It follows the Folder above it."
        },
    )?;
    Ok(settings_of(folder))
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewGrant {
    #[validate(required, max_length(40))]
    grantee: String,
    #[validate(required, one_of("view", "contribute", "manage"))]
    level: String,
}

pub async fn grant(
    user: Authenticated<User>,
    session: Session,
    Params(folder): Params<Ulid>,
    Valid(form): Valid<NewGrant>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let reentered = reentry::require(&session)?;
    let Some(grantee) = GranteeId::parse(&form.grantee) else {
        invalid!(grantee => folders::UNKNOWN_GRANTEE);
    };
    let Some(level) = Level::from_name(&form.level) else {
        invalid!(level => "Choose View, Contribute or Manage.");
    };
    folders::set_grant(&reentered, access.company, user.id, folder, grantee, level).await?;
    inertia::flash("status", "Access saved.")?;
    Ok(settings_of(folder))
}

pub async fn revoke(
    user: Authenticated<User>,
    session: Session,
    Params((folder, grant)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let reentered = reentry::require(&session)?;
    folders::remove_grant(&reentered, access.company, user.id, folder, grant).await?;
    inertia::flash("status", "Access removed.")?;
    Ok(settings_of(folder))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Confidentiality {
    #[validate(required, one_of("yes", "no"))]
    confidential: String,
}

/// Mark a Folder Confidential, or no longer (W2.8, D-152): Manage and a
/// re-entry.
pub async fn confidential(
    user: Authenticated<User>,
    session: Session,
    Params(folder): Params<Ulid>,
    Valid(form): Valid<Confidentiality>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let reentered = reentry::require(&session)?;
    let confidential = form.confidential == "yes";
    // The page after this may show another Folder: an admin without a grant
    // has just closed this one to themselves.
    let name = folders::set_confidential(&reentered, access.company, user.id, folder, confidential)
        .await?;
    inertia::flash(
        "status",
        if confidential {
            format!(
                "“{name}” is marked Confidential. Admins without a grant no longer see what is in it."
            )
        } else {
            format!("“{name}” is no longer marked Confidential.")
        },
    )?;
    Ok(settings_of(folder))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Joining {
    #[validate(required, one_of("view", "contribute", "manage"))]
    level: String,
}

/// A company admin adds themselves to a Confidential folder (D-152): a
/// re-entry, a log entry and an email to those who manage it.
pub async fn add_myself(
    user: Authenticated<User>,
    session: Session,
    Params(folder): Params<Ulid>,
    Valid(form): Valid<Joining>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let reentered = reentry::require(&session)?;
    let Some(level) = Level::from_name(&form.level) else {
        invalid!(level => "Choose View, Contribute or Manage.");
    };
    folders::add_admin(
        &reentered,
        access.company,
        user.id,
        access.abilities,
        folder,
        level,
    )
    .await?;
    inertia::flash(
        "status",
        "You were added to the Confidential folder. The people who manage it have been told.",
    )?;
    Ok(settings_of(folder))
}

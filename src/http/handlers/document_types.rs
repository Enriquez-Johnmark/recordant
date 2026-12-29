//! The Document types page (W2.3, D-153): a company admin sees every type,
//! retired ones too, and adds, renames, retires, restores and deletes types
//! and their fields. Admins only (403 for anyone else); another company's
//! type or field is not found (404). No password re-entry: a type changes
//! nobody's access. The Folder each sensitivity label suggests when filing
//! is chosen here too (W2.6, D-157), and the one each type starts with when a
//! file is attached to a Contact or Project (W6.4, D-180), and which Facts it
//! usually says (W14.13, D-224), who approves its Versions (W10.1, D-233),
//! and how long its Documents are kept (W11.1, D-236).

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;

use crate::abilities::{self, Ability};
use crate::approvals;
use crate::attaching;
use crate::document_types::{self, Kind};
use crate::models::User;
use crate::retention::{self, TypedRule};
use crate::sensitivity::{self, Sensitivity};
use crate::tenancy;
use crate::usual_facts;

#[laravel::query]
pub struct Selection {
    #[serde(rename = "type")]
    selected: Option<Ulid>,
}

pub async fn index(
    user: Authenticated<User>,
    session: Session,
    Query(selection): Query<Selection>,
) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let (types, folders, suggestions, defaults, usual, steps, approvers, retention) =
        tenancy::within(access.company, async |tx| {
            let types = document_types::all(tx).await?;
            let folders = sensitivity::choices(tx, user.id).await?;
            let suggestions = sensitivity::suggestions(tx, &folders).await?;
            let defaults = attaching::defaults_for_admin(tx, &folders).await?;
            let usual = usual_facts::all(tx).await?;
            let steps = approvals::steps(tx, None).await?;
            let approvers = approvals::choices(tx).await?;
            let retention = retention::rules(tx, None).await?;
            Ok((
                types,
                folders,
                suggestions,
                defaults,
                usual,
                steps,
                approvers,
                retention,
            ))
        })
        .await?;
    // A type the company does not have is passed over, as if not asked for.
    let selected = selection
        .selected
        .filter(|id| types.iter().any(|t| t.id == *id));
    Ok(inertia::render(
        "document-types/Index",
        props! {
            document_types => types,
            selected => selected,
            currencies => document_types::CURRENCIES,
            folders => folders,
            suggestions => suggestions,
            default_folders => defaults,
            usual_facts => usual,
            steps => steps,
            approvers => approvers,
            retention => retention,
        },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct TypeForm {
    #[validate(required, max_length(100))]
    name: String,
    #[serde(default)]
    #[validate(each(max_length(1000)))]
    aliases: Vec<String>,
    #[validate(required, one_of("official", "draft"))]
    default_file_as: String,
    /// The sensitivity label filing starts with (W2.6, D-157).
    #[serde(default)]
    default_sensitivity: Option<Sensitivity>,
    #[serde(default)]
    #[validate(each(max_length(1000)))]
    issue_statuses: Vec<String>,
    #[serde(default)]
    usually_on_paper: bool,
    #[serde(default)]
    usually_expires: bool,
    /// How many days before the expiry date to remind (W10.2), as typed.
    #[serde(default)]
    #[validate(each(max_length(1000)))]
    remind_days: Vec<String>,
}

impl TypeForm {
    fn settings(self) -> laravel::Result<document_types::Settings> {
        Ok(document_types::settings(&document_types::Settings {
            name: self.name,
            aliases: self.aliases,
            default_file_as: self.default_file_as,
            default_sensitivity: self.default_sensitivity,
            issue_statuses: self.issue_statuses,
            usually_on_paper: self.usually_on_paper,
            usually_expires: self.usually_expires,
            remind_days: document_types::remind_days(&self.remind_days)?,
        })?)
    }
}

fn to_type(id: Ulid) -> Redirect {
    Redirect::to(format!("/document-types?type={id}"))
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<TypeForm>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let settings = form.settings()?;
    let id = document_types::create(access.company, user.id, &settings).await?;
    inertia::flash(
        "status",
        format!("Document type “{}” added.", settings.name),
    )?;
    Ok(to_type(id))
}

pub async fn update(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<TypeForm>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let settings = form.settings()?;
    document_types::update(access.company, user.id, id, &settings).await?;
    inertia::flash("status", "Document type saved.")?;
    Ok(to_type(id))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Retirement {
    #[validate(required, one_of("yes", "no"))]
    retired: String,
}

pub async fn retire(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<Retirement>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let retired = form.retired == "yes";
    document_types::set_retired(access.company, user.id, id, retired).await?;
    inertia::flash(
        "status",
        if retired {
            "Document type retired. It is no longer offered for filing."
        } else {
            "Document type restored. It is offered for filing again."
        },
    )?;
    Ok(to_type(id))
}

pub async fn destroy(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    document_types::delete(access.company, user.id, id).await?;
    inertia::flash("status", "Document type deleted.")?;
    Ok(Redirect::to("/document-types"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewField {
    #[validate(required, max_length(100))]
    label: String,
    #[validate(
        required,
        one_of("text", "number", "amount", "date", "choice", "yes_no")
    )]
    kind: String,
    #[serde(default)]
    #[validate(each(max_length(1000)))]
    options: Vec<String>,
}

pub async fn store_field(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<NewField>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let Some(kind) = Kind::from_name(&form.kind) else {
        invalid!(kind => "Choose a kind from the list.");
    };
    let settings = document_types::field_settings(&form.label, kind, &form.options)?;
    document_types::add_field(access.company, user.id, id, kind, &settings).await?;
    inertia::flash("status", format!("Field “{}” added.", settings.label))?;
    Ok(to_type(id))
}

#[laravel::input]
#[validate(authenticated)]
pub struct FieldEdit {
    #[validate(required, max_length(100))]
    label: String,
    #[serde(default)]
    #[validate(each(max_length(1000)))]
    options: Vec<String>,
}

pub async fn update_field(
    user: Authenticated<User>,
    session: Session,
    Params((id, field)): Params<(Ulid, Ulid)>,
    Valid(form): Valid<FieldEdit>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    document_types::update_field(
        access.company,
        user.id,
        id,
        field,
        &form.label,
        &form.options,
    )
    .await?;
    inertia::flash("status", "Field saved.")?;
    Ok(to_type(id))
}

pub async fn retire_field(
    user: Authenticated<User>,
    session: Session,
    Params((id, field)): Params<(Ulid, Ulid)>,
    Valid(form): Valid<Retirement>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let retired = form.retired == "yes";
    document_types::set_field_retired(access.company, user.id, id, field, retired).await?;
    inertia::flash(
        "status",
        if retired {
            "Field retired. Filing no longer asks for it."
        } else {
            "Field restored. Filing asks for it again."
        },
    )?;
    Ok(to_type(id))
}

pub async fn destroy_field(
    user: Authenticated<User>,
    session: Session,
    Params((id, field)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    document_types::delete_field(access.company, user.id, id, field).await?;
    inertia::flash("status", "Field deleted.")?;
    Ok(to_type(id))
}

#[laravel::input]
#[validate(authenticated)]
pub struct FieldOrder {
    #[validate(required, each(max_length(26)))]
    fields: Vec<String>,
}

pub async fn reorder_fields(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<FieldOrder>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let Ok(order) = form
        .fields
        .iter()
        .map(|field| field.parse::<Ulid>())
        .collect::<Result<Vec<_>, _>>()
    else {
        invalid!(fields => "The fields changed meanwhile. Reload the page and try again.");
    };
    document_types::reorder_fields(access.company, user.id, id, &order).await?;
    inertia::flash("status", "Fields reordered.")?;
    Ok(to_type(id))
}

pub async fn store_fact(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(typed): Valid<usual_facts::Typed>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    usual_facts::add(access.company, user.id, id, &typed).await?;
    inertia::flash("status", "Usual Fact added.")?;
    Ok(to_type(id))
}

pub async fn update_fact(
    user: Authenticated<User>,
    session: Session,
    Params((id, fact)): Params<(Ulid, Ulid)>,
    Valid(typed): Valid<usual_facts::Typed>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    usual_facts::change(access.company, user.id, id, fact, &typed).await?;
    inertia::flash("status", "Usual Fact saved.")?;
    Ok(to_type(id))
}

pub async fn destroy_fact(
    user: Authenticated<User>,
    session: Session,
    Params((id, fact)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    usual_facts::remove(access.company, user.id, id, fact).await?;
    inertia::flash("status", "Usual Fact removed.")?;
    Ok(to_type(id))
}

#[laravel::input]
#[validate(authenticated)]
pub struct SuggestedFolder {
    sensitivity: Sensitivity,
    /// The Folder to suggest; blank for none.
    #[serde(default)]
    #[validate(max_length(26))]
    folder: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DefaultFolder {
    /// Blank for none.
    #[serde(default)]
    #[validate(max_length(26))]
    folder: Option<String>,
}

/// The Folder a file of this type starts with when it is attached to a
/// Contact or Project (W6.4, D-180).
pub async fn default_folder(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<DefaultFolder>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let folder = chosen_folder(form.folder.as_deref())?;
    attaching::set_default(access.company, user.id, id, folder).await?;
    inertia::flash("status", "Default Folder saved.")?;
    Ok(to_type(id))
}

/// The Folder's id as a form sends it; none when blank.
fn chosen_folder(typed: Option<&str>) -> laravel::Result<Option<Ulid>> {
    match typed.map(str::parse::<Ulid>) {
        None => Ok(None),
        Some(Ok(folder)) => Ok(Some(folder)),
        Some(Err(_)) => invalid!(folder => sensitivity::NOT_A_CHOICE),
    }
}

/// The Folder a sensitivity label suggests when filing (W2.6, D-157).
pub async fn suggest_folder(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<SuggestedFolder>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let folder = chosen_folder(form.folder.as_deref())?;
    sensitivity::suggest(access.company, user.id, form.sensitivity, folder).await?;
    inertia::flash("status", "Suggested Folder saved.")?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
pub struct Steps {
    /// `role:<id>` or `person:<id>` for each step; empty for no approval.
    #[serde(default)]
    #[validate(each(max_length(50)))]
    steps: Vec<String>,
}

/// Say who approves the Versions of a type, and in which order (W10.1).
pub async fn set_steps(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<Steps>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    approvals::set_steps(access.company, user.id, id, &form.steps).await?;
    inertia::flash("status", "Approval steps saved.")?;
    Ok(to_type(id))
}

pub async fn set_retention(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(typed): Valid<TypedRule>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    retention::set_rule(access.company, user.id, id, &typed).await?;
    inertia::flash("status", "Retention saved. Nothing is deleted by itself.")?;
    Ok(to_type(id))
}

pub async fn remove_retention(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    retention::remove_rule(access.company, user.id, id).await?;
    inertia::flash("status", "Retention rule removed.")?;
    Ok(to_type(id))
}

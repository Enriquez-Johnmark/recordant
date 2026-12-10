//! Abilities, and the one check every page, job and API route uses (W1.8,
//! F1.7, D-054, D-092).
//!
//! A person's abilities come from their role in the current company (a role
//! belongs to the membership, so it differs per company). Handlers call
//! [`require`]: it finds the company from the session, reads the role there,
//! and answers 403 when the role lacks the ability. Code that already knows
//! the company (a job, a role change) calls [`of`] or [`in_company`] and then
//! [`Abilities::require`]. Semgrep keeps handlers from reading the current
//! company any other way (`recordant.company-only-through-abilities`).
//!
//! Another company's records are not an ability question: they stay a 404
//! through the company guard (D-052).

use laravel::db::{self, Transaction};
use laravel::prelude::Session;
use laravel::str::Ulid;
use serde::ser::{Serialize, SerializeMap, Serializer};

use crate::tenancy;

/// One thing a person may do in a company. The names are the ones stored in
/// `roles.abilities` (database/sql/0008_roles.sql).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ability {
    /// Work in the company at all: pages, uploads, filing.
    Use,
    /// Take original files away; without it, previews only (D-054).
    Download,
    /// Start a bulk or folder export (D-033, D-090).
    Export,
    /// Run the company: people, roles and settings.
    Admin,
    /// See and file everyone's Inbox items, not only one's own (D-092).
    InboxReview,
}

impl Ability {
    /// Every ability, in the order pages show them.
    pub const ALL: [Self; 5] = [
        Self::Use,
        Self::Download,
        Self::Export,
        Self::Admin,
        Self::InboxReview,
    ];

    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Use => "use",
            Self::Download => "download",
            Self::Export => "export",
            Self::Admin => "admin",
            Self::InboxReview => "inbox_review",
        }
    }

    /// The ability with this stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|ability| ability.name() == name)
    }

    const fn bit(self) -> u8 {
        1 << self as u8
    }

    /// What a refused person is told.
    const fn refusal(self) -> &'static str {
        match self {
            Self::Use => "Your role in this company does not let you work here.",
            Self::Download => "Your role does not allow downloads.",
            Self::Export => "Your role does not allow exports.",
            Self::Admin => "Only company admins can do this.",
            Self::InboxReview => "Only Inbox reviewers can do this.",
        }
    }
}

/// The abilities one person has in one company.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Abilities(u8);

impl Abilities {
    /// No ability: someone with no role in the company.
    pub const NONE: Self = Self(0);

    /// Whether the abilities include `ability`.
    #[must_use]
    pub const fn has(self, ability: Ability) -> bool {
        self.0 & ability.bit() != 0
    }

    /// The stored names, in [`Ability::ALL`] order.
    #[must_use]
    pub fn names(self) -> Vec<&'static str> {
        Ability::ALL
            .into_iter()
            .filter(|ability| self.has(*ability))
            .map(Ability::name)
            .collect()
    }

    /// Abilities from stored names.
    ///
    /// # Errors
    ///
    /// Fails on a name that is not an ability. The database refuses such
    /// names too, so this means the code and the schema disagree.
    pub fn from_names<S: AsRef<str>>(names: impl IntoIterator<Item = S>) -> laravel::Result<Self> {
        let mut abilities = Self::NONE;
        for name in names {
            let name = name.as_ref();
            let ability = Ability::from_name(name)
                .ok_or_else(|| laravel::Error::msg(format!("unknown ability {name:?}")))?;
            abilities.0 |= ability.bit();
        }
        Ok(abilities)
    }

    /// Refuse with 403 unless the abilities include `ability`.
    ///
    /// # Errors
    ///
    /// Returns 403, with a message naming what is missing.
    pub fn require(self, ability: Ability) -> laravel::Result<()> {
        if self.has(ability) {
            Ok(())
        } else {
            laravel::abort!(403, ability.refusal())
        }
    }
}

/// Pages receive abilities as `{ "use": true, "download": false, ... }`, so a
/// button can be left out when the person may not use it.
impl Serialize for Abilities {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(Ability::ALL.len()))?;
        for ability in Ability::ALL {
            map.serialize_entry(ability.name(), &self.has(ability))?;
        }
        map.end()
    }
}

/// The user's abilities in the company of an open company transaction
/// (inside [`tenancy::within`]). Row-level security limits the query to that
/// company.
///
/// # Errors
///
/// Returns the query's error.
pub async fn in_company(tx: &mut Transaction<'_>, user_id: i64) -> laravel::Result<Abilities> {
    let rows = db::query!(
        tx,
        "SELECT unnest(r.abilities) AS ability
         FROM memberships m
         JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
         WHERE m.user_id = {user_id}"
    )
    .select()
    .await?;
    let names = rows
        .iter()
        .map(|row| row.try_get::<String>("ability"))
        .collect::<laravel::Result<Vec<_>>>()?;
    Abilities::from_names(names)
}

/// The user's abilities in `company`.
///
/// # Errors
///
/// Returns the query's error.
pub async fn of(company: Ulid, user_id: i64) -> laravel::Result<Abilities> {
    tenancy::within(company, async |tx| in_company(tx, user_id).await).await
}

/// The company a request works in, and what the user may do there.
#[derive(Clone, Copy, Debug)]
pub struct Access {
    pub company: Ulid,
    pub abilities: Abilities,
}

/// The check: the user's current company (from the session), provided their
/// role there includes `ability`.
///
/// # Errors
///
/// Returns 403 when the user belongs to no company or their role lacks
/// `ability`, or a query's error.
pub async fn require(session: &Session, user_id: i64, ability: Ability) -> laravel::Result<Access> {
    let company = tenancy::current_company(session, user_id).await?;
    let abilities = of(company, user_id).await?;
    abilities.require(ability)?;
    Ok(Access { company, abilities })
}

/// The user's abilities in the company the session points at, for showing
/// or hiding buttons. No company means no abilities, not an error.
///
/// # Errors
///
/// Returns a query's error.
pub async fn for_session(session: &Session, user_id: i64) -> laravel::Result<Abilities> {
    match tenancy::chosen_company(session, user_id).await? {
        Some(company) => of(company, user_id).await,
        None => Ok(Abilities::NONE),
    }
}

//! Single sign-on (W15.8, D-221): signing in with a Google or Microsoft
//! account in place of the password.
//!
//! - It replaces the password step alone: the second step stays, whatever
//!   the account's own (D-144), and a dangerous action still asks for the
//!   Recordant password (D-143), which everyone keeps.
//! - Nobody gets an account by it. An account of theirs that nobody used
//!   here before is theirs when the provider confirmed its address and the
//!   address is that of someone our clients invited; from then on it is
//!   known by the provider's own id of it, which stays when its address
//!   changes. It is kept only once the second step is passed, and the person
//!   is told by email.
//! - A company can require it (`require`): of one organisation there, a
//!   Google Workspace domain or a Microsoft tenant, so that someone who may
//!   no longer sign in at their company no longer gets in here. What a
//!   session signed in with is kept in it ([`of`]), and `tenancy` opens a
//!   company that requires more to no other session.
//! - Our own staff never sign in with it: they have no company, and their
//!   accounts are ours to look after.

use laravel::auth::social::{Provider as Named, User as Account};
use laravel::db::{self, Transaction};
use laravel::mail;
use laravel::prelude::Session;
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::abilities::{self, Ability};
use crate::activity::{self, Event};
use crate::mail::AccountConnected;
use crate::models::User;
use crate::reentry::Reentered;
use crate::{export, security, tenancy};

/// What the session signed in with, when it was not a password.
const SIGNED_IN_WITH: &str = "sign_in.with";

/// The Microsoft "tenant" of everyone's personal accounts: no organisation.
const PERSONAL_ACCOUNTS: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";

/// Who a person signs in with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Google,
    Microsoft,
}

impl Provider {
    pub const ALL: [Self; 2] = [Self::Google, Self::Microsoft];

    /// The stored name, which is the framework's too.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Microsoft => "microsoft",
        }
    }

    /// As people know it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Microsoft => "Microsoft",
        }
    }

    /// The provider with this stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.name() == name)
    }

    /// Those we have a client of, in the order the sign-in page shows them.
    #[must_use]
    pub fn offered() -> Vec<Self> {
        let config = laravel::config();
        Self::ALL
            .into_iter()
            .filter(|one| config.social.client(one.name()).is_some())
            .collect()
    }

    /// The framework's own name for it.
    #[must_use]
    pub const fn named(self) -> Named {
        match self {
            Self::Google => Named::GOOGLE,
            Self::Microsoft => Named::MICROSOFT,
        }
    }
}

/// What someone signed in with: the provider, and the organisation there
/// that the account belongs to. A personal account belongs to none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct With {
    pub provider: Provider,
    pub organisation: Option<String>,
}

/// What a company requires of everyone who works in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Required {
    pub provider: Provider,
    pub organisation: String,
}

impl Required {
    /// From what the database says of a company, if it requires anything.
    #[must_use]
    pub fn read(provider: Option<&str>, organisation: Option<String>) -> Option<Self> {
        Some(Self {
            provider: Provider::from_name(provider?)?,
            organisation: organisation?,
        })
    }

    /// Whether a session that signed in with `with` is enough.
    #[must_use]
    pub fn met_by(&self, with: Option<&With>) -> bool {
        with.is_some_and(|with| {
            with.provider == self.provider
                && with.organisation.as_deref() == Some(self.organisation.as_str())
        })
    }

    /// What someone who signed in otherwise is told, by a company's name.
    #[must_use]
    pub fn said(&self, company: &str) -> String {
        let provider = self.provider.label();
        match self.provider {
            Provider::Google => format!(
                "{company} asks everyone to sign in with {provider}, with an account of {}.",
                self.organisation
            ),
            // A tenant is a long id that means nothing to anyone.
            Provider::Microsoft => format!(
                "{company} asks everyone to sign in with {provider}, with their work account."
            ),
        }
    }
}

/// Someone who came back from the provider and has the second step before
/// them: whose account it is there, to be kept once that is passed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Arrival {
    pub with: With,
    subject: String,
    address: String,
}

/// What a session signed in with; none for a password.
#[must_use]
pub fn of(session: &Session) -> Option<With> {
    session.get(SIGNED_IN_WITH)
}

/// The session starts, signed in with `with` or with a password.
pub fn note(session: &Session, with: Option<&With>) {
    match with {
        Some(with) => session.put(SIGNED_IN_WITH, with),
        None => session.forget(SIGNED_IN_WITH),
    }
}

/// Read what the provider said of someone. Its id of the account and its
/// organisation come from the signed claims alone.
#[must_use]
pub fn arrived(provider: Provider, account: &Account) -> Arrival {
    let claim = |name: &str| {
        let said = account.raw.get(name).and_then(Value::as_str);
        said.filter(|said| !said.is_empty()).map(str::to_lowercase)
    };
    let (organisation, subject) = match provider {
        Provider::Google => (claim("hd"), account.id.clone()),
        // An id there is one tenant's own.
        Provider::Microsoft => {
            let tenant = claim("tid");
            let subject = format!("{}:{}", tenant.as_deref().unwrap_or("-"), account.id);
            (tenant.filter(|id| id != PERSONAL_ACCOUNTS), subject)
        }
    };
    let address = account.email.as_ref().map(|email| email.address.as_str());
    Arrival {
        with: With {
            provider,
            organisation,
        },
        subject,
        address: address.unwrap_or_default().to_lowercase(),
    }
}

/// Whose account it is.
#[derive(Debug)]
pub enum Whose {
    Theirs(User),
    /// The provider does not say that the address is theirs now, so it proves
    /// nothing.
    Unconfirmed,
    /// Nobody here has this address.
    Nobody,
    /// Someone here has this address, and signs in with another account of
    /// the same provider: an address that was given to someone else since.
    Another(User),
}

/// Whether the provider knows who has `address` now, and not only who had it
/// when the account was made. It does for an organisation's own accounts and
/// for its own mailboxes. Anyone may make a personal account with an address
/// of elsewhere, and keeps it when the mailbox goes to someone else.
fn speaks_for(with: &With, address: &str) -> bool {
    let domain = address.rsplit_once('@').map(|(_, domain)| domain);
    let own: &[&str] = match with.provider {
        Provider::Google => &["gmail.com", "googlemail.com"],
        Provider::Microsoft => &["outlook.com", "hotmail.com", "live.com", "msn.com"],
    };
    with.organisation.is_some()
        || domain.is_some_and(|domain| own.contains(&domain.to_lowercase().as_str()))
}

/// Whose account `arrival` is. `confirmed` is the address the provider
/// confirmed, if it did.
///
/// # Errors
///
/// Returns the database's error.
pub async fn whose(arrival: &Arrival, confirmed: Option<&str>) -> laravel::Result<Whose> {
    let provider = arrival.with.provider.name();
    if let Some(user) = User::signed_in_by(provider, &arrival.subject).await? {
        return Ok(Whose::Theirs(user));
    }
    let Some(address) = confirmed.filter(|address| speaks_for(&arrival.with, address)) else {
        return Ok(Whose::Unconfirmed);
    };
    let Some(user) = User::with_email(&address.to_lowercase()).await? else {
        return Ok(Whose::Nobody);
    };
    let other: Option<i64> = db::query!(
        "SELECT 1::bigint FROM sign_in_accounts WHERE user_id = {user.id} AND provider = {provider}"
    )
    .scalar()
    .await?;
    Ok(if other.is_some() {
        Whose::Another(user)
    } else {
        Whose::Theirs(user)
    })
}

/// The second step is passed: keep whose account it is, and tell the person
/// the first time. False when the account was given to someone else
/// meanwhile, and nobody may be signed in with it.
///
/// # Errors
///
/// Returns the database's error.
pub async fn keep(user: &User, arrival: &Arrival) -> laravel::Result<bool> {
    let label = arrival.with.provider.label();
    let provider = arrival.with.provider.name();
    let used = db::query!(
        "UPDATE sign_in_accounts SET last_used_at = now()
         WHERE provider = {provider} AND subject = {arrival.subject} AND user_id = {user.id}"
    )
    .update()
    .await?;
    if used == 1 {
        return Ok(true);
    }
    let kept = db::query!(
        "INSERT INTO sign_in_accounts (user_id, provider, subject)
         VALUES ({user.id}, {provider}, {arrival.subject}) ON CONFLICT DO NOTHING"
    )
    .update()
    .await?;
    if kept == 0 {
        return Ok(false);
    }
    let email = AccountConnected::new(&user.name, label, &arrival.address);
    // It works whether or not its email can be queued.
    if let Err(error) = mail::to(user).queue(email).await {
        laravel::report(error);
    }
    Ok(true)
}

/// One of a person's accounts, as their Account page lists it.
#[derive(Debug, Serialize, db::FromRow)]
pub struct Connected {
    pub provider: String,
    pub since: String,
    pub last_used: String,
}

/// The accounts that sign `user` in.
///
/// # Errors
///
/// Returns the database's error.
pub async fn accounts(user: i64) -> laravel::Result<Vec<Connected>> {
    db::query!(
        "SELECT provider,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS since,
                to_char(last_used_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS last_used
         FROM sign_in_accounts WHERE user_id = {user} ORDER BY provider"
    )
    .select_as()
    .await
}

/// Have `provider` no longer sign `user` in. False when it did not.
///
/// # Errors
///
/// Returns the database's error.
pub async fn remove(
    _reentered: &Reentered,
    user: i64,
    provider: Provider,
) -> laravel::Result<bool> {
    let provider = provider.name();
    let removed =
        db::query!("DELETE FROM sign_in_accounts WHERE user_id = {user} AND provider = {provider}")
            .delete()
            .await?;
    Ok(removed == 1)
}

/// What an admin is told who asks for it without having signed in that way.
pub const NOT_THAT_WAY: &str = "Sign in with your company's Google Workspace or Microsoft account first. Then you can require it of everyone, and be sure that it works.";

/// Have `company` require what `with`, the admin's own session, signed in
/// with; or take the requirement back. An admin can only ask for what just
/// let themselves in, so nobody locks a company out by a typing mistake.
/// From everyone's next click it holds for those already signed in too.
///
/// # Errors
///
/// A validation error on `required` when the session signed in with no
/// organisation's account; 403 when `actor` is not a company admin; or the
/// database's error.
pub async fn require(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    with: Option<With>,
    required: bool,
) -> laravel::Result<()> {
    let new = match (required, with) {
        (false, _) => None,
        (
            true,
            Some(With {
                provider,
                organisation: Some(organisation),
            }),
        ) => Some(Required {
            provider,
            organisation,
        }),
        (true, _) => invalid!(required => NOT_THAT_WAY),
    };
    abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        let old = required_by(tx, company).await?;
        if old == new {
            return Ok(());
        }
        set(tx, company, new.as_ref()).await?;
        let event = Event::SignInChanged {
            old: old.as_ref(),
            new: new.as_ref(),
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// Why we did not lift a company's requirement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoReason,
    NotAnAdmin,
    NothingRequired,
}

impl Refusal {
    #[must_use]
    pub const fn sentence(self) -> &'static str {
        match self {
            Self::NoReason => export::Refusal::NoReason.sentence(),
            Self::NotAnAdmin => export::Refusal::NotAnAdmin.sentence(),
            Self::NothingRequired => "The company does not require Google or Microsoft.",
        }
    }
}

/// Let the people of `company` sign in with a password again, for the admin
/// with the email address `asked_by`. For a company whose accounts there no
/// longer work: nobody of it can sign in to say so (W15.8, D-221).
///
/// # Errors
///
/// Returns the database's error.
pub async fn allow_passwords(
    company: Ulid,
    asked_by: &str,
    reason: &str,
) -> laravel::Result<Result<(), Refusal>> {
    let Some(reason) = export::why(reason) else {
        return Ok(Err(Refusal::NoReason));
    };
    let lifted = tenancy::within(company, async |tx| {
        let Some(asked_by) = export::admin_with(tx, asked_by).await? else {
            return Ok(Err(Refusal::NotAnAdmin));
        };
        let Some(old) = required_by(tx, company).await? else {
            return Ok(Err(Refusal::NothingRequired));
        };
        set(tx, company, None).await?;
        let event = Event::PasswordsAllowed {
            old: &old,
            asked_by,
            reason,
        };
        activity::record(tx, company, None, &event).await?;
        Ok(Ok(()))
    })
    .await?;
    if lifted.is_ok() {
        security::record(security::Event::PasswordsAllowed { company }).await?;
    }
    Ok(lifted)
}

/// What `company` requires now, held until the transaction ends.
async fn required_by(tx: &mut Transaction<'_>, company: Ulid) -> laravel::Result<Option<Required>> {
    let row = db::query!(
        tx,
        "SELECT sign_in_provider, sign_in_organisation FROM companies
         WHERE id = {company} FOR NO KEY UPDATE"
    )
    .select_one()
    .await?;
    let Some(row) = row else { laravel::abort!(404) };
    let provider: Option<String> = row.try_get("sign_in_provider")?;
    Ok(Required::read(
        provider.as_deref(),
        row.try_get("sign_in_organisation")?,
    ))
}

async fn set(
    tx: &mut Transaction<'_>,
    company: Ulid,
    new: Option<&Required>,
) -> laravel::Result<()> {
    let provider = new.map(|new| new.provider.name());
    let organisation = new.map(|new| new.organisation.as_str());
    db::query!(
        tx,
        "UPDATE companies SET sign_in_provider = {provider}, sign_in_organisation = {organisation},
                              updated_at = now()
         WHERE id = {company}"
    )
    .update()
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use laravel::auth::social::User as Account;
    use serde_json::json;

    use super::*;

    fn with(provider: Provider, organisation: Option<&str>) -> With {
        With {
            provider,
            organisation: organisation.map(str::to_owned),
        }
    }

    #[test]
    fn the_organisation_is_what_the_provider_signed() {
        let google = |claims| {
            let account: Account = Account::fake("1")
                .verified_email("A@B.ph")
                .raw(claims)
                .into();
            arrived(Provider::Google, &account)
        };
        let office = google(json!({ "hd": "Acme.PH" }));
        assert_eq!(office.with, with(Provider::Google, Some("acme.ph")));
        assert_eq!(
            (office.subject.as_str(), office.address.as_str()),
            ("1", "a@b.ph")
        );
        for personal in [
            json!(null),
            json!({}),
            json!({ "hd": "" }),
            json!({ "hd": 1 }),
        ] {
            assert_eq!(google(personal).with, with(Provider::Google, None));
        }

        let microsoft = |tenant: &str| {
            let account: Account = Account::fake("7").raw(json!({ "tid": tenant })).into();
            arrived(Provider::Microsoft, &account)
        };
        let office = microsoft("4F2C");
        assert_eq!(office.with, with(Provider::Microsoft, Some("4f2c")));
        assert_eq!(office.subject, "4f2c:7");
        let personal = microsoft(PERSONAL_ACCOUNTS);
        assert_eq!(personal.with, with(Provider::Microsoft, None));
        assert_eq!(personal.subject, format!("{PERSONAL_ACCOUNTS}:7"));
    }

    #[test]
    fn only_the_same_organisation_is_enough() {
        let asked = Required {
            provider: Provider::Google,
            organisation: "acme.ph".to_owned(),
        };
        assert!(asked.met_by(Some(&with(Provider::Google, Some("acme.ph")))));
        for less in [
            None,
            Some(with(Provider::Google, None)),
            Some(with(Provider::Google, Some("other.ph"))),
            Some(with(Provider::Microsoft, Some("acme.ph"))),
        ] {
            assert!(!asked.met_by(less.as_ref()), "{less:?}");
        }
    }

    #[test]
    fn a_personal_account_speaks_for_its_own_mailboxes_alone() {
        let (google, microsoft) = (Provider::Google, Provider::Microsoft);
        for (provider, organisation, address, speaks) in [
            (google, Some("acme.ph"), "jose@acme.ph", true),
            (google, None, "jose@acme.ph", false),
            (google, None, "jose@Gmail.com", true),
            (google, None, "jose@outlook.com", false),
            (google, None, "gmail.com", false),
            (google, None, "jose@notgmail.com", false),
            (microsoft, Some("4f2c"), "jose@acme.ph", true),
            (microsoft, None, "jose@acme.ph", false),
            (microsoft, None, "jose@hotmail.com", true),
            (microsoft, None, "jose@gmail.com", false),
        ] {
            let said = speaks_for(&with(provider, organisation), address);
            assert_eq!(said, speaks, "{provider:?} {organisation:?} {address}");
        }
    }

    #[test]
    fn half_a_requirement_is_none() {
        assert_eq!(Required::read(None, None), None);
        assert_eq!(Required::read(Some("google"), None), None);
        assert_eq!(Required::read(Some("other"), Some("x".to_owned())), None);
        assert!(Required::read(Some("microsoft"), Some("x".to_owned())).is_some());
    }
}

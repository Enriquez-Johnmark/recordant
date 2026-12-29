use laravel::auth::{Authenticatable, MustVerifyEmail, RememberToken};
use laravel::db;
use laravel::db::Transaction;
use laravel::hash::PasswordHash;
use laravel::mail::Address;
use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::activity::TwoStepRemoved;

#[model]
#[derive(Authenticatable, MustVerifyEmail)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[serde(skip)]
    pub mfa_secret: Option<String>,
    pub mfa_confirmed_at: Option<Timestamp>,
    #[serde(skip)]
    pub mfa_last_step: Option<i64>,
    /// Our own staff, who use the staff console and belong to no company
    /// (W1.1, D-139). Set only by the `staff:create` command.
    #[default]
    pub is_staff: bool,
    /// The random id passkeys know this person by (W1.6), so no email
    /// address or database id is given to an authenticator.
    #[default]
    #[serde(skip)]
    pub passkey_handle: Uuid,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Someone who has no second step to sign in with, as `mfa:check` names them.
#[derive(db::FromRow)]
pub struct WithoutSecondStep {
    pub name: String,
    pub email: String,
}

impl User {
    /// The account with this address, if any. An invitation link (W1.4,
    /// D-145) offers a new person a password and someone with an account a
    /// sign-in; only the person holding the link learns which.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn with_email(email: &str) -> laravel::Result<Option<Self>> {
        Self::query().filter(Self::email.eq(email)).first().await
    }

    /// Whoever made the connection whose key a request has (W15.1, D-240).
    /// Someone whose address is not confirmed works nowhere (W1.3).
    ///
    /// # Errors
    ///
    /// The database's error.
    pub async fn behind_a_key(id: i64) -> laravel::Result<Option<Self>> {
        let maker = Self::find(id).await?;
        Ok(maker.filter(|user| user.email_verified_at.is_some()))
    }

    /// The person whom this Google or Microsoft account signs in, if any
    /// (W15.8, D-221). `subject` is the provider's own id of the account.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn signed_in_by(provider: &str, subject: &str) -> laravel::Result<Option<Self>> {
        let id: Option<i64> = db::query!(
            "SELECT user_id FROM sign_in_accounts
             WHERE provider = {provider} AND subject = {subject}"
        )
        .scalar()
        .await?;
        match id {
            Some(id) => Self::find(id).await,
            None => Ok(None),
        }
    }

    /// Create the account of a new person accepting an invitation (W1.4,
    /// D-145), with their address verified: the link came to it. Runs on the
    /// caller's transaction before a company is set, because inside a company
    /// only its members are visible and the person is not one yet
    /// (`tenancy::before_joining`). `None` when the address already has an
    /// account.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn create_invited(
        tx: &mut Transaction<'_>,
        name: &str,
        email: &str,
        password: &PasswordHash,
    ) -> laravel::Result<Option<i64>> {
        db::query!(
            tx,
            "INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
             VALUES ({name}, {email}, {password}, now(), now(), now())
             ON CONFLICT (email) DO NOTHING
             RETURNING id"
        )
        .insert_returning_id()
        .await
    }

    /// Remove the person's authenticator app (W1.6, D-144), unless it is
    /// their last way to pass the second step: only someone with a passkey
    /// can. False when nothing was removed. A dangerous action: it takes a
    /// re-entry proof.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn remove_authenticator(
        _reentered: &crate::reentry::Reentered,
        user_id: i64,
    ) -> laravel::Result<bool> {
        let removed = db::query!(
            "UPDATE users SET mfa_secret = NULL, mfa_confirmed_at = NULL, mfa_last_step = NULL
             WHERE id = {user_id} AND mfa_confirmed_at IS NOT NULL
               AND EXISTS (SELECT 1 FROM passkeys WHERE user_id = {user_id})"
        )
        .update()
        .await?;
        Ok(removed == 1)
    }

    /// Reset the two-step sign-in of the person with `email`, for the
    /// operator command `mfa:reset` only (W1.6, D-144): remove their app,
    /// passkeys and recovery codes, and sign them out everywhere (their
    /// sessions and remember-me token). One statement, so all of it happens
    /// or none. Returns the person's id and what was removed, for the
    /// log, or `None` when no account has that address.
    ///
    /// A company admin's reset is `factors::reset_member`, inside the
    /// company guard.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn reset_two_step_by_operator(
        email: &str,
    ) -> laravel::Result<Option<TwoStepRemoved>> {
        let row = db::query!(
            "WITH person AS (
                 SELECT id, mfa_confirmed_at IS NOT NULL AS had_app
                 FROM users WHERE email = {email} FOR UPDATE
             ), cleared_app AS (
                 UPDATE users
                 SET mfa_secret = NULL, mfa_confirmed_at = NULL, mfa_last_step = NULL, remember_token = NULL
                 WHERE id IN (SELECT id FROM person) RETURNING id
             ), gone_passkeys AS (
                 DELETE FROM passkeys WHERE user_id IN (SELECT id FROM person) RETURNING id
             ), gone_codes AS (
                 DELETE FROM recovery_codes WHERE user_id IN (SELECT id FROM person) RETURNING used_at
             ), gone_sessions AS (
                 DELETE FROM sessions WHERE user_id IN (SELECT id FROM person) RETURNING id
             )
             SELECT p.id, p.had_app,
                    (SELECT count(*) FROM gone_passkeys) AS passkeys,
                    (SELECT count(*) FROM gone_codes WHERE used_at IS NULL) AS recovery_codes_left,
                    (SELECT count(*) FROM gone_sessions) AS sessions
             FROM person p JOIN cleared_app c ON c.id = p.id"
        )
        .select()
        .await?;
        let Some(row) = row.first() else {
            return Ok(None);
        };
        Ok(Some(TwoStepRemoved {
            user_id: row.try_get("id")?,
            app: row.try_get("had_app")?,
            passkeys: row.try_get("passkeys")?,
            recovery_codes_left: row.try_get("recovery_codes_left")?,
            sessions: row.try_get("sessions")?,
        }))
    }

    /// Our own staff with neither an authenticator app nor a passkey, for
    /// the operator command `mfa:check` only (W8.3, D-169).
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn staff_without_second_step() -> laravel::Result<Vec<WithoutSecondStep>> {
        db::query!(
            "SELECT name, email FROM users
             WHERE is_staff AND mfa_confirmed_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM passkeys p WHERE p.user_id = users.id)
             ORDER BY lower(name), id"
        )
        .select_as()
        .await
    }

    /// Put a new authenticator app in place of the person's old one (W1.6,
    /// D-144). `encrypted_secret` is the new secret as `mfa::encrypt` gives
    /// it, and `step` the step of the code that proved it, so that code
    /// cannot be used again. A dangerous action: it takes a re-entry proof.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn replace_authenticator(
        _reentered: &crate::reentry::Reentered,
        user_id: i64,
        encrypted_secret: &str,
        step: i64,
    ) -> laravel::Result<()> {
        db::query!(
            "UPDATE users SET mfa_secret = {encrypted_secret}, mfa_confirmed_at = now(),
                              mfa_last_step = {step}
             WHERE id = {user_id}"
        )
        .update()
        .await?;
        Ok(())
    }
}

/// Where the framework sends a person's reset and verification links.
impl From<&User> for Address {
    fn from(user: &User) -> Self {
        Address::new(&user.email).with_name(&user.name)
    }
}

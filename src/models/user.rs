use laravel::auth::{Authenticatable, MustVerifyEmail, RememberToken};
use laravel::db;
use laravel::hash::PasswordHash;
use laravel::mail::Address;
use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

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

impl User {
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

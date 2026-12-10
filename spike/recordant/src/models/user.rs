use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::model;
use laravel::time::Timestamp;

#[model]
#[derive(Authenticatable)]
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
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

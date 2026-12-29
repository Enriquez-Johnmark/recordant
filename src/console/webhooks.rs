//! `webhooks:send`, every minute, and `webhooks:clear`, every night: what
//! connections are told of (W15.2, D-241). See `super::schedule`.

use laravel::console::command;

use crate::webhooks;

/// Tell other software what happened since the last time.
#[command("webhooks:send")]
pub async fn send() -> laravel::Result<u8> {
    webhooks::send_due().await?;
    Ok(0)
}

/// Remove what was told more than a week ago, and what waited that long.
#[command("webhooks:clear")]
pub async fn clear() -> laravel::Result<u8> {
    webhooks::forget_old().await?;
    Ok(0)
}

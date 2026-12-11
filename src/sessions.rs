//! How long a signed-in session may last (W1.7, D-058). The idle limit is the
//! session lifetime (`SESSION_LIFETIME=60`); this module keeps the other one:
//! twelve hours from sign-in, however busy the session has been.

use laravel::prelude::Session;

use crate::mfa;

/// When the person signed in, as Unix seconds from `mfa::now()`, so tests can
/// travel in time.
const SIGNED_IN_AT: &str = "session.signed_in_at";

/// A session ends twelve hours after sign-in (D-058).
pub const MAX_SECONDS: u64 = 12 * 60 * 60;

/// What the sign-in page says to someone the limit signed out.
pub const ENDED: &str = "You were signed out after 12 hours. Sign in again to continue.";

/// Start the twelve hours. Called once sign-in has finished.
pub fn start(session: &Session) {
    session.put(SIGNED_IN_AT, mfa::now());
}

/// Whether the session has passed its twelve hours. A session with no start
/// time (signed in some other way) starts its twelve hours now, so every
/// session is bounded.
pub fn has_ended(session: &Session) -> bool {
    let now = mfa::now();
    match session.get::<u64>(SIGNED_IN_AT) {
        Some(started) => now.saturating_sub(started) >= MAX_SECONDS,
        None => {
            session.put(SIGNED_IN_AT, now);
            false
        }
    }
}

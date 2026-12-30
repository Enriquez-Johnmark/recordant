//! How long a signed-in session may last (W1.7, D-058, D-141). The standard
//! idle limit is the session lifetime (`SESSION_LIFETIME=60`); this module
//! keeps the other two: twelve hours from sign-in, however busy the session
//! has been, and a company's shorter idle time.

use laravel::cookie::Cookie;
use laravel::prelude::*;

use crate::mfa;

/// When the person signed in, as Unix seconds from `mfa::now()`, so tests can
/// travel in time.
const SIGNED_IN_AT: &str = "session.signed_in_at";

/// When the person last opened a signed-in page, in the same seconds.
const LAST_SEEN_AT: &str = "session.last_seen_at";

/// Remembers in the browser when a signed-in page was last opened there and
/// how long that lasts, `<seconds>.<minutes>`, and nothing of whose it was.
/// A session that was left alone too long is gone, and with it why. Kept for
/// as long as a session lasts at most.
const LEFT_ALONE: &str = "left_alone";

/// A session ends twelve hours after sign-in (D-058).
pub const MAX_SECONDS: u64 = 12 * 60 * 60;

/// What the sign-in page says to someone the twelve hours signed out.
pub const ENDED: &str = "You were signed out after 12 hours. Sign in again to continue.";

/// What the sign-in page says to someone their company's idle time signed out.
#[must_use]
pub fn idle_message(minutes: u64) -> String {
    format!(
        "You were signed out after {minutes} minutes without activity. Sign in again to continue."
    )
}

/// Start the twelve hours and the idle time. Called once sign-in has finished.
pub fn start(session: &Session) {
    let now = mfa::now();
    session.put(SIGNED_IN_AT, now);
    session.put(LAST_SEEN_AT, now);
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

/// Whether the session has been idle for longer than `minutes`. A session
/// with no last activity has not been idle.
pub fn was_idle_for(session: &Session, minutes: u64) -> bool {
    session
        .get::<u64>(LAST_SEEN_AT)
        .is_some_and(|seen| mfa::now().saturating_sub(seen) > minutes * 60)
}

/// Note this request as the session's latest activity.
pub fn seen(session: &Session) {
    session.put(LAST_SEEN_AT, mfa::now());
}

/// What tells the sign-in page later that this session was left alone for
/// `minutes`, unless a company has a shorter time.
pub fn in_the_browser(shorter: Option<u64>) -> Cookie {
    let minutes = shorter.unwrap_or(laravel::config().session.lifetime.as_secs() / 60);
    let lasts = MAX_SECONDS.cast_signed().seconds();
    Cookie::new(LEFT_ALONE, format!("{}.{minutes}", mfa::now())).max_age(lasts)
}

/// The same, when the session ended in another way.
pub const NOT_LEFT_ALONE: &str = LEFT_ALONE;

/// What the sign-in page says to someone whose session is gone because they
/// left it alone, though the server knows no more of it.
#[must_use]
pub fn was_left_alone(request: &Request) -> Option<String> {
    let kept = request.cookie(LEFT_ALONE)?;
    let (seen, minutes) = kept.split_once('.')?;
    let (seen, minutes): (u64, u64) = (seen.parse().ok()?, minutes.parse().ok()?);
    let away = mfa::now().saturating_sub(seen);
    (away > minutes.checked_mul(60)?).then(|| idle_message(minutes))
}

/// A device as a person recognises it, from its browser's user agent:
/// "Firefox on Windows". Our own small reading of the common browsers
/// (D-141), not a full parser: anything else is "Unknown browser".
#[must_use]
pub fn describe_device(user_agent: &str) -> String {
    // Order matters: Edge, Opera and Samsung Internet also say "Chrome";
    // Chrome also says "Safari".
    let browser = [
        ("Edg", "Edge"),
        ("OPR/", "Opera"),
        ("SamsungBrowser/", "Samsung Internet"),
        ("Firefox/", "Firefox"),
        ("FxiOS/", "Firefox"),
        ("CriOS/", "Chrome"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]
    .iter()
    .find(|(marker, _)| user_agent.contains(marker))
    .map(|(_, name)| *name);

    // iPhones and iPads also say "Mac OS X"; Android also says "Linux".
    let system = [
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Windows", "Windows"),
        ("CrOS", "ChromeOS"),
        ("Macintosh", "macOS"),
        ("Linux", "Linux"),
    ]
    .iter()
    .find(|(marker, _)| user_agent.contains(marker))
    .map(|(_, name)| *name);

    match (browser, system) {
        (Some(browser), Some(system)) => format!("{browser} on {system}"),
        (Some(browser), None) => browser.to_owned(),
        (None, Some(system)) => format!("Unknown browser on {system}"),
        (None, None) => "Unknown browser".to_owned(),
    }
}

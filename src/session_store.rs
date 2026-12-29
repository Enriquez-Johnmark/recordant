//! Where sessions are kept (D-251): in the table `sessions`, as the
//! framework's own `database` driver does, but a request writes only what it
//! changed. The framework's writes the whole session at the end of every
//! request, so of two that overlap the later one undoes what the other did: a
//! page that asks for a preview every few seconds, or the pictures of its
//! pages, made the password just typed again be forgotten, and the message
//! "Details saved" never shown.
//!
//! `http::middleware::remember_session` puts what was read into the session
//! under [`READ`] at the start of a request; it is taken out here, and never
//! kept.

use std::time::Duration;

use laravel::db;
use laravel::session::{Identity, SessionStore, Write};
use serde_json::{Map, Value};

/// What the session held when the request began.
pub const READ: &str = "_read";

/// The token every form carries; the framework makes one where none is.
const TOKEN: &str = "_token";

/// How often a request tries again when others write at the same moment. Each
/// time, one of them has finished.
const TURNS: usize = 100;

pub struct Sessions;

impl SessionStore for Sessions {
    async fn read(&self, id: &str, lifetime: Duration) -> laravel::Result<Option<String>> {
        let since = laravel::now().checked_sub(lifetime)?;
        db::query!("SELECT payload FROM sessions WHERE id = {id} AND last_activity >= {since}")
            .scalar()
            .await
    }

    async fn write(
        &self,
        id: &str,
        payload: String,
        _lifetime: Duration,
        identity: &Identity,
        write: Write,
    ) -> laravel::Result<()> {
        let mut mine: Map<String, Value> = serde_json::from_str(&payload)?;
        let read = match mine.remove(READ) {
            Some(Value::Object(read)) => Some(read),
            _ => None,
        };
        let payload = serde_json::to_string(&mine)?;
        let user = identity.user_id().and_then(Value::as_i64);
        let address = identity.ip_address().map(|ip| ip.to_string());
        let (agent, now) = (identity.user_agent(), laravel::now());
        if write == Write::New {
            db::query!(
                "INSERT INTO sessions (id, user_id, ip_address, user_agent, payload, last_activity)
                 VALUES ({id}, {user}, {address}, {agent}, {payload}, {now})
                 ON CONFLICT (id) DO UPDATE
                 SET user_id = EXCLUDED.user_id, ip_address = EXCLUDED.ip_address, user_agent = EXCLUDED.user_agent,
                     payload = EXCLUDED.payload, last_activity = EXCLUDED.last_activity"
            )
            .insert()
            .await?;
            return Ok(());
        }
        // Nearly always nobody else wrote it meanwhile, and the first turn
        // does. Otherwise the changes go on top of what is there now.
        let (mut was, mut payload) = match &read {
            Some(read) => (Some(serde_json::to_string(read)?), payload),
            // It was emptied on purpose, whatever is there.
            None => (None, payload),
        };
        for _ in 0..TURNS {
            let written = db::query!(
                "UPDATE sessions SET user_id = {user}, ip_address = {address}, user_agent = {agent},
                                     payload = {payload}, last_activity = {now}
                 WHERE id = {id} AND ({was}::text IS NULL OR payload = {was})"
            )
            .update()
            .await?;
            let Some(read) = &read else { return Ok(()) };
            if written > 0 {
                return Ok(());
            }
            // None when it ended meanwhile: it is not begun again.
            let Some(stored) = db::query!("SELECT payload FROM sessions WHERE id = {id}")
                .scalar::<String>()
                .await?
            else {
                return Ok(());
            };
            let there = serde_json::from_str(&stored).unwrap_or_default();
            payload = serde_json::to_string(&with_changes(there, read, &mine))?;
            was = Some(stored);
        }
        Err(laravel::Error::msg(
            "a session is written by too many requests at once",
        ))
    }

    async fn destroy(&self, id: &str) -> laravel::Result<()> {
        db::query!("DELETE FROM sessions WHERE id = {id}")
            .delete()
            .await?;
        Ok(())
    }

    async fn destroy_others(&self, user_id: &Value, except: &str) -> laravel::Result<()> {
        let user = user_id.as_i64();
        db::query!("DELETE FROM sessions WHERE user_id = {user} AND id <> {except}")
            .delete()
            .await?;
        Ok(())
    }

    async fn collect_garbage(&self, lifetime: Duration) -> laravel::Result<()> {
        let since = laravel::now().checked_sub(lifetime)?;
        db::query!("DELETE FROM sessions WHERE last_activity < {since}")
            .delete()
            .await?;
        Ok(())
    }
}

/// `stored` with what a request changed that found `read` and leaves `mine`.
fn with_changes(
    mut stored: Map<String, Value>,
    read: &Map<String, Value>,
    mine: &Map<String, Value>,
) -> Map<String, Value> {
    change(&mut stored, read, mine);
    if let Some(token) = mine.get(TOKEN) {
        stored.entry(TOKEN).or_insert_with(|| token.clone());
    }
    stored
}

fn change(stored: &mut Map<String, Value>, read: &Map<String, Value>, mine: &Map<String, Value>) {
    for name in read.keys().filter(|name| !mine.contains_key(*name)) {
        stored.remove(name);
    }
    for (name, new) in mine {
        let old = read.get(name);
        if old == Some(new) {
            continue;
        }
        match (stored.get_mut(name), old, new) {
            (Some(Value::Object(there)), Some(Value::Object(old)), Value::Object(new)) => {
                change(there, old, new);
            }
            _ => {
                stored.insert(name.clone(), new.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn merged(stored: Value, read: Value, mine: Value) -> Value {
        let of = |value: Value| serde_json::from_value(value).expect("an object");
        Value::Object(with_changes(of(stored), &of(read), &of(mine)))
    }

    #[test]
    fn only_what_a_request_changed_is_written() {
        // The other one took `old` out, put `new` in and typed the password.
        let read = json!({ "_token": "t", "a": 1, "old": 1, "auth": { "web": 7, "at": 1 } });
        let stored = json!({ "_token": "t", "a": 1, "new": 1, "auth": { "web": 7, "at": 2 } });
        assert_eq!(merged(stored.clone(), read.clone(), read.clone()), stored);
        let mine =
            json!({ "_token": "t", "b": 5, "old": 1, "auth": { "web": 7, "at": 1, "seen": 3 } });
        assert_eq!(
            merged(stored, read, mine),
            json!({ "_token": "t", "b": 5, "new": 1, "auth": { "web": 7, "at": 2, "seen": 3 } })
        );
    }

    #[test]
    fn what_both_changed_is_as_the_later_one_says() {
        let read = json!({ "_token": "t", "a": 1, "b": { "c": 1 }, "d": 1 });
        let stored = json!({ "_token": "t", "a": 2, "b": 4 });
        let mine = json!({ "_token": "t", "a": 3, "b": { "c": 2 }, "d": { "e": 1 } });
        assert_eq!(merged(stored, read, mine.clone()), mine);
    }

    #[test]
    fn a_session_without_a_token_gets_the_one_that_was_made() {
        let with = json!({ "_token": "made" });
        assert_eq!(merged(json!({}), with.clone(), with.clone()), with);
        assert_eq!(
            merged(json!({ "_token": "t" }), with.clone(), with),
            json!({ "_token": "t" })
        );
    }
}

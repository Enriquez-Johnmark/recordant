//! What the forms of Contacts and Projects share (W6.1, W6.2): typed text
//! made tidy or refused in words, and what one save changed.

use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::details::YEARS;

/// Text that says something, without the spaces around it.
pub(crate) fn filled(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

/// Whether nothing was typed.
pub(crate) fn blank(text: Option<&str>) -> bool {
    filled(text).is_none()
}

/// `text` when it can be kept: short enough, and nothing in it that no
/// keyboard types.
fn kept(
    field: &str,
    text: String,
    most: usize,
    wrong: &mut impl FnMut(&str, &str),
) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    if text.chars().any(|c| c.is_control() && c != '\n') {
        wrong(
            field,
            "This has a character that cannot be kept. Type it again.",
        );
        return None;
    }
    if text.chars().count() > most {
        wrong(field, &format!("Use {most} characters or fewer."));
        return None;
    }
    Some(text)
}

/// Text of one line, with single spaces between its words.
pub(crate) fn line(
    field: &str,
    text: Option<&str>,
    most: usize,
    wrong: &mut impl FnMut(&str, &str),
) -> Option<String> {
    let words: Vec<&str> = text?.split_whitespace().collect();
    kept(field, words.join(" "), most, wrong)
}

/// The same for text of several lines; blank ones go.
pub(crate) fn lines(
    field: &str,
    text: Option<&str>,
    most: usize,
    wrong: &mut impl FnMut(&str, &str),
) -> Option<String> {
    let lines: Vec<String> = text?
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect();
    kept(field, lines.join("\n"), most, wrong)
}

/// An email address by its shape alone: nothing is sent to it.
pub(crate) fn email(
    field: &str,
    text: Option<&str>,
    wrong: &mut impl FnMut(&str, &str),
) -> Option<String> {
    let email = line(field, text, 255, wrong)?;
    let shaped = !email.contains(' ')
        && email.split_once('@').is_some_and(|(name, domain)| {
            !name.is_empty()
                && !domain.contains('@')
                && domain
                    .split_once('.')
                    .is_some_and(|(first, rest)| !first.is_empty() && !rest.is_empty())
        });
    if !shaped {
        wrong(field, "Enter an email address, such as ana@example.com.");
    }
    shaped.then_some(email)
}

/// What one save changed, as its Activity log entry keeps it: the old and
/// new values of only what changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Change {
    pub old: Map<String, Value>,
    pub new: Map<String, Value>,
}

impl Change {
    pub(crate) fn between(old: &impl Serialize, new: &impl Serialize) -> Self {
        let mut change = Self::default();
        if let (Value::Object(old), Value::Object(new)) = (json!(old), json!(new)) {
            for (name, value) in new {
                let before = old.get(&name).cloned().unwrap_or_default();
                if before != value {
                    change.old.insert(name.clone(), before);
                    change.new.insert(name, value);
                }
            }
        }
        change
    }
}

/// A day typed or picked, `what` it is for being said when it is not one.
pub(crate) fn day(
    field: &str,
    what: &str,
    text: Option<&str>,
    wrong: &mut impl FnMut(&str, &str),
) -> Option<Date> {
    let text = filled(text)?;
    let day = text
        .parse::<Date>()
        .ok()
        .filter(|day| day.to_string() == text && YEARS.contains(&day.year()));
    if day.is_none() {
        wrong(
            field,
            &format!("Enter the {what} as YYYY-MM-DD, from 1900 to 2100."),
        );
    }
    day
}

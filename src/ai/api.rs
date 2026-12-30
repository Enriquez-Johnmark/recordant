//! One request to the AI's API, over plain HTTP (W14.1, D-259). `super::ask`
//! alone calls it. Nothing of what is sent or answered goes in a log or an
//! error: the pages of a Document are in both.

use std::error::Error as _;
use std::sync::LazyLock;

use laravel::http::client::reqwest::{self, redirect};
use laravel::http::client::{Client, Error, Response};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

/// The version of the API that this was written for.
const VERSION: &str = "2026-10-21";

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::new()
        .timeout(180.seconds())
        .connect_timeout(10.seconds())
        .user_agent("Recordant")
        .configure_transport(|transport| {
            // The key goes where the settings say, and nowhere an answer says.
            transport.redirect(redirect::Policy::none()).no_proxy()
        })
});

/// Where it is asked, with which key, and which model.
pub(super) struct To<'a> {
    pub url: &'a str,
    pub key: &'a str,
    pub model: &'a str,
    pub effort: Option<&'a str>,
}

/// What came back.
pub(super) struct Reply {
    pub said: Said,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

pub(super) enum Said {
    /// What it should be: JSON, of whatever shape. Whoever asked checks it.
    Json(Value),
    /// It would not answer.
    Refused,
    /// The answer did not fit.
    TooLong,
    /// Something else than what was asked for.
    Unusable,
}

/// Why there is no reply.
pub(super) struct Failure {
    /// Whether it may have been charged all the same.
    pub unsure: bool,
    pub why: String,
}

#[derive(Deserialize)]
struct Message {
    stop_reason: Option<String>,
    #[serde(default)]
    content: Vec<Block>,
    usage: Usage,
}

/// Thinking comes in blocks of its own, which are passed over.
#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: i64,
    output_tokens: i64,
    // Nothing asks for a cache, so these are 0. Would they not be, they count
    // as any other word that was sent.
    #[serde(default)]
    cache_creation_input_tokens: Option<i64>,
    #[serde(default)]
    cache_read_input_tokens: Option<i64>,
}

/// The body of a request. `system` is ours; `pages` is what a Document says.
pub(super) fn body(
    to: &To<'_>,
    system: &str,
    pages: &Value,
    schema: &Value,
    most_tokens: u32,
) -> String {
    let mut output = json!({ "format": { "type": "json_schema", "schema": schema } });
    if let Some(effort) = to.effort {
        output["effort"] = json!(effort);
    }
    json!({
        "model": to.model,
        "max_tokens": most_tokens,
        "system": system,
        "messages": [{ "role": "user", "content": pages.to_string() }],
        "output_config": output,
    })
    .to_string()
}

/// Send `body` once. It is never sent again from here: each time costs, and
/// whoever asked counts it first.
pub(super) async fn send(to: &To<'_>, body: String) -> Result<Reply, Failure> {
    let url = format!("{}/v1/messages", to.url.trim_end_matches('/'));
    let answer = CLIENT
        .post(url)
        .header("x-api-key", to.key)
        .header("anthropic-version", VERSION)
        .body(body, "application/json")
        .await;
    let answer = answer.map_err(|error| Failure {
        unsure: !never_got_there(&error),
        why: if error.is_timeout() {
            "it did not answer in time".to_owned()
        } else {
            "it could not be reached, or stopped halfway".to_owned()
        },
    })?;
    let status = answer.status().as_u16();
    tracing::info!(status, request = request_id(&answer), "AI was asked");
    if !answer.successful() {
        return Err(Failure {
            // Turned away before it was read: a mistake of ours, too many
            // requests at once, or too busy.
            unsure: !((400..500).contains(&status) || status == 529),
            why: format!("it answered {status}"),
        });
    }
    let Ok(message) = answer.json::<Message>() else {
        return Err(Failure {
            unsure: true,
            why: "its answer could not be read".to_owned(),
        });
    };
    let used = message.usage;
    Ok(Reply {
        input_tokens: used.input_tokens
            + used.cache_creation_input_tokens.unwrap_or(0)
            + used.cache_read_input_tokens.unwrap_or(0),
        output_tokens: used.output_tokens,
        said: said(message.stop_reason.as_deref(), &message.content),
    })
}

fn said(stop: Option<&str>, content: &[Block]) -> Said {
    match stop {
        Some("end_turn") => {}
        Some("refusal") => return Said::Refused,
        Some("max_tokens" | "model_context_window_exceeded") => return Said::TooLong,
        _ => return Said::Unusable,
    }
    let text: String = content
        .iter()
        .filter(|block| block.kind == "text")
        .map(|block| block.text.as_str())
        .collect();
    serde_json::from_str(&text).map_or(Said::Unusable, Said::Json)
}

/// Whether no connection was ever made, so that nothing was sent.
fn never_got_there(error: &Error) -> bool {
    let Error::Connection(error) = error else {
        // It could not be put together at all.
        return true;
    };
    error
        .source()
        .and_then(|source| source.downcast_ref::<reqwest::Error>())
        .is_some_and(reqwest::Error::is_connect)
}

/// The number their support asks for, and nothing that is not one.
fn request_id(answer: &Response) -> String {
    answer
        .header("request-id")
        .unwrap_or_default()
        .chars()
        .filter(|one| one.is_ascii_alphanumeric() || *one == '_')
        .take(64)
        .collect()
}

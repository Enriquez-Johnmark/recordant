//! A stand-in for the AI's API (W14.1, D-259), on a port of this machine: a
//! real one, so that a test sees what goes out over the network and what does
//! not. It answers what a test told it to, and keeps every request.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use app::ai::{Ai, Dollars};
use laravel::db;
use laravel::str::Ulid;
use serde_json::{Value, json};
use tokio::sync::oneshot;

/// A request as it arrived.
#[derive(Clone, Debug)]
pub struct Heard {
    /// The first line and the headers, in lower case.
    pub head: String,
    pub body: String,
}

impl Heard {
    #[must_use]
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).expect("JSON")
    }

    /// The pages in it, as they are sent.
    #[must_use]
    pub fn pages(&self) -> Value {
        let body = self.json();
        let text = body["messages"][0]["content"].as_str().expect("a text");
        serde_json::from_str(text).expect("JSON in the message")
    }
}

/// What it does with a request.
pub enum Reply {
    /// A status and a body.
    Http(u16, String),
    /// It hangs up without a word.
    HangUp,
    /// It says that the request arrived, and answers once told to.
    Later(oneshot::Sender<()>, mpsc::Receiver<()>, Box<Reply>),
}

/// An answer of `said`, for these tokens sent and answered.
#[must_use]
pub fn says(said: &Value, tokens: (i64, i64)) -> Reply {
    stops("end_turn", &said.to_string(), tokens)
}

/// An answer that ended for this reason.
#[must_use]
pub fn stops(reason: &str, text: &str, (input, output): (i64, i64)) -> Reply {
    // What was kept from before or is kept now is counted apart from the rest.
    let (made, read) = (i64::from(input > 1), (input > 1).then_some(1));
    let input = input - made - read.unwrap_or(0);
    let body = json!({
        "id": "msg_made_up", "type": "message", "role": "assistant",
        "content": [
            { "type": "thinking", "thinking": "", "signature": "x" },
            { "type": "text", "text": text },
        ],
        "stop_reason": reason,
        "usage": { "input_tokens": input, "output_tokens": output,
                   "cache_creation_input_tokens": made, "cache_read_input_tokens": read },
    });
    Reply::Http(200, body.to_string())
}

#[derive(Default)]
struct State {
    heard: Vec<Heard>,
    replies: VecDeque<Reply>,
}

#[derive(Clone)]
pub struct StandIn {
    pub url: String,
    state: Arc<Mutex<State>>,
}

impl StandIn {
    /// Start one. It answers `{}` when it was told nothing.
    #[must_use]
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("http://{}", listener.local_addr().expect("its address"));
        let state = Arc::new(Mutex::new(State::default()));
        let shared = Arc::clone(&state);
        std::thread::spawn(move || {
            for asker in listener.incoming().flatten() {
                let state = Arc::clone(&shared);
                std::thread::spawn(move || drop(answer(asker, &state)));
            }
        });
        Self { url, state }
    }

    /// What it does next, after what it was told before.
    pub fn will(&self, reply: Reply) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.replies.push_back(reply);
    }

    #[must_use]
    pub fn heard(&self) -> Vec<Heard> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.heard.clone()
    }

    /// The settings of a worker that asks it: 2 dollars for a million tokens
    /// sent and 10 for a million answered.
    #[must_use]
    pub fn settings(&self) -> Ai {
        Ai {
            on: true,
            limit: Dollars(10_000_000_000),
            url: self.url.clone(),
            key: Some("a-key-that-is-made-up".to_owned()),
            model: Some("a-model".to_owned()),
            effort: None,
            price_in: Some(Dollars(2_000_000_000)),
            price_out: Some(Dollars(10_000_000_000)),
        }
    }
}

fn answer(mut asker: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    let mut reader = BufReader::new(asker.try_clone()?);
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        if reader.read_line(&mut head)? == 0 {
            // Someone looked whether it is there, and sent nothing.
            return Ok(());
        }
    }
    let head = head.to_lowercase();
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .and_then(|length| length.trim().parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let reply = {
        let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
        state.heard.push(Heard {
            head,
            body: String::from_utf8_lossy(&body).into_owned(),
        });
        state.replies.pop_front()
    };
    let mut reply = reply.unwrap_or_else(|| says(&json!({}), (1, 1)));
    if let Reply::Later(arrived, go, then) = reply {
        // Whoever waits for either may have gone.
        let _ = arrived.send(());
        let _ = go.recv();
        reply = *then;
    }
    if let Reply::Http(status, body) = reply {
        let length = body.len();
        write!(
            asker,
            "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\nrequest-id: req_1; made up\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}"
        )?;
    }
    Ok(())
}

/// Turn it on in a company, as its admin would have.
pub async fn on(company: Ulid) -> laravel::Result<()> {
    db::query!("UPDATE companies SET ai = true WHERE id = {company}")
        .update()
        .await?;
    Ok(())
}

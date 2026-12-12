//! The security log lines a test causes. The framework has no log fake, so
//! this listens with `tracing`'s own subscriber trait, on the test's thread
//! only, for the `recordant::security` target. Each line reads
//! `LEVEL message field=value ...`.

use std::fmt::{Debug, Write};
use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::DefaultGuard;
use tracing::{Event, Metadata, Subscriber};

const TARGET: &str = "recordant::security";

/// The lines written so far. Listening ends when the guard is dropped.
#[derive(Clone, Default)]
pub struct Logs(Arc<Mutex<Vec<String>>>);

impl Logs {
    pub fn lines(&self) -> Vec<String> {
        self.0.lock().expect("the log lines").clone()
    }

    /// The lines whose message is `message`.
    pub fn with_message(&self, message: &str) -> Vec<String> {
        self.lines()
            .into_iter()
            .filter(|line| {
                line.split_once(' ')
                    .map(|(_, rest)| rest)
                    .unwrap_or_default()
                    .starts_with(message)
            })
            .collect()
    }
}

/// Listen to the security log until the returned guard is dropped.
pub fn capture() -> (Logs, DefaultGuard) {
    let logs = Logs::default();
    let guard = tracing::subscriber::set_default(Listener(logs.clone()));
    (logs, guard)
}

struct Listener(Logs);

#[derive(Default)]
struct Line {
    message: String,
    fields: String,
}

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else {
            let _ = write!(self.fields, " {}={value:?}", field.name());
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            let _ = write!(self.fields, " {}={value}", field.name());
        }
    }
}

impl Subscriber for Listener {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target() == TARGET
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut line = Line::default();
        event.record(&mut line);
        let level = event.metadata().level();
        self.0
            .0
            .lock()
            .expect("the log lines")
            .push(format!("{level} {}{}", line.message, line.fields));
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

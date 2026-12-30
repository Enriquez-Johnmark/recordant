//! What the app would write in its log, at every level, whatever a server is
//! set to.

use std::fmt::{Debug, Write as _};
use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::DefaultGuard;
use tracing::{Dispatch, Event, Metadata, Subscriber};

/// Keeps every line, with every field, until it is dropped.
pub struct Logs {
    lines: Arc<Mutex<String>>,
    _guard: DefaultGuard,
    _second: Dispatch,
}

impl Logs {
    #[must_use]
    pub fn start() -> Self {
        let lines = Arc::new(Mutex::new(String::new()));
        // While there is one alone, a line that another test comes by first is
        // taken for one that nobody wants, and is missing here: so there are two.
        let second = Dispatch::new(Keep(Arc::default()));
        let guard = tracing::subscriber::set_default(Keep(Arc::clone(&lines)));
        Self {
            lines,
            _guard: guard,
            _second: second,
        }
    }

    /// # Panics
    ///
    /// When a writer panicked.
    #[must_use]
    pub fn text(&self) -> String {
        self.lines.lock().expect("the lines").clone()
    }
}

struct Keep(Arc<Mutex<String>>);

struct Fields<'a>(&'a mut String);

impl Visit for Fields<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let _ = write!(self.0, " {field}={value:?}");
    }
}

impl Keep {
    fn write(&self, what: &Metadata<'_>, fields: impl FnOnce(&mut Fields<'_>)) {
        let mut lines = self.0.lock().expect("the lines");
        let _ = write!(lines, "{} {}", what.level(), what.target());
        fields(&mut Fields(&mut lines));
        lines.push('\n');
    }
}

impl Subscriber for Keep {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, span: &Attributes<'_>) -> Id {
        self.write(span.metadata(), |fields| span.record(fields));
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, values: &Record<'_>) {
        let mut lines = self.0.lock().expect("the lines");
        values.record(&mut Fields(&mut lines));
        lines.push('\n');
    }

    fn event(&self, event: &Event<'_>) {
        self.write(event.metadata(), |fields| event.record(fields));
    }

    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

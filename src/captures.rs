//! The capture record: how a file arrived (W3.7, D-247). Who sent it and when
//! is with the Version already; this is by which way, and from what device or
//! software. An upload carries it, and its Version keeps it for good.

use laravel::db;
use laravel::str::Ulid;
use serde::Serialize;

use crate::{connections, security};

/// By which way a file arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    /// Someone sent it with their browser.
    Person,
    /// It was made from a template (W14.10).
    Template,
    /// It was one of many (W15.4).
    Import,
    /// A company's own software sent it (W15.1).
    Connection,
    /// Someone outside the company sent it in its portal (W12.2).
    Portal,
    /// Someone without an account sent it through an upload link (W12.3).
    Link,
    /// It came by email to the company's address (W10.4).
    Email,
}

impl Channel {
    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Template => "template",
            Self::Import => "import",
            Self::Connection => "connection",
            Self::Portal => "portal",
            Self::Link => "link",
            Self::Email => "email",
        }
    }
}

/// How a file arrived.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Capture {
    /// [`Channel::name`].
    pub channel: String,
    /// The browser and its system, such as "Chrome on Windows", or the name
    /// of the connection; for the portal, who sent it, kept by their id in
    /// `outside_people` and read with their name; for an upload link its id,
    /// read as whom it is for; and for an email its id, read as whom it is
    /// from.
    pub sent_from: String,
}

impl Capture {
    /// Of a file this request sends by `channel`. One that came through a
    /// connection says its name, whatever it asked for.
    #[must_use]
    pub fn now(channel: Channel) -> Self {
        let (channel, sent_from) = match connections::through() {
            Some(name) => (Channel::Connection, name),
            None => (channel, security::device()),
        };
        Self {
            channel: channel.name().to_owned(),
            sent_from,
        }
    }

    /// Of a file that `person`, outside the company, sends in its portal.
    #[must_use]
    pub fn outside(person: Ulid) -> Self {
        Self {
            channel: Channel::Portal.name().to_owned(),
            sent_from: person.to_string(),
        }
    }

    /// Of a file that someone sends through the upload link `link`.
    #[must_use]
    pub fn through(link: Ulid) -> Self {
        Self {
            channel: Channel::Link.name().to_owned(),
            sent_from: link.to_string(),
        }
    }

    /// Of a file in the email `mail` (W10.4).
    #[must_use]
    pub fn by_email(mail: Ulid) -> Self {
        Self {
            channel: Channel::Email.name().to_owned(),
            sent_from: mail.to_string(),
        }
    }

    /// In words, as resources/js/lib/captures.ts says it on the screens.
    #[must_use]
    pub fn said(&self) -> String {
        let from = &self.sent_from;
        match self.channel.as_str() {
            "template" => format!("made from a template, in {from}"),
            "import" => format!("sent in an import, from {from}"),
            "connection" => format!("sent by the connection “{from}”"),
            "portal" => format!("sent in the client portal by {from}, who is outside the company"),
            "link" => format!("sent through an upload link for {from}, who is outside the company"),
            "email" => format!("sent by email from {from}"),
            _ => format!("sent from {from}"),
        }
    }

    /// As it is stored: both of it, or neither.
    #[must_use]
    pub fn from_stored(channel: Option<String>, sent_from: Option<String>) -> Option<Self> {
        Some(Self {
            channel: channel?,
            sent_from: sent_from?,
        })
    }
}

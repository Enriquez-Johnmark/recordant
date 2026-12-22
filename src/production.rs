//! What must be set right on a server before clients use it (Q6, D-177).
//!
//! The settings for a developer's machine are unsafe in production: pages
//! that show errors in full, links over plain HTTP, mail written to a log.
//! `production:check` (`src/console/production_settings.rs`) reads the
//! settings a server would run with and names each unsafe one. It never
//! writes a setting's value: some are secrets.

use std::net::IpAddr;
use std::str::FromStr;

use laravel::config::app::Environment;
use laravel::config::cache::StoreConfig;
use laravel::config::database::{Source, SslMode};
use laravel::config::mail::MailerConfig;
use laravel::config::queue::ConnectionConfig;
use laravel::config::session::Driver;
use laravel::config::{Config, Section};
use laravel::cookie::SameSite;
use laravel::prelude::*;
use webauthn_rs::prelude::Url;

use crate::storage::Storage;

/// The load balancer in front of the app. Requests from these addresses
/// alone say whose request they pass on and that it came over HTTPS; the
/// sign-in limits and the logs go by that address. With none, everyone
/// behind the balancer counts as one visitor.
#[derive(Clone, Section)]
pub struct Proxies {
    #[env("TRUSTED_PROXIES", default = Addresses::default())]
    pub addresses: Addresses,
}

/// Addresses and networks, such as `10.0.0.5, 10.1.0.0/16`. Never "anyone":
/// whoever is trusted can give any address as the visitor's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Addresses(Vec<String>);

impl Addresses {
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }

    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromStr for Addresses {
    type Err = String;

    fn from_str(list: &str) -> Result<Self, Self::Err> {
        list.split(',')
            .map(str::trim)
            .filter(|one| !one.is_empty())
            .map(|one| {
                is_address(one)
                    .then(|| one.to_owned())
                    .ok_or_else(|| format!("`{one}` is not an IP address or a network"))
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

/// An IP address, or a network smaller than the whole internet.
fn is_address(one: &str) -> bool {
    let (address, bits) = one
        .split_once('/')
        .map_or((one, None), |(a, b)| (a, Some(b)));
    let Ok(address) = address.parse::<IpAddr>() else {
        return false;
    };
    let most = if address.is_ipv4() { 32 } else { 128 };
    bits.is_none_or(|bits| {
        bits.parse::<u8>()
            .is_ok_and(|bits| (1..=most).contains(&bits))
    })
}

/// Which of our servers the settings are for (D-122).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Server {
    /// Answers people. It must not be able to write checked files.
    Web,
    /// Checks files. The only one with keys to the documents bucket.
    ScanWorker,
}

/// The settings that are not safe for clients, each named with what it must
/// be. Empty when all are.
#[must_use]
pub fn problems(config: &Config, server: Server) -> Vec<&'static str> {
    let mut found = Vec::new();
    let mut wrong = |unsafe_now: bool, what: &'static str| {
        if unsafe_now {
            found.push(what);
        }
    };

    let app = &config.app;
    wrong(
        !matches!(app.env, Environment::Production | Environment::Staging),
        "APP_ENV must be production, or staging: elsewhere the app answers for any host name.",
    );
    wrong(
        app.debug,
        "APP_DEBUG must be false: error pages would show the code and the request.",
    );
    wrong(
        app.key.as_deref().is_none_or(str::is_empty),
        "APP_KEY must be set, to a key no other place uses.",
    );
    wrong(
        !is_public_https(&app.url),
        "APP_URL must be the site's own https address: links in emails, secure cookies and HTTPS alone depend on it.",
    );
    wrong(
        noisy(config.logging.level.as_str()),
        "LOG_LEVEL must not be debug or trace: such lines hold the addresses of links that sign people in or up.",
    );

    let session = &config.session;
    wrong(
        !matches!(session.driver, Driver::Database),
        "SESSION_DRIVER must be database: signing someone out everywhere deletes their sessions there.",
    );
    wrong(
        session.lifetime > 60.minutes(),
        "SESSION_LIFETIME must be 60 or less, in minutes.",
    );
    wrong(
        session.secure == Some(false) || !session.http_only,
        "SESSION_SECURE_COOKIE and SESSION_HTTP_ONLY must not be false.",
    );
    wrong(
        matches!(session.same_site, SameSite::None),
        "SESSION_SAME_SITE must be lax or strict: other sites could act as the person signed in.",
    );
    wrong(
        session.domain.is_some(),
        "SESSION_DOMAIN must stay unset: the cookie would go to every other site on the domain.",
    );
    wrong(
        config.hashing.rounds < 12,
        "BCRYPT_ROUNDS must be 12 or more.",
    );

    wrong(
        !matches!(
            config.cache.stores.get(&config.cache.default),
            Some(StoreConfig::Database(_) | StoreConfig::Redis(_))
        ),
        "CACHE_STORE must be database or redis: lockouts and reset links are kept there, for every server.",
    );
    wrong(
        !matches!(
            config.queue.connections.get(&config.queue.default),
            Some(
                ConnectionConfig::Database(_)
                    | ConnectionConfig::Redis(_)
                    | ConnectionConfig::Sqs(_)
            )
        ),
        "QUEUE_CONNECTION must be database, redis or sqs: files are checked by the separate worker.",
    );
    wrong(
        !matches!(
            config.mail.mailers.get(&config.mail.default),
            Some(MailerConfig::Resend(_) | MailerConfig::Ses(_))
        ),
        "MAIL_MAILER must be a real provider: `log` writes sign-in links to the log and sends nothing.",
    );
    wrong(
        config.mail.from.email().ends_with("example.com"),
        "MAIL_FROM_ADDRESS must be an address of ours.",
    );
    wrong(
        !config
            .database
            .connections
            .values()
            .all(|connection| is_private(&connection.source)),
        "DATABASE_URL must have sslmode=verify-full: the database holds every company's data.",
    );

    let storage = config.section::<Storage>();
    wrong(
        storage
            .endpoint
            .as_deref()
            .is_some_and(|endpoint| !endpoint.is_empty() && !is_public_https(endpoint)),
        "STORAGE_ENDPOINT must be an https address, or unset for AWS.",
    );
    wrong(
        !has_key(
            storage.quarantine_key.as_ref(),
            storage.quarantine_secret.as_ref(),
        ),
        "QUARANTINE_ACCESS_KEY_ID and QUARANTINE_SECRET_ACCESS_KEY must be set.",
    );
    let documents = has_key(
        storage.documents_key.as_ref(),
        storage.documents_secret.as_ref(),
    );
    match server {
        Server::Web => {
            wrong(
                storage.documents_key.is_some() || storage.documents_secret.is_some(),
                "DOCUMENTS_ACCESS_KEY_ID and DOCUMENTS_SECRET_ACCESS_KEY must not be here: only the scan worker may write checked files.",
            );
            wrong(
                config.section::<Proxies>().addresses.is_empty(),
                "TRUSTED_PROXIES must hold the load balancer's addresses: the sign-in limits would count everyone as one visitor.",
            );
        }
        Server::ScanWorker => wrong(
            !documents,
            "DOCUMENTS_ACCESS_KEY_ID and DOCUMENTS_SECRET_ACCESS_KEY must be set.",
        ),
    }

    found
}

/// An https address that is not this computer's own.
fn is_public_https(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str().is_some_and(|host| {
                !matches!(host, "localhost" | "127.0.0.1" | "[::1]")
                    && !host.ends_with(".localhost")
            })
    })
}

/// Whether any part of the app would write its debug lines.
fn noisy(levels: &str) -> bool {
    levels.split(',').any(|one| {
        let level = one.rsplit('=').next().unwrap_or(one).trim();
        level.eq_ignore_ascii_case("debug") || level.eq_ignore_ascii_case("trace")
    })
}

/// Whether nobody between us and the database can read along or pretend to
/// be it. A database set up in code instead of by `DATABASE_URL` is not
/// ours, so it counts as unsafe.
fn is_private(source: &Source) -> bool {
    match source {
        Source::Url(url) => Url::parse(url).is_ok_and(|url| {
            url.query_pairs()
                .filter(|(name, _)| name == "sslmode" || name == "ssl-mode")
                .last()
                .is_some_and(|(_, mode)| matches!(mode.parse(), Ok(SslMode::VerifyFull)))
        }),
        _ => false,
    }
}

fn has_key(id: Option<&String>, secret: Option<&String>) -> bool {
    [id, secret]
        .into_iter()
        .all(|part| part.is_some_and(|part| !part.is_empty()))
}

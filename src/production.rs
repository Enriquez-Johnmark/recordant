//! What must be set right on a server before clients use it (Q6, D-177).
//!
//! The settings for a developer's machine are unsafe in production: pages
//! that show errors in full, links over plain HTTP, mail written to a log.
//! `production:check` (`src/console/production_settings.rs`) reads the
//! settings a server would run with and names each unsafe one. It never
//! writes a setting's value: some are secrets.

use std::net::IpAddr;
use std::path::Path;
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

use crate::ai::{self, Ai, Dollars};
use crate::alerts::Alerts;
use crate::antivirus::Antivirus;
use crate::scan_mail::ScanMail;
use crate::stamps::Stamps;
use crate::storage::Storage;
use crate::tools::Tools;
use crate::unlocking::Sealing;
use crate::webhooks::Webhooks;

/// The load balancer in front of the app. Requests from these addresses
/// alone say whose request they pass on and that it came over HTTPS; the
/// sign-in limits and the logs go by that address. With none, everyone
/// behind the balancer counts as one visitor.
#[derive(Clone, Section)]
pub struct Proxies {
    #[env("TRUSTED_PROXIES", default = Addresses::default())]
    pub addresses: Addresses,
}

/// Our clients at Google and Microsoft (W15.8), as the framework reads them:
/// it passes over one of which half is missing.
#[derive(Clone, Section)]
pub struct Accounts {
    #[env("GOOGLE_CLIENT_ID")]
    google_id: Option<String>,
    #[env("GOOGLE_CLIENT_SECRET")]
    google_secret: Option<String>,
    #[env("MICROSOFT_CLIENT_ID")]
    microsoft_id: Option<String>,
    #[env("MICROSOFT_CLIENT_SECRET")]
    microsoft_secret: Option<String>,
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
    /// Checks files. The only one with keys to the originals bucket, and
    /// with none of the web server's secrets (W3.5, D-189): the files it
    /// opens may be made to break the program that reads them.
    ScanWorker,
}

/// What the settings are asked, each with what one must be.
#[derive(Default)]
struct Asked(Vec<&'static str>);

impl Asked {
    fn wrong(&mut self, unsafe_now: bool, what: &'static str) {
        if unsafe_now {
            self.0.push(what);
        }
    }
}

/// The settings that are not safe for clients, each named with what it must
/// be. Empty when all are.
#[must_use]
pub fn problems(config: &Config, server: Server) -> Vec<&'static str> {
    let mut asked = Asked::default();
    any_server(config, &mut asked);
    match server {
        Server::Web => web_server(config, &mut asked),
        Server::ScanWorker => scan_worker(config, &mut asked),
    }
    asked.0
}

fn any_server(config: &Config, asked: &mut Asked) {
    asked.wrong(
        !matches!(
            config.app.env,
            Environment::Production | Environment::Staging
        ),
        "APP_ENV must be production, or staging: elsewhere the app answers for any host name.",
    );
    asked.wrong(
        config.app.debug,
        "APP_DEBUG must be false: error pages would show the code and the request.",
    );
    asked.wrong(
        noisy(config.logging.level.as_str()),
        "LOG_LEVEL must not be debug or trace: such lines hold the addresses of links that sign people in or up.",
    );
    asked.wrong(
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
    asked.wrong(
        !config
            .database
            .connections
            .values()
            .all(|connection| is_private(&connection.source)),
        "DATABASE_URL must have sslmode=verify-full: the database holds every company's data.",
    );
    let storage = config.section::<Storage>();
    asked.wrong(
        storage
            .endpoint
            .as_deref()
            .is_some_and(|endpoint| !endpoint.is_empty() && !is_public_https(endpoint)),
        "STORAGE_ENDPOINT must be an https address, or unset for AWS.",
    );
    asked.wrong(
        !has_key(
            storage.quarantine_key.as_ref(),
            storage.quarantine_secret.as_ref(),
        ),
        "QUARANTINE_ACCESS_KEY_ID and QUARANTINE_SECRET_ACCESS_KEY must be set.",
    );
    let key = config.section::<Sealing>().key.as_deref();
    asked.wrong(
        key.is_none_or(|key| key.len() < 32 || key.starts_with("dev-")),
        "UNLOCK_KEY must be a long random key, the same on both servers and used nowhere else: the passwords of files wait under it.",
    );
}

fn web_server(config: &Config, asked: &mut Asked) {
    asked.wrong(
        config.app.key.as_deref().is_none_or(str::is_empty),
        "APP_KEY must be set, to a key no other place uses.",
    );
    asked.wrong(
        !is_public_https(&config.app.url),
        "APP_URL must be the site's own https address: links in emails, secure cookies and HTTPS alone depend on it.",
    );

    let session = &config.session;
    asked.wrong(
        !matches!(session.driver, Driver::Database),
        "SESSION_DRIVER must be database: signing someone out everywhere deletes their sessions there.",
    );
    asked.wrong(
        session.lifetime > 60.minutes(),
        "SESSION_LIFETIME must be 60 or less, in minutes.",
    );
    asked.wrong(
        session.secure == Some(false) || !session.http_only,
        "SESSION_SECURE_COOKIE and SESSION_HTTP_ONLY must not be false.",
    );
    asked.wrong(
        matches!(session.same_site, SameSite::None),
        "SESSION_SAME_SITE must be lax or strict: other sites could act as the person signed in.",
    );
    asked.wrong(
        session.domain.is_some(),
        "SESSION_DOMAIN must stay unset: the cookie would go to every other site on the domain.",
    );
    asked.wrong(
        config.hashing.rounds < 12,
        "BCRYPT_ROUNDS must be 12 or more.",
    );
    asked.wrong(
        !matches!(
            config.cache.stores.get(&config.cache.default),
            Some(StoreConfig::Database(_) | StoreConfig::Redis(_))
        ),
        "CACHE_STORE must be database or redis: lockouts and reset links are kept there, for every server.",
    );
    asked.wrong(
        !sends_mail(config),
        "MAIL_MAILER must be a real provider: `log` writes sign-in links to the log and sends nothing.",
    );
    asked.wrong(
        config.mail.from.email().ends_with("example.com"),
        "MAIL_FROM_ADDRESS must be an address of ours.",
    );

    let storage = config.section::<Storage>();
    asked.wrong(
        storage.originals_key.is_some() || storage.originals_secret.is_some(),
        "ORIGINALS_ACCESS_KEY_ID and ORIGINALS_SECRET_ACCESS_KEY must not be here: only the scan worker may write checked files.",
    );
    asked.wrong(
        !has_key(
            storage.originals_read_key.as_ref(),
            storage.originals_read_secret.as_ref(),
        ),
        "ORIGINALS_READ_ACCESS_KEY_ID and ORIGINALS_READ_SECRET_ACCESS_KEY must be set: without them nobody can download a file.",
    );
    asked.wrong(
        !has_key(storage.digests_key.as_ref(), storage.digests_secret.as_ref()),
        "DIGESTS_ACCESS_KEY_ID and DIGESTS_SECRET_ACCESS_KEY must be set: without them nothing outside the database shows that an Activity log was changed.",
    );
    asked.wrong(
        !config
            .section::<Stamps>()
            .url
            .as_ref()
            .is_some_and(|url| url.starts_with("https://")),
        "TIMESTAMP_URL must be a time-stamp authority's address and begin with https://: only we would say when an Activity log's fingerprint was made.",
    );
    asked.wrong(
        !has_key(
            storage.security_key.as_ref(),
            storage.security_secret.as_ref(),
        ),
        "SECURITY_ACCESS_KEY_ID and SECURITY_SECRET_ACCESS_KEY must be set: the Security log would have no copy outside the database.",
    );
    asked.wrong(
        !has_key(storage.ledger_key.as_ref(), storage.ledger_secret.as_ref()),
        "LEDGER_ACCESS_KEY_ID and LEDGER_SECRET_ACCESS_KEY must be set: a restore would bring back what was permanently deleted.",
    );
    asked.wrong(
        !has_key(storage.derived_key.as_ref(), storage.derived_secret.as_ref()),
        "DERIVED_ACCESS_KEY_ID and DERIVED_SECRET_ACCESS_KEY must be set: nobody could download a searchable copy.",
    );
    asked.wrong(
        !has_key(storage.exports_key.as_ref(), storage.exports_secret.as_ref()),
        "EXPORTS_ACCESS_KEY_ID and EXPORTS_SECRET_ACCESS_KEY must be set: without them no company can export its records itself.",
    );
    asked.wrong(
        storage.mail_key.is_some() || storage.mail_secret.is_some(),
        "SCAN_MAIL_ACCESS_KEY_ID and SCAN_MAIL_SECRET_ACCESS_KEY must not be here: only the scan worker reads what people send by email.",
    );
    asked.wrong(
        config.section::<Webhooks>().anywhere,
        "WEBHOOKS_ANYWHERE must not be set: a client could have this server send to addresses inside our own network.",
    );
    asked.wrong(
        is_set(config.section::<Ai>().key.as_ref()),
        "AI_KEY must not be here: only the processing server asks AI.",
    );
    let accounts = config.section::<Accounts>();
    asked.wrong(
        accounts.google_id.is_some() != accounts.google_secret.is_some(),
        "GOOGLE_CLIENT_ID and GOOGLE_CLIENT_SECRET must both be set, or neither: nobody is offered Google otherwise.",
    );
    asked.wrong(
        accounts.microsoft_id.is_some() != accounts.microsoft_secret.is_some(),
        "MICROSOFT_CLIENT_ID and MICROSOFT_CLIENT_SECRET must both be set, or neither: nobody is offered Microsoft otherwise.",
    );
    asked.wrong(
        config.section::<Alerts>().to.is_empty(),
        "ALERTS_TO must hold our own addresses: nobody would know that files wait, or that the virus scanner is down.",
    );
    asked.wrong(
        config.section::<Proxies>().addresses.is_empty(),
        "TRUSTED_PROXIES must hold the load balancer's addresses: the sign-in limits would count everyone as one visitor.",
    );
}

fn scan_worker(config: &Config, asked: &mut Asked) {
    let accounts = config.section::<Accounts>();
    asked.wrong(
        accounts.google_secret.is_some() || accounts.microsoft_secret.is_some(),
        "GOOGLE_CLIENT_SECRET and MICROSOFT_CLIENT_SECRET must not be here: only the web server signs people in.",
    );
    let storage = config.section::<Storage>();
    asked.wrong(
        !has_key(
            storage.originals_key.as_ref(),
            storage.originals_secret.as_ref(),
        ),
        "ORIGINALS_ACCESS_KEY_ID and ORIGINALS_SECRET_ACCESS_KEY must be set.",
    );
    asked.wrong(
        !has_key(storage.derived_key.as_ref(), storage.derived_secret.as_ref()),
        "DERIVED_ACCESS_KEY_ID and DERIVED_SECRET_ACCESS_KEY must be set: a copy of something that was erased would stay in storage.",
    );
    asked.wrong(
        !has_key(storage.exports_key.as_ref(), storage.exports_secret.as_ref()),
        "EXPORTS_ACCESS_KEY_ID and EXPORTS_SECRET_ACCESS_KEY must be set: an export with something in it that was erased would stay in storage for days.",
    );
    asked.wrong(
        config.section::<ScanMail>().domain().is_some()
            && !has_key(storage.mail_key.as_ref(), storage.mail_secret.as_ref()),
        "SCAN_MAIL_ACCESS_KEY_ID and SCAN_MAIL_SECRET_ACCESS_KEY must be set, as SCAN_MAIL_DOMAIN is: mail would arrive and nobody would take it.",
    );
    asked.wrong(
        config.app.key.as_deref().is_some_and(|key| !key.is_empty())
            || config.app.previous_keys.iter().any(|key| !key.is_empty()),
        "APP_KEY and APP_PREVIOUS_KEYS must not be here: they open people's sessions, and a file could be made to take over this worker.",
    );
    asked.wrong(
        sends_mail(config)
            || config.mail.mailers.values().any(
                |mailer| matches!(mailer, MailerConfig::Resend(resend) if !resend.key.is_empty()),
            ),
        "MAIL_MAILER and RESEND_API_KEY must not be here: only the web server's own worker sends mail.",
    );
    asked.wrong(
        !matches!(
            config.cache.stores.get(&config.cache.default),
            Some(StoreConfig::Memory)
        ),
        "CACHE_STORE must be memory: the lockouts are in the shared one, and this worker's login cannot open it.",
    );
    asked.wrong(
        Path::new(&config.section::<Tools>().engine).file_name() != Some("podman".as_ref()),
        "TOOLS_ENGINE must be podman, run as the worker's own user: whoever may start a container with Docker is the administrator of this server.",
    );
    let scanner = &config.section::<Antivirus>().socket;
    asked.wrong(
        !scanner.is_absolute() || scanner.starts_with("/tmp") || scanner.starts_with("/var/tmp"),
        "ANTIVIRUS_SOCKET must be in a folder of the worker's own, never /tmp, where another program could answer in the scanner's place.",
    );
    let ai = config.section::<Ai>();
    let priced = |price: Option<Dollars>| price.is_some_and(|price| price.0 > 0);
    asked.wrong(
        ai.on
            && !(is_set(ai.key.as_ref())
                && is_set(ai.model.as_ref())
                && priced(ai.price_in)
                && priced(ai.price_out)),
        "AI_KEY, AI_MODEL, AI_PRICE_IN and AI_PRICE_OUT must be set, as AI is on: without the prices no limit holds.",
    );
    asked.wrong(
        ai.on && ai.url != ai::PROVIDER,
        "AI_URL must stay unset: the page on which a company turns AI on names who gets the text of its Documents.",
    );
}

/// Whether emails go out through a real provider.
fn sends_mail(config: &Config) -> bool {
    matches!(
        config.mail.mailers.get(&config.mail.default),
        Some(MailerConfig::Resend(_) | MailerConfig::Ses(_))
    )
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

fn is_set(setting: Option<&String>) -> bool {
    setting.is_some_and(|setting| !setting.is_empty())
}

fn has_key(id: Option<&String>, secret: Option<&String>) -> bool {
    is_set(id) && is_set(secret)
}

//! Q6 (D-177): `production:check` passes the settings a server should have
//! and names each one that is unsafe; the visitor's address comes from the
//! load balancer alone.

use std::collections::BTreeMap;

use app::production::{Addresses, Server, problems};
use app::testing::fixtures;
use laravel::db;
use laravel::testing::prelude::*;

// Made up. Beside the name of the setting, the scanner for secrets takes such
// a value for a real one.
// The shortest a key may be: 32 characters.
const LONG_ENOUGH: &str = "SECRET-Q6-just-as-long-as-needed";
const TOO_SHORT: &str = "SECRET-Q6-one-letter-less-is-no";

/// What a web server in production is given.
const WEB: [(&str, &str); 33] = [
    ("APP_ENV", "production"),
    ("APP_DEBUG", "false"),
    ("APP_URL", "https://app.recordant.test"),
    ("LOG_LEVEL", "info"),
    ("SESSION_DRIVER", "database"),
    ("SESSION_LIFETIME", "60"),
    ("BCRYPT_ROUNDS", "12"),
    ("CACHE_STORE", "database"),
    ("QUEUE_CONNECTION", "database"),
    ("MAIL_MAILER", "resend"),
    ("RESEND_API_KEY", "a-key"),
    ("MAIL_FROM_ADDRESS", "no-reply@recordant.test"),
    ("STORAGE_ENDPOINT", "https://storage.recordant.test"),
    ("QUARANTINE_ACCESS_KEY_ID", "a-key"),
    ("QUARANTINE_SECRET_ACCESS_KEY", "SECRET-Q6"),
    ("ORIGINALS_ACCESS_KEY_ID", ""),
    ("ORIGINALS_SECRET_ACCESS_KEY", ""),
    ("ORIGINALS_READ_ACCESS_KEY_ID", "a-key"),
    ("ORIGINALS_READ_SECRET_ACCESS_KEY", "SECRET-Q6"),
    ("DIGESTS_ACCESS_KEY_ID", "a-key"),
    ("DIGESTS_SECRET_ACCESS_KEY", "SECRET-Q6"),
    ("TIMESTAMP_URL", "https://stamps.recordant.test/tsr"),
    ("SECURITY_ACCESS_KEY_ID", "a-key"),
    ("SECURITY_SECRET_ACCESS_KEY", "SECRET-Q6"),
    ("LEDGER_ACCESS_KEY_ID", "a-key"),
    ("LEDGER_SECRET_ACCESS_KEY", "SECRET-Q6"),
    ("DERIVED_ACCESS_KEY_ID", "a-key"),
    ("DERIVED_SECRET_ACCESS_KEY", "SECRET-Q6"),
    ("EXPORTS_ACCESS_KEY_ID", "a-key"),
    ("EXPORTS_SECRET_ACCESS_KEY", "SECRET-Q6"),
    ("UNLOCK_KEY", LONG_ENOUGH),
    ("ALERTS_TO", "ops@recordant.test"),
    ("TRUSTED_PROXIES", "10.0.0.5, 10.1.0.0/16"),
];

/// What the processing server is given (W3.5, D-189): nothing of the web
/// server's but the way to storage.
const WORKER: [(&str, &str); 16] = [
    ("APP_ENV", "production"),
    ("APP_DEBUG", "false"),
    ("LOG_LEVEL", "info"),
    ("QUEUE_CONNECTION", "database"),
    ("STORAGE_ENDPOINT", "https://storage.recordant.test"),
    ("QUARANTINE_ACCESS_KEY_ID", "a-key"),
    ("QUARANTINE_SECRET_ACCESS_KEY", "SECRET-Q6"),
    ("ORIGINALS_ACCESS_KEY_ID", "a-key"),
    ("ORIGINALS_SECRET_ACCESS_KEY", "SECRET-Q6"),
    ("DERIVED_ACCESS_KEY_ID", "a-key"),
    ("DERIVED_SECRET_ACCESS_KEY", "SECRET-Q6"),
    ("EXPORTS_ACCESS_KEY_ID", "a-key"),
    ("EXPORTS_SECRET_ACCESS_KEY", "SECRET-Q6"),
    ("UNLOCK_KEY", LONG_ENOUGH),
    ("TOOLS_ENGINE", "podman"),
    ("ANTIVIRUS_SOCKET", "/run/recordant/clamd.sock"),
];

/// The problems found with `changed` in place of the safe settings.
fn found(changed: &[(&'static str, &'static str)], worker: bool) -> Vec<String> {
    let mut settings: BTreeMap<_, _> = if worker {
        WORKER.into_iter().collect()
    } else {
        WEB.into_iter().collect()
    };
    settings.extend(changed.iter().copied());
    let env = laravel::config::Env::from_iter(settings);
    let mut config = laravel::config::Config::from_env(&env);
    config.discover("app", &env);
    let server = if worker {
        Server::ScanWorker
    } else {
        Server::Web
    };
    problems(&config, server)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// Neither is in `WEB`, so that nothing passes for want of them.
const DATABASE: (&str, &str) = (
    "DATABASE_URL",
    "postgres://recordant_app:SECRET-Q6@db.recordant.test/recordant?sslmode=verify-full",
);
/// What the worker has where AI is on (W14.1).
const AI: [(&str, &str); 5] = [
    ("AI", "true"),
    ("AI_KEY", "SECRET-Q6"),
    ("AI_MODEL", "a-model"),
    ("AI_PRICE_IN", "2"),
    ("AI_PRICE_OUT", "10"),
];
const KEY: (&str, &str) = (
    "APP_KEY",
    "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
);

#[test]
fn a_server_set_up_right_has_no_problem() {
    assert_eq!(found(&[DATABASE, KEY], false), Vec::<String>::new());

    // Nobody signs in on the worker, calls it or gets mail from it.
    assert_eq!(found(&[DATABASE], true), Vec::<String>::new());
    let mail = [
        DATABASE,
        ("SCAN_MAIL_DOMAIN", "in.recordant.test"),
        ("SCAN_MAIL_ACCESS_KEY_ID", "KEY-Q6"),
        ("SCAN_MAIL_SECRET_ACCESS_KEY", "SECRET-Q6"),
    ];
    assert_eq!(found(&mail, true), Vec::<String>::new());

    // AI (W14.1), which the web server needs no key for.
    assert_eq!(
        found(&[&[DATABASE], &AI[..]].concat(), true),
        Vec::<String>::new()
    );
    assert_eq!(
        found(&[DATABASE, KEY, ("AI", "true")], false),
        Vec::<String>::new()
    );

    // Its own storage, and AWS, which needs no address.
    for safe in [
        ("APP_ENV", "staging"),
        ("SESSION_SAME_SITE", "strict"),
        ("SESSION_LIFETIME", "15"),
        ("CACHE_STORE", "redis"),
        ("QUEUE_CONNECTION", "sqs"),
        ("MAIL_MAILER", "ses"),
        ("LOG_LEVEL", "warn,app=info"),
        ("STORAGE_ENDPOINT", ""),
    ] {
        assert_eq!(
            found(&[DATABASE, KEY, safe], false),
            Vec::<String>::new(),
            "{safe:?}"
        );
    }
}

/// One unsafe setting at a time: it alone is named.
#[test]
fn each_unsafe_setting_is_named() {
    const URL: &str = "postgres://recordant_app:SECRET-Q6@db.recordant.test/recordant";
    let require: &'static str = Box::leak(format!("{URL}?sslmode=require").into_boxed_str());
    // The last one is the one that counts.
    let twice: &'static str =
        Box::leak(format!("{URL}?sslmode=verify-full&sslmode=disable").into_boxed_str());
    // The driver reads this spelling too.
    let spelled: &'static str =
        Box::leak(format!("{URL}?sslmode=verify-full&ssl-mode=disable").into_boxed_str());
    for (name, value, start) in [
        ("APP_ENV", "local", "APP_ENV"),
        ("APP_ENV", "testing", "APP_ENV"),
        ("APP_ENV", "Production", "APP_ENV"),
        ("APP_DEBUG", "true", "APP_DEBUG"),
        ("APP_KEY", "", "APP_KEY"),
        ("APP_URL", "http://app.recordant.test", "APP_URL"),
        ("APP_URL", "https://localhost", "APP_URL"),
        ("APP_URL", "https://127.0.0.1", "APP_URL"),
        ("LOG_LEVEL", "debug", "LOG_LEVEL"),
        ("LOG_LEVEL", "info,laravel::request=debug", "LOG_LEVEL"),
        ("LOG_LEVEL", "TRACE", "LOG_LEVEL"),
        ("SESSION_DRIVER", "cookie", "SESSION_DRIVER"),
        ("SESSION_LIFETIME", "61", "SESSION_LIFETIME"),
        ("SESSION_SECURE_COOKIE", "false", "SESSION_SECURE_COOKIE"),
        ("SESSION_HTTP_ONLY", "false", "SESSION_SECURE_COOKIE"),
        ("SESSION_SAME_SITE", "none", "SESSION_SAME_SITE"),
        ("SESSION_DOMAIN", "recordant.test", "SESSION_DOMAIN"),
        ("BCRYPT_ROUNDS", "11", "BCRYPT_ROUNDS"),
        ("CACHE_STORE", "memory", "CACHE_STORE"),
        ("CACHE_STORE", "discard", "CACHE_STORE"),
        ("QUEUE_CONNECTION", "sync", "QUEUE_CONNECTION"),
        ("QUEUE_CONNECTION", "discard", "QUEUE_CONNECTION"),
        ("MAIL_MAILER", "log", "MAIL_MAILER"),
        (
            "MAIL_FROM_ADDRESS",
            "no-reply@example.com",
            "MAIL_FROM_ADDRESS",
        ),
        ("ALERTS_TO", "", "ALERTS_TO"),
        ("DATABASE_URL", URL, "DATABASE_URL"),
        ("DATABASE_URL", require, "DATABASE_URL"),
        ("DATABASE_URL", twice, "DATABASE_URL"),
        ("DATABASE_URL", spelled, "DATABASE_URL"),
        (
            "STORAGE_ENDPOINT",
            "http://storage.recordant.test",
            "STORAGE_ENDPOINT",
        ),
        ("QUARANTINE_ACCESS_KEY_ID", "", "QUARANTINE_ACCESS_KEY_ID"),
        (
            "ORIGINALS_READ_ACCESS_KEY_ID",
            "",
            "ORIGINALS_READ_ACCESS_KEY_ID",
        ),
        (
            "ORIGINALS_READ_SECRET_ACCESS_KEY",
            "",
            "ORIGINALS_READ_ACCESS_KEY_ID",
        ),
        (
            "QUARANTINE_SECRET_ACCESS_KEY",
            "",
            "QUARANTINE_ACCESS_KEY_ID",
        ),
        (
            "ORIGINALS_ACCESS_KEY_ID",
            "a-key",
            "ORIGINALS_ACCESS_KEY_ID",
        ),
        (
            "ORIGINALS_SECRET_ACCESS_KEY",
            "a-key",
            "ORIGINALS_ACCESS_KEY_ID",
        ),
        ("DIGESTS_ACCESS_KEY_ID", "", "DIGESTS_ACCESS_KEY_ID"),
        ("DIGESTS_SECRET_ACCESS_KEY", "", "DIGESTS_ACCESS_KEY_ID"),
        ("TIMESTAMP_URL", "", "TIMESTAMP_URL"),
        ("WEBHOOKS_ANYWHERE", "true", "WEBHOOKS_ANYWHERE"),
        // The mail people send is for the worker alone (W10.4).
        (
            "SCAN_MAIL_ACCESS_KEY_ID",
            "KEY-Q6",
            "SCAN_MAIL_ACCESS_KEY_ID",
        ),
        (
            "SCAN_MAIL_SECRET_ACCESS_KEY",
            "SECRET-Q6",
            "SCAN_MAIL_ACCESS_KEY_ID",
        ),
        (
            "TIMESTAMP_URL",
            "http://stamps.recordant.test/tsr",
            "TIMESTAMP_URL",
        ),
        ("SECURITY_ACCESS_KEY_ID", "", "SECURITY_ACCESS_KEY_ID"),
        ("SECURITY_SECRET_ACCESS_KEY", "", "SECURITY_ACCESS_KEY_ID"),
        ("LEDGER_ACCESS_KEY_ID", "", "LEDGER_ACCESS_KEY_ID"),
        ("LEDGER_SECRET_ACCESS_KEY", "", "LEDGER_ACCESS_KEY_ID"),
        ("DERIVED_ACCESS_KEY_ID", "", "DERIVED_ACCESS_KEY_ID"),
        ("DERIVED_SECRET_ACCESS_KEY", "", "DERIVED_ACCESS_KEY_ID"),
        ("EXPORTS_ACCESS_KEY_ID", "", "EXPORTS_ACCESS_KEY_ID"),
        ("EXPORTS_SECRET_ACCESS_KEY", "", "EXPORTS_ACCESS_KEY_ID"),
        ("UNLOCK_KEY", "", "UNLOCK_KEY"),
        ("UNLOCK_KEY", TOO_SHORT, "UNLOCK_KEY"),
        (
            "UNLOCK_KEY",
            "dev-unlock-key-of-this-machine-alone",
            "UNLOCK_KEY",
        ),
        ("TRUSTED_PROXIES", "", "TRUSTED_PROXIES"),
        // Half of a client at Google or Microsoft (W15.8).
        ("AI_KEY", "SECRET-Q6", "AI_KEY must not be here"),
        ("GOOGLE_CLIENT_ID", "an-id", "GOOGLE_CLIENT_ID"),
        ("GOOGLE_CLIENT_SECRET", "SECRET-Q6", "GOOGLE_CLIENT_ID"),
        ("MICROSOFT_CLIENT_ID", "an-id", "MICROSOFT_CLIENT_ID"),
        (
            "MICROSOFT_CLIENT_SECRET",
            "SECRET-Q6",
            "MICROSOFT_CLIENT_ID",
        ),
    ] {
        let problems = found(&[DATABASE, KEY, (name, value)], false);
        assert_eq!(problems.len(), 1, "{name}={value}: {problems:?}");
        assert!(
            problems[0].starts_with(start),
            "{name}={value}: {problems:?}"
        );
    }
}

/// The same for the worker: what it lacks, and what of the web server's it
/// must not hold (W3.5, D-189).
#[test]
fn each_unsafe_setting_of_the_worker_is_named() {
    for (name, value, start) in [
        ("APP_ENV", "local", "APP_ENV"),
        ("APP_DEBUG", "true", "APP_DEBUG"),
        ("LOG_LEVEL", "debug", "LOG_LEVEL"),
        ("QUEUE_CONNECTION", "sync", "QUEUE_CONNECTION"),
        (
            "DATABASE_URL",
            "postgres://recordant_worker:SECRET-Q6@db.recordant.test/recordant",
            "DATABASE_URL",
        ),
        (
            "STORAGE_ENDPOINT",
            "http://storage.recordant.test",
            "STORAGE_ENDPOINT",
        ),
        ("QUARANTINE_ACCESS_KEY_ID", "", "QUARANTINE_ACCESS_KEY_ID"),
        (
            "ORIGINALS_ACCESS_KEY_ID",
            "",
            "ORIGINALS_ACCESS_KEY_ID and ORIGINALS_SECRET_ACCESS_KEY must be set",
        ),
        (
            "ORIGINALS_SECRET_ACCESS_KEY",
            "",
            "ORIGINALS_ACCESS_KEY_ID and ORIGINALS_SECRET_ACCESS_KEY must be set",
        ),
        ("DERIVED_ACCESS_KEY_ID", "", "DERIVED_ACCESS_KEY_ID"),
        ("DERIVED_SECRET_ACCESS_KEY", "", "DERIVED_ACCESS_KEY_ID"),
        ("EXPORTS_ACCESS_KEY_ID", "", "EXPORTS_ACCESS_KEY_ID"),
        ("EXPORTS_SECRET_ACCESS_KEY", "", "EXPORTS_ACCESS_KEY_ID"),
        // Mail arrives, and nobody would take it (W10.4).
        (
            "SCAN_MAIL_DOMAIN",
            "in.recordant.test",
            "SCAN_MAIL_ACCESS_KEY_ID",
        ),
        ("UNLOCK_KEY", "", "UNLOCK_KEY"),
        ("UNLOCK_KEY", TOO_SHORT, "UNLOCK_KEY"),
        (
            "UNLOCK_KEY",
            "dev-unlock-key-of-this-machine-alone",
            "UNLOCK_KEY",
        ),
        ("GOOGLE_CLIENT_SECRET", "SECRET-Q6", "GOOGLE_CLIENT_SECRET"),
        (
            "MICROSOFT_CLIENT_SECRET",
            "SECRET-Q6",
            "GOOGLE_CLIENT_SECRET",
        ),
        ("APP_KEY", KEY.1, "APP_KEY"),
        ("APP_PREVIOUS_KEYS", KEY.1, "APP_KEY"),
        ("MAIL_MAILER", "resend", "MAIL_MAILER"),
        ("MAIL_MAILER", "ses", "MAIL_MAILER"),
        ("RESEND_API_KEY", "a-key", "MAIL_MAILER"),
        ("CACHE_STORE", "database", "CACHE_STORE"),
        ("TOOLS_ENGINE", "docker", "TOOLS_ENGINE"),
        ("TOOLS_ENGINE", "/usr/bin/docker", "TOOLS_ENGINE"),
        ("ANTIVIRUS_SOCKET", "/tmp/a/clamd.sock", "ANTIVIRUS_SOCKET"),
        (
            "ANTIVIRUS_SOCKET",
            "/var/tmp/clamd.sock",
            "ANTIVIRUS_SOCKET",
        ),
        ("ANTIVIRUS_SOCKET", "clamd.sock", "ANTIVIRUS_SOCKET"),
    ] {
        let problems = found(&[DATABASE, (name, value)], true);
        assert_eq!(problems.len(), 1, "{name}={value}: {problems:?}");
        assert!(
            problems[0].starts_with(start),
            "{name}={value}: {problems:?}"
        );
    }
}

/// AI without what it needs, or sent to another than the page names (W14.1).
#[test]
fn ai_needs_a_key_a_model_and_its_prices() {
    for (name, value, start) in [
        (
            "AI_KEY",
            "",
            "AI_KEY, AI_MODEL, AI_PRICE_IN and AI_PRICE_OUT must be set",
        ),
        (
            "AI_MODEL",
            "",
            "AI_KEY, AI_MODEL, AI_PRICE_IN and AI_PRICE_OUT must be set",
        ),
        (
            "AI_PRICE_IN",
            "0",
            "AI_KEY, AI_MODEL, AI_PRICE_IN and AI_PRICE_OUT must be set",
        ),
        (
            "AI_PRICE_OUT",
            "0",
            "AI_KEY, AI_MODEL, AI_PRICE_IN and AI_PRICE_OUT must be set",
        ),
        (
            "AI_URL",
            "https://ai.recordant.test",
            "AI_URL must stay unset",
        ),
        ("AI_URL", "http://127.0.0.1:9", "AI_URL must stay unset"),
    ] {
        let set = [&[DATABASE], &AI[..], &[(name, value)]].concat();
        let problems = found(&set, true);
        assert_eq!(problems.len(), 1, "{name}={value}: {problems:?}");
        assert!(
            problems[0].starts_with(start),
            "{name}={value}: {problems:?}"
        );
        // None of it matters where AI is off.
        let off = [&set[..], &[("AI", "false")]].concat();
        assert_eq!(found(&off, true), Vec::<String>::new());
    }
}

fn unsafe_server() -> Application {
    app::testing::configure()
        .with_envs([
            ("QUARANTINE_ACCESS_KEY_ID", "KEY-Q6"),
            ("QUARANTINE_SECRET_ACCESS_KEY", "SECRET-Q6"),
            ("ORIGINALS_ACCESS_KEY_ID", "KEY-Q6"),
            ("ORIGINALS_SECRET_ACCESS_KEY", "SECRET-Q6"),
        ])
        .create()
}

/// The settings of the tests themselves are unsafe: the command says so,
/// ends with 1, and shows no setting's value.
#[laravel::test(app = unsafe_server)]
async fn the_command_fails_on_unsafe_settings_and_shows_no_value(app: Application) {
    let web = app.command("production:check").await;
    web.assert_exit_code(1)
        .assert_error_output_contains("APP_DEBUG must be false")
        .assert_error_output_contains(
            "ORIGINALS_ACCESS_KEY_ID and ORIGINALS_SECRET_ACCESS_KEY must not be here",
        )
        .assert_error_output_missing("KEY-Q6")
        .assert_error_output_missing("SECRET-Q6");

    let worker = app.command_args(["production:check", "--worker"]).await;
    worker
        .assert_exit_code(1)
        .assert_error_output_contains("APP_DEBUG must be false")
        .assert_error_output_contains("APP_KEY and APP_PREVIOUS_KEYS must not be here")
        .assert_error_output_missing("ORIGINALS_ACCESS_KEY_ID")
        .assert_error_output_missing("SECRET-Q6")
        .assert_error_output_missing("TRUSTED_PROXIES");
}

#[test]
fn only_addresses_and_networks_can_be_trusted() {
    let read = |list: &str| list.parse::<Addresses>();
    let some = read(" 10.0.0.5, 10.1.0.0/16 ,2001:db8::/32,").expect("three");
    assert_eq!(
        some.iter().collect::<Vec<_>>(),
        ["10.0.0.5", "10.1.0.0/16", "2001:db8::/32"]
    );
    for anyone in ["*", "0.0.0.0/0", "::/0", "10.0.0.5,*"] {
        assert!(read(anyone).is_err(), "{anyone}");
    }
    for wrong in [
        "balancer.internal",
        "10.0.0.0/33",
        "10.0.0.0/",
        "10.0.0",
        "::/129",
    ] {
        assert!(read(wrong).is_err(), "{wrong}");
    }
}

fn behind_a_balancer() -> Application {
    app::testing::configure()
        .with_env("TRUSTED_PROXIES", "10.0.0.5,10.1.0.0/16")
        .create()
}

/// The address the Security log has for a wrong password sent from `peer`,
/// which says it came for `visitor`.
async fn logged(app: &Application, peer: [u8; 4], visitor: &str) -> laravel::Result<String> {
    app.post("/login")
        .with_ip(peer)
        .header("x-forwarded-for", visitor)
        .form([("email", "rosa@luzon.test"), ("password", "not it")])
        .await
        .assert_invalid(&["email"]);
    let ip: Option<String> =
        db::query!("SELECT host(ip) FROM security_log ORDER BY id DESC LIMIT 1")
            .scalar()
            .await?;
    Ok(ip.expect("an address"))
}

/// The sign-in limits and the log go by the visitor's address: the one the
/// balancer gives, never one a visitor makes up.
#[laravel::test(app = behind_a_balancer)]
async fn only_the_balancer_says_who_is_asking(app: Application) -> laravel::Result<()> {
    fixtures::user("Rosa", "rosa@luzon.test").await?;

    for balancer in [[10, 0, 0, 5], [10, 1, 200, 9]] {
        assert_eq!(logged(&app, balancer, "203.0.113.7").await?, "203.0.113.7");
        // What the visitor sent along comes first, and is not believed.
        assert_eq!(
            logged(&app, balancer, "198.51.100.1, 203.0.113.8").await?,
            "203.0.113.8"
        );
    }
    for stranger in [[10, 0, 0, 6], [203, 0, 113, 9]] {
        let itself = stranger.map(|part| part.to_string()).join(".");
        assert_eq!(logged(&app, stranger, "203.0.113.7").await?, itself);
    }
    Ok(())
}

/// Unless told of a balancer, the app believes nobody.
#[laravel::test]
async fn nobody_is_trusted_by_default(app: Application) -> laravel::Result<()> {
    fixtures::user("Rosa", "rosa@luzon.test").await?;
    assert_eq!(
        logged(&app, [127, 0, 0, 1], "203.0.113.7").await?,
        "127.0.0.1"
    );
    Ok(())
}

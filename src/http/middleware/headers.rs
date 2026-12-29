//! What every answer tells the browser to refuse (Q6, D-170), beside the two
//! headers the framework adds itself.
//!
//! - **Scripts:** only ours, each marked with a number that is new on every
//!   request, and what those load. Inline styles stay allowed: the
//!   notification library adds its own, and it cannot be given the number.
//! - **Sending:** only to the app, and to the storage the browser uploads
//!   parts to with signed addresses.
//! - **Frames:** nobody shows our pages in one, ourselves included.
//! - **Links:** another site we lead to learns no address of ours: they hold
//!   record ids, and a password link its token.
//! - **Copies:** a page or an answer with company data is never stored on
//!   the computer. Our scripts and styles are, for as long as they last:
//!   their names change with what is in them.
//! - **HTTPS alone,** for a year, where the app itself is on https.
//!   Subdomains are left out until hosting settles the domain (CT-08).

use std::path::Path;

use laravel::config::Section;
use laravel::http::{Next, Request, Response, middleware};
use laravel::{str, view};

use crate::storage::Storage;

#[middleware]
pub async fn safe_headers(storage: Section<Storage>, request: Request, next: Next) -> Response {
    let built = request.path().starts_with("/build/assets/");
    let nonce = str::random(32);
    view::use_csp_nonce(&nonce);
    let mut response = next.run(request).await;

    let app = &laravel::config().app;
    let mut headers = vec![
        ("x-frame-options", "DENY".to_owned()),
        ("referrer-policy", "same-origin".to_owned()),
        ("cross-origin-opener-policy", "same-origin".to_owned()),
        ("cross-origin-resource-policy", "same-origin".to_owned()),
        (
            "permissions-policy",
            "camera=(), geolocation=(), microphone=(), payment=(), usb=()".to_owned(),
        ),
    ];
    // A person's file has a stricter one of its own (W3.6, D-192).
    let own = response.headers().contains_key("content-security-policy");
    headers.extend(
        (!own && !from_vite(app.debug, Path::new("public/hot"))).then(|| {
            (
                "content-security-policy",
                policy(&nonce, &storage.upload_origin()),
            )
        }),
    );
    if app.url.starts_with("https://") {
        headers.push(("strict-transport-security", "max-age=31536000".to_owned()));
    }
    if built && response.status().is_success() {
        headers.push((
            "cache-control",
            "public, max-age=31536000, immutable".to_owned(),
        ));
    } else {
        headers.push(("cache-control", "no-store".to_owned()));
    }
    for (name, value) in headers {
        response = response.with_header(name, value);
    }
    response
}

/// Whether pages come from Vite's own server, which loads from and sends to
/// another address. Only on a developer's machine, whatever file is there.
fn from_vite(debug: bool, hot: &Path) -> bool {
    debug && hot.exists()
}

fn policy(nonce: &str, storage: &str) -> String {
    // 'self' is for browsers too old to know 'strict-dynamic'.
    [
        "default-src 'self'",
        &format!("script-src 'self' 'nonce-{nonce}' 'strict-dynamic'"),
        "style-src 'self' 'unsafe-inline'",
        "img-src 'self' data:",
        "font-src 'self' data:",
        &format!("connect-src 'self' {storage}"),
        // The phone's Scan page keeps itself (public/scan-worker.js, W15.5).
        "worker-src 'self'",
        "object-src 'none'",
        "base-uri 'none'",
        "form-action 'self'",
        "frame-ancestors 'none'",
    ]
    .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_developers_page_goes_without_the_policy() {
        let (there, missing) = (Path::new("Cargo.toml"), Path::new("public/nothing"));
        assert!(from_vite(true, there));
        assert!(!from_vite(true, missing));
        assert!(!from_vite(false, there), "never in production");
    }
}

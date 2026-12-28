//! A time-stamp authority (RFC 3161) made of `openssl ts`, which also checks
//! what it signed (W11.6).

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::http::client::{self, HttpFake, Request};
use tempfile::TempDir;

pub const AUTHORITY: &str = "https://stamps.recordant.test/tsr";

const SETTINGS: &str = "
[tsa]
default_tsa = ours
[ours]
serial = serial
crypto_device = builtin
signer_cert = tsa.pem
certs = ca.pem
signer_key = tsa.key
signer_digest = sha256
default_policy = 1.2.3.4.1
digests = sha256
accuracy = millisecs:500
ess_cert_id_alg = sha256
";

const MAKE: &str = "
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj '/CN=An authority' -keyout ca.key -out ca.pem
openssl req -newkey rsa:2048 -nodes -subj '/CN=Its clock' -keyout tsa.key -out tsa.csr
echo 'extendedKeyUsage = critical,timeStamping' > ext
openssl x509 -req -in tsa.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 2 -extfile ext -out tsa.pem
echo 01 > serial
";

pub struct Authority(TempDir);

impl Authority {
    pub fn open() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("settings"), SETTINGS).expect("settings");
        let authority = Self(folder);
        assert!(authority.run("sh", &["-ec", MAKE]), "its certificates");
        authority
    }

    fn run(&self, program: &str, with: &[&str]) -> bool {
        let done = Command::new(program)
            .args(with)
            .current_dir(self.0.path())
            .output()
            .expect("it runs");
        done.status.success()
    }

    /// What it answers to `request`.
    pub fn answer(folder: &Path, request: &[u8]) -> Vec<u8> {
        std::fs::write(folder.join("request"), request).expect("the request");
        let done = Command::new("openssl")
            .args(
                "ts -reply -config settings -section ours -queryfile request -out answer"
                    .split(' '),
            )
            .current_dir(folder)
            .output()
            .expect("openssl runs");
        assert!(done.status.success(), "{done:?}");
        std::fs::read(folder.join("answer")).expect("the answer")
    }

    /// Answer what the app asks, as long as this is held.
    pub fn listen(&self) -> HttpFake {
        self.listen_but(|_| false)
    }

    /// The same, but for the requests that `refuses` picks, the first being 1.
    pub fn listen_but(&self, refuses: impl Fn(usize) -> bool + Send + Sync + 'static) -> HttpFake {
        let folder = self.0.path().to_owned();
        let asked = AtomicUsize::new(0);
        client::fake().with("stamps.recordant.test/*", move |request: &Request| {
            assert_eq!(
                request.header("content-type"),
                Some("application/timestamp-query")
            );
            if refuses(asked.fetch_add(1, Ordering::Relaxed) + 1) {
                return client::response().status(503);
            }
            client::response().body(Self::answer(&folder, request.body()))
        })
    }

    /// Whether the standard tool finds that `stamp` is on `file`.
    pub fn verifies(&self, file: &[u8], stamp: &[u8]) -> bool {
        std::fs::write(self.0.path().join("file"), file).expect("the file");
        std::fs::write(self.0.path().join("stamp"), stamp).expect("the stamp");
        let with = "ts -verify -data file -in stamp -CAfile ca.pem";
        self.run("openssl", &with.split(' ').collect::<Vec<_>>())
    }
}

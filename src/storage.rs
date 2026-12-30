//! Where files are kept (W3.1, D-188). `scripts/storage_layout.py` describes
//! every bucket and what each key may do; the app uses two so far:
//!
//! * Quarantine: the web app may create multipart uploads and sign part URLs
//!   for the browser, and never read a file; the worker may read and delete.
//!   Nothing here is trusted.
//! * Originals: only the worker has a key that writes (D-122), so a
//!   compromised web process cannot add clean files or change one. The web
//!   app's own key reads a file it names, for a download (W3.6, D-192).
//!   What is removed or overwritten here can be brought back for 35 days,
//!   unless every copy is removed on purpose.
//!
//! What a file is called says nothing about the company or the file
//! ([`Folder`]).

use std::collections::BTreeSet;
use std::time::Duration;

use aws_sdk_s3::Client;
use aws_sdk_s3::config::{
    BehaviorVersion, Credentials, Region, RequestChecksumCalculation, ResponseChecksumValidation,
};
use aws_sdk_s3::error::SdkError;
use aws_sdk_s3::primitives::ByteStream;
use aws_sdk_s3::types::{
    CompletedMultipartUpload, CompletedPart, ObjectLockLegalHold, ObjectLockLegalHoldStatus,
};
use aws_smithy_http_client::tls::{Provider, rustls_provider::CryptoMode};
use bytes::Bytes;
use laravel::config::Section;
use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::stream::{Stream, stream};
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::activity::Logged;
use crate::quarantine::Unchecked;
use crate::signatures;

#[derive(Clone, Section)]
pub struct Storage {
    /// S3-compatible endpoint; empty means AWS itself.
    #[env("STORAGE_ENDPOINT")]
    pub endpoint: Option<String>,

    #[env("STORAGE_REGION", default = "us-east-1")]
    pub region: String,

    #[env("QUARANTINE_BUCKET", default = "recordant-quarantine")]
    pub quarantine_bucket: String,

    #[env("QUARANTINE_ACCESS_KEY_ID")]
    pub quarantine_key: Option<String>,

    #[env("QUARANTINE_SECRET_ACCESS_KEY")]
    pub quarantine_secret: Option<String>,

    #[env("ORIGINALS_BUCKET", default = "recordant-originals")]
    pub originals_bucket: String,

    #[env("ORIGINALS_ACCESS_KEY_ID")]
    pub originals_key: Option<String>,

    #[env("ORIGINALS_SECRET_ACCESS_KEY")]
    pub originals_secret: Option<String>,

    /// The web server's own key: it reads a file it is asked for by name and
    /// does nothing else there (W3.6, D-192).
    #[env("ORIGINALS_READ_ACCESS_KEY_ID")]
    pub originals_read_key: Option<String>,

    #[env("ORIGINALS_READ_SECRET_ACCESS_KEY")]
    pub originals_read_secret: Option<String>,

    /// What is made of an Original file and can be made again (W9.5).
    #[env("DERIVED_BUCKET", default = "recordant-derived")]
    pub derived_bucket: String,

    /// The web server's reads one by its name; the worker's adds and removes
    /// them. Neither may do the other's.
    #[env("DERIVED_ACCESS_KEY_ID")]
    pub derived_key: Option<String>,

    #[env("DERIVED_SECRET_ACCESS_KEY")]
    pub derived_secret: Option<String>,

    /// Fingerprints of each company's Activity log, which nobody can change
    /// or remove (W5.2, D-197).
    #[env("DIGESTS_BUCKET", default = "recordant-digests")]
    pub digests_bucket: String,

    /// The web server's: it adds and lists them, and nothing else.
    #[env("DIGESTS_ACCESS_KEY_ID")]
    pub digests_key: Option<String>,

    #[env("DIGESTS_SECRET_ACCESS_KEY")]
    pub digests_secret: Option<String>,

    /// The copy of our Security log (W5.5, D-198).
    #[env("SECURITY_BUCKET", default = "recordant-security")]
    pub security_bucket: String,

    /// The web server's: it adds to the copy, and nothing else.
    #[env("SECURITY_ACCESS_KEY_ID")]
    pub security_key: Option<String>,

    #[env("SECURITY_SECRET_ACCESS_KEY")]
    pub security_secret: Option<String>,

    /// What was permanently deleted (W7.4, D-199).
    #[env("LEDGER_BUCKET", default = "recordant-ledger")]
    pub ledger_bucket: String,

    /// The web server's: it adds to the ledger and lists it, and nothing else.
    #[env("LEDGER_ACCESS_KEY_ID")]
    pub ledger_key: Option<String>,

    #[env("LEDGER_SECRET_ACCESS_KEY")]
    pub ledger_secret: Option<String>,

    /// The exports a company's admins made (W9.6, D-212), for 7 days.
    #[env("EXPORTS_BUCKET", default = "recordant-exports")]
    pub exports_bucket: String,

    /// The web server's adds an export and reads one by its name; the
    /// worker's removes them. Neither may do the other's.
    #[env("EXPORTS_ACCESS_KEY_ID")]
    pub exports_key: Option<String>,

    #[env("EXPORTS_SECRET_ACCESS_KEY")]
    pub exports_secret: Option<String>,

    /// Mail to companies' addresses, as the mail service puts it there
    /// (W10.4, D-256).
    #[env("SCAN_MAIL_BUCKET", default = "recordant-mail")]
    pub mail_bucket: String,

    /// What the names of the messages in it begin with.
    #[env("SCAN_MAIL_PREFIX", default = "arrived/")]
    pub mail_prefix: String,

    /// The worker's alone: it lists, reads and removes messages.
    #[env("SCAN_MAIL_ACCESS_KEY_ID")]
    pub mail_key: Option<String>,

    #[env("SCAN_MAIL_SECRET_ACCESS_KEY")]
    pub mail_secret: Option<String>,

    /// Size of each uploaded part in MiB (S3's minimum is 5).
    #[env("UPLOAD_PART_MIB", default = 8)]
    pub part_mib: i64,

    /// Largest file accepted, in MiB: 1 GB (D-045).
    #[env("UPLOAD_MAX_MIB", default = 1024)]
    pub max_mib: i64,
}

/// How long a signed part URL stays valid.
pub const PART_URL_LIFETIME: Duration = Duration::from_secs(15 * 60);

const MIB: i64 = 1024 * 1024;

impl Storage {
    pub fn part_size(&self) -> i64 {
        self.part_mib.max(5) * MIB
    }

    pub fn max_size(&self) -> i64 {
        self.max_mib * MIB
    }

    /// The same, as people say it.
    pub fn max_size_said(&self) -> String {
        if self.max_mib % 1024 == 0 {
            format!("{} GB", self.max_mib / 1024)
        } else {
            format!("{} MB", self.max_mib)
        }
    }

    /// Where the signed part addresses point, as the browser names it: the
    /// one place besides the app a page may send to (Q6, D-170).
    pub fn upload_origin(&self) -> String {
        match self.endpoint.as_deref().filter(|e| !e.is_empty()) {
            Some(endpoint) => {
                let after_scheme = endpoint.find("://").map_or(0, |at| at + 3);
                let end = endpoint[after_scheme..]
                    .find('/')
                    .map_or(endpoint.len(), |at| after_scheme + at);
                endpoint[..end].to_owned()
            }
            None => format!(
                "https://{}.s3.{}.amazonaws.com",
                self.quarantine_bucket, self.region
            ),
        }
    }

    pub fn quarantine(&self) -> laravel::Result<Client> {
        self.client(
            "quarantine",
            self.quarantine_key.as_deref(),
            self.quarantine_secret.as_deref(),
        )
    }

    /// Only the worker's environment has this key.
    pub fn originals(&self) -> laravel::Result<Client> {
        self.client(
            "originals",
            self.originals_key.as_deref(),
            self.originals_secret.as_deref(),
        )
    }

    /// Client for the originals bucket that can only read a file by its name.
    ///
    /// # Errors
    ///
    /// Returns an error when this process has no such keys.
    pub fn originals_reader(&self) -> laravel::Result<Client> {
        self.client(
            "originals reading",
            self.originals_read_key.as_deref(),
            self.originals_read_secret.as_deref(),
        )
    }

    /// Client for the bucket of Derived files (W9.5).
    ///
    /// # Errors
    ///
    /// Returns an error when this process has no such keys.
    pub fn derived(&self) -> laravel::Result<Client> {
        self.client(
            "derived files",
            self.derived_key.as_deref(),
            self.derived_secret.as_deref(),
        )
    }

    /// Client for the bucket of the Activity log's digests (W5.2).
    ///
    /// # Errors
    ///
    /// Returns an error when this process has no such keys.
    pub fn digests(&self) -> laravel::Result<Client> {
        self.client(
            "digests",
            self.digests_key.as_deref(),
            self.digests_secret.as_deref(),
        )
    }

    /// Client for the copy of our Security log (W5.5).
    ///
    /// # Errors
    ///
    /// Returns an error when this process has no such keys.
    pub fn security(&self) -> laravel::Result<Client> {
        self.client(
            "security",
            self.security_key.as_deref(),
            self.security_secret.as_deref(),
        )
    }

    /// Client for the ledger of permanent deletes (W7.4).
    ///
    /// # Errors
    ///
    /// Returns an error when this process has no such keys.
    pub fn ledger(&self) -> laravel::Result<Client> {
        self.client(
            "ledger",
            self.ledger_key.as_deref(),
            self.ledger_secret.as_deref(),
        )
    }

    /// Client for the exports that companies make (W9.6).
    ///
    /// # Errors
    ///
    /// Returns an error when this process has no such keys.
    pub fn exports(&self) -> laravel::Result<Client> {
        self.client(
            "exports",
            self.exports_key.as_deref(),
            self.exports_secret.as_deref(),
        )
    }

    /// Client for the mail that arrived (W10.4).
    ///
    /// # Errors
    ///
    /// Returns an error when this process has no such keys.
    pub fn arrived(&self) -> laravel::Result<Client> {
        self.client(
            "mail",
            self.mail_key.as_deref(),
            self.mail_secret.as_deref(),
        )
    }

    /// Client that reads Original files, with whichever of the two keys this
    /// server has.
    ///
    /// # Errors
    ///
    /// Returns an error when this process has neither.
    pub fn originals_to_read(&self) -> laravel::Result<Client> {
        self.originals().or_else(|_| self.originals_reader())
    }

    fn client(
        &self,
        name: &str,
        key: Option<&str>,
        secret: Option<&str>,
    ) -> laravel::Result<Client> {
        let (Some(key), Some(secret)) = (
            key.filter(|k| !k.is_empty()),
            secret.filter(|s| !s.is_empty()),
        ) else {
            return Err(laravel::Error::msg(format!(
                "this process has no {name} storage keys"
            )));
        };

        let mut config = aws_sdk_s3::Config::builder()
            .behavior_version(BehaviorVersion::latest())
            .http_client(
                aws_smithy_http_client::Builder::new()
                    .tls_provider(Provider::Rustls(CryptoMode::Ring))
                    .build_https(),
            )
            .region(Region::new(self.region.clone()))
            .credentials_provider(Credentials::new(key, secret, None, None, "recordant"))
            // Browsers PUT the parts; don't make them send checksum headers.
            .request_checksum_calculation(RequestChecksumCalculation::WhenRequired)
            .response_checksum_validation(ResponseChecksumValidation::WhenRequired);

        if let Some(endpoint) = self.endpoint.as_deref().filter(|e| !e.is_empty()) {
            config = config.endpoint_url(endpoint).force_path_style(true);
        }

        Ok(Client::from_conf(config.build()))
    }
}

/// Remove every file of `bucket` whose name starts with `prefix`, from a
/// bucket that keeps nothing of what is removed.
async fn empty(client: &Client, bucket: &str, prefix: &str) -> laravel::Result<()> {
    loop {
        // Always from the start: what was on a page is gone after it.
        let page = client
            .list_objects_v2()
            .bucket(bucket)
            .prefix(prefix)
            .send()
            .await
            .map_err(s3_error)?;
        for key in page.contents().iter().filter_map(|file| file.key()) {
            client
                .delete_object()
                .bucket(bucket)
                .key(key)
                .send()
                .await
                .map_err(s3_error)?;
        }
        if page.is_truncated() != Some(true) {
            return Ok(());
        }
    }
}

/// Every name there is under `prefix` in a bucket with versions, once each,
/// also of what was removed.
async fn names_ever(
    client: &Client,
    bucket: &str,
    prefix: &str,
) -> laravel::Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    let (mut key, mut version) = (None, None);
    loop {
        let page = client
            .list_object_versions()
            .bucket(bucket)
            .prefix(prefix)
            .set_key_marker(key)
            .set_version_id_marker(version)
            .send()
            .await
            .map_err(s3_error)?;
        let files = page.versions().iter().filter_map(|v| v.key());
        let marks = page.delete_markers().iter().filter_map(|m| m.key());
        names.extend(files.chain(marks).map(ToOwned::to_owned));
        if page.is_truncated() != Some(true) {
            return Ok(names);
        }
        key = page.next_key_marker().map(ToOwned::to_owned);
        version = page.next_version_id_marker().map(ToOwned::to_owned);
    }
}

/// A company's own folder in every bucket: a random name, made with the
/// company and kept only in our database (D-188). Everything a job stores,
/// removes or looks through for a company is inside it, and the database
/// refuses a row that names a file anywhere else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder(String);

impl Folder {
    /// The folder of `company`, inside its transaction.
    ///
    /// # Errors
    ///
    /// Returns the database's error, or one when there is no such company.
    pub async fn of(tx: &mut Transaction<'_>, company: Ulid) -> laravel::Result<Self> {
        let folder: Option<String> = db::query!(
            tx,
            "SELECT storage_folder FROM companies WHERE id = {company}"
        )
        .scalar()
        .await?;
        folder
            .map(Self)
            .ok_or_else(|| laravel::Error::msg("this company has no folder in storage"))
    }

    /// A name for a file on its way in, in quarantine.
    #[must_use]
    pub fn new_upload(&self) -> String {
        format!("{}/{}", self.0, str::random(32))
    }

    /// A new name for an export (W9.6).
    #[must_use]
    pub fn new_export(&self) -> String {
        format!("{}/{}.zip", self.0, str::ulid())
    }

    /// A name for a file of `document`: one of its own, so removing one
    /// Version's file can never touch another's.
    #[must_use]
    pub fn new_file(&self, document: Ulid) -> String {
        format!("{}{}", self.of_document(document), str::random(32))
    }

    /// What the names of all files of `document` start with, so that they can
    /// be found when it is erased, those of Versions deleted before it too.
    /// Not its id, which holds the time it was made.
    #[must_use]
    pub fn of_document(&self, document: Ulid) -> String {
        let hash = hex::encode(Sha256::digest(format!("{}/{document}", self.0)));
        format!("{}/{}/", self.0, &hash[..32])
    }

    /// What the names of all the company's files start with.
    #[must_use]
    pub fn prefix(&self) -> String {
        format!("{}/", self.0)
    }

    /// Whether `key` names a file of this company.
    #[must_use]
    pub fn holds(&self, key: &str) -> bool {
        key.strip_prefix(&self.0)
            .is_some_and(|rest| rest.starts_with('/'))
    }
}

/// Where a company's files are kept for as long as a row names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    Originals,
    Derived,
}

/// A file found in storage.
#[derive(Debug)]
pub struct Found {
    pub key: String,
    pub since: Timestamp,
}

/// Proof that a Version's Original file is in the originals bucket ("object
/// before row", D-075, D-149). Only [`Storage::put_original`] makes one, after
/// the bucket has taken the file, and [`crate::versions::add`] will not record
/// a Version without it: a row can never name a file that was never stored.
#[derive(Debug)]
pub struct Stored {
    key: String,
    sha256: String,
    size: i64,
    media_type: &'static str,
    marks: Marks,
}

/// What stays known of a file for good, besides its kind and content.
#[derive(Clone, Copy, Debug, Default)]
pub struct Marks {
    /// Whether the PDF holds a digital signature (W2.11, D-159); `None` for
    /// any other kind of file.
    pub digitally_signed: Option<bool>,
    /// Whether a signed PDF is as it was signed (W14.9, D-227).
    pub signature: Option<signatures::State>,
    /// Why it was let in without being checked completely (W3.3, D-193);
    /// `None` for one the scanner found clean.
    pub unchecked: Option<Unchecked>,
}

impl Marks {
    /// Those of a file the scanner found clean.
    #[must_use]
    pub const fn clean(digitally_signed: Option<bool>) -> Self {
        Self {
            digitally_signed,
            signature: None,
            unchecked: None,
        }
    }
}

impl Stored {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    pub const fn size(&self) -> i64 {
        self.size
    }

    pub const fn media_type(&self) -> &'static str {
        self.media_type
    }

    pub const fn marks(&self) -> Marks {
        self.marks
    }

    /// For the tests' `stored` helper, which records Versions without a
    /// storage server; a Semgrep rule keeps it in tests.
    #[doc(hidden)]
    pub(crate) const fn minted_for_tests(
        key: String,
        sha256: String,
        size: i64,
        media_type: &'static str,
        marks: Marks,
    ) -> Self {
        Self {
            key,
            sha256,
            size,
            media_type,
            marks,
        }
    }
}

impl Storage {
    /// Put a Version's Original file in the originals bucket, under a new
    /// name in the company's folder. The hash, size,
    /// media type and marks are the worker's own, read from the file
    /// itself.
    ///
    /// # Errors
    ///
    /// Returns the storage error: no receipt, so no Version.
    pub async fn put_original(
        &self,
        (folder, document): (&Folder, Ulid),
        file: &std::path::Path,
        sha256: String,
        size: i64,
        media_type: &'static str,
        marks: Marks,
    ) -> laravel::Result<Stored> {
        let key = folder.new_file(document);
        self.originals()?
            .put_object()
            .bucket(&self.originals_bucket)
            .key(&key)
            .content_type(media_type)
            .body(ByteStream::from_path(file).await.map_err(s3_error)?)
            .send()
            .await
            .map_err(s3_error)?;
        Ok(Stored {
            key,
            sha256,
            size,
            media_type,
            marks,
        })
    }

    /// The receipt for another Version of what is stored at `key` (W3.8,
    /// D-070), which the caller read from a row of the same company with this
    /// hash. None when it is not there or not of this size: then the file is
    /// stored as if it were the first.
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn use_again(
        &self,
        key: &str,
        sha256: String,
        size: i64,
        media_type: &'static str,
        marks: Marks,
    ) -> laravel::Result<Option<Stored>> {
        let there = self
            .originals()?
            .head_object()
            .bucket(&self.originals_bucket)
            .key(key)
            .send()
            .await;
        match there {
            Ok(file) => Ok((file.content_length() == Some(size)).then(|| Stored {
                key: key.to_owned(),
                sha256,
                size,
                media_type,
                marks,
            })),
            Err(error) if error.as_service_error().is_some_and(|e| e.is_not_found()) => Ok(None),
            Err(error) => Err(s3_error(error)),
        }
    }

    /// Check that a Version's Original file is still in the documents
    /// bucket. The scan asks once its rows are written and their file is
    /// held ([`crate::versions::add`]), so that no Version is ever recorded
    /// without its file (D-075).
    ///
    /// # Errors
    ///
    /// Returns the storage error, such as when it is gone: the scan rolls
    /// back and is tried again, which puts the file back.
    pub async fn still_there(&self, stored: &Stored) -> laravel::Result<()> {
        self.originals()?
            .head_object()
            .bucket(&self.originals_bucket)
            .key(&stored.key)
            .send()
            .await
            .map_err(s3_error)?;
        Ok(())
    }

    /// A Version's Original file from the originals bucket; none when it is
    /// not there. For the export of a company's records (W7.3).
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn original(&self, key: &str) -> laravel::Result<Option<ByteStream>> {
        let answer = self
            .originals_to_read()?
            .get_object()
            .bucket(&self.originals_bucket)
            .key(key)
            .send()
            .await;
        match answer {
            Ok(object) => Ok(Some(object.body)),
            Err(SdkError::ServiceError(error)) if error.err().is_no_such_key() => Ok(None),
            Err(error) => Err(s3_error(error)),
        }
    }

    /// An Original file, opened for someone who downloads it. Nothing of it
    /// goes out before [`Opened::give`] has the receipt of its log entry.
    ///
    /// # Errors
    ///
    /// Returns the storage error, also when the file is not there.
    pub async fn open_original(&self, key: &str) -> laravel::Result<Opened> {
        let object = self
            .originals_reader()?
            .get_object()
            .bucket(&self.originals_bucket)
            .key(key)
            .send()
            .await
            .map_err(s3_error)?;
        Ok(Opened(object.body))
    }

    /// A file in quarantine, for its check.
    ///
    /// # Errors
    ///
    /// Returns the storage error, also when the file is not there.
    pub async fn quarantined(&self, key: &str) -> laravel::Result<ByteStream> {
        let object = self
            .quarantine()?
            .get_object()
            .bucket(&self.quarantine_bucket)
            .key(key)
            .send()
            .await
            .map_err(s3_error)?;
        Ok(object.body)
    }

    /// Remove a file from quarantine; one already gone is not an error. Only
    /// the worker's key may.
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn drop_quarantined(&self, key: &str) -> laravel::Result<()> {
        self.quarantine()?
            .delete_object()
            .bucket(&self.quarantine_bucket)
            .key(key)
            .send()
            .await
            .map_err(s3_error)?;
        Ok(())
    }

    /// The names of the messages that arrived (W10.4).
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn arrived_mail(&self) -> laravel::Result<Vec<String>> {
        let mail = self.arrived()?;
        let (mut keys, mut from) = (Vec::new(), None);
        loop {
            let page = mail
                .list_objects_v2()
                .bucket(&self.mail_bucket)
                .prefix(&self.mail_prefix)
                .set_continuation_token(from)
                .send()
                .await
                .map_err(s3_error)?;
            keys.extend(
                page.contents()
                    .iter()
                    .filter_map(|file| file.key().map(ToOwned::to_owned)),
            );
            from = page.next_continuation_token().map(ToOwned::to_owned);
            if from.is_none() {
                return Ok(keys);
            }
        }
    }

    /// A message as it arrived; none when it is not there. The mail service
    /// takes none of more than 40 MB.
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn mail(&self, key: &str) -> laravel::Result<Option<Vec<u8>>> {
        let sent = self
            .arrived()?
            .get_object()
            .bucket(&self.mail_bucket)
            .key(key)
            .send()
            .await;
        match sent {
            Ok(object) => {
                let read = object.body.collect().await.map_err(s3_error)?;
                Ok(Some(read.to_vec()))
            }
            Err(SdkError::ServiceError(error)) if error.err().is_no_such_key() => Ok(None),
            Err(error) => Err(s3_error(error)),
        }
    }

    /// Remove a message; one already gone is not an error.
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn drop_mail(&self, key: &str) -> laravel::Result<()> {
        self.arrived()?
            .delete_object()
            .bucket(&self.mail_bucket)
            .key(key)
            .send()
            .await
            .map_err(s3_error)?;
        Ok(())
    }

    /// Keep a file made of an Original file of `document`, and return its
    /// name. Its row in `derived_files` comes after it.
    ///
    /// # Errors
    ///
    /// Returns the disk's or the storage error.
    pub async fn put_derived(
        &self,
        (folder, document): (&Folder, Ulid),
        file: &std::path::Path,
        media_type: &str,
    ) -> laravel::Result<String> {
        let key = folder.new_file(document);
        self.derived()?
            .put_object()
            .bucket(&self.derived_bucket)
            .key(&key)
            .content_type(media_type)
            .body(ByteStream::from_path(file).await.map_err(s3_error)?)
            .send()
            .await
            .map_err(s3_error)?;
        Ok(key)
    }

    /// A Derived file, for the worker that makes something else of it (W14.7);
    /// none when it is not there.
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn derived_file(&self, key: &str) -> laravel::Result<Option<ByteStream>> {
        let answer = self
            .derived()?
            .get_object()
            .bucket(&self.derived_bucket)
            .key(key)
            .send()
            .await;
        match answer {
            Ok(object) => Ok(Some(object.body)),
            Err(SdkError::ServiceError(error)) if error.err().is_no_such_key() => Ok(None),
            Err(error) => Err(s3_error(error)),
        }
    }

    /// Open a Derived file for someone who may have it. Nothing of it can be
    /// had before the access is logged ([`Opened::give`]).
    ///
    /// # Errors
    ///
    /// Returns the storage error, also when it is not there.
    pub async fn open_derived(&self, key: &str) -> laravel::Result<Opened> {
        let object = self
            .derived()?
            .get_object()
            .bucket(&self.derived_bucket)
            .key(key)
            .send()
            .await
            .map_err(s3_error)?;
        Ok(Opened(object.body))
    }

    /// Remove every Derived file whose name starts with `prefix`, which may
    /// be a whole name. The bucket keeps none of them.
    ///
    /// # Errors
    ///
    /// Returns the storage error; what is left is found by the next attempt.
    pub async fn drop_derived(&self, prefix: &str) -> laravel::Result<()> {
        empty(&self.derived()?, &self.derived_bucket, prefix).await
    }

    /// Start writing an export at `key` (W9.6).
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn start_export(&self, key: &str) -> laravel::Result<Writing> {
        let client = self.exports()?;
        let begun = client
            .create_multipart_upload()
            .bucket(&self.exports_bucket)
            .key(key)
            .content_type("application/zip")
            .send()
            .await
            .map_err(s3_error)?;
        Ok(Writing {
            upload: begun
                .upload_id()
                .ok_or_else(|| laravel::Error::msg("storage gave the upload no id"))?
                .to_owned(),
            client,
            bucket: self.exports_bucket.clone(),
            key: key.to_owned(),
            parts: Vec::new(),
            size: 0,
        })
    }

    /// The export at `key` from byte `start` on, for the admin who asked for
    /// it. Nothing of it goes out before [`Opened::give`] has the receipt.
    ///
    /// # Errors
    ///
    /// Returns the storage error, also when it is not there.
    pub async fn open_export(&self, key: &str, start: i64) -> laravel::Result<Opened> {
        let object = self
            .exports()?
            .get_object()
            .bucket(&self.exports_bucket)
            .key(key)
            .set_range((start > 0).then(|| format!("bytes={start}-")))
            .send()
            .await
            .map_err(s3_error)?;
        Ok(Opened(object.body))
    }

    /// Remove an export; one already gone is not an error. Only the worker's
    /// key may.
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn drop_export(&self, key: &str) -> laravel::Result<()> {
        self.exports()?
            .delete_object()
            .bucket(&self.exports_bucket)
            .key(key)
            .send()
            .await
            .map_err(s3_error)?;
        Ok(())
    }

    /// Remove every export of a company that has left (W7.3).
    ///
    /// # Errors
    ///
    /// Returns the storage error; what is left is found by the next attempt.
    pub async fn empty_exports(&self, folder: &Folder) -> laravel::Result<()> {
        empty(&self.exports()?, &self.exports_bucket, &folder.prefix()).await
    }

    /// Remove whatever of a company is still in quarantine, when it has left
    /// (W7.3).
    ///
    /// # Errors
    ///
    /// Returns the storage error; what is left is found by the next attempt.
    pub async fn empty_quarantine(&self, folder: &Folder) -> laravel::Result<()> {
        empty(
            &self.quarantine()?,
            &self.quarantine_bucket,
            &folder.prefix(),
        )
        .await
    }

    /// Drop the parts of an upload nobody finished; none left is not an
    /// error.
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn drop_parts(&self, key: &str, upload: &str) -> laravel::Result<()> {
        let dropped = self
            .quarantine()?
            .abort_multipart_upload()
            .bucket(&self.quarantine_bucket)
            .key(key)
            .upload_id(upload)
            .send()
            .await;
        match dropped {
            Err(SdkError::ServiceError(error)) if error.err().is_no_such_upload() => Ok(()),
            dropped => dropped.map(|_| ()).map_err(s3_error),
        }
    }

    /// Remove a file from the originals bucket; one already gone is not an
    /// error. It can be brought back for 35 days (D-098c). Only the jobs
    /// that follow a permanent delete and sweep up do this, once no Version
    /// names the file (row before object, D-075).
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn remove(&self, key: &str) -> laravel::Result<()> {
        self.originals()?
            .delete_object()
            .bucket(&self.originals_bucket)
            .key(key)
            .send()
            .await
            .map_err(s3_error)?;
        Ok(())
    }

    /// Remove every stored copy of what is named `prefix` or starts with it,
    /// for good: the files, those removed or overwritten before, and the
    /// marks removal leaves (D-188).
    ///
    /// # Errors
    ///
    /// Returns the storage error; what is left is found by the next attempt.
    pub async fn remove_every_copy(&self, prefix: &str) -> laravel::Result<()> {
        self.remove_copies(prefix, false).await
    }

    /// The same for all of a company that has left (W7.3), also what a legal
    /// hold keeps: the records it was about are gone (D-235).
    ///
    /// # Errors
    ///
    /// Returns the storage error; what is left is found by the next attempt.
    pub async fn empty_originals(&self, folder: &Folder) -> laravel::Result<()> {
        self.remove_copies(&folder.prefix(), true).await
    }

    async fn remove_copies(&self, prefix: &str, held_too: bool) -> laravel::Result<()> {
        let client = self.originals()?;
        loop {
            // Always from the start: what was on a page is gone after it.
            let page = client
                .list_object_versions()
                .bucket(&self.originals_bucket)
                .prefix(prefix)
                .send()
                .await
                .map_err(s3_error)?;
            let files = page
                .versions()
                .iter()
                .map(|v| (v.key(), v.version_id(), held_too));
            let marks = page
                .delete_markers()
                .iter()
                .map(|m| (m.key(), m.version_id(), false));
            let mut found = false;
            for (key, version, lift) in files.chain(marks) {
                found = true;
                if lift {
                    self.set_hold(&client, key, version, false).await?;
                }
                client
                    .delete_object()
                    .bucket(&self.originals_bucket)
                    .set_key(key.map(ToOwned::to_owned))
                    .set_version_id(version.map(ToOwned::to_owned))
                    .send()
                    .await
                    .map_err(s3_error)?;
            }
            if !found {
                return Ok(());
            }
        }
    }

    /// Have storage refuse to remove any copy of the Original file at `key`,
    /// or let it again (W11.2, D-235). Only the worker's key may. One that is
    /// not there is an error when it is to be held.
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn hold(&self, key: &str, held: bool) -> laravel::Result<()> {
        let client = self.originals()?;
        let page = client
            .list_object_versions()
            .bucket(&self.originals_bucket)
            .prefix(key)
            .send()
            .await
            .map_err(s3_error)?;
        // Every copy, also one that was removed and can still be brought back.
        let copies: Vec<_> = page
            .versions()
            .iter()
            .filter(|copy| copy.key() == Some(key))
            .collect();
        if copies.is_empty() && held {
            return Err(laravel::Error::msg("a file to hold is not in storage"));
        }
        for copy in copies {
            self.set_hold(&client, copy.key(), copy.version_id(), held)
                .await?;
        }
        Ok(())
    }

    async fn set_hold(
        &self,
        client: &Client,
        key: Option<&str>,
        version: Option<&str>,
        held: bool,
    ) -> laravel::Result<()> {
        let status = if held {
            ObjectLockLegalHoldStatus::On
        } else {
            ObjectLockLegalHoldStatus::Off
        };
        client
            .put_object_legal_hold()
            .bucket(&self.originals_bucket)
            .set_key(key.map(ToOwned::to_owned))
            .set_version_id(version.map(ToOwned::to_owned))
            .legal_hold(ObjectLockLegalHold::builder().status(status).build())
            .send()
            .await
            .map_err(s3_error)?;
        Ok(())
    }

    /// The name of everything stored under `prefix`, once each, also of what
    /// was removed and can still be brought back.
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn every_name(&self, prefix: &str) -> laravel::Result<BTreeSet<String>> {
        names_ever(&self.originals()?, &self.originals_bucket, prefix).await
    }

    /// The same for the Activity log's digests, also of one that someone
    /// tried to remove (W5.2).
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn every_digest(&self, prefix: &str) -> laravel::Result<BTreeSet<String>> {
        names_ever(&self.digests()?, &self.digests_bucket, prefix).await
    }

    /// The same of the ledger of permanent deletes (W7.4).
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn every_deletion(&self, prefix: &str) -> laravel::Result<BTreeSet<String>> {
        names_ever(&self.ledger()?, &self.ledger_bucket, prefix).await
    }

    /// One page of the files in `folder` that are kept `there`, and where the
    /// next one starts; none when this was the last.
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn files_in(
        &self,
        folder: &Folder,
        there: Kept,
        from: Option<String>,
    ) -> laravel::Result<(Vec<Found>, Option<String>)> {
        let (client, bucket) = match there {
            Kept::Originals => (self.originals()?, &self.originals_bucket),
            Kept::Derived => (self.derived()?, &self.derived_bucket),
        };
        let page = client
            .list_objects_v2()
            .bucket(bucket)
            .prefix(folder.prefix())
            .set_continuation_token(from)
            .send()
            .await
            .map_err(s3_error)?;
        let files = page
            .contents()
            .iter()
            .map(|file| {
                let (Some(key), Some(since)) = (file.key(), file.last_modified()) else {
                    return Err(laravel::Error::msg(
                        "storage listed a file without its name or time",
                    ));
                };
                Ok(Found {
                    key: key.to_owned(),
                    since: Timestamp::from_second(since.secs())?,
                })
            })
            .collect::<laravel::Result<_>>()?;
        Ok((files, page.next_continuation_token().map(ToOwned::to_owned)))
    }
}

/// How large a part is best after `sent` others: 16 MiB at first and 256 MiB
/// from the 4,000th on.
const fn best_part(sent: usize) -> usize {
    let doubled = sent / 1000;
    16 << (20 + if doubled < 4 { doubled } else { 4 })
}

/// An export on its way into storage, in parts (W9.6). It is there once
/// [`Writing::done`] says so, and never before.
#[must_use = "an export that is not finished must be given up"]
pub struct Writing {
    client: Client,
    bucket: String,
    key: String,
    upload: String,
    parts: Vec<CompletedPart>,
    size: i64,
}

impl Writing {
    /// How large the next part is best. S3 takes 10,000 of them, so they grow
    /// with the export: it holds 1.8 TB, and a small one takes little memory.
    #[must_use]
    pub fn next_part(&self) -> usize {
        best_part(self.parts.len())
    }

    /// Add the next part.
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn part(&mut self, bytes: Vec<u8>) -> laravel::Result<()> {
        let number = i32::try_from(self.parts.len() + 1)?;
        self.size += i64::try_from(bytes.len())?;
        let sent = self
            .client
            .upload_part()
            .bucket(&self.bucket)
            .key(&self.key)
            .upload_id(&self.upload)
            .part_number(number)
            .body(bytes.into())
            .send()
            .await
            .map_err(s3_error)?;
        self.parts.push(
            CompletedPart::builder()
                .part_number(number)
                .set_e_tag(sent.e_tag().map(ToOwned::to_owned))
                .build(),
        );
        Ok(())
    }

    /// Finish it, and give its size.
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn done(self) -> laravel::Result<i64> {
        self.client
            .complete_multipart_upload()
            .bucket(&self.bucket)
            .key(&self.key)
            .upload_id(&self.upload)
            .multipart_upload(
                CompletedMultipartUpload::builder()
                    .set_parts(Some(self.parts))
                    .build(),
            )
            .send()
            .await
            .map_err(s3_error)?;
        Ok(self.size)
    }

    /// Give it up: what was sent goes. Storage does so itself after 7 days.
    pub async fn give_up(self) {
        let gone = self
            .client
            .abort_multipart_upload()
            .bucket(&self.bucket)
            .key(&self.key)
            .upload_id(&self.upload)
            .send()
            .await;
        if let Err(error) = gone {
            laravel::report(s3_error(error));
        }
    }
}

/// A stored file that waits to be given out (W3.6).
pub struct Opened(ByteStream);

impl Opened {
    /// Its content, piece by piece: no file is held in memory. Takes the
    /// proof that the access is in the Activity log ("no log, no access",
    /// D-060).
    pub fn give(mut self, _logged: Logged) -> impl Stream<Item = laravel::Result<Bytes>> + Send {
        stream! {
            while let Some(piece) = self.0.next().await {
                yield piece.map_err(s3_error);
            }
        }
    }
}

/// Turn an AWS SDK error into a framework error with the service's message.
pub fn s3_error(error: impl std::error::Error + Send + Sync + 'static) -> laravel::Error {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(inner) = source {
        message = format!("{message}: {inner}");
        source = inner.source();
    }
    laravel::Error::msg(format!("storage: {message}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// S3 takes 10,000 parts, so an export may be 1.8 TB.
    #[test]
    fn the_parts_of_an_export_grow_with_it() {
        let mib = |sent| best_part(sent) >> 20;
        let sizes = [0, 999, 1000, 1999, 2000, 3000, 4000, 9999].map(mib);
        assert_eq!(sizes, [16, 16, 32, 32, 64, 128, 256, 256]);
        assert!((0..10_000).map(mib).sum::<usize>() > 1_700_000);
    }
}

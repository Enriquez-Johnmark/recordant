//! Two buckets with two sets of keys (D-122 criteria 1 and 2).
//!
//! * Quarantine: the web app may create multipart uploads and sign part URLs
//!   for the browser; the worker may read and delete. Nothing here is trusted.
//! * Documents: only the worker has these keys. The web app's environment
//!   leaves them empty, so a compromised web process cannot write clean files.

use std::time::Duration;

use aws_sdk_s3::Client;
use aws_sdk_s3::config::{
    BehaviorVersion, Credentials, Region, RequestChecksumCalculation, ResponseChecksumValidation,
};
use aws_sdk_s3::error::SdkError;
use aws_sdk_s3::primitives::ByteStream;
use aws_smithy_http_client::tls::{Provider, rustls_provider::CryptoMode};
use laravel::config::Section;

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

    #[env("DOCUMENTS_BUCKET", default = "recordant-documents")]
    pub documents_bucket: String,

    #[env("DOCUMENTS_ACCESS_KEY_ID")]
    pub documents_key: Option<String>,

    #[env("DOCUMENTS_SECRET_ACCESS_KEY")]
    pub documents_secret: Option<String>,

    /// Size of each uploaded part in MiB (S3's minimum is 5).
    #[env("UPLOAD_PART_MIB", default = 8)]
    pub part_mib: i64,

    /// Largest file accepted, in MiB.
    #[env("UPLOAD_MAX_MIB", default = 2048)]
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

    /// Only the worker's environment has these keys.
    pub fn documents(&self) -> laravel::Result<Client> {
        self.client(
            "documents",
            self.documents_key.as_deref(),
            self.documents_secret.as_deref(),
        )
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

/// Proof that a Version's Original file is in the documents bucket ("object
/// before row", D-075, D-149). Only [`Storage::put_original`] makes one, after
/// the bucket has taken the file, and [`crate::versions::add`] will not record
/// a Version without it: a row can never name a file that was never stored.
#[derive(Debug)]
pub struct Stored {
    key: String,
    sha256: String,
    size: i64,
    media_type: &'static str,
    digitally_signed: Option<bool>,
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

    /// Whether the PDF holds a digital signature (W2.11, D-159); `None` for
    /// any other kind of file.
    pub const fn digitally_signed(&self) -> Option<bool> {
        self.digitally_signed
    }

    /// For the tests' `stored` helper, which records Versions without a
    /// storage server; a Semgrep rule keeps it in tests.
    #[doc(hidden)]
    pub(crate) const fn minted_for_tests(
        key: String,
        sha256: String,
        size: i64,
        media_type: &'static str,
        digitally_signed: Option<bool>,
    ) -> Self {
        Self {
            key,
            sha256,
            size,
            media_type,
            digitally_signed,
        }
    }
}

impl Storage {
    /// Put a Version's Original file in the documents bucket. The hash, size,
    /// media type and signature mark are the worker's own, read from the file
    /// itself.
    ///
    /// # Errors
    ///
    /// Returns the storage error: no receipt, so no Version.
    pub async fn put_original(
        &self,
        key: String,
        file: &std::path::Path,
        sha256: String,
        size: i64,
        media_type: &'static str,
        digitally_signed: Option<bool>,
    ) -> laravel::Result<Stored> {
        self.documents()?
            .put_object()
            .bucket(&self.documents_bucket)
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
            digitally_signed,
        })
    }

    /// Check that a Version's Original file is still in the documents
    /// bucket. The scan asks once its rows are written and their file is
    /// held ([`crate::versions::add`]): until W3.1 gives every file a key of
    /// its own, the same file captured twice shares one, and a permanent
    /// delete of the other may have removed it since it was put there
    /// (W2.10, D-155).
    ///
    /// # Errors
    ///
    /// Returns the storage error, such as when it is gone: the scan rolls
    /// back and is tried again, which puts the file back.
    pub async fn still_there(&self, stored: &Stored) -> laravel::Result<()> {
        self.documents()?
            .head_object()
            .bucket(&self.documents_bucket)
            .key(&stored.key)
            .send()
            .await
            .map_err(s3_error)?;
        Ok(())
    }

    /// A Version's Original file from the documents bucket; none when it is
    /// not there. For the export of a company's records (W7.3).
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn original(&self, key: &str) -> laravel::Result<Option<ByteStream>> {
        let answer = self
            .documents()?
            .get_object()
            .bucket(&self.documents_bucket)
            .key(key)
            .send()
            .await;
        match answer {
            Ok(object) => Ok(Some(object.body)),
            Err(SdkError::ServiceError(error)) if error.err().is_no_such_key() => Ok(None),
            Err(error) => Err(s3_error(error)),
        }
    }

    /// Remove a file from the documents bucket; one already gone is not an
    /// error. Only the job that follows a permanent delete does this, once
    /// no Version names the file (row before object, D-075).
    ///
    /// # Errors
    ///
    /// Returns the storage error.
    pub async fn remove(&self, key: &str) -> laravel::Result<()> {
        self.documents()?
            .delete_object()
            .bucket(&self.documents_bucket)
            .key(key)
            .send()
            .await
            .map_err(s3_error)?;
        Ok(())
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

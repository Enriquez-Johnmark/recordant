//! A software passkey (W1.6, D-144): it stands in for a phone or a laptop's
//! fingerprint reader. It answers the options our server sends with the same
//! JSON a browser would post back, so the tests go through the real
//! `webauthn-rs` checks: origin, challenge, signature, user verification and
//! the signature counter.

use passkey_authenticator::{Authenticator, MemoryStore, UiHint, UserCheck, UserValidationMethod};
use passkey_client::{Client, DefaultClientData};
use passkey_crypto::AvailableBackend;
use passkey_types::ctap2::{Aaguid, Ctap2Error};
use passkey_types::webauthn::{CredentialCreationOptions, CredentialRequestOptions};
use serde_json::Value;
use webauthn_rs::prelude::Url;

/// The person is there; `verifies` says whether the device also checks
/// who they are (fingerprint, face or PIN) or only that someone touched it.
pub struct Person {
    verifies: bool,
}

#[async_trait::async_trait]
impl UserValidationMethod for Person {
    type PasskeyItem = passkey_types::Passkey;

    async fn check_user<'a>(
        &self,
        _hint: UiHint<'a, Self::PasskeyItem>,
        presence: bool,
        verification: bool,
    ) -> Result<UserCheck, Ctap2Error> {
        Ok(UserCheck {
            presence,
            verification: verification && self.verifies,
        })
    }

    fn is_presence_enabled(&self) -> bool {
        true
    }

    fn is_verification_enabled(&self) -> Option<bool> {
        self.verifies.then_some(true)
    }
}

type SoftwareClient =
    Client<MemoryStore, Person, AvailableBackend, public_suffix::PublicSuffixList, ()>;

/// One device holding passkeys, used from one web address.
pub struct Device {
    client: SoftwareClient,
    origin: Url,
}

impl Device {
    /// A device that checks who the person is, used on the app's own
    /// address (`APP_URL`).
    pub fn new() -> Self {
        Self::with(true)
    }

    /// A device that only checks someone touched it, as a basic security
    /// key does.
    pub fn touch_only() -> Self {
        Self::with(false)
    }

    fn with(verifies: bool) -> Self {
        let mut authenticator = Authenticator::new(
            Aaguid::new_empty(),
            MemoryStore::new(),
            Person { verifies },
            AvailableBackend,
        );
        // Like most security keys, count every signature, so a copied
        // passkey shows up as a counter that went back.
        authenticator.set_make_credentials_with_signature_counter(true);
        Self {
            client: Client::new(authenticator).allows_insecure_localhost(true),
            origin: Url::parse(&laravel::config().app.url).expect("APP_URL is a URL"),
        }
    }

    /// Use the device on `origin` from now on, as on a site pretending to
    /// be ours.
    pub fn go_to(&mut self, origin: &str) {
        self.origin = Url::parse(origin).expect("an origin");
    }

    /// Answer the server's options for a new passkey (`{"publicKey": …}`)
    /// with what the browser would post back.
    pub async fn register(&mut self, options: &Value) -> Value {
        let request: CredentialCreationOptions =
            serde_json::from_value(options.clone()).expect("creation options a browser accepts");
        let created = self
            .client
            .register(&self.origin, request, DefaultClientData)
            .await
            .expect("the device makes a passkey");
        serde_json::to_value(created).expect("a JSON answer")
    }

    /// Answer the server's options for a sign-in (`{"publicKey": …}`).
    pub async fn authenticate(&mut self, options: &Value) -> Value {
        let request: CredentialRequestOptions =
            serde_json::from_value(options.clone()).expect("request options a browser accepts");
        let signed = self
            .client
            .authenticate(&self.origin, request, DefaultClientData)
            .await
            .expect("the device signs in");
        serde_json::to_value(signed).expect("a JSON answer")
    }

    /// Hold the same passkeys as `other`.
    pub fn copy_passkeys_from(&mut self, other: &Device) {
        let theirs = other.client.authenticator().store().clone();
        self.client.authenticator_mut().store_mut().extend(theirs);
    }

    /// Wind every passkey's signature counter back to `to`, as a copy made
    /// earlier would have it.
    pub fn wind_counter_back(&mut self, to: u32) {
        for passkey in self.client.authenticator_mut().store_mut().values_mut() {
            passkey.counter = Some(to);
        }
    }
}

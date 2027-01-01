//! Credentials as providers with a lifecycle (`docs/auth.md`).
//!
//! A [`CredentialProvider`] answers one question — what is the current bearer token? — and
//! owns whatever work that takes. Everything above the transport sees only
//! [`token`](CredentialProvider::token). The first provider is [`StaticProvider`]: a
//! long-lived key in the OS keychain.
//!
//! **No value in this module reaches a log by being formatted.** A [`Token`] prints as
//! redacted, and an [`AuthError`] has nowhere to hold a credential: its variants carry a
//! reference, a status code or a fixed string, never what was read or what was supplied.

use std::fmt;
use std::time::Instant;

use async_trait::async_trait;
pub use secrecy::{ExposeSecret, SecretString};

mod static_key;

pub use static_key::StaticProvider;

/// Vends the bearer token for one credential. One provider may serve several runs at once.
#[async_trait]
pub trait CredentialProvider: Send + Sync {
    /// Returns a currently-valid bearer token, refreshing if needed.
    async fn token(&self) -> Result<Token, AuthError>;

    /// Called when the gateway rejects a token that this provider vended, so the provider
    /// can invalidate its cache and re-acquire once.
    async fn invalidate(&self);
}

/// A bearer token. Its `Debug` prints the value as redacted, and it has no `Display`:
///
/// ```compile_fail,E0277
/// fn show<T: std::fmt::Display>(_: &T) {}
/// fn go(token: &stanchion_core::credential::Token) { show(token); }
/// ```
#[derive(Debug)]
pub struct Token {
    pub value: SecretString,
    /// `None` for a credential that does not say when it lapses, as a static key does not.
    pub expires_at: Option<Instant>,
}

/// The name a long-lived credential is stored under. It is what settings hold in place of
/// the credential (`docs/architecture.md`, "Persistence"), so it is not secret itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CredentialRef(pub String);

/// Why a credential could not be stored, read or deleted. Never carries the credential.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthError {
    /// Nothing is stored under this reference.
    NotFound(CredentialRef),
    /// The credential cannot be sent as a bearer token. Says what is wrong with it, in a
    /// fixed string, and not what it was.
    Malformed(&'static str),
    /// The keychain refused, with the `OSStatus` it gave.
    Keychain(i32),
    /// The provider stopped before it answered.
    Interrupted,
}

impl fmt::Display for AuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AuthError::NotFound(reference) => write!(
                f,
                "no credential is stored under \"{}\"",
                crate::consent::render::escape_inline(reference.0.as_bytes())
            ),
            AuthError::Malformed(what) => write!(f, "the credential {what}"),
            AuthError::Keychain(status) => write!(f, "the keychain refused (OSStatus {status})"),
            AuthError::Interrupted => f.write_str("the credential provider stopped"),
        }
    }
}

impl std::error::Error for AuthError {}

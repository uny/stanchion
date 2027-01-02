//! The `static` provider: a long-lived key, kept in the OS keychain and nowhere else.

use std::thread;

use async_trait::async_trait;
use futures_channel::oneshot;
use secrecy::{ExposeSecret, SecretString};
use security_framework::passwords::{
    delete_generic_password, generic_password, set_generic_password, PasswordOptions,
};
use zeroize::Zeroize;

use super::{AuthError, CredentialProvider, CredentialRef, Token};

/// The keychain service every stanchion credential is filed under; the account within it is
/// the [`CredentialRef`].
const SERVICE: &str = "dev.stanchion.credential";

/// `errSecItemNotFound`.
const ITEM_NOT_FOUND: i32 = -25300;

/// A long-lived key under one [`CredentialRef`].
///
/// It keeps no copy of the key: every [`token`](CredentialProvider::token) reads the
/// keychain, so a replaced or deleted key takes effect on the next request and the key is in
/// memory only while a request needs it. That leaves
/// [`invalidate`](CredentialProvider::invalidate) nothing to drop.
///
/// Storing and deleting are this provider's own, and not on the trait, because no other
/// provider is given its credential by the user. Whoever calls [`store`](Self::store) is
/// writing core-owned state (`docs/architecture.md`) and owes the consent that takes.
#[derive(Clone, Debug)]
pub struct StaticProvider {
    service: &'static str,
    reference: CredentialRef,
}

impl StaticProvider {
    pub fn new(reference: CredentialRef) -> Self {
        StaticProvider {
            service: SERVICE,
            reference,
        }
    }

    /// Stores `key`, replacing what was there. Refuses one that could not be sent, so that a
    /// newline picked up while pasting is reported here and not on the first request.
    pub async fn store(&self, key: SecretString) -> Result<(), AuthError> {
        check(key.expose_secret())?;
        self.keychain(move |service, account| {
            set_generic_password(service, account, key.expose_secret().as_bytes())
        })
        .await
    }

    /// Deletes the key. [`AuthError::NotFound`] if there was none.
    pub async fn delete(&self) -> Result<(), AuthError> {
        self.keychain(delete_generic_password).await
    }

    /// Runs one keychain call on a thread of its own: the call blocks, and for as long as the
    /// user takes when the keychain is locked and macOS asks for its password.
    async fn keychain<T: Send + 'static>(
        &self,
        call: impl FnOnce(&str, &str) -> Result<T, security_framework::base::Error> + Send + 'static,
    ) -> Result<T, AuthError> {
        let (tx, rx) = oneshot::channel();
        let StaticProvider { service, reference } = self.clone();
        thread::Builder::new()
            .name("keychain".into())
            .spawn(move || {
                let result = call(service, &reference.0).map_err(|e| match e.code() {
                    ITEM_NOT_FOUND => AuthError::NotFound(reference),
                    status => AuthError::Keychain(status),
                });
                // The caller may have gone away; a result nobody waits for is dropped.
                let _ = tx.send(result);
            })
            .map_err(|_| AuthError::Interrupted)?;
        rx.await.map_err(|_| AuthError::Interrupted)?
    }
}

#[async_trait]
impl CredentialProvider for StaticProvider {
    async fn token(&self) -> Result<Token, AuthError> {
        let value = self
            .keychain(|service, account| {
                generic_password(PasswordOptions::new_generic_password(service, account))
                    .map(secret)
            })
            .await??;
        Ok(Token {
            value,
            expires_at: None,
        })
    }

    async fn invalidate(&self) {}
}

/// The stored bytes as a secret. `FromUtf8Error` holds the bytes and prints them, so it is
/// taken apart here and not passed on.
fn secret(bytes: Vec<u8>) -> Result<SecretString, AuthError> {
    let value = match String::from_utf8(bytes) {
        Ok(value) => SecretString::from(value),
        Err(e) => {
            e.into_bytes().zeroize();
            return Err(AuthError::Malformed("is not text"));
        }
    };
    check(value.expose_secret())?;
    Ok(value)
}

/// Whether `key` can follow `Bearer ` in a header: visible ASCII, with no whitespace.
fn check(key: &str) -> Result<(), AuthError> {
    if key.is_empty() {
        Err(AuthError::Malformed("is empty"))
    } else if !key.bytes().all(|b| b.is_ascii_graphic()) {
        Err(AuthError::Malformed(
            "contains whitespace or a character that is not ASCII",
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    /// Not [`SERVICE`]: no test reads, writes or deletes an item the application made.
    const TEST_SERVICE: &str = "dev.stanchion.credential.test";

    const KEY: &str = "sk-example-first";

    /// A provider over the real keychain, under an account no other test or run has, whose
    /// item is deleted by exact name when it goes.
    struct Scratch(StaticProvider);

    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            Scratch(StaticProvider {
                service: TEST_SERVICE,
                reference: CredentialRef(format!("{}-{nanos}-{n}", std::process::id())),
            })
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = delete_generic_password(TEST_SERVICE, &self.0.reference.0);
        }
    }

    async fn read(provider: &dyn CredentialProvider) -> Result<String, AuthError> {
        let token = provider.token().await?;
        assert!(token.expires_at.is_none());
        Ok(token.value.expose_secret().to_owned())
    }

    #[tokio::test]
    async fn a_key_is_stored_replaced_read_and_deleted() {
        let scratch = Scratch::new();
        let provider = &scratch.0;
        let missing = Err(AuthError::NotFound(provider.reference.clone()));

        assert_eq!(read(provider).await, missing);
        provider.store(KEY.into()).await.unwrap();
        assert_eq!(read(provider).await.unwrap(), KEY);

        // A replacement is seen by a provider that already vended the old key.
        provider.store("sk-example-second".into()).await.unwrap();
        provider.invalidate().await;
        assert_eq!(read(provider).await.unwrap(), "sk-example-second");

        provider.delete().await.unwrap();
        assert_eq!(read(provider).await, missing);
        assert_eq!(provider.delete().await.map(|()| String::new()), missing);
    }

    #[tokio::test]
    async fn two_references_do_not_share_a_key() {
        let (a, b) = (Scratch::new(), Scratch::new());
        a.0.store(KEY.into()).await.unwrap();
        b.0.store("sk-example-other".into()).await.unwrap();
        a.0.delete().await.unwrap();
        assert_eq!(read(&b.0).await.unwrap(), "sk-example-other");
    }

    /// An empty account is a name like any other to the keychain, and not a wildcard: were it
    /// one, a blank reference would send another gateway's key.
    #[tokio::test]
    async fn an_empty_reference_matches_no_other_key() {
        let scratch = Scratch::new();
        scratch.0.store(KEY.into()).await.unwrap();
        let blank = StaticProvider {
            service: TEST_SERVICE,
            reference: CredentialRef(String::new()),
        };
        let missing = AuthError::NotFound(blank.reference.clone());
        assert_eq!(read(&blank).await, Err(missing.clone()));
        assert_eq!(blank.delete().await, Err(missing));
        assert_eq!(read(&scratch.0).await.unwrap(), KEY);
    }

    #[tokio::test]
    async fn formatting_a_token_does_not_produce_its_value() {
        let scratch = Scratch::new();
        scratch.0.store(KEY.into()).await.unwrap();
        let token = scratch.0.token().await.unwrap();
        assert_eq!(token.value.expose_secret(), KEY);

        for printed in [
            format!("{token:?}"),
            format!("{token:#?}"),
            format!("{:?}", token.value),
            format!("{:?}", scratch.0),
        ] {
            assert!(!printed.contains(KEY), "{printed}");
        }
        assert!(format!("{token:?}").contains("REDACTED"));
    }

    #[tokio::test]
    async fn a_key_that_cannot_be_sent_is_refused_without_being_quoted() {
        let scratch = Scratch::new();
        for bad in ["", "sk-example\n", "sk-example bad", "sk-example-é"] {
            let error = scratch.0.store(bad.into()).await.unwrap_err();
            assert!(matches!(error, AuthError::Malformed(_)), "{bad:?}");
            let printed = format!("{error} {error:?}");
            assert!(!printed.contains("sk-example"), "{printed}");
        }
        assert!(matches!(
            scratch.0.token().await,
            Err(AuthError::NotFound(_))
        ));
    }

    /// An item another program wrote, or damaged, in the bytes `FromUtf8Error` would print.
    #[tokio::test]
    async fn stored_bytes_that_are_not_text_are_not_quoted() {
        let scratch = Scratch::new();
        let bytes = [b"sk-example".as_slice(), &[0xff]].concat();
        set_generic_password(TEST_SERVICE, &scratch.0.reference.0, &bytes).unwrap();

        let error = scratch.0.token().await.unwrap_err();
        assert_eq!(error, AuthError::Malformed("is not text"));
        let printed = format!("{error} {error:?}");
        assert!(!printed.contains("sk-example"), "{printed}");
        // `sk-` as a byte list, the form `Debug` would give it.
        assert!(!printed.contains("115, 107, 45"), "{printed}");
    }
}

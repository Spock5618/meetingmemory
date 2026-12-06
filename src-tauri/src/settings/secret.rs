//! Secret storage abstraction.
//!
//! API keys live in the operating system keychain, never in SQLite. Tests use
//! [`MemorySecretStore`]; production uses [`KeyringSecretStore`]. Errors carry
//! no secret value and are mapped to a stable command code by the settings
//! layer.

use std::collections::BTreeMap;
use std::sync::Mutex;

/// Service name used for every MeetingMemory credential.
pub const SECRET_SERVICE: &str = "io.github.spock5618.meetingmemory";
/// Account name of the ASR API key.
pub const ASR_API_KEY_ACCOUNT: &str = "asr_api_key";

/// Error returned when a secret store cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecretStoreError;

impl std::fmt::Display for SecretStoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("the operating system secret store is unavailable")
    }
}

impl std::error::Error for SecretStoreError {}

/// Read/write/delete secrets by service and account.
///
/// Implementations must never log values. `get` returns `None` for a missing
/// entry and an error only when the store itself cannot be accessed.
pub trait SecretStore: Send + Sync {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, SecretStoreError>;
    fn set(&self, service: &str, account: &str, value: &str) -> Result<(), SecretStoreError>;
    fn delete(&self, service: &str, account: &str) -> Result<(), SecretStoreError>;
}

/// Operating-system keychain backed by the `keyring` crate.
pub struct KeyringSecretStore;

impl KeyringSecretStore {
    pub fn new() -> Self {
        Self
    }
}

impl Default for KeyringSecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretStore for KeyringSecretStore {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, SecretStoreError> {
        let entry = keyring::Entry::new(service, account).map_err(|_| SecretStoreError)?;
        match entry.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(SecretStoreError),
        }
    }

    fn set(&self, service: &str, account: &str, value: &str) -> Result<(), SecretStoreError> {
        let entry = keyring::Entry::new(service, account).map_err(|_| SecretStoreError)?;
        entry.set_password(value).map_err(|_| SecretStoreError)
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), SecretStoreError> {
        let entry = keyring::Entry::new(service, account).map_err(|_| SecretStoreError)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(SecretStoreError),
        }
    }
}

/// In-memory secret store for tests. It never touches the OS keychain.
#[derive(Default)]
pub struct MemorySecretStore {
    values: Mutex<BTreeMap<(String, String), String>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Preload a value, used by tests and by env fallback simulations.
    pub fn insert(&self, service: &str, account: &str, value: &str) {
        if let Ok(mut values) = self.values.lock() {
            values.insert(
                (service.to_string(), account.to_string()),
                value.to_string(),
            );
        }
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, SecretStoreError> {
        let values = self.values.lock().map_err(|_| SecretStoreError)?;
        Ok(values
            .get(&(service.to_string(), account.to_string()))
            .cloned())
    }

    fn set(&self, service: &str, account: &str, value: &str) -> Result<(), SecretStoreError> {
        let mut values = self.values.lock().map_err(|_| SecretStoreError)?;
        values.insert(
            (service.to_string(), account.to_string()),
            value.to_string(),
        );
        Ok(())
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), SecretStoreError> {
        let mut values = self.values.lock().map_err(|_| SecretStoreError)?;
        values.remove(&(service.to_string(), account.to_string()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_round_trips_and_deletes() {
        let store = MemorySecretStore::new();
        assert_eq!(store.get("svc", "account").expect("get"), None);
        store.set("svc", "account", "secret").expect("set");
        assert_eq!(
            store.get("svc", "account").expect("get"),
            Some("secret".to_string())
        );
        store.delete("svc", "account").expect("delete");
        assert_eq!(store.get("svc", "account").expect("get"), None);
        store.delete("svc", "account").expect("idempotent delete");
    }
}

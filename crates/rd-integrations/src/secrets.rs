//! Secrets live in the OS keyring, never in config files (BLUEPRINT 10.5, 11.4).

use std::collections::HashMap;
use std::sync::Mutex;

use crate::IntegrationError;

const SERVICE: &str = "RustyDeck";

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>, IntegrationError>;
    fn set(&self, key: &str, value: &str) -> Result<(), IntegrationError>;
    fn delete(&self, key: &str) -> Result<(), IntegrationError>;
}

/// Windows Credential Manager through the `keyring` crate. Keys look like `integrations.ha.token`.
#[derive(Debug, Default, Clone, Copy)]
pub struct KeyringStore;

impl KeyringStore {
    fn entry(key: &str) -> Result<keyring::Entry, IntegrationError> {
        keyring::Entry::new(SERVICE, key).map_err(|e| IntegrationError::Secret(e.to_string()))
    }
}

impl SecretStore for KeyringStore {
    fn get(&self, key: &str) -> Result<Option<String>, IntegrationError> {
        match Self::entry(key)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(IntegrationError::Secret(e.to_string())),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), IntegrationError> {
        Self::entry(key)?
            .set_password(value)
            .map_err(|e| IntegrationError::Secret(e.to_string()))
    }

    fn delete(&self, key: &str) -> Result<(), IntegrationError> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(IntegrationError::Secret(e.to_string())),
        }
    }
}

/// In-memory store for tests and demo mode.
#[derive(Debug, Default)]
pub struct MemoryStore(Mutex<HashMap<String, String>>);

impl MemoryStore {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, key: &str) -> Result<Option<String>, IntegrationError> {
        Ok(self.lock().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), IntegrationError> {
        self.lock().insert(key.to_owned(), value.to_owned());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), IntegrationError> {
        self.lock().remove(key);
        Ok(())
    }
}

/// Keyring key names used by the integrations.
pub mod keys {
    pub const HA_TOKEN: &str = "integrations.ha.token";
    pub const MQTT_PASSWORD: &str = "integrations.mqtt.password";
    pub const OBS_PASSWORD: &str = "integrations.obs.password";
    pub const CALENDAR_URL_PREFIX: &str = "integrations.calendar.url.";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_roundtrip() {
        let s = MemoryStore::default();
        assert_eq!(s.get("a").unwrap(), None);
        s.set("a", "b").unwrap();
        assert_eq!(s.get("a").unwrap().as_deref(), Some("b"));
        s.delete("a").unwrap();
        assert_eq!(s.get("a").unwrap(), None);
    }
}

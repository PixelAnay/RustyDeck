//! Plugin secrets in the Windows Credential Manager. One entry per `plugin/key`, service `RustyDeck plugins`.
//! Other systems use [`crate::bus::MemorySecrets`] until their keyrings are added.

use crate::bus::SecretStore;

const SERVICE: &str = "RustyDeck plugins";

#[derive(Debug, Default)]
pub struct KeyringSecrets;

fn entry(plugin: &str, key: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, &format!("{plugin}/{key}")).map_err(|e| e.to_string())
}

impl SecretStore for KeyringSecrets {
    fn get(&self, plugin: &str, key: &str) -> Option<String> {
        match entry(plugin, key).ok()?.get_password() {
            Ok(v) => Some(v),
            Err(keyring::Error::NoEntry) => None,
            Err(e) => {
                tracing::warn!(plugin, key, error = %e, "cannot read a secret from the keyring");
                None
            }
        }
    }

    fn set(&self, plugin: &str, key: &str, value: &str) -> Result<(), String> {
        entry(plugin, key)?
            .set_password(value)
            .map_err(|e| e.to_string())
    }

    fn delete(&self, plugin: &str, key: &str) -> Result<(), String> {
        match entry(plugin, key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

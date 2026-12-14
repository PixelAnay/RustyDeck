//! Trusted device keys. The phone's key is read over adb (only the adb shell can read it), so presenting it proves
//! the caller is the `RustyDeck` app and not another app using the tunnel. Only SHA-256 hashes are kept.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use sha2::{Digest, Sha256};

/// A device key is 256 random bits as 64 lowercase hex characters (`PinStore.deviceKey`).
pub fn valid_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn hash(key: &str) -> [u8; 32] {
    Sha256::digest(key.as_bytes()).into()
}

/// Serial to key hash. Cheap to share behind an `Arc`.
#[derive(Default)]
pub struct DeviceKeys {
    by_serial: Mutex<HashMap<String, [u8; 32]>>,
}

impl DeviceKeys {
    pub fn new() -> Self {
        Self::default()
    }

    /// Trust `key` for `serial`, replacing an earlier key. Returns `false` when the key is malformed.
    pub fn trust(&self, serial: &str, key: &str) -> bool {
        if !valid_key(key) {
            return false;
        }
        self.by_serial
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(serial.to_owned(), hash(key));
        true
    }

    pub fn revoke(&self, serial: &str) {
        self.by_serial
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(serial);
    }

    pub fn len(&self) -> usize {
        self.by_serial
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Does `candidate` match any trusted key? Visits every entry and compares hashes without stopping early.
    pub fn verify(&self, candidate: &str) -> bool {
        if !valid_key(candidate) {
            return false;
        }
        let want = hash(candidate);
        let map = self
            .by_serial
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut hit = 0_u8;
        for known in map.values() {
            let mut diff = 0_u8;
            for (a, b) in known.iter().zip(want.iter()) {
                diff |= a ^ b;
            }
            hit |= u8::from(diff == 0);
        }
        hit == 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    #[test]
    fn trust_verify_revoke() {
        let k = DeviceKeys::new();
        assert!(!k.verify(K));
        assert!(k.trust("a", K));
        assert!(k.verify(K));
        assert!(!k.verify(&K.replace('0', "1")));
        k.revoke("a");
        assert!(!k.verify(K));
    }

    #[test]
    fn rejects_malformed_keys() {
        let k = DeviceKeys::new();
        assert!(!k.trust("a", "short"));
        assert!(!k.trust("a", &K.to_uppercase()));
        assert!(k.is_empty());
    }
}

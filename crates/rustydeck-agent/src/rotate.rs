//! Certificate rotation with USB re-pin (BLUEPRINT M5.7, section 10.4).
//!
//! The agent has one TLS leaf, shared by the USB and Wi-Fi listeners (`usb-cert.pem`, `usb-key.pem`). Rotation
//! makes a new pair, writes it, and pushes the new SHA-256 pin to every phone that is connected over adb.
//!
//! Order matters: [`rotate_files`] first, [`repin_online`] next, then the listeners are restarted so they load the
//! new pair. A phone that was unplugged keeps the old pin until it is plugged in again; the device loop pushes the
//! current pin on every link, so it heals itself. Phones that only know the agent over Wi-Fi hold the old pin and
//! cannot verify the new certificate: they must pair again (the editor says so before it rotates).
//!
//! Nothing here touches the network except `adb`, and nothing logs a key.

use std::path::Path;

use rd_adb::AdbClient;

use crate::usb::{push_pin, ProvisionError, UsbError, UsbIdentity};

/// Result of writing a new certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rotation {
    /// Pin of the previous certificate, `None` when there was none or it was unreadable.
    pub old_fingerprint: Option<String>,
    /// Pin of the new certificate (64 lowercase hex characters).
    pub new_fingerprint: String,
}

/// Result of pushing the new pin to one phone.
#[derive(Debug)]
pub struct RepinResult {
    pub serial: String,
    pub outcome: Result<(), ProvisionError>,
}

/// Replace the stored certificate and key in `dir` with a freshly generated pair.
///
/// The new key is written before the new certificate, so a crash never leaves a certificate without its key.
pub fn rotate_files(dir: &Path) -> Result<Rotation, UsbError> {
    let old_fingerprint = UsbIdentity::load_or_create(dir)
        .ok()
        .map(|id| id.fingerprint().to_owned());
    let fresh = UsbIdentity::generate()?;
    fresh.save(dir)?;
    tracing::info!("certificate rotated; listeners must be restarted to use it");
    Ok(Rotation {
        old_fingerprint,
        new_fingerprint: fresh.fingerprint().to_owned(),
    })
}

/// Push `fingerprint` to each serial in turn. One failing phone does not stop the others.
pub async fn repin_all(adb: &AdbClient, serials: &[String], fingerprint: &str) -> Vec<RepinResult> {
    let mut out = Vec::with_capacity(serials.len());
    for serial in serials {
        let outcome = push_pin(adb, serial, fingerprint).await;
        if let Err(e) = &outcome {
            tracing::warn!(%serial, "could not re-pin the phone: {e}");
        }
        out.push(RepinResult {
            serial: serial.clone(),
            outcome,
        });
    }
    out
}

/// Re-pin every phone adb reports as ready.
pub async fn repin_online(adb: &AdbClient, fingerprint: &str) -> Vec<RepinResult> {
    let serials: Vec<String> = match adb.devices().await {
        Ok(list) => list
            .into_iter()
            .filter(|d| d.state.is_ready())
            .map(|d| d.serial)
            .collect(),
        Err(e) => {
            tracing::warn!("cannot list adb devices for re-pin: {e}");
            Vec::new()
        }
    };
    repin_all(adb, &serials, fingerprint).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_changes_the_pin_and_the_new_pair_loads() {
        let dir = tempfile::tempdir().unwrap();
        let first = UsbIdentity::load_or_create(dir.path()).unwrap();
        let r = rotate_files(dir.path()).unwrap();
        assert_eq!(r.old_fingerprint.as_deref(), Some(first.fingerprint()));
        assert_ne!(r.new_fingerprint, first.fingerprint());
        assert_eq!(r.new_fingerprint.len(), 64);
        let loaded = UsbIdentity::load_or_create(dir.path()).unwrap();
        assert_eq!(loaded.fingerprint(), r.new_fingerprint);
    }

    #[test]
    fn rotation_without_a_stored_pair_still_works() {
        let dir = tempfile::tempdir().unwrap();
        let r = rotate_files(dir.path()).unwrap();
        // load_or_create inside rotate_files made one first, so an old pin is reported.
        assert!(r.old_fingerprint.is_some());
        assert_ne!(Some(r.new_fingerprint.clone()), r.old_fingerprint);
    }

    #[tokio::test]
    async fn a_bad_pin_is_refused_per_phone_without_calling_adb() {
        let adb = AdbClient::new("127.0.0.1:1");
        let res = repin_all(&adb, &["a".to_owned(), "b".to_owned()], "nothex").await;
        assert_eq!(res.len(), 2);
        assert!(res
            .iter()
            .all(|r| matches!(r.outcome, Err(ProvisionError::BadPin))));
    }
}

//! Key exchange with the phone over adb (BLUEPRINT 8.2). The app's `UsbKeyProvider` is guarded by
//! `android.permission.DUMP`, which only the adb shell holds.

use std::time::Duration;

use rd_adb::{AdbClient, AdbError};

use super::keys::valid_key;

/// Android package that owns the key provider.
pub const APP_PACKAGE: &str = "com.projectfuel.rustydeck";
const KEY_URI: &str = "content://com.projectfuel.rustydeck.key/key";
const PIN_URI: &str = "content://com.projectfuel.rustydeck.key/pin";
const SHELL_TIMEOUT: Duration = Duration::from_secs(8);
const OUTPUT_CAP: usize = 4096;

#[derive(Debug, thiserror::Error)]
pub enum ProvisionError {
    #[error("adb: {0}")]
    Adb(#[from] AdbError),
    /// The provider answered with no row or an error: the app is not installed or not ready.
    #[error("the RustyDeck app is not installed on the phone")]
    NotInstalled,
    #[error("the key provider answered with an unexpected reply")]
    BadReply,
    #[error("the provider belongs to another package")]
    WrongPackage,
    #[error("pin must be 64 lowercase hex characters")]
    BadPin,
}

/// Value of `name=` in an Android `content query` row (`Row: 0 package=a.b, key=ab12, pin=NULL`).
fn column<'a>(row: &'a str, name: &str) -> Option<&'a str> {
    let after_row = row.split_once(' ').map_or(row, |(_, r)| r);
    let after_index = after_row.split_once(' ').map_or(after_row, |(_, r)| r);
    after_index
        .split(", ")
        .find_map(|part| part.trim().strip_prefix(name)?.strip_prefix('='))
        .map(str::trim)
}

/// Parse the output of the key query. The provider must report our package name, and the key must be well formed.
pub fn parse_key_reply(text: &str) -> Result<String, ProvisionError> {
    let row = text
        .lines()
        .find(|l| l.starts_with("Row:"))
        .ok_or(ProvisionError::NotInstalled)?;
    if column(row, "package") != Some(APP_PACKAGE) {
        return Err(ProvisionError::WrongPackage);
    }
    match column(row, "key") {
        Some(k) if valid_key(k) => Ok(k.to_owned()),
        _ => Err(ProvisionError::BadReply),
    }
}

/// Read the phone's device key (`content query` over adb).
pub async fn read_device_key(adb: &AdbClient, serial: &str) -> Result<String, ProvisionError> {
    let out = adb
        .shell(
            serial,
            &["content", "query", "--uri", KEY_URI],
            SHELL_TIMEOUT,
            OUTPUT_CAP,
        )
        .await?;
    parse_key_reply(&out.text)
}

/// Write the agent's certificate fingerprint to the phone (`content insert` over adb). The phone pins it for
/// `wss://127.0.0.1:<port>/ws`.
pub async fn push_pin(
    adb: &AdbClient,
    serial: &str,
    fingerprint: &str,
) -> Result<(), ProvisionError> {
    if !valid_key(fingerprint) {
        return Err(ProvisionError::BadPin);
    }
    let bind = format!("pin:s:{fingerprint}");
    let out = adb
        .shell(
            serial,
            &["content", "insert", "--uri", PIN_URI, "--bind", &bind],
            SHELL_TIMEOUT,
            OUTPUT_CAP,
        )
        .await?;
    // `content` prints a stack trace and no exit code over the v1 shell service.
    if out.text.contains("Exception") || out.text.contains("Error:") {
        return Err(ProvisionError::NotInstalled);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    #[test]
    fn parses_a_row() {
        let t = format!("Row: 0 package={APP_PACKAGE}, key={K}, pin=NULL\n");
        assert_eq!(parse_key_reply(&t).unwrap(), K);
    }

    #[test]
    fn refuses_foreign_package_and_bad_key() {
        let t = format!("Row: 0 package=evil.app, key={K}, pin=NULL");
        assert!(matches!(
            parse_key_reply(&t),
            Err(ProvisionError::WrongPackage)
        ));
        let t = format!("Row: 0 package={APP_PACKAGE}, key=zz, pin=NULL");
        assert!(matches!(parse_key_reply(&t), Err(ProvisionError::BadReply)));
        assert!(matches!(
            parse_key_reply("No result found.\n"),
            Err(ProvisionError::NotInstalled)
        ));
    }
}

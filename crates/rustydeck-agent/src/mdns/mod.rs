//! LAN discovery: advertises `_rustydeck._tcp` while the Wi-Fi listener runs (BLUEPRINT 8.3, TODO M5.4).
//!
//! The record carries only what a phone needs to find the computer and recognise it: the instance name (the
//! computer name), the listener port, the protocol version `v=1` and `fp=`, the first 16 hex characters of the
//! certificate fingerprint. It never carries the pairing code, a token or the full fingerprint: finding the
//! computer is not a way to pair with it, and the phone still verifies the whole pin during pairing.

use mdns_sd::{ServiceDaemon, ServiceInfo};
use tokio_util::sync::CancellationToken;

/// DNS-SD service type.
pub const SERVICE_TYPE: &str = "_rustydeck._tcp.local.";
/// TXT `v` value: the discovery record layout.
pub const RECORD_VERSION: &str = "1";
/// Hex characters of the fingerprint put into `fp`.
pub const FP_LEN: usize = 16;
/// A DNS label holds at most 63 bytes.
const LABEL_MAX: usize = 63;

#[derive(Debug, thiserror::Error)]
pub enum MdnsError {
    #[error("mDNS: {0}")]
    Daemon(#[from] mdns_sd::Error),
}

/// What is advertised, before it is handed to the mDNS library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// Instance name shown to the phone: the computer name.
    pub instance: String,
    /// Host name for the address records, ending in `.local.`.
    pub host: String,
    pub port: u16,
    pub txt: Vec<(String, String)>,
}

fn truncate_bytes(s: &str, max: usize) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if out.len() + c.len_utf8() > max {
            break;
        }
        out.push(c);
    }
    out
}

/// Build the record for `computer` (its name), the lowercase hex `fingerprint` and the listener `port`.
pub fn build_record(computer: &str, fingerprint: &str, port: u16) -> Record {
    let cleaned: String = computer.chars().filter(|c| !c.is_control()).collect();
    let instance = match truncate_bytes(cleaned.trim(), LABEL_MAX) {
        s if s.is_empty() => "RustyDeck".to_owned(),
        s => s,
    };
    let host_label: String = computer
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let host_label = truncate_bytes(host_label.trim_matches('-'), LABEL_MAX);
    let host_label = if host_label.is_empty() {
        "rustydeck".to_owned()
    } else {
        host_label
    };
    let fp: String = fingerprint
        .chars()
        .filter(char::is_ascii_hexdigit)
        .map(|c| c.to_ascii_lowercase())
        .take(FP_LEN)
        .collect();
    Record {
        instance,
        host: format!("{host_label}.local."),
        port,
        txt: vec![
            ("fp".to_owned(), fp),
            ("v".to_owned(), RECORD_VERSION.to_owned()),
        ],
    }
}

impl Record {
    fn to_service_info(&self) -> Result<ServiceInfo, MdnsError> {
        let props: Vec<(&str, &str)> = self
            .txt
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        // An empty address list plus `enable_addr_auto` makes the daemon use the addresses of the computer's
        // interfaces, and follow them when they change.
        Ok(ServiceInfo::new(
            SERVICE_TYPE,
            &self.instance,
            &self.host,
            "",
            self.port,
            &props[..],
        )?
        .enable_addr_auto())
    }
}

/// The name of this computer, for the instance name.
pub fn computer_name() -> String {
    sysinfo::System::host_name().unwrap_or_default()
}

/// Advertise `record` until `cancel` fires, then withdraw it and stop the responder thread. An error (no usable
/// network interface, for instance) goes back to the supervisor, which retries with backoff.
pub async fn advertise(record: Record, cancel: CancellationToken) -> Result<(), MdnsError> {
    let info = record.to_service_info()?;
    let fullname = info.get_fullname().to_owned();
    let daemon = ServiceDaemon::new()?;
    if let Err(e) = daemon.register(info) {
        let _ = daemon.shutdown();
        return Err(e.into());
    }
    tracing::info!(name = %record.instance, port = record.port, "advertising on the local network (mDNS)");
    cancel.cancelled().await;
    // The goodbye packet lets phones drop the entry at once instead of waiting for the TTL.
    if let Err(e) = daemon.unregister(&fullname) {
        tracing::debug!("mDNS unregister failed: {e}");
    }
    if let Err(e) = daemon.shutdown() {
        tracing::debug!("mDNS shutdown failed: {e}");
    }
    tracing::info!("mDNS advertising stopped");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FP: &str = "ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789";

    #[test]
    fn record_has_exactly_fp_and_version() {
        let r = build_record("DESKTOP-1", FP, 47601);
        assert_eq!(r.instance, "DESKTOP-1");
        assert_eq!(r.host, "desktop-1.local.");
        assert_eq!(r.port, 47601);
        assert_eq!(
            r.txt,
            vec![
                ("fp".to_owned(), "abcdef0123456789".to_owned()),
                ("v".to_owned(), "1".to_owned())
            ]
        );
    }

    #[test]
    fn full_fingerprint_never_reaches_the_record() {
        let r = build_record("pc", FP, 1);
        let all = format!("{:?}", r.txt);
        assert!(!all.contains(&FP.to_ascii_lowercase()[..17]));
        assert!(r.txt.iter().all(|(_, v)| v.len() <= FP_LEN));
    }

    #[test]
    fn odd_computer_names_are_made_safe() {
        let r = build_record("  Anay's PC\u{7} ", FP, 1);
        assert_eq!(r.instance, "Anay's PC");
        assert_eq!(r.host, "anay-s-pc.local.");
        let empty = build_record("", FP, 1);
        assert_eq!(empty.instance, "RustyDeck");
        assert_eq!(empty.host, "rustydeck.local.");
        let long = build_record(&"x".repeat(200), FP, 1);
        assert_eq!(long.instance.len(), 63);
        assert_eq!(long.host.len(), 63 + ".local.".len());
        let wide = build_record(&"Ã©".repeat(100), FP, 1);
        assert!(wide.instance.len() <= 63);
        assert_eq!(wide.host, "rustydeck.local.");
    }

    #[test]
    fn short_or_non_hex_fingerprint_is_filtered() {
        let r = build_record("pc", "zz12", 1);
        assert_eq!(r.txt[0].1, "12");
    }

    #[test]
    fn service_info_matches_the_record() {
        let info = build_record("pc", FP, 47601).to_service_info().unwrap();
        assert_eq!(info.get_type(), SERVICE_TYPE);
        assert_eq!(info.get_port(), 47601);
        assert_eq!(info.get_fullname(), "pc._rustydeck._tcp.local.");
        assert_eq!(info.get_property_val_str("fp"), Some("abcdef0123456789"));
        assert_eq!(info.get_property_val_str("v"), Some("1"));
    }

    #[tokio::test]
    async fn advertise_stops_when_cancelled() {
        let cancel = CancellationToken::new();
        let c = cancel.clone();
        let task = tokio::spawn(advertise(build_record("rd-test", FP, 47601), c));
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        // A machine without a usable interface returns an error here; both ends are acceptable.
        if task.is_finished() {
            let _ = task.await.unwrap();
            return;
        }
        cancel.cancel();
        let r = tokio::time::timeout(std::time::Duration::from_secs(5), task)
            .await
            .expect("stops promptly")
            .unwrap();
        assert!(r.is_ok());
    }
}

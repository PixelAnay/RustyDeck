//! The agent's TLS identity for the USB listener (BLUEPRINT 10.4): an ECDSA P-256 self-signed leaf made with
//! `rcgen`, kept under the config dir. The private key is a [`Secret`] and is written readable by the owner only.

use std::io;
use std::path::Path;
use std::sync::Arc;

use rustls::crypto::CryptoProvider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::ServerConfig;
use sha2::{Digest, Sha256};

use super::UsbError;
use crate::secret::Secret;

pub const CERT_FILE: &str = "usb-cert.pem";
pub const KEY_FILE: &str = "usb-key.pem";

/// Certificate, key and the SHA-256 pin of the leaf.
pub struct UsbIdentity {
    cert_der: Vec<u8>,
    key_pem: Secret<String>,
    fingerprint: String,
}

/// The ring crypto provider used by every TLS config in the agent.
#[allow(deprecated)] // the replacement adds post-quantum suites that Android 5 to 9 clients cannot negotiate
pub fn crypto_provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Lowercase hex SHA-256 of a DER certificate: the pin the phone stores.
pub fn fingerprint_of(der: &[u8]) -> String {
    hex(&Sha256::digest(der))
}

impl UsbIdentity {
    /// Load `usb-cert.pem` and `usb-key.pem` from `dir`, or generate and save a new pair. A pair that cannot be
    /// parsed is replaced (the phones are re-pinned over USB on the next connect).
    pub fn load_or_create(dir: &Path) -> Result<Self, UsbError> {
        let cert_path = dir.join(CERT_FILE);
        let key_path = dir.join(KEY_FILE);
        if let (Ok(cert_pem), Ok(key_pem)) = (
            std::fs::read_to_string(&cert_path),
            std::fs::read_to_string(&key_path),
        ) {
            match Self::from_pem(&cert_pem, key_pem) {
                Ok(id) => return Ok(id),
                Err(e) => {
                    tracing::warn!("stored USB certificate is unusable, making a new one: {e}");
                }
            }
        }
        let id = Self::generate()?;
        std::fs::create_dir_all(dir)?;
        // Key first, so a crash never leaves a certificate without its key.
        write_private(&key_path, id.key_pem.expose())?;
        std::fs::write(&cert_path, pem_of(&id.cert_der))?;
        Ok(id)
    }

    /// A fresh identity, not saved.
    pub fn generate() -> Result<Self, UsbError> {
        let key = rcgen::KeyPair::generate().map_err(|e| UsbError::Cert(e.to_string()))?;
        let mut params = rcgen::CertificateParams::new(vec!["localhost".to_owned()])
            .map_err(|e| UsbError::Cert(e.to_string()))?;
        params
            .subject_alt_names
            .push(rcgen::SanType::IpAddress(std::net::IpAddr::from([
                127, 0, 0, 1,
            ])));
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "RustyDeck USB");
        let cert = params
            .self_signed(&key)
            .map_err(|e| UsbError::Cert(e.to_string()))?;
        let der = cert.der().to_vec();
        Ok(Self {
            fingerprint: fingerprint_of(&der),
            cert_der: der,
            key_pem: Secret::new(key.serialize_pem()),
        })
    }

    fn from_pem(cert_pem: &str, key_pem: String) -> Result<Self, UsbError> {
        let cert = CertificateDer::from_pem_slice(cert_pem.as_bytes())
            .map_err(|e| UsbError::Cert(e.to_string()))?;
        let id = Self {
            fingerprint: fingerprint_of(&cert),
            cert_der: cert.to_vec(),
            key_pem: Secret::new(key_pem),
        };
        // Prove the key parses and matches the provider before trusting the pair.
        id.server_config()?;
        Ok(id)
    }

    /// Write this identity to `dir` (key first). Used by certificate rotation.
    pub fn save(&self, dir: &Path) -> Result<(), UsbError> {
        std::fs::create_dir_all(dir)?;
        write_private(&dir.join(KEY_FILE), self.key_pem.expose())?;
        std::fs::write(dir.join(CERT_FILE), pem_of(&self.cert_der))?;
        Ok(())
    }

    /// Lowercase hex SHA-256 of the leaf certificate (64 characters).
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn cert_der(&self) -> &[u8] {
        &self.cert_der
    }

    /// TLS 1.2/1.3 server config speaking HTTP/1.1 only.
    pub fn server_config(&self) -> Result<Arc<ServerConfig>, UsbError> {
        let key = PrivateKeyDer::from_pem_slice(self.key_pem.expose().as_bytes())
            .map_err(|e| UsbError::Cert(e.to_string()))?;
        let mut cfg = ServerConfig::builder_with_provider(crypto_provider())
            .with_safe_default_protocol_versions()
            .map_err(|e| UsbError::Cert(e.to_string()))?
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(self.cert_der.clone())], key)
            .map_err(|e| UsbError::Cert(e.to_string()))?;
        cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(cfg))
    }
}

impl std::fmt::Debug for UsbIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UsbIdentity")
            .field("fingerprint", &self.fingerprint)
            .field("key", &self.key_pem)
            .finish_non_exhaustive()
    }
}

fn pem_of(der: &[u8]) -> String {
    use std::fmt::Write;
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b64 = String::new();
    for chunk in der.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                b64.push(char::from(B64[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                b64.push('=');
            }
        }
    }
    let mut out = String::from("-----BEGIN CERTIFICATE-----\n");
    for line in b64.as_bytes().chunks(64) {
        let _ = writeln!(out, "{}", String::from_utf8_lossy(line));
    }
    out.push_str("-----END CERTIFICATE-----\n");
    out
}

#[cfg(unix)]
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(text.as_bytes())
}

/// On Windows the user profile directory is private to the user.
#[cfg(not(unix))]
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    std::fs::write(path, text)
}

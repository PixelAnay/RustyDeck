use std::cell::RefCell;
use std::collections::HashMap;

use blake2::{Blake2b512, Digest as _};
use ed25519_dalek::{Signer, SigningKey};
use sha2::Sha256;

use super::*;

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64(bytes: &[u8]) -> String {
    let mut s = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                s.push(char::from(B64[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                s.push('=');
            }
        }
    }
    s
}

struct Keys {
    sk: SigningKey,
    id: [u8; 8],
}

impl Keys {
    fn new(seed: u8) -> Self {
        Self {
            sk: SigningKey::from_bytes(&[seed; 32]),
            id: [seed; 8],
        }
    }
    fn public(&self) -> String {
        let mut raw = b"Ed".to_vec();
        raw.extend_from_slice(&self.id);
        raw.extend_from_slice(self.sk.verifying_key().as_bytes());
        b64(&raw)
    }
    /// A prehashed ("ED") minisign signature file, like `minisign -S` writes.
    fn sign(&self, data: &[u8]) -> Vec<u8> {
        let hash = Blake2b512::digest(data);
        let sig = self.sk.sign(&hash).to_bytes();
        let mut raw = b"ED".to_vec();
        raw.extend_from_slice(&self.id);
        raw.extend_from_slice(&sig);
        let comment = "timestamp:1 file:test";
        let mut global = sig.to_vec();
        global.extend_from_slice(comment.as_bytes());
        let gsig = self.sk.sign(&global).to_bytes();
        format!(
            "untrusted comment: signature from minisign secret key\n{}\ntrusted comment: {comment}\n{}\n",
            b64(&raw),
            b64(&gsig)
        )
        .into_bytes()
    }
}

#[derive(Default)]
struct Mock {
    files: RefCell<HashMap<String, Vec<u8>>>,
}

impl Mock {
    fn put(&self, url: &str, body: Vec<u8>) {
        self.files.borrow_mut().insert(url.to_owned(), body);
    }
}

impl Fetcher for Mock {
    fn get(&self, url: &str, max: usize) -> Result<Vec<u8>, UpdateError> {
        let body = self
            .files
            .borrow()
            .get(url)
            .cloned()
            .ok_or_else(|| UpdateError::Fetch(format!("404 {url}")))?;
        if body.len() > max {
            return Err(UpdateError::Fetch("too large".into()));
        }
        Ok(body)
    }
}

const MURL: &str = "https://example.test/latest.json";
const EURL: &str = "https://example.test/agent.exe";

fn hex(b: &[u8]) -> String {
    use std::fmt::Write;
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

/// A mock release server with a manifest for `version` and an exe signed by `keys`.
fn release(keys: &Keys, version: &str, exe: &[u8]) -> Mock {
    let m = Mock::default();
    let manifest = Manifest {
        version: version.to_owned(),
        notes: "notes".into(),
        assets: vec![Asset {
            name: WINDOWS_ASSET.into(),
            url: EURL.into(),
            sha256: hex(&Sha256::digest(exe)),
            size: exe.len() as u64,
        }],
    };
    let body = serde_json::to_vec(&manifest).unwrap();
    m.put(&format!("{MURL}.minisig"), keys.sign(&body));
    m.put(MURL, body);
    m.put(&format!("{EURL}.minisig"), keys.sign(exe));
    m.put(EURL, exe.to_vec());
    m
}

#[test]
fn signature_roundtrip_and_tamper() {
    let k = Keys::new(7);
    let sig = k.sign(b"hello");
    verify_signature(&k.public(), b"hello", &sig).unwrap();
    assert!(verify_signature(&k.public(), b"hellO", &sig).is_err());
    assert!(verify_signature(&Keys::new(8).public(), b"hello", &sig).is_err());
}

#[test]
fn placeholder_key_refuses_everything() {
    let k = Keys::new(7);
    let r = verify_signature(PUBLIC_KEY, b"x", &k.sign(b"x"));
    assert!(matches!(r, Err(UpdateError::NoPublicKey)));
}

#[test]
fn newer_version_is_found_and_same_or_older_is_not() {
    let k = Keys::new(1);
    let m = release(&k, "0.2.0", b"exe");
    let a = check(&m, MURL, &k.public(), "0.1.0").unwrap().unwrap();
    assert_eq!(a.version, "0.2.0");
    assert!(check(&m, MURL, &k.public(), "0.2.0").unwrap().is_none());
    assert!(check(&m, MURL, &k.public(), "0.3.0").unwrap().is_none());
}

#[test]
fn version_ordering() {
    assert!(is_newer("0.10.0", "0.9.9"));
    assert!(is_newer("1.0.0", "1.0.0-rc1"));
    assert!(!is_newer("1.0.0-rc1", "1.0.0"));
    assert!(!is_newer("garbage", "1.0.0"));
    assert!(is_newer("v1.0.1", "1.0.0"));
}

#[test]
fn manifest_with_a_wrong_signature_is_rejected() {
    let k = Keys::new(1);
    let m = release(&Keys::new(2), "0.2.0", b"exe");
    assert!(matches!(
        check(&m, MURL, &k.public(), "0.1.0"),
        Err(UpdateError::Signature(_))
    ));
}

#[test]
fn http_urls_are_refused() {
    let k = Keys::new(1);
    let m = Mock::default();
    assert!(matches!(
        check(&m, "http://example.test/latest.json", &k.public(), "0.1.0"),
        Err(UpdateError::NotHttps(_))
    ));
}

#[test]
fn stage_then_apply_swaps_the_exe() {
    let k = Keys::new(1);
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("rustydeck-agent.exe");
    std::fs::write(&exe, b"old exe").unwrap();
    let m = release(&k, "0.2.0", b"new exe");
    let a = check(&m, MURL, &k.public(), "0.1.0").unwrap().unwrap();
    let staged = download_and_stage(&m, &k.public(), &a, dir.path()).unwrap();
    assert_eq!(staged.version, "0.2.0");

    let relaunch = apply_pending(dir.path(), &exe, "0.1.0").unwrap();
    assert_eq!(relaunch.as_deref(), Some(exe.as_path()));
    assert_eq!(std::fs::read(&exe).unwrap(), b"new exe");
    assert_eq!(
        std::fs::read(dir.path().join("rustydeck-agent.exe.old")).unwrap(),
        b"old exe"
    );
    // Nothing left to apply.
    assert!(apply_pending(dir.path(), &exe, "0.2.0").unwrap().is_none());
    cleanup_old(&exe);
    assert!(!dir.path().join("rustydeck-agent.exe.old").exists());
}

#[test]
fn a_tampered_exe_is_never_staged() {
    let k = Keys::new(1);
    let dir = tempfile::tempdir().unwrap();
    let m = release(&k, "0.2.0", b"new exe");
    let a = check(&m, MURL, &k.public(), "0.1.0").unwrap().unwrap();
    // Same length, different bytes: the hash check fails.
    m.put(EURL, b"new EXE".to_vec());
    assert!(matches!(
        download_and_stage(&m, &k.public(), &a, dir.path()),
        Err(UpdateError::HashMismatch)
    ));
    assert!(!dir.path().join("update").join("staged").exists());
}

#[test]
fn a_bad_exe_signature_is_never_staged() {
    let k = Keys::new(1);
    let dir = tempfile::tempdir().unwrap();
    let m = release(&k, "0.2.0", b"new exe");
    let a = check(&m, MURL, &k.public(), "0.1.0").unwrap().unwrap();
    m.put(&format!("{EURL}.minisig"), Keys::new(9).sign(b"new exe"));
    assert!(matches!(
        download_and_stage(&m, &k.public(), &a, dir.path()),
        Err(UpdateError::Signature(_))
    ));
}

#[test]
fn a_staged_file_changed_on_disk_is_discarded() {
    let k = Keys::new(1);
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("a.exe");
    std::fs::write(&exe, b"old").unwrap();
    let m = release(&k, "0.2.0", b"new exe");
    let a = check(&m, MURL, &k.public(), "0.1.0").unwrap().unwrap();
    download_and_stage(&m, &k.public(), &a, dir.path()).unwrap();
    std::fs::write(dir.path().join("update/staged/agent.exe"), b"evil").unwrap();
    assert!(apply_pending(dir.path(), &exe, "0.1.0").unwrap().is_none());
    assert_eq!(std::fs::read(&exe).unwrap(), b"old");
    assert!(!dir.path().join("update/staged").exists());
}

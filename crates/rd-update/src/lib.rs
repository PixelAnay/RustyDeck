//! Opt-in self-update for the agent (BLUEPRINT M11.2).
//!
//! Flow, all of it triggered by the user (`rustydeck-agent --update`), never in the background:
//! 1. [`check`] downloads the release manifest (`latest.json`) and its minisign signature, verifies the signature
//!    with the public key embedded in the binary ([`PUBLIC_KEY`]), and reports a newer version if there is one.
//! 2. [`download_and_stage`] downloads the agent exe, checks size cap, SHA-256 from the signed manifest and the
//!    exe's own minisign signature, then writes it to `<dir>/update/staged/`.
//! 3. On the next start, [`apply_pending`] swaps the staged exe in (the running exe is renamed to `.old`,
//!    which Windows allows) and returns the path to relaunch.
//!
//! Network access goes through the [`Fetcher`] trait so the agent can plug in its shared client and tests can plug
//! in a mock. A downgrade or a same-version manifest is refused. Only `https://` URLs are accepted.
//!
//! Limit: the update replaces the agent exe only. The panel and editor folders next to it are not swapped.

mod stage;
mod verify;

#[cfg(feature = "http")]
mod http;

use std::path::Path;

use serde::{Deserialize, Serialize};

pub use stage::{apply_pending, cleanup_old, download_and_stage, Staged};
pub use verify::verify_signature;

#[cfg(feature = "http")]
pub use http::UreqFetcher;

/// Minisign public key (the base64 line of `minisign.pub`) that signs releases.
/// PLACEHOLDER: replace with the real key before the first release that has updates. While it is a placeholder every
/// check fails with [`UpdateError::NoPublicKey`], so an unconfigured build can never install anything.
pub const PUBLIC_KEY: &str = "REPLACE_WITH_MINISIGN_PUBLIC_KEY";

/// Where the manifest lives. The signature is at the same URL plus `.minisig`.
pub const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/PixelAnay/RustyDeck/releases/latest/download/latest.json";

/// Name of the agent exe asset for this platform.
pub const WINDOWS_ASSET: &str = "rustydeck-agent-windows-x64.exe";

/// Largest manifest accepted.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
/// Largest agent exe accepted (the budget is 15 MB; this leaves room).
pub const MAX_EXE_BYTES: usize = 40 * 1024 * 1024;
/// Largest signature file accepted.
pub const MAX_SIG_BYTES: usize = 4 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("no update public key is built into this agent")]
    NoPublicKey,
    #[error("download failed: {0}")]
    Fetch(String),
    #[error("signature check failed: {0}")]
    Signature(String),
    #[error("manifest is not valid: {0}")]
    Manifest(String),
    #[error("the downloaded file does not match the signed manifest")]
    HashMismatch,
    #[error("only https URLs are accepted: {0}")]
    NotHttps(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

/// Downloads bytes. Implementations must enforce `max_bytes` and time limits.
pub trait Fetcher {
    fn get(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, UpdateError>;
}

/// One downloadable file listed in the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub url: String,
    /// Lowercase hex SHA-256.
    pub sha256: String,
    pub size: u64,
}

/// The signed release manifest (`latest.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    pub assets: Vec<Asset>,
}

/// A newer release found by [`check`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Available {
    pub version: String,
    pub notes: String,
    pub asset: Asset,
}

/// Compare `a` and `b` as `major.minor.patch[-pre]`. A release is newer than its own pre-release.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    fn parse(v: &str) -> Option<(u64, u64, u64, bool)> {
        let v = v.strip_prefix('v').unwrap_or(v);
        let (core, pre) = match v.split_once(['-', '+']) {
            Some((c, _)) => (c, true),
            None => (v, false),
        };
        let mut it = core.split('.');
        let a = it.next()?.parse().ok()?;
        let b = it.next()?.parse().ok()?;
        let c = it.next()?.parse().ok()?;
        if it.next().is_some() {
            return None;
        }
        Some((a, b, c, !pre))
    }
    match (parse(candidate), parse(current)) {
        (Some(x), Some(y)) => x > y,
        _ => false,
    }
}

pub(crate) fn require_https(url: &str) -> Result<(), UpdateError> {
    if url.starts_with("https://") {
        Ok(())
    } else {
        Err(UpdateError::NotHttps(url.chars().take(80).collect()))
    }
}

/// Fetch and verify the manifest at `manifest_url` against `public_key`; return the update if it is newer than
/// `current`. `Ok(None)` means up to date.
pub fn check(
    fetcher: &dyn Fetcher,
    manifest_url: &str,
    public_key: &str,
    current: &str,
) -> Result<Option<Available>, UpdateError> {
    require_https(manifest_url)?;
    let body = fetcher.get(manifest_url, MAX_MANIFEST_BYTES)?;
    let sig = fetcher.get(&format!("{manifest_url}.minisig"), MAX_SIG_BYTES)?;
    verify_signature(public_key, &body, &sig)?;
    let manifest: Manifest =
        serde_json::from_slice(&body).map_err(|e| UpdateError::Manifest(e.to_string()))?;
    if !is_newer(&manifest.version, current) {
        tracing::info!(current, latest = %manifest.version, "agent is up to date");
        return Ok(None);
    }
    let asset = manifest
        .assets
        .into_iter()
        .find(|a| a.name == WINDOWS_ASSET)
        .ok_or_else(|| UpdateError::Manifest(format!("no asset named {WINDOWS_ASSET}")))?;
    require_https(&asset.url)?;
    if asset.sha256.len() != 64 || !asset.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(UpdateError::Manifest(
            "asset sha256 is not 64 hex characters".into(),
        ));
    }
    if asset.size == 0 || asset.size > MAX_EXE_BYTES as u64 {
        return Err(UpdateError::Manifest("asset size is out of range".into()));
    }
    Ok(Some(Available {
        version: manifest.version,
        notes: manifest.notes,
        asset,
    }))
}

/// Directory used for staging, below the agent's config dir.
pub fn update_dir(config_dir: &Path) -> std::path::PathBuf {
    config_dir.join("update")
}

#[cfg(test)]
mod tests;

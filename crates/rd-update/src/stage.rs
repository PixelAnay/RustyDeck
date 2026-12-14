//! Staging and the swap on restart.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    is_newer, require_https, update_dir, verify_signature, Available, Fetcher, UpdateError,
    MAX_EXE_BYTES, MAX_SIG_BYTES,
};

const STAGED_DIR: &str = "staged";
const STAGED_EXE: &str = "agent.exe";
const STAGED_META: &str = "staged.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Staged {
    pub version: String,
    pub sha256: String,
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Download the exe of `available`, verify it and stage it below `config_dir/update/staged`.
/// Checks, in order: size cap, SHA-256 from the signed manifest, minisign signature of the exe itself.
pub fn download_and_stage(
    fetcher: &dyn Fetcher,
    public_key: &str,
    available: &Available,
    config_dir: &Path,
) -> Result<Staged, UpdateError> {
    require_https(&available.asset.url)?;
    let exe = fetcher.get(&available.asset.url, MAX_EXE_BYTES)?;
    if exe.len() as u64 != available.asset.size {
        return Err(UpdateError::HashMismatch);
    }
    let digest = hex(&Sha256::digest(&exe));
    if !digest.eq_ignore_ascii_case(&available.asset.sha256) {
        return Err(UpdateError::HashMismatch);
    }
    let sig = fetcher.get(&format!("{}.minisig", available.asset.url), MAX_SIG_BYTES)?;
    verify_signature(public_key, &exe, &sig)?;

    let dir = update_dir(config_dir).join(STAGED_DIR);
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    let part = dir.join("agent.exe.part");
    fs::write(&part, &exe)?;
    fs::rename(&part, dir.join(STAGED_EXE))?;
    let staged = Staged {
        version: available.version.clone(),
        sha256: digest,
    };
    let meta = serde_json::to_vec(&staged).map_err(|e| UpdateError::Manifest(e.to_string()))?;
    // The metadata file is written last: its presence means the staging finished.
    fs::write(dir.join(STAGED_META), meta)?;
    tracing::info!(version = %staged.version, "update staged; it installs on the next start");
    Ok(staged)
}

/// Remove the `.old` copy left by an earlier swap. Call it at startup; failure is not an error.
pub fn cleanup_old(exe: &Path) {
    let _ = fs::remove_file(old_path(exe));
}

fn old_path(exe: &Path) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(".old");
    exe.with_file_name(name)
}

/// If a staged update is newer than `current_version`, swap it over `exe` and return `Some(exe)` so the caller can
/// relaunch it. A staged file that fails its hash check, or is not newer, is deleted. `Ok(None)` means nothing to do.
pub fn apply_pending(
    config_dir: &Path,
    exe: &Path,
    current_version: &str,
) -> Result<Option<PathBuf>, UpdateError> {
    let dir = update_dir(config_dir).join(STAGED_DIR);
    let Ok(meta) = fs::read(dir.join(STAGED_META)) else {
        return Ok(None);
    };
    let discard = |why: &str| {
        tracing::warn!("discarding staged update: {why}");
        let _ = fs::remove_dir_all(&dir);
    };
    let Ok(staged) = serde_json::from_slice::<Staged>(&meta) else {
        discard("metadata unreadable");
        return Ok(None);
    };
    let staged_exe = dir.join(STAGED_EXE);
    let Ok(bytes) = fs::read(&staged_exe) else {
        discard("exe missing");
        return Ok(None);
    };
    if !hex(&Sha256::digest(&bytes)).eq_ignore_ascii_case(&staged.sha256) {
        discard("hash changed since staging");
        return Ok(None);
    }
    if !is_newer(&staged.version, current_version) {
        discard("not newer than the running version");
        return Ok(None);
    }

    let old = old_path(exe);
    let _ = fs::remove_file(&old);
    // A running exe cannot be overwritten on Windows but it can be renamed.
    fs::rename(exe, &old)?;
    if let Err(e) = fs::copy(&staged_exe, exe) {
        // Put the old exe back so the agent still starts.
        let _ = fs::remove_file(exe);
        fs::rename(&old, exe)?;
        return Err(e.into());
    }
    let _ = fs::remove_dir_all(&dir);
    tracing::info!(version = %staged.version, "update installed");
    Ok(Some(exe.to_path_buf()))
}

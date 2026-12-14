//! The plugin store (BLUEPRINT 16.3): install from a folder or zip into `.staging`, validate, review, approve by
//! content hash, enable and disable. A changed file disables the plugin until it is approved again.
//!
//! Layout under `root`: `installed/<id>/`, `.staging/`, `state.json`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::PluginError;
use crate::manifest::{safe_relative, Kind, Manifest, Risk, MANIFEST_FILE};

pub const MAX_FILES: usize = 500;
pub const MAX_TOTAL_BYTES: u64 = 20 * 1024 * 1024;
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_ZIP_BYTES: usize = 25 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginState {
    #[serde(default)]
    pub enabled: bool,
    /// Content hash the user approved. Empty until the first approval.
    #[serde(default)]
    pub approved_hash: String,
    #[serde(default)]
    pub settings: BTreeMap<String, Value>,
    /// Why the store turned the plugin off by itself (shown in the editor).
    #[serde(default)]
    pub disabled_reason: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct StateFile {
    #[serde(default)]
    plugins: BTreeMap<String, PluginState>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionReview {
    pub id: String,
    pub action: String,
    pub label: String,
    pub risk: Risk,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingReview {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub label: String,
    pub default: Option<Value>,
}

/// What the user sees before enabling.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub license: String,
    pub description: String,
    pub kind: Option<Kind>,
    pub runs_code: bool,
    /// Plain words about what enabling means.
    pub warnings: Vec<String>,
    pub hosts: Vec<String>,
    pub reads: Vec<String>,
    pub topics: Vec<String>,
    pub actions: Vec<ActionReview>,
    pub settings: Vec<SettingReview>,
    pub secrets: Vec<String>,
    pub widgets: Vec<String>,
    pub hash: String,
    pub enabled: bool,
    pub approved: bool,
    pub disabled_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PermissionDiff {
    pub added_hosts: Vec<String>,
    pub removed_hosts: Vec<String>,
    pub added_reads: Vec<String>,
    pub added_actions: Vec<String>,
    /// The plugin did not run code before and does now.
    pub now_runs_code: bool,
}

impl PermissionDiff {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallOutcome {
    pub id: String,
    pub updated: bool,
    pub review: Review,
    pub diff: PermissionDiff,
}

/// An enabled, hash-verified plugin ready to run.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub manifest: Manifest,
    pub dir: PathBuf,
    pub settings: BTreeMap<String, Value>,
}

pub struct PluginStore {
    root: PathBuf,
    state: Mutex<StateFile>,
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// Hash of every file (relative path and content, sorted). Symlinks make the folder invalid.
pub fn hash_dir(dir: &Path) -> Result<String, PluginError> {
    let files = list_files(dir)?;
    let mut h = Sha256::new();
    for (rel, path) in files {
        let data = fs::read(path)?;
        h.update(rel.as_bytes());
        h.update([0]);
        h.update((data.len() as u64).to_le_bytes());
        h.update(&data);
    }
    Ok(hex(&h.finalize()))
}

/// Sorted `(relative path with /, absolute path)`; enforces the caps and rejects symlinks.
fn list_files(dir: &Path) -> Result<Vec<(String, PathBuf)>, PluginError> {
    let mut out = Vec::new();
    let mut total = 0u64;
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((d, prefix)) = stack.pop() {
        for entry in fs::read_dir(&d)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let meta = fs::symlink_metadata(entry.path())?;
            if meta.file_type().is_symlink() {
                return Err(PluginError::invalid(format!(
                    "`{rel}` is a link; links are not allowed in plugins"
                )));
            }
            if meta.is_dir() {
                stack.push((entry.path(), rel));
            } else {
                if meta.len() > MAX_FILE_BYTES {
                    return Err(PluginError::invalid(format!(
                        "`{rel}` is larger than 10 MB"
                    )));
                }
                total += meta.len();
                if total > MAX_TOTAL_BYTES || out.len() >= MAX_FILES {
                    return Err(PluginError::invalid(
                        "the plugin is too large (20 MB or 500 files at most)",
                    ));
                }
                out.push((rel, entry.path()));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), PluginError> {
    for (rel, path) in list_files(from)? {
        let dest = to.join(&rel);
        if let Some(p) = dest.parent() {
            fs::create_dir_all(p)?;
        }
        fs::copy(path, dest)?;
    }
    Ok(())
}

fn warnings(m: &Manifest) -> Vec<String> {
    let mut w = Vec::new();
    match m.kind() {
        Some(Kind::Command | Kind::Process) => w.push(
            "This plugin runs a program on your computer with your user rights. It can read your files and use the network. Only enable it if you trust its author.".into(),
        ),
        Some(Kind::Declarative) => w.push(
            "This plugin only contacts the listed hosts. It runs no code on your computer.".into(),
        ),
        None => {}
    }
    if !m.widgets.is_empty() {
        w.push("Its widgets run in a sandbox and can only read the topics listed here.".into());
    }
    w
}

fn review_of(m: &Manifest, hash: &str, st: Option<&PluginState>) -> Review {
    let p = m.provider.as_ref();
    Review {
        id: m.id.clone(),
        name: m.name.clone(),
        version: m.version.clone(),
        author: m.author.clone(),
        license: m.license.clone(),
        description: m.description.clone(),
        kind: m.kind(),
        runs_code: m.runs_code(),
        warnings: warnings(m),
        hosts: m.permissions.network.clone(),
        reads: m.permissions.reads.clone(),
        topics: p
            .map(|p| p.topics.iter().map(|t| m.topic_name(&t.id)).collect())
            .unwrap_or_default(),
        actions: p
            .map(|p| {
                p.actions
                    .iter()
                    .map(|a| ActionReview {
                        id: a.id.clone(),
                        action: m.action_name(&a.id),
                        label: a.label.clone().unwrap_or_else(|| a.id.clone()),
                        risk: a.risk,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        settings: m
            .settings
            .iter()
            .filter(|s| s.kind != "secret")
            .map(|s| SettingReview {
                key: s.key.clone(),
                kind: s.kind.clone(),
                label: s.label.clone(),
                default: s
                    .default
                    .as_ref()
                    .and_then(|d| serde_json::to_value(d).ok()),
            })
            .collect(),
        secrets: m
            .settings
            .iter()
            .filter(|s| s.kind == "secret")
            .map(|s| s.key.clone())
            .collect(),
        widgets: m.widgets.iter().map(|w| w.kind.clone()).collect(),
        hash: hash.to_string(),
        enabled: st.is_some_and(|s| s.enabled),
        approved: st.is_some_and(|s| !s.approved_hash.is_empty() && s.approved_hash == hash),
        disabled_reason: st.and_then(|s| s.disabled_reason.clone()),
    }
}

/// What the new version asks for beyond the old one.
pub fn permission_diff(old: &Manifest, new: &Manifest) -> PermissionDiff {
    let names = |m: &Manifest| -> Vec<String> {
        m.provider
            .as_ref()
            .map(|p| p.actions.iter().map(|a| a.id.clone()).collect())
            .unwrap_or_default()
    };
    let minus = |a: &[String], b: &[String]| {
        a.iter()
            .filter(|x| !b.contains(x))
            .cloned()
            .collect::<Vec<_>>()
    };
    PermissionDiff {
        added_hosts: minus(&new.permissions.network, &old.permissions.network),
        removed_hosts: minus(&old.permissions.network, &new.permissions.network),
        added_reads: minus(&new.permissions.reads, &old.permissions.reads),
        added_actions: minus(&names(new), &names(old)),
        now_runs_code: new.runs_code() && !old.runs_code(),
    }
}

impl PluginStore {
    pub fn open(root: &Path) -> Result<Self, PluginError> {
        fs::create_dir_all(root.join("installed"))?;
        let _ = fs::remove_dir_all(root.join(".staging"));
        fs::create_dir_all(root.join(".staging"))?;
        let state = match fs::read_to_string(root.join("state.json")) {
            Ok(t) => serde_json::from_str(&t).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "plugins/state.json is unreadable; every plugin starts disabled");
                StateFile::default()
            }),
            Err(_) => StateFile::default(),
        };
        Ok(Self {
            root: root.to_path_buf(),
            state: Mutex::new(state),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn st(&self) -> MutexGuard<'_, StateFile> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, st: &StateFile) -> Result<(), PluginError> {
        let tmp = self.root.join("state.json.tmp");
        let text =
            serde_json::to_string_pretty(st).map_err(|e| PluginError::failed(e.to_string()))?;
        fs::write(&tmp, text)?;
        fs::rename(&tmp, self.root.join("state.json"))?;
        Ok(())
    }

    pub fn dir_of(&self, id: &str) -> PathBuf {
        self.root.join("installed").join(id)
    }

    fn manifest_of(&self, id: &str) -> Result<Manifest, PluginError> {
        if !crate::manifest::valid_id(id) {
            return Err(PluginError::NotFound(id.to_string()));
        }
        let text = fs::read_to_string(self.dir_of(id).join(MANIFEST_FILE))
            .map_err(|_| PluginError::NotFound(id.to_string()))?;
        Manifest::parse(&text)
    }

    /// Install from a folder holding `plugin.toml` (or one level below it).
    pub fn install_folder(&self, src: &Path) -> Result<InstallOutcome, PluginError> {
        let stage = self.new_stage()?;
        let r = (|| {
            copy_tree(src, &stage)?;
            self.finish_install(&stage)
        })();
        let _ = fs::remove_dir_all(&stage);
        r
    }

    /// Install from the bytes of a `.zip`. Entry names are checked against zip-slip, links are refused, sizes are
    /// counted while reading (not trusted from the header).
    pub fn install_zip(&self, bytes: &[u8]) -> Result<InstallOutcome, PluginError> {
        if bytes.len() > MAX_ZIP_BYTES {
            return Err(PluginError::invalid("the zip is larger than 25 MB"));
        }
        let stage = self.new_stage()?;
        let r = (|| {
            extract_zip(bytes, &stage)?;
            self.finish_install(&stage)
        })();
        let _ = fs::remove_dir_all(&stage);
        r
    }

    fn new_stage(&self) -> Result<PathBuf, PluginError> {
        let mut b = [0u8; 8];
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        b.copy_from_slice(&(n as u64).to_le_bytes());
        let dir = self.root.join(".staging").join(hex(&b));
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn finish_install(&self, stage: &Path) -> Result<InstallOutcome, PluginError> {
        let base = find_plugin_root(stage)?;
        let text = fs::read_to_string(base.join(MANIFEST_FILE))
            .map_err(|_| PluginError::invalid("plugin.toml is missing or not text"))?;
        let manifest = Manifest::parse(&text)?;
        check_files(&manifest, &base)?;
        let hash = hash_dir(&base)?;
        let old = self.manifest_of(&manifest.id).ok();
        let dest = self.dir_of(&manifest.id);
        let backup = self
            .root
            .join(".staging")
            .join(format!("old-{}", manifest.id));
        let _ = fs::remove_dir_all(&backup);
        if dest.exists() {
            fs::rename(&dest, &backup)?;
        }
        if let Err(e) = copy_tree(&base, &dest) {
            let _ = fs::remove_dir_all(&dest);
            if backup.exists() {
                let _ = fs::rename(&backup, &dest);
            }
            return Err(e);
        }
        let _ = fs::remove_dir_all(&backup);
        let diff = old
            .as_ref()
            .map(|o| permission_diff(o, &manifest))
            .unwrap_or_default();
        let mut st = self.st();
        let entry = st.plugins.entry(manifest.id.clone()).or_default();
        // Installed (or updated) plugins are off until the user approves this exact content.
        entry.enabled = false;
        entry.approved_hash.clear();
        entry.disabled_reason = old
            .is_some()
            .then(|| "updated: review and enable again".to_string());
        let review = review_of(&manifest, &hash, Some(entry));
        self.save(&st)?;
        Ok(InstallOutcome {
            id: manifest.id,
            updated: old.is_some(),
            review,
            diff,
        })
    }

    pub fn list(&self) -> Vec<Review> {
        let mut out = Vec::new();
        let Ok(rd) = fs::read_dir(self.root.join("installed")) else {
            return out;
        };
        for e in rd.flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            match self.review(&id) {
                Ok(r) => out.push(r),
                Err(err) => {
                    tracing::warn!(plugin = %id, error = %err, "skipping a broken plugin folder");
                }
            }
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn review(&self, id: &str) -> Result<Review, PluginError> {
        let m = self.manifest_of(id)?;
        let hash = hash_dir(&self.dir_of(id))?;
        Ok(review_of(&m, &hash, self.st().plugins.get(id)))
    }

    /// Approve the content with `hash` and turn the plugin on. `hash` must be the hash the user saw.
    pub fn enable(&self, id: &str, hash: &str) -> Result<Review, PluginError> {
        let m = self.manifest_of(id)?;
        let now = hash_dir(&self.dir_of(id))?;
        if now != hash {
            return Err(PluginError::Conflict(
                "the plugin changed since it was reviewed; open the review again".into(),
            ));
        }
        if !platform_ok(&m) {
            return Err(PluginError::Denied(
                "this plugin does not support this operating system".into(),
            ));
        }
        let mut st = self.st();
        let e = st.plugins.entry(id.to_string()).or_default();
        e.enabled = true;
        e.approved_hash.clone_from(&now);
        e.disabled_reason = None;
        let review = review_of(&m, &now, Some(e));
        self.save(&st)?;
        Ok(review)
    }

    pub fn disable(&self, id: &str) -> Result<(), PluginError> {
        self.manifest_of(id)?;
        let mut st = self.st();
        if let Some(e) = st.plugins.get_mut(id) {
            e.enabled = false;
            e.disabled_reason = None;
        }
        self.save(&st)
    }

    pub fn uninstall(&self, id: &str) -> Result<(), PluginError> {
        self.manifest_of(id)?;
        fs::remove_dir_all(self.dir_of(id))?;
        let mut st = self.st();
        st.plugins.remove(id);
        self.save(&st)
    }

    /// Enabled plugins whose files still match the approved hash. A mismatch disables the plugin and says why.
    pub fn load_enabled(&self) -> Vec<Loaded> {
        let ids: Vec<String> = self
            .st()
            .plugins
            .iter()
            .filter(|(_, s)| s.enabled)
            .map(|(k, _)| k.clone())
            .collect();
        let mut out = Vec::new();
        for id in ids {
            match self.verify(&id) {
                Ok(l) => out.push(l),
                Err(e) => tracing::warn!(plugin = %id, error = %e, "plugin not loaded"),
            }
        }
        out
    }

    fn verify(&self, id: &str) -> Result<Loaded, PluginError> {
        let m = self.manifest_of(id)?;
        let now = hash_dir(&self.dir_of(id))?;
        let mut st = self.st();
        let e = st.plugins.entry(id.to_string()).or_default();
        if e.approved_hash != now {
            e.enabled = false;
            e.disabled_reason =
                Some("files changed since approval; review and enable again".into());
            let msg = PluginError::Denied(e.disabled_reason.clone().unwrap_or_default());
            self.save(&st)?;
            return Err(msg);
        }
        Ok(Loaded {
            manifest: m,
            dir: self.dir_of(id),
            settings: e.settings.clone(),
        })
    }

    pub fn settings(&self, id: &str) -> Result<BTreeMap<String, Value>, PluginError> {
        let m = self.manifest_of(id)?;
        let st = self.st();
        let saved = st
            .plugins
            .get(id)
            .map(|s| s.settings.clone())
            .unwrap_or_default();
        let mut out = BTreeMap::new();
        for s in m.settings.iter().filter(|s| s.kind != "secret") {
            let v = saved
                .get(&s.key)
                .cloned()
                .or_else(|| {
                    s.default
                        .as_ref()
                        .and_then(|d| serde_json::to_value(d).ok())
                })
                .unwrap_or(Value::Null);
            out.insert(s.key.clone(), v);
        }
        Ok(out)
    }

    /// Save non-secret settings. Unknown keys and secret keys are refused.
    pub fn put_settings(
        &self,
        id: &str,
        values: &BTreeMap<String, Value>,
    ) -> Result<(), PluginError> {
        let m = self.manifest_of(id)?;
        for (k, v) in values {
            let def = m
                .settings
                .iter()
                .find(|s| &s.key == k)
                .ok_or_else(|| PluginError::invalid(format!("unknown setting `{k}`")))?;
            if def.kind == "secret" {
                return Err(PluginError::invalid(format!(
                    "`{k}` is a secret; store it with the secrets call"
                )));
            }
            let ok = match def.kind.as_str() {
                "number" => v.is_number(),
                "bool" => v.is_boolean(),
                _ => v.is_string(),
            };
            if !ok {
                return Err(PluginError::invalid(format!(
                    "setting `{k}` has the wrong type"
                )));
            }
            if v.as_str().is_some_and(|s| s.len() > 2000) {
                return Err(PluginError::invalid(format!("setting `{k}` is too long")));
            }
        }
        let mut st = self.st();
        st.plugins
            .entry(id.to_string())
            .or_default()
            .settings
            .extend(values.clone());
        self.save(&st)
    }

    /// True when `key` is a secret setting of the installed plugin.
    pub fn is_secret_key(&self, id: &str, key: &str) -> Result<bool, PluginError> {
        Ok(self
            .manifest_of(id)?
            .settings
            .iter()
            .any(|s| s.key == key && s.kind == "secret"))
    }
}

fn platform_ok(m: &Manifest) -> bool {
    let here = std::env::consts::OS;
    let here = if here == "macos" { "macos" } else { here };
    m.provider
        .as_ref()
        .is_none_or(|p| p.platforms.is_empty() || p.platforms.iter().any(|x| x == here))
}

/// The folder that holds `plugin.toml`: `stage` itself or its only child folder.
fn find_plugin_root(stage: &Path) -> Result<PathBuf, PluginError> {
    if stage.join(MANIFEST_FILE).is_file() {
        return Ok(stage.to_path_buf());
    }
    let dirs: Vec<_> = fs::read_dir(stage)?.flatten().collect();
    if dirs.len() == 1 && dirs[0].path().join(MANIFEST_FILE).is_file() {
        return Ok(dirs[0].path());
    }
    Err(PluginError::invalid(
        "plugin.toml was not found at the top of the plugin",
    ))
}

/// Files a manifest points at must exist.
fn check_files(m: &Manifest, base: &Path) -> Result<(), PluginError> {
    let mut need: Vec<&str> = m
        .widgets
        .iter()
        .flat_map(|w| [w.manifest.as_str(), w.entry.as_str()])
        .collect();
    if let Some(p) = &m.provider {
        need.extend(p.topics.iter().filter_map(|t| t.schema.as_deref()));
        need.extend(p.actions.iter().filter_map(|a| a.args.as_deref()));
    }
    for rel in need {
        if !safe_relative(rel) || !base.join(rel).is_file() {
            return Err(PluginError::invalid(format!(
                "`{rel}` is listed in plugin.toml but missing"
            )));
        }
    }
    Ok(())
}

fn extract_zip(bytes: &[u8], to: &Path) -> Result<(), PluginError> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| PluginError::invalid(format!("not a valid zip: {e}")))?;
    if zip.len() > MAX_FILES * 2 {
        return Err(PluginError::invalid("the zip has too many entries"));
    }
    let mut total = 0u64;
    let mut files = 0usize;
    for i in 0..zip.len() {
        let mut f = zip
            .by_index(i)
            .map_err(|e| PluginError::invalid(format!("bad zip entry: {e}")))?;
        let Some(rel) = f.enclosed_name() else {
            return Err(PluginError::invalid(format!(
                "unsafe path in zip: {}",
                f.name()
            )));
        };
        if f.unix_mode().is_some_and(|m| m & 0o170_000 == 0o120_000) {
            return Err(PluginError::invalid("links are not allowed in plugins"));
        }
        let dest = to.join(&rel);
        if f.is_dir() {
            fs::create_dir_all(&dest)?;
            continue;
        }
        files += 1;
        if files > MAX_FILES {
            return Err(PluginError::invalid("the plugin has too many files"));
        }
        if let Some(p) = dest.parent() {
            fs::create_dir_all(p)?;
        }
        let mut data = Vec::new();
        (&mut f).take(MAX_FILE_BYTES + 1).read_to_end(&mut data)?;
        total += data.len() as u64;
        if data.len() as u64 > MAX_FILE_BYTES || total > MAX_TOTAL_BYTES {
            return Err(PluginError::invalid(
                "the plugin is too large once unpacked",
            ));
        }
        fs::write(dest, data)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const M: &str = "id = \"hello\"\nname = \"Hello\"\nversion = \"1.0.0\"\napi = 1\n[provider]\nkind = \"process\"\ncommand = \"run.cmd\"\n[[provider.topics]]\nid = \"greeting\"\n";

    fn plugin(dir: &Path, manifest: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("plugin.toml"), manifest).unwrap();
        fs::write(dir.join("run.cmd"), "echo hi").unwrap();
    }

    fn store() -> (tempfile::TempDir, PluginStore) {
        let t = tempfile::tempdir().unwrap();
        let s = PluginStore::open(&t.path().join("plugins")).unwrap();
        (t, s)
    }

    #[test]
    fn install_review_enable_and_hash_guard() {
        let (t, s) = store();
        let src = t.path().join("src");
        plugin(&src, M);
        let out = s.install_folder(&src).unwrap();
        assert!(!out.updated && out.review.runs_code && !out.review.enabled);
        assert!(s.load_enabled().is_empty());
        // wrong hash is refused
        assert!(matches!(
            s.enable("hello", "abc"),
            Err(PluginError::Conflict(_))
        ));
        let r = s.enable("hello", &out.review.hash).unwrap();
        assert!(r.enabled && r.approved);
        assert_eq!(s.load_enabled().len(), 1);
        // a changed file disables it
        fs::write(s.dir_of("hello").join("run.cmd"), "echo evil").unwrap();
        assert!(s.load_enabled().is_empty());
        let r = s.review("hello").unwrap();
        assert!(!r.enabled && !r.approved);
        assert!(r.disabled_reason.unwrap().contains("changed"));
        // state survives a reopen
        let s2 = PluginStore::open(s.root()).unwrap();
        assert!(!s2.review("hello").unwrap().enabled);
    }

    #[test]
    fn update_resets_approval_and_reports_permission_diff() {
        let (t, s) = store();
        let src = t.path().join("src");
        plugin(&src, "id = \"hello\"\nname = \"Hello\"\nversion = \"1.0.0\"\napi = 1\n[permissions]\nnetwork = [\"a.com\"]\n");
        let o = s.install_folder(&src).unwrap();
        s.enable("hello", &o.review.hash).unwrap();
        plugin(
            &src,
            &format!("{M}[permissions]\nnetwork = [\"b.com\"]\n")
                .replace("version = \"1.0.0\"", "version = \"1.1.0\""),
        );
        let o2 = s.install_folder(&src).unwrap();
        assert!(o2.updated);
        assert!(o2.diff.now_runs_code);
        assert_eq!(o2.diff.added_hosts, vec!["b.com"]);
        assert_eq!(o2.diff.removed_hosts, vec!["a.com"]);
        assert!(!s.review("hello").unwrap().enabled);
    }

    #[test]
    fn zip_slip_and_missing_manifest_are_refused() {
        let (_t, s) = store();
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("../evil.txt", o).unwrap();
            z.write_all(b"x").unwrap();
            z.finish().unwrap();
        }
        assert!(s.install_zip(&buf).is_err());
        assert!(!s.root().join("evil.txt").exists());
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("readme.txt", o).unwrap();
            z.write_all(b"x").unwrap();
            z.finish().unwrap();
        }
        assert!(s.install_zip(&buf).is_err());
    }

    #[test]
    fn zip_with_one_top_folder_installs() {
        let (_t, s) = store();
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("hello/plugin.toml", o).unwrap();
            z.write_all(M.as_bytes()).unwrap();
            z.start_file("hello/run.cmd", o).unwrap();
            z.write_all(b"echo").unwrap();
            z.finish().unwrap();
        }
        let o = s.install_zip(&buf).unwrap();
        assert_eq!(o.id, "hello");
        assert_eq!(s.list().len(), 1);
    }

    #[test]
    fn settings_validate_and_secrets_are_refused() {
        let (t, s) = store();
        let src = t.path().join("src");
        plugin(&src, &format!("{M}[[settings]]\nkey = \"url\"\ntype = \"text\"\nlabel = \"U\"\ndefault = \"x\"\n[[settings]]\nkey = \"pw\"\ntype = \"secret\"\nlabel = \"P\"\n"));
        s.install_folder(&src).unwrap();
        assert_eq!(s.settings("hello").unwrap()["url"], "x");
        let mut v = BTreeMap::new();
        v.insert("url".to_string(), Value::from("y"));
        s.put_settings("hello", &v).unwrap();
        assert_eq!(s.settings("hello").unwrap()["url"], "y");
        v.insert("pw".to_string(), Value::from("z"));
        assert!(s.put_settings("hello", &v).is_err());
        assert!(!s.settings("hello").unwrap().contains_key("pw"));
        assert!(s.is_secret_key("hello", "pw").unwrap());
    }

    #[test]
    fn uninstall_removes_files_and_state() {
        let (t, s) = store();
        let src = t.path().join("src");
        plugin(&src, M);
        s.install_folder(&src).unwrap();
        s.uninstall("hello").unwrap();
        assert!(s.list().is_empty());
        assert!(matches!(s.review("hello"), Err(PluginError::NotFound(_))));
        assert!(matches!(s.review("../x"), Err(PluginError::NotFound(_))));
    }
}

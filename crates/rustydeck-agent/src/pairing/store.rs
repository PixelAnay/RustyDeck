//! Paired devices, persisted in `devices.toml` (BLUEPRINT 8.3, 11.2).
//!
//! The file holds only the SHA-256 of each device token (the token itself is 256 random bits, so the hash cannot be
//! walked back and a stolen file does not log anyone in). Lookups hash the presented token and compare against every
//! record in constant time.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use toml_edit::{value, Array, ArrayOfTables, DocumentMut, Item, Table};

use crate::auth::{ct_eq, random_hex};
use crate::secret::Secret;

pub const FILE: &str = "devices.toml";
pub const MAX_DEVICES: usize = 32;
pub const MAX_NAME: usize = 40;
const MAX_TOKEN: usize = 128;
/// Device facts the phone may volunteer; everything else is dropped.
const INFO_KEYS: [&str; 4] = ["model", "os", "app", "locale"];

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("no such device")]
    NotFound,
    #[error("too many paired devices (limit {MAX_DEVICES})")]
    TooMany,
    #[error("{0}")]
    Invalid(String),
    #[error("system random source failed: {0}")]
    Random(String),
    #[error("cannot save devices: {0}")]
    Save(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    /// The Android app. Full capabilities.
    Android,
    /// A browser panel. No dangerous actions.
    Browser,
}

impl DeviceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Android => "android",
            Self::Browser => "browser",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "android" => Some(Self::Android),
            "browser" => Some(Self::Browser),
            _ => None,
        }
    }

    /// Browser panels never run dangerous actions (BLUEPRINT 8.6).
    pub fn may_run_dangerous(self) -> bool {
        self == Self::Android
    }
}

#[derive(Debug, Clone)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub token_hash: String,
    pub created_ms: u64,
    pub last_seen_ms: Option<u64>,
    pub blocked: bool,
    pub layout_profile: Option<String>,
    pub info: Map<String, Value>,
}

impl Device {
    /// Public view: never includes the token hash.
    pub fn to_json(&self, online: bool) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "kind": self.kind.as_str(),
            "created": self.created_ms,
            "lastSeen": self.last_seen_ms,
            "blocked": self.blocked,
            "layoutProfile": self.layout_profile,
            "online": online,
            "info": self.info,
        })
    }
}

/// Who a valid token belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authed {
    pub id: String,
    pub kind: DeviceKind,
}

/// Wi-Fi preferences kept next to the devices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WifiPrefs {
    pub enabled: bool,
    pub browser_panel: bool,
    pub allowed_hosts: Vec<String>,
}

#[derive(Default)]
struct Inner {
    devices: Vec<Device>,
    wifi: WifiPrefs,
}

pub struct DeviceStore {
    path: PathBuf,
    inner: Mutex<Inner>,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn hash_token(token: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(token.as_bytes()) {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// A fresh 256-bit token as 64 hex characters.
pub fn new_token() -> Result<Secret<String>, StoreError> {
    random_hex(32)
        .map(Secret::new)
        .map_err(|e| StoreError::Random(e.to_string()))
}

/// Validate a display name: trimmed, 1 to 40 characters, no control characters.
pub fn clean_name(raw: &str) -> Result<String, StoreError> {
    let n = raw.trim();
    if n.is_empty() || n.chars().count() > MAX_NAME || n.chars().any(char::is_control) {
        return Err(StoreError::Invalid(format!(
            "the name must be 1 to {MAX_NAME} characters without control characters"
        )));
    }
    Ok(n.to_owned())
}

/// A layout profile id is a config segment: `[a-z0-9_-]{1,64}`.
pub fn valid_profile(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 64
        && p.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Keep a few short string facts the phone volunteers (model, Android version, app version, locale).
pub fn clean_info(raw: Option<&Value>) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(Value::Object(m)) = raw {
        for k in INFO_KEYS {
            if let Some(s) = m.get(k).and_then(Value::as_str) {
                let s: String = s.chars().filter(|c| !c.is_control()).take(64).collect();
                if !s.is_empty() {
                    out.insert(k.to_owned(), Value::String(s));
                }
            }
        }
    }
    out
}

impl DeviceStore {
    /// Load `<dir>/devices.toml`. A file that does not parse is moved aside and the store starts empty (fail
    /// closed: nobody stays paired by accident of a bad edit).
    pub fn open(dir: &Path) -> Result<Self, StoreError> {
        let path = dir.join(FILE);
        let inner = match std::fs::read_to_string(&path) {
            Ok(text) => match parse(&text) {
                Ok(i) => i,
                Err(e) => {
                    let aside = path.with_extension(format!("toml.bad-{}", now_ms() / 1000));
                    tracing::error!(error = %e, "devices.toml is unusable, moved aside; no devices are paired");
                    std::fs::rename(&path, &aside).map_err(|e| StoreError::Save(e.to_string()))?;
                    Inner::default()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Inner::default(),
            Err(e) => return Err(StoreError::Save(e.to_string())),
        };
        Ok(Self {
            path,
            inner: Mutex::new(inner),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, inner: &Inner) -> Result<(), StoreError> {
        rd_config::atomic_write(&self.path, render(inner).as_bytes())
            .map_err(|e| StoreError::Save(e.to_string()))
    }

    pub fn list(&self) -> Vec<Device> {
        self.lock().devices.clone()
    }

    pub fn get(&self, id: &str) -> Option<Device> {
        self.lock().devices.iter().find(|d| d.id == id).cloned()
    }

    /// True while `id` exists and is not blocked.
    pub fn is_active(&self, id: &str) -> bool {
        self.lock().devices.iter().any(|d| d.id == id && !d.blocked)
    }

    pub fn wifi(&self) -> WifiPrefs {
        self.lock().wifi.clone()
    }

    pub fn update_wifi(&self, f: impl FnOnce(&mut WifiPrefs)) -> Result<WifiPrefs, StoreError> {
        let mut g = self.lock();
        f(&mut g.wifi);
        self.save(&g)?;
        Ok(g.wifi.clone())
    }

    /// Add a device and return it with its one-time token.
    pub fn add(
        &self,
        name: &str,
        kind: DeviceKind,
        info: Map<String, Value>,
    ) -> Result<(Device, Secret<String>), StoreError> {
        let name = clean_name(name)?;
        let token = new_token()?;
        let mut g = self.lock();
        if g.devices.len() >= MAX_DEVICES {
            return Err(StoreError::TooMany);
        }
        let id = loop {
            let id = format!(
                "d_{}",
                random_hex(6).map_err(|e| StoreError::Random(e.to_string()))?
            );
            if !g.devices.iter().any(|d| d.id == id) {
                break id;
            }
        };
        let dev = Device {
            id,
            name,
            kind,
            token_hash: hash_token(token.expose()),
            created_ms: now_ms(),
            last_seen_ms: None,
            blocked: false,
            layout_profile: None,
            info,
        };
        g.devices.push(dev.clone());
        if let Err(e) = self.save(&g) {
            g.devices.pop();
            return Err(e);
        }
        Ok((dev, token))
    }

    /// The device a token belongs to, unless it is blocked or unknown. Hashes the token and compares it to every
    /// record without stopping early.
    pub fn authenticate(&self, token: &str) -> Option<Authed> {
        if token.is_empty() || token.len() > MAX_TOKEN {
            return None;
        }
        let hash = hash_token(token);
        let g = self.lock();
        let mut found: Option<&Device> = None;
        for d in &g.devices {
            if ct_eq(&d.token_hash, &hash) {
                found = Some(d);
            }
        }
        found.filter(|d| !d.blocked).map(|d| Authed {
            id: d.id.clone(),
            kind: d.kind,
        })
    }

    /// Record a connection. In memory until the next save.
    pub fn touch(&self, id: &str) {
        if let Some(d) = self.lock().devices.iter_mut().find(|d| d.id == id) {
            d.last_seen_ms = Some(now_ms());
        }
    }

    /// Write the file (used after `touch` when a session ends).
    pub fn flush(&self) -> Result<(), StoreError> {
        let g = self.lock();
        self.save(&g)
    }

    fn edit(&self, id: &str, f: impl FnOnce(&mut Device)) -> Result<Device, StoreError> {
        let mut g = self.lock();
        let idx = g
            .devices
            .iter()
            .position(|d| d.id == id)
            .ok_or(StoreError::NotFound)?;
        let before = g.devices[idx].clone();
        f(&mut g.devices[idx]);
        if let Err(e) = self.save(&g) {
            g.devices[idx] = before;
            return Err(e);
        }
        Ok(g.devices[idx].clone())
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<Device, StoreError> {
        let name = clean_name(name)?;
        self.edit(id, |d| d.name = name)
    }

    pub fn set_blocked(&self, id: &str, blocked: bool) -> Result<Device, StoreError> {
        self.edit(id, |d| d.blocked = blocked)
    }

    pub fn set_layout_profile(
        &self,
        id: &str,
        profile: Option<&str>,
    ) -> Result<Device, StoreError> {
        if let Some(p) = profile {
            if !valid_profile(p) {
                return Err(StoreError::Invalid("invalid layout profile id".into()));
            }
        }
        self.edit(id, |d| d.layout_profile = profile.map(str::to_owned))
    }

    /// Forget the device. Its token stops working at once.
    pub fn revoke(&self, id: &str) -> Result<(), StoreError> {
        let mut g = self.lock();
        let idx = g
            .devices
            .iter()
            .position(|d| d.id == id)
            .ok_or(StoreError::NotFound)?;
        let removed = g.devices.remove(idx);
        if let Err(e) = self.save(&g) {
            g.devices.insert(idx, removed);
            return Err(e);
        }
        Ok(())
    }
}

fn parse(text: &str) -> Result<Inner, String> {
    let doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| e.to_string())?;
    let mut inner = Inner::default();
    if let Some(t) = doc.get("wifi").and_then(Item::as_table) {
        inner.wifi.enabled = t.get("enabled").and_then(Item::as_bool).unwrap_or(false);
        inner.wifi.browser_panel = t
            .get("browser_panel")
            .and_then(Item::as_bool)
            .unwrap_or(false);
        if let Some(a) = t.get("allowed_hosts").and_then(Item::as_array) {
            inner.wifi.allowed_hosts = a
                .iter()
                .filter_map(|v| v.as_str())
                .filter(|h| super::hosts::valid_host_name(h))
                .map(str::to_owned)
                .collect();
        }
    }
    if let Some(list) = doc.get("devices").and_then(Item::as_array_of_tables) {
        for t in list {
            let s = |k: &str| t.get(k).and_then(Item::as_str).map(str::to_owned);
            let (Some(id), Some(name), Some(hash)) = (s("id"), s("name"), s("token_hash")) else {
                return Err("a device entry lacks id, name or token_hash".into());
            };
            let kind = s("kind")
                .as_deref()
                .and_then(DeviceKind::parse)
                .ok_or("a device entry has an unknown kind")?;
            let info = s("info")
                .and_then(|j| serde_json::from_str::<Value>(&j).ok())
                .map(|v| clean_info(Some(&v)))
                .unwrap_or_default();
            inner.devices.push(Device {
                id,
                name,
                kind,
                token_hash: hash,
                created_ms: t
                    .get("created_ms")
                    .and_then(Item::as_integer)
                    .map_or(0, |i| u64::try_from(i).unwrap_or(0)),
                last_seen_ms: t
                    .get("last_seen_ms")
                    .and_then(Item::as_integer)
                    .and_then(|i| u64::try_from(i).ok()),
                blocked: t.get("blocked").and_then(Item::as_bool).unwrap_or(false),
                layout_profile: s("layout_profile").filter(|p| valid_profile(p)),
                info,
            });
        }
    }
    Ok(inner)
}

fn render(inner: &Inner) -> String {
    let mut doc = DocumentMut::new();
    doc["schema"] = value(1);
    let mut w = Table::new();
    w["enabled"] = value(inner.wifi.enabled);
    w["browser_panel"] = value(inner.wifi.browser_panel);
    let mut hosts = Array::new();
    for h in &inner.wifi.allowed_hosts {
        hosts.push(h.as_str());
    }
    w["allowed_hosts"] = value(hosts);
    doc["wifi"] = Item::Table(w);
    let mut list = ArrayOfTables::new();
    for d in &inner.devices {
        let mut t = Table::new();
        t["id"] = value(d.id.as_str());
        t["name"] = value(d.name.as_str());
        t["kind"] = value(d.kind.as_str());
        t["token_hash"] = value(d.token_hash.as_str());
        t["created_ms"] = value(i64::try_from(d.created_ms).unwrap_or(i64::MAX));
        if let Some(ms) = d.last_seen_ms {
            t["last_seen_ms"] = value(i64::try_from(ms).unwrap_or(i64::MAX));
        }
        t["blocked"] = value(d.blocked);
        if let Some(p) = &d.layout_profile {
            t["layout_profile"] = value(p.as_str());
        }
        if !d.info.is_empty() {
            t["info"] = value(Value::Object(d.info.clone()).to_string());
        }
        list.push(t);
    }
    doc["devices"] = Item::ArrayOfTables(list);
    format!(
        "# Paired devices. Token hashes only; the tokens live on the devices. Manage devices in the editor.\n{doc}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, DeviceStore) {
        let d = tempfile::tempdir().unwrap();
        let s = DeviceStore::open(d.path()).unwrap();
        (d, s)
    }

    #[test]
    fn add_authenticate_and_persist_only_the_hash() {
        let (d, s) = store();
        let (dev, token) = s.add("Pixel", DeviceKind::Android, Map::new()).unwrap();
        assert_eq!(token.expose().len(), 64);
        assert_eq!(
            s.authenticate(token.expose()),
            Some(Authed {
                id: dev.id.clone(),
                kind: DeviceKind::Android
            })
        );
        assert_eq!(s.authenticate("nope"), None);
        assert_eq!(s.authenticate(""), None);
        assert_eq!(s.authenticate(&"a".repeat(500)), None);
        let text = std::fs::read_to_string(d.path().join(FILE)).unwrap();
        assert!(!text.contains(token.expose()), "token never on disk");
        assert!(text.contains(&dev.token_hash));
        let again = DeviceStore::open(d.path()).unwrap();
        assert!(
            again.authenticate(token.expose()).is_some(),
            "survives restart"
        );
    }

    #[test]
    fn blocked_and_revoked_tokens_fail_at_once() {
        let (_d, s) = store();
        let (dev, token) = s.add("A", DeviceKind::Browser, Map::new()).unwrap();
        s.set_blocked(&dev.id, true).unwrap();
        assert!(s.authenticate(token.expose()).is_none());
        assert!(!s.is_active(&dev.id));
        s.set_blocked(&dev.id, false).unwrap();
        assert!(s.authenticate(token.expose()).is_some());
        s.revoke(&dev.id).unwrap();
        assert!(s.authenticate(token.expose()).is_none());
        assert!(matches!(s.revoke(&dev.id), Err(StoreError::NotFound)));
    }

    #[test]
    fn names_profiles_and_limits_are_validated() {
        let (_d, s) = store();
        assert!(s.add("", DeviceKind::Android, Map::new()).is_err());
        assert!(s.add("a\nb", DeviceKind::Android, Map::new()).is_err());
        assert!(s
            .add(&"x".repeat(41), DeviceKind::Android, Map::new())
            .is_err());
        let (dev, _) = s.add("  Tab  ", DeviceKind::Android, Map::new()).unwrap();
        assert_eq!(dev.name, "Tab");
        assert!(s.rename(&dev.id, "").is_err());
        assert_eq!(s.rename(&dev.id, "Kitchen").unwrap().name, "Kitchen");
        assert!(s.set_layout_profile(&dev.id, Some("../x")).is_err());
        assert_eq!(
            s.set_layout_profile(&dev.id, Some("kitchen"))
                .unwrap()
                .layout_profile,
            Some("kitchen".into())
        );
        assert_eq!(
            s.set_layout_profile(&dev.id, None).unwrap().layout_profile,
            None
        );
        for i in 1..MAX_DEVICES {
            s.add(&format!("d{i}"), DeviceKind::Android, Map::new())
                .unwrap();
        }
        assert!(matches!(
            s.add("one more", DeviceKind::Android, Map::new()),
            Err(StoreError::TooMany)
        ));
    }

    #[test]
    fn info_is_filtered_and_wifi_prefs_round_trip() {
        let (d, s) = store();
        let info = clean_info(Some(
            &json!({"model": "moto g54", "evil": "x", "os": 5, "app": "0.1\n"}),
        ));
        assert_eq!(info.len(), 2);
        let (dev, _) = s.add("P", DeviceKind::Android, info).unwrap();
        s.update_wifi(|w| {
            w.enabled = true;
            w.allowed_hosts = vec!["deck.example".into()];
        })
        .unwrap();
        let again = DeviceStore::open(d.path()).unwrap();
        assert!(again.wifi().enabled);
        assert_eq!(again.wifi().allowed_hosts, ["deck.example"]);
        assert_eq!(again.get(&dev.id).unwrap().info["model"], "moto g54");
        let public = dev.to_json(false);
        assert!(public.get("token_hash").is_none() && public.get("tokenHash").is_none());
    }

    #[test]
    fn a_bad_file_is_moved_aside_and_nobody_is_paired() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(FILE), "this is = = not toml [[").unwrap();
        let s = DeviceStore::open(d.path()).unwrap();
        assert!(s.list().is_empty());
        let moved = std::fs::read_dir(d.path())
            .unwrap()
            .any(|e| e.unwrap().file_name().to_string_lossy().contains(".bad-"));
        assert!(moved);
    }
}

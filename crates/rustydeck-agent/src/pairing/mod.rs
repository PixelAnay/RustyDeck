//! Pairing and the device registry (BLUEPRINT 8.3, 8.6, 10; TODO M5.1, M5.2, M5.3, M5.5).
//!
//! # API shapes (fixed; mirrored in `docs/pairing-api.md`)
//!
//! All JSON keys are camelCase. Times are Unix milliseconds unless the name ends in `Secs`.
//!
//! ## Local router (loopback, `/api/*` needs the local session cookie or `Authorization: Bearer <local-token>`)
//!
//! | Request | Body | Reply |
//! |---|---|---|
//! | `GET /api/devices` | none | `[Device]` |
//! | `POST /api/devices/{id}/rename` | `{"name": "Kitchen tablet"}` | `Device` |
//! | `POST /api/devices/{id}/block` | `{"blocked": true}` (default `true`; `false` unblocks) | `Device` |
//! | `POST /api/devices/{id}/revoke` | none | `204`; the token dies and live sessions get `bye` `revoked` |
//! | `POST /api/devices/{id}/layout` | `{"profile": "kitchen"}` or `{"profile": null}` | `Device` (stored only) |
//! | `POST /api/pairing/start` | `{"kind": "android"}` or `{"kind": "browser"}` (default `android`) | `PairingStart` |
//! | `GET /api/pairing/status` | none | `PairingStatus` |
//! | `POST /api/pairing/cancel` | none | `PairingStatus` |
//! | `GET /api/wifi` | none | `WifiStatus` |
//! | `POST /api/wifi` | `{"enabled": true, "browserPanel": false, "allowedHosts": ["deck.example"]}`, every key optional | `WifiStatus` |
//!
//! Errors: `{"error": "<message>"}` with 400 (bad input), 404 (unknown device), 409 (port in use), 503 (no
//! pairing service, for example in a test build).
//!
//! `Device`: `{id, name, kind: "android"|"browser", created, lastSeen: number|null, blocked, layoutProfile:
//! string|null, online, info: {model?, os?, app?, locale?}}`. Never carries a token or hash. The hub topic
//! `devices.paired` holds the same array as `GET /api/devices`.
//!
//! `PairingStart`: `{kind, code: "ABCD-EFGH", expiresAt, expiresInSecs: 300, attempts: 10, checkCode: "AB12 CD34",
//! fingerprint: <64 hex>, port, hosts: [ip...], name: <PC name>, qr: "rustydeck://pair?...", link: <same as qr>,
//! url: "https://<ip>:<port>/panel/" | null}`. Starting turns Wi-Fi on when it is off. `url` is set for `browser`.
//! `qr` is `rustydeck://pair?v=1&name=<pct>&fp=<hex>&port=<n>&hosts=<ip,ip>&code=<ABCDEFGH>` (code without dash).
//!
//! `PairingStatus`: `{active, kind, code, expiresInSecs, attemptsLeft, expired, result}` where `result` is
//! `null`, `{"state":"claimed","deviceId","name"}`, `{"state":"cancelled"}` or `{"state":"tooManyAttempts"}`.
//!
//! `WifiStatus`: `{enabled, running, port, fingerprint, checkCode, browserPanel, hosts: [ip...], allowedHosts,
//! error: string|null}`.
//!
//! ## Wi-Fi listener (HTTPS, port 47601 by default; Host must be one of this PC's addresses or names)
//!
//! | Request | Auth | Reply |
//! |---|---|---|
//! | `POST /pair/claim` | the one-time code | see below |
//! | `GET /ws` (WebSocket) | device token: `Authorization: Bearer <token>` or the `__Host-rd-browser` cookie | session |
//! | `GET /healthz` | none | `ok` |
//! | `GET /`, `GET /panel/*` | none, only while `browserPanel` is on | panel app |
//!
//! `POST /pair/claim` body: `{"code": "ABCD-EFGH", "deviceName": "Pixel 7", "kind": "android"|"browser" (default
//! `android`, must match the kind of the active code), "publicInfo": {model?, os?, app?, locale?}}`. Max 4 KB.
//!
//! Reply for `android` (200): `{deviceId, token: <64 hex, shown once>, pin: <fingerprint, 64 hex>, checkCode, name:
//! <PC name>, port, hosts}`. Reply for `browser` (200): `{deviceId, kind: "browser", name, checkCode}` and
//! `Set-Cookie: __Host-rd-browser=<64 hex>; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=31536000`.
//!
//! Claim errors: `{"error": {"code", "message"}}`: 400 `bad_request`, 403 `invalid_code` (wrong, used, burned or
//! no code), 410 `expired`, 429 `locked` or `rate_limited` (with `Retry-After`), 503 `unavailable`.
//!
//! Nothing else exists on this listener. There is no `/api`, no `/editor`, no `/asset`.

pub mod codes;
pub mod hosts;
pub mod http;
pub mod store;

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use serde_json::{json, Map, Value};
use tokio_util::sync::CancellationToken;

use self::codes::{ClaimError, Codes, Outcome};
use self::hosts::{AddressSource, HostGuard};
use self::store::{Authed, Device, DeviceKind, DeviceStore, StoreError, WifiPrefs};
use crate::hub::Hub;
use crate::secret::Secret;

/// Hub topic with the paired device list.
pub const TOPIC: &str = "devices.paired";

#[derive(Debug, thiserror::Error)]
pub enum PairingError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("system random source failed: {0}")]
    Random(String),
}

#[derive(Clone)]
pub struct PairingConfig {
    /// Config directory that holds `devices.toml`.
    pub dir: PathBuf,
    /// Shown to the phone as the PC name.
    pub pc_name: String,
    /// SHA-256 of the TLS leaf, lowercase hex: the pin.
    pub fingerprint: String,
    /// Wi-Fi port (also what the Host header must carry).
    pub port: u16,
    pub addresses: AddressSource,
}

/// A claim that was accepted.
pub struct Claimed {
    pub device: Device,
    /// Shown once; only its hash is stored.
    pub token: Secret<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ClaimFailure {
    #[error("claim refused")]
    Code(ClaimError),
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Unavailable(String),
}

type LiveMap = HashMap<String, Vec<(u64, CancellationToken)>>;

pub struct Pairing {
    pub devices: DeviceStore,
    codes: Mutex<Codes>,
    live: Mutex<LiveMap>,
    next_conn: AtomicU64,
    pub hosts: HostGuard,
    hub: Arc<Hub>,
    pc_name: String,
    fingerprint: String,
    addresses: AddressSource,
    browser_panel: AtomicBool,
}

/// Percent-encode everything but RFC 3986 unreserved characters.
fn pct(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// `AB12 CD34`: the first 8 hex characters of the fingerprint, for the user to compare on both screens.
pub fn check_code(fingerprint: &str) -> String {
    let f: String = fingerprint
        .chars()
        .take(8)
        .collect::<String>()
        .to_uppercase();
    format!("{} {}", f.get(..4).unwrap_or(""), f.get(4..).unwrap_or(""))
}

impl Pairing {
    pub fn open(cfg: PairingConfig, hub: Arc<Hub>) -> Result<Arc<Self>, PairingError> {
        let devices = DeviceStore::open(&cfg.dir)?;
        let prefs = devices.wifi();
        let hosts = HostGuard::new(cfg.addresses.clone(), cfg.port, &prefs.allowed_hosts);
        let p = Arc::new(Self {
            devices,
            codes: Mutex::new(Codes::default()),
            live: Mutex::new(HashMap::new()),
            next_conn: AtomicU64::new(1),
            hosts,
            hub,
            pc_name: cfg.pc_name,
            fingerprint: cfg.fingerprint,
            addresses: cfg.addresses,
            browser_panel: AtomicBool::new(prefs.browser_panel),
        });
        p.publish();
        Ok(p)
    }

    fn codes(&self) -> MutexGuard<'_, Codes> {
        self.codes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn live(&self) -> MutexGuard<'_, LiveMap> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn pc_name(&self) -> &str {
        &self.pc_name
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn port(&self) -> u16 {
        self.hosts.port()
    }

    /// Addresses a phone can use to reach this PC.
    pub fn candidate_hosts(&self) -> Vec<String> {
        hosts::usable_hosts(&(self.addresses)())
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    pub fn browser_panel(&self) -> bool {
        self.browser_panel.load(Ordering::Relaxed)
    }

    pub fn wifi_prefs(&self) -> WifiPrefs {
        self.devices.wifi()
    }

    /// Save new Wi-Fi preferences and apply the live parts (browser panel switch, allowed names).
    pub fn update_wifi(&self, f: impl FnOnce(&mut WifiPrefs)) -> Result<WifiPrefs, PairingError> {
        let prefs = self.devices.update_wifi(f)?;
        self.browser_panel
            .store(prefs.browser_panel, Ordering::Relaxed);
        self.hosts.set_extra_names(&prefs.allowed_hosts);
        Ok(prefs)
    }

    /// The device list as published on [`TOPIC`] and returned by `GET /api/devices`.
    pub fn devices_json(&self) -> Value {
        let live = self.live();
        Value::Array(
            self.devices
                .list()
                .iter()
                .map(|d| d.to_json(live.get(&d.id).is_some_and(|c| !c.is_empty())))
                .collect(),
        )
    }

    pub fn device_json(&self, d: &Device) -> Value {
        let online = self.live().get(&d.id).is_some_and(|c| !c.is_empty());
        d.to_json(online)
    }

    fn publish(&self) {
        self.hub.publish(TOPIC, self.devices_json());
    }

    /// Create a one-time code and describe how to use it.
    pub fn start(&self, kind: DeviceKind, now: Instant) -> Result<Value, PairingError> {
        let code = codes::generate_code().map_err(|e| PairingError::Random(e.to_string()))?;
        self.hosts.refresh();
        self.codes().start(code.clone(), kind, now);
        let hosts = self.candidate_hosts();
        let port = self.port();
        let qr = format!(
            "rustydeck://pair?v=1&name={}&fp={}&port={port}&hosts={}&code={code}",
            pct(&self.pc_name),
            self.fingerprint,
            hosts.join(",")
        );
        let url = (kind == DeviceKind::Browser)
            .then(|| hosts.first().map(|h| format!("https://{h}:{port}/panel/")))
            .flatten();
        Ok(json!({
            "kind": kind.as_str(),
            "code": codes::display_code(&code),
            "expiresAt": store::now_ms() + codes::TTL.as_millis() as u64,
            "expiresInSecs": codes::TTL.as_secs(),
            "attempts": codes::MAX_ATTEMPTS,
            "checkCode": check_code(&self.fingerprint),
            "fingerprint": self.fingerprint,
            "port": port,
            "hosts": hosts,
            "name": self.pc_name,
            "qr": qr,
            "link": qr,
            "url": url,
        }))
    }

    pub fn status(&self, now: Instant) -> Value {
        let s = self.codes().status(now);
        let result = match &s.outcome {
            None => Value::Null,
            Some(Outcome::Claimed { device_id, name }) => {
                json!({"state": "claimed", "deviceId": device_id, "name": name})
            }
            Some(Outcome::Cancelled) => json!({"state": "cancelled"}),
            Some(Outcome::TooManyAttempts) => json!({"state": "tooManyAttempts"}),
        };
        json!({
            "active": s.active,
            "kind": s.kind.map(DeviceKind::as_str),
            "code": s.code,
            "expiresInSecs": s.expires_in.map(|d| d.as_secs()),
            "attemptsLeft": s.attempts_left,
            "expired": s.expired,
            "result": result,
        })
    }

    pub fn cancel(&self) {
        self.codes().cancel();
    }

    /// Check the code and create the device.
    pub fn claim(
        &self,
        ip: IpAddr,
        code: &str,
        name: &str,
        kind: DeviceKind,
        info: Map<String, Value>,
        now: Instant,
    ) -> Result<Claimed, ClaimFailure> {
        let name = store::clean_name(name).map_err(|e| ClaimFailure::BadRequest(e.to_string()))?;
        self.codes()
            .check(ip, code, kind, now)
            .map_err(ClaimFailure::Code)?;
        match self.devices.add(&name, kind, info) {
            Ok((device, token)) => {
                self.codes()
                    .set_claimed(device.id.clone(), device.name.clone());
                self.publish();
                tracing::info!(device = %device.id, kind = kind.as_str(), "device paired");
                Ok(Claimed { device, token })
            }
            Err(StoreError::TooMany) => Err(ClaimFailure::Unavailable(
                "too many paired devices; remove one first".into(),
            )),
            Err(e) => {
                tracing::error!(error = %e, "cannot store the new device");
                Err(ClaimFailure::Unavailable("cannot save the device".into()))
            }
        }
    }

    // ---- registry changes (each closes live sessions where needed and republishes) ----

    pub fn rename(&self, id: &str, name: &str) -> Result<Device, StoreError> {
        let d = self.devices.rename(id, name)?;
        self.publish();
        Ok(d)
    }

    pub fn set_layout_profile(&self, id: &str, p: Option<&str>) -> Result<Device, StoreError> {
        let d = self.devices.set_layout_profile(id, p)?;
        self.publish();
        Ok(d)
    }

    pub fn set_blocked(&self, id: &str, blocked: bool) -> Result<Device, StoreError> {
        // Store first, then close: a connection that registers in between sees the block (see `register`).
        let d = self.devices.set_blocked(id, blocked)?;
        if blocked {
            self.close_live(id);
        }
        self.publish();
        Ok(d)
    }

    pub fn revoke(&self, id: &str) -> Result<(), StoreError> {
        self.devices.revoke(id)?;
        self.close_live(id);
        self.publish();
        Ok(())
    }

    fn close_live(&self, id: &str) {
        if let Some(conns) = self.live().get(id) {
            for (_, c) in conns {
                c.cancel();
            }
        }
    }

    /// Close every live LAN session (Wi-Fi was turned off).
    pub fn close_all_live(&self) {
        for conns in self.live().values() {
            for (_, c) in conns {
                c.cancel();
            }
        }
    }

    /// Check a token from a WebSocket upgrade.
    pub fn authenticate(&self, token: &str) -> Option<Authed> {
        self.devices.authenticate(token)
    }

    /// Track a connected session so revoking or blocking closes it. `None` when the device was removed or blocked
    /// after the token check.
    pub fn register(self: &Arc<Self>, auth: &Authed) -> Option<LiveGuard> {
        let conn = self.next_conn.fetch_add(1, Ordering::Relaxed);
        let cancel = CancellationToken::new();
        self.live()
            .entry(auth.id.clone())
            .or_default()
            .push((conn, cancel.clone()));
        // Insert first, check second: a revoke that ran in between either closes this entry or is seen here.
        let guard = LiveGuard {
            pairing: Arc::clone(self),
            id: auth.id.clone(),
            conn,
            cancel,
        };
        if !self.devices.is_active(&auth.id) {
            return None;
        }
        self.devices.touch(&auth.id);
        self.publish();
        Some(guard)
    }

    /// Number of live LAN sessions (tests, diagnostics).
    pub fn live_count(&self) -> usize {
        self.live().values().map(Vec::len).sum()
    }
}

/// A registered live session. Dropping it unregisters it and records `lastSeen`.
pub struct LiveGuard {
    pairing: Arc<Pairing>,
    id: String,
    conn: u64,
    cancel: CancellationToken,
}

impl LiveGuard {
    /// Cancelled when the device is revoked or blocked, or Wi-Fi is turned off.
    pub fn cancelled(&self) -> CancellationToken {
        self.cancel.clone()
    }

    pub fn device_id(&self) -> &str {
        &self.id
    }
}

impl Drop for LiveGuard {
    fn drop(&mut self) {
        {
            let mut live = self.pairing.live();
            if let Some(v) = live.get_mut(&self.id) {
                v.retain(|(c, _)| *c != self.conn);
                if v.is_empty() {
                    live.remove(&self.id);
                }
            }
        }
        self.pairing.devices.touch(&self.id);
        if let Err(e) = self.pairing.devices.flush() {
            tracing::warn!(error = %e, "cannot save lastSeen");
        }
        self.pairing.publish();
    }
}

//! Push values, notifications, the inbox and the rules runtime (BLUEPRINT 17, TODO M7.1 to M7.3).
//!
//! State lives in memory behind one mutex and is published to the hub topics `push.<key>`, `events`, `notify`,
//! `inbox` and `rules.state` after each change. `state/push.json`, `state/inbox.json` and `state/webhook.json`
//! under the config directory are written by [`Automation::flush`] (the rules task calls it once a second).
//! The webhook key is stored as a SHA-256 hash and shown once, when it is created.

pub mod runtime;
pub mod webhook;

use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rd_rules::{valid_push_key, Effect, Engine, RuleError, TestReport};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use tokio::sync::Notify;

use crate::actions::Actions;
use crate::hub::Hub;

pub const MAX_PUSH_KEYS: usize = 500;
pub const MAX_BODY: usize = 16 * 1024;
const MAX_VALUE_JSON: usize = 4 * 1024;
const MAX_ITEMS_JSON: usize = 8 * 1024;
const EVENT_RING: usize = 50;
const NOTIFY_RING: usize = 20;
const INBOX_MAX: usize = 100;
const SOUNDS: [&str; 6] = ["ding", "chime", "pop", "alert", "soft", "none"];
const LEVELS: [&str; 5] = ["info", "ok", "warn", "error", "crit"];
const VIBRATE: [&str; 5] = ["none", "short", "long", "double", "sos"];

#[derive(Debug, thiserror::Error)]
pub enum AutomationError {
    #[error("invalid key: use a-z, 0-9, `.`, `_` and `-` (1 to 64 characters)")]
    InvalidKey,
    #[error("too many push keys (max {MAX_PUSH_KEYS})")]
    TooMany,
    #[error("{0}")]
    Invalid(String),
    #[error("unknown key")]
    NotFound,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn sha_hex(s: &str) -> String {
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(s.as_bytes()) {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Constant-time equality of two equally long hex digests.
fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// Webhook settings (`state/webhook.json`).
#[derive(Debug, Clone, Default)]
struct WebhookCfg {
    key_hash: Option<String>,
    /// The Wi-Fi webhook routes (`/hook/*`) exist only while this is on.
    lan_enabled: bool,
    /// Loopback webhook routes need the webhook key or the local session (default: open on loopback).
    require_key: bool,
}

#[derive(Default)]
struct Inner {
    push: BTreeMap<String, Map<String, Value>>,
    events: VecDeque<Value>,
    notifies: VecDeque<Value>,
    seq: u64,
    inbox: VecDeque<Value>,
    webhook: WebhookCfg,
    dirty_push: bool,
    dirty_inbox: bool,
    dirty_webhook: bool,
}

/// Request budget of the Wi-Fi webhook routes: 30 requests per second, and 60 s of lockout after 10 bad keys.
#[derive(Default)]
struct Gate {
    window_start: Option<Instant>,
    count: u32,
    fails: VecDeque<Instant>,
    locked_until: Option<Instant>,
}

pub struct Automation {
    hub: Arc<Hub>,
    state_dir: PathBuf,
    inner: Mutex<Inner>,
    pub(crate) engine: Mutex<Engine>,
    pub(crate) pending: Mutex<Vec<Effect>>,
    pub(crate) errors: Mutex<BTreeMap<String, String>>,
    pub(crate) wake: Notify,
    pub(crate) actions: Arc<Actions>,
    gate: Mutex<Gate>,
}

impl Automation {
    /// Load the saved state and publish it.
    pub fn open(dir: &Path, hub: Arc<Hub>, actions: Arc<Actions>) -> Arc<Self> {
        let state_dir = dir.join("state");
        let mut inner = Inner::default();
        if let Some(v) = read_json(&state_dir.join("push.json")) {
            if let Some(o) = v.get("entries").and_then(Value::as_object) {
                for (k, e) in o.iter().take(MAX_PUSH_KEYS) {
                    if let (true, Some(e)) = (valid_push_key(k), e.as_object()) {
                        inner.push.insert(k.clone(), e.clone());
                    }
                }
            }
        }
        if let Some(v) = read_json(&state_dir.join("inbox.json")) {
            if let Some(a) = v.get("items").and_then(Value::as_array) {
                inner.inbox = a.iter().take(INBOX_MAX).cloned().collect();
            }
            inner.seq = v.get("seq").and_then(Value::as_u64).unwrap_or(0);
        }
        if let Some(v) = read_json(&state_dir.join("webhook.json")) {
            inner.webhook = WebhookCfg {
                key_hash: v.get("keyHash").and_then(Value::as_str).map(str::to_owned),
                lan_enabled: v
                    .get("lanEnabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                require_key: v
                    .get("requireKey")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            };
        }
        let me = Arc::new(Self {
            hub,
            state_dir,
            inner: Mutex::new(inner),
            engine: Mutex::new(Engine::new()),
            pending: Mutex::new(Vec::new()),
            errors: Mutex::new(BTreeMap::new()),
            wake: Notify::new(),
            actions,
            gate: Mutex::new(Gate::default()),
        });
        let i = lock(&me.inner);
        for (k, e) in &i.push {
            me.hub
                .publish(&format!("push.{k}"), Value::Object(e.clone()));
        }
        me.publish_events(&i);
        me.publish_inbox(&i);
        drop(i);
        me.publish_rules_state();
        me
    }

    // ---- push values ----

    /// Store a pushed value from a webhook body (plain text, a number or a JSON object).
    pub fn push_body(&self, key: &str, body: &[u8], now: u64) -> Result<(), AutomationError> {
        let entry = parse_push_body(body, now)?;
        self.store_push(key, entry)
    }

    /// Store a value set by a rule (`set_push`).
    pub fn push_value(&self, key: &str, value: Value, now: u64) -> Result<(), AutomationError> {
        let mut m = Map::new();
        m.insert("value".into(), value);
        m.insert("updatedMs".into(), json!(now));
        self.store_push(key, m)
    }

    fn store_push(&self, key: &str, entry: Map<String, Value>) -> Result<(), AutomationError> {
        if !valid_push_key(key) {
            return Err(AutomationError::InvalidKey);
        }
        {
            let mut i = lock(&self.inner);
            if !i.push.contains_key(key) && i.push.len() >= MAX_PUSH_KEYS {
                return Err(AutomationError::TooMany);
            }
            i.push.insert(key.to_owned(), entry.clone());
            i.dirty_push = true;
        }
        self.hub
            .publish(&format!("push.{key}"), Value::Object(entry));
        self.wake.notify_one();
        Ok(())
    }

    pub fn push_delete(&self, key: &str, now: u64) -> Result<(), AutomationError> {
        {
            let mut i = lock(&self.inner);
            if i.push.remove(key).is_none() {
                return Err(AutomationError::NotFound);
            }
            i.dirty_push = true;
        }
        self.hub.publish(
            &format!("push.{key}"),
            json!({"value": null, "deleted": true, "updatedMs": now}),
        );
        self.wake.notify_one();
        Ok(())
    }

    /// Values received so far, newest first, for the editor's Webhooks screen.
    pub fn push_list(&self) -> Vec<Value> {
        let i = lock(&self.inner);
        let mut v: Vec<Value> = i
            .push
            .iter()
            .map(|(k, e)| {
                let mut o = e.clone();
                o.insert("key".into(), json!(k));
                o.insert(
                    "updatedAt".into(),
                    o.get("updatedMs").cloned().unwrap_or(Value::Null),
                );
                Value::Object(o)
            })
            .collect();
        v.sort_by_key(|e| std::cmp::Reverse(e["updatedAt"].as_u64().unwrap_or(0)));
        v
    }

    /// Entries whose `ttl` ran out become `{value: null, expired: true}`.
    pub fn expire(&self, now: u64) {
        let mut out = Vec::new();
        {
            let mut i = lock(&self.inner);
            for (k, e) in &mut i.push {
                let due = e
                    .get("expiresMs")
                    .and_then(Value::as_u64)
                    .is_some_and(|t| t <= now);
                if due {
                    e.remove("expiresMs");
                    e.insert("value".into(), Value::Null);
                    e.insert("expired".into(), json!(true));
                    out.push((k.clone(), e.clone()));
                }
            }
            if !out.is_empty() {
                i.dirty_push = true;
            }
        }
        for (k, e) in out {
            self.hub.publish(&format!("push.{k}"), Value::Object(e));
        }
    }

    // ---- events, notifications, inbox ----

    /// Append an event to the ring and publish `events` (and `notify` for notifications).
    pub fn emit(&self, kind: &str, data: &Value, now: u64) -> u64 {
        let mut i = lock(&self.inner);
        i.seq += 1;
        let ev = json!({"seq": i.seq, "kind": kind, "data": data, "ts": now});
        i.events.push_back(ev.clone());
        while i.events.len() > EVENT_RING {
            i.events.pop_front();
        }
        if kind == "notify" {
            i.notifies.push_back(ev);
            while i.notifies.len() > NOTIFY_RING {
                i.notifies.pop_front();
            }
        }
        self.publish_events(&i);
        i.seq
    }

    fn publish_events(&self, i: &Inner) {
        self.hub.publish(
            "events",
            json!({"seq": i.seq, "items": i.events.iter().collect::<Vec<_>>()}),
        );
        self.hub.publish(
            "notify",
            json!({"seq": i.seq, "items": i.notifies.iter().collect::<Vec<_>>()}),
        );
    }

    fn publish_inbox(&self, i: &Inner) {
        self.hub.publish(
            "inbox",
            json!({"count": i.inbox.len(), "items": i.inbox.iter().collect::<Vec<_>>()}),
        );
    }

    /// Validate a notification, emit the `notify` event and (unless `inbox` is false) add it to the inbox.
    pub fn notify(&self, body: &Value, now: u64) -> Result<u64, AutomationError> {
        let n = normalize_notify(body)?;
        let to_inbox = n.get("inbox").and_then(Value::as_bool).unwrap_or(true);
        let seq = self.emit("notify", &Value::Object(n.clone()), now);
        if to_inbox {
            let mut i = lock(&self.inner);
            let mut item = n;
            item.insert("id".into(), json!(format!("n{seq}")));
            item.insert("ts".into(), json!(now));
            i.inbox.push_front(Value::Object(item));
            i.inbox.truncate(INBOX_MAX);
            i.dirty_inbox = true;
            self.publish_inbox(&i);
        }
        Ok(seq)
    }

    pub fn goto_page(&self, page: &str, countdown: u32, now: u64) -> Result<u64, AutomationError> {
        let ok = page == "next" || page == "prev" || page == "back" || valid_id(page);
        if !ok {
            return Err(AutomationError::Invalid("invalid page id".into()));
        }
        Ok(self.emit("page", &json!({"page": page, "countdown": countdown}), now))
    }

    pub fn inbox_dismiss(&self, id: &str) -> bool {
        let mut i = lock(&self.inner);
        let before = i.inbox.len();
        i.inbox.retain(|x| x["id"].as_str() != Some(id));
        let changed = i.inbox.len() != before;
        if changed {
            i.dirty_inbox = true;
            self.publish_inbox(&i);
        }
        changed
    }

    pub fn inbox_clear(&self) {
        let mut i = lock(&self.inner);
        i.inbox.clear();
        i.dirty_inbox = true;
        self.publish_inbox(&i);
    }

    pub fn inbox_json(&self) -> Value {
        let i = lock(&self.inner);
        json!({"count": i.inbox.len(), "items": i.inbox.iter().collect::<Vec<_>>()})
    }

    // ---- webhook settings ----

    /// `GET /api/webhooks`: no key, only whether one exists.
    pub fn webhook_json(&self) -> Value {
        // Two statements on purpose: the guard from the first lock must be dropped before push_list locks again.
        let cfg = lock(&self.inner).webhook.clone();
        let values = self.push_list();
        json!({
            "requireKey": cfg.require_key,
            "keySet": cfg.key_hash.is_some(),
            "lanEnabled": cfg.lan_enabled,
            "values": values,
        })
    }

    pub fn set_webhook(&self, lan_enabled: Option<bool>, require_key: Option<bool>) {
        let mut i = lock(&self.inner);
        if let Some(v) = lan_enabled {
            i.webhook.lan_enabled = v;
        }
        if let Some(v) = require_key {
            i.webhook.require_key = v;
        }
        i.dirty_webhook = true;
    }

    /// Create a new webhook key. The plain key is returned once; only its hash is kept.
    pub fn rotate_key(&self) -> Result<String, AutomationError> {
        let mut raw = [0u8; 32];
        getrandom::fill(&mut raw)
            .map_err(|e| AutomationError::Invalid(format!("no random numbers: {e}")))?;
        let mut key = String::from("wh_");
        for b in raw {
            let _ = write!(key, "{b:02x}");
        }
        let mut i = lock(&self.inner);
        i.webhook.key_hash = Some(sha_hex(&key));
        i.dirty_webhook = true;
        Ok(key)
    }

    pub fn key_matches(&self, candidate: &str) -> bool {
        let hash = lock(&self.inner).webhook.key_hash.clone();
        // Always hash, so the time does not tell whether a key is set.
        let cand = sha_hex(candidate);
        hash.is_some_and(|h| ct_eq(&h, &cand))
    }

    pub fn lan_enabled(&self) -> bool {
        lock(&self.inner).webhook.lan_enabled
    }

    pub fn require_key(&self) -> bool {
        lock(&self.inner).webhook.require_key
    }

    /// Rate limit for the Wi-Fi webhook routes. `Err(())` means answer 429.
    #[allow(clippy::result_unit_err)]
    pub fn lan_admit(&self, now: Instant) -> Result<(), ()> {
        let mut g = lock(&self.gate);
        if g.locked_until.is_some_and(|t| now < t) {
            return Err(());
        }
        if g.window_start
            .is_none_or(|s| now.duration_since(s).as_secs() >= 1)
        {
            g.window_start = Some(now);
            g.count = 0;
        }
        g.count += 1;
        if g.count > 30 {
            return Err(());
        }
        Ok(())
    }

    /// Record a failed key; ten in a minute lock the routes for a minute.
    pub fn lan_failed(&self, now: Instant) {
        let mut g = lock(&self.gate);
        g.fails.push_back(now);
        while g
            .fails
            .front()
            .is_some_and(|t| now.duration_since(*t).as_secs() >= 60)
        {
            g.fails.pop_front();
        }
        if g.fails.len() >= 10 {
            g.locked_until = Some(now + std::time::Duration::from_secs(60));
            g.fails.clear();
        }
    }

    // ---- rules ----

    /// Check a `rules` section before it is saved.
    pub fn validate_rules(data: &Value) -> Result<(), RuleError> {
        rd_rules::parse_rules(data).map(|_| ())
    }

    /// Replace the rules from a loaded or saved `rules` section. An invalid section keeps the old rules.
    pub fn set_rules(&self, data: &Value) {
        match rd_rules::parse_rules(data) {
            Ok(set) => {
                let paused = set.paused_until_ms;
                let undo = {
                    let mut e = lock(&self.engine);
                    // A pause set from the panel lives in memory; the file only sets it when it is later.
                    let keep = e.paused_until().max(paused);
                    let undo = e.set_rules(set);
                    e.pause_until(keep);
                    undo
                };
                lock(&self.pending).extend(undo);
                self.wake.notify_one();
            }
            Err(e) => tracing::warn!(error = %e, "rules file is invalid; rules unchanged"),
        }
        self.publish_rules_state();
    }

    /// Pause all rules for `minutes` (0 resumes).
    pub fn pause_rules(&self, minutes: u64, now: u64) {
        let until = if minutes == 0 {
            0
        } else {
            now + minutes.min(7 * 24 * 60) * 60_000
        };
        lock(&self.engine).pause_until(until);
        self.wake.notify_one();
        self.publish_rules_state();
    }

    pub fn test_report(&self, id: &str) -> Option<TestReport> {
        let facts = runtime::HubFacts::new(&self.hub);
        lock(&self.engine).report(id, &facts)
    }

    pub(crate) fn engine_test_effect(&self, id: &str) -> Option<Effect> {
        lock(&self.engine).test(id)
    }

    pub(crate) fn publish_rules_state(&self) {
        let now = now_ms();
        let (statuses, paused_until) = {
            let e = lock(&self.engine);
            (e.statuses(now), e.paused_until())
        };
        let errors = lock(&self.errors).clone();
        self.hub.publish(
            "rules.state",
            json!({
                "paused": now < paused_until,
                "pausedUntil": if now < paused_until { json!(paused_until) } else { Value::Null },
                "rules": statuses,
                "errors": errors,
            }),
        );
    }

    // ---- persistence ----

    /// Write changed state files. Called about once a second; does nothing when nothing changed.
    pub fn flush(&self) {
        let (push, inbox, webhook) = {
            let mut i = lock(&self.inner);
            let push =
                std::mem::take(&mut i.dirty_push).then(|| json!({"schema": 1, "entries": i.push}));
            let inbox = std::mem::take(&mut i.dirty_inbox).then(
                || json!({"schema": 1, "seq": i.seq, "items": i.inbox.iter().collect::<Vec<_>>()}),
            );
            let webhook = std::mem::take(&mut i.dirty_webhook).then(|| {
                json!({"schema": 1, "keyHash": i.webhook.key_hash, "lanEnabled": i.webhook.lan_enabled,
                       "requireKey": i.webhook.require_key})
            });
            (push, inbox, webhook)
        };
        for (name, v) in [
            ("push.json", push),
            ("inbox.json", inbox),
            ("webhook.json", webhook),
        ] {
            if let Some(v) = v {
                if let Err(e) = write_json(&self.state_dir.join(name), &v) {
                    tracing::warn!(file = name, error = %e, "cannot save state");
                }
            }
        }
    }
}

fn read_json(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str(&text) {
        Ok(v) => Some(v),
        Err(e) => {
            tracing::warn!(file = %path.display(), error = %e, "state file is unreadable; starting empty");
            None
        }
    }
}

fn write_json(path: &Path, v: &Value) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(v)?)?;
    std::fs::rename(&tmp, path)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn cut(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn small(v: &Value, max: usize, what: &str) -> Result<(), AutomationError> {
    if v.to_string().len() > max {
        return Err(AutomationError::Invalid(format!("`{what}` is too large")));
    }
    Ok(())
}

/// Plain body (`21.5`, `on`) or JSON `{ value, title, sub, unit, icon, level, progress, items, ttl }`.
pub fn parse_push_body(body: &[u8], now: u64) -> Result<Map<String, Value>, AutomationError> {
    if body.len() > MAX_BODY {
        return Err(AutomationError::Invalid("body is too large".into()));
    }
    let text = std::str::from_utf8(body)
        .map_err(|_| AutomationError::Invalid("body is not UTF-8 text".into()))?
        .trim();
    let parsed = serde_json::from_str::<Value>(text).ok();
    let mut out = Map::new();
    match parsed {
        Some(Value::Object(o)) => {
            for k in ["title", "sub", "unit", "icon"] {
                if let Some(s) = o.get(k).and_then(Value::as_str) {
                    out.insert(k.into(), json!(cut(s, 200)));
                }
            }
            if let Some(v) = o.get("value") {
                small(v, MAX_VALUE_JSON, "value")?;
                out.insert("value".into(), v.clone());
            } else {
                out.insert("value".into(), Value::Null);
            }
            if let Some(l) = o.get("level").and_then(Value::as_str) {
                let l = l.to_ascii_lowercase();
                out.insert(
                    "level".into(),
                    json!(if LEVELS.contains(&l.as_str()) {
                        l
                    } else {
                        "info".into()
                    }),
                );
            }
            if let Some(p) = o
                .get("progress")
                .and_then(Value::as_f64)
                .filter(|p| p.is_finite())
            {
                out.insert("progress".into(), json!(p.clamp(0.0, 100.0)));
            }
            if let Some(items) = o.get("items") {
                let a = items
                    .as_array()
                    .ok_or_else(|| AutomationError::Invalid("`items` must be a list".into()))?;
                if a.len() > 50 {
                    return Err(AutomationError::Invalid(
                        "`items` has more than 50 entries".into(),
                    ));
                }
                small(items, MAX_ITEMS_JSON, "items")?;
                out.insert("items".into(), items.clone());
            }
            if let Some(ttl) = o.get("ttl").and_then(Value::as_u64) {
                if !(1..=31_536_000).contains(&ttl) {
                    return Err(AutomationError::Invalid(
                        "`ttl` must be 1 to 31536000 seconds".into(),
                    ));
                }
                out.insert("expiresMs".into(), json!(now + ttl * 1000));
            }
        }
        Some(v @ (Value::Number(_) | Value::Bool(_))) => {
            out.insert("value".into(), v);
        }
        _ => {
            if text.is_empty() {
                return Err(AutomationError::Invalid("the body is empty".into()));
            }
            out.insert("value".into(), json!(cut(text, 500)));
        }
    }
    out.insert("updatedMs".into(), json!(now));
    Ok(out)
}

/// Validate and normalise a notification body. Unknown fields are dropped.
pub fn normalize_notify(b: &Value) -> Result<Map<String, Value>, AutomationError> {
    let o = b
        .as_object()
        .ok_or_else(|| AutomationError::Invalid("the body must be a JSON object".into()))?;
    let title = o
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| AutomationError::Invalid("`title` is required".into()))?;
    let mut n = Map::new();
    n.insert("title".into(), json!(cut(title, 120)));
    n.insert(
        "text".into(),
        json!(cut(
            o.get("text").and_then(Value::as_str).unwrap_or(""),
            500
        )),
    );
    let level = o
        .get("level")
        .and_then(Value::as_str)
        .unwrap_or("info")
        .to_ascii_lowercase();
    n.insert(
        "level".into(),
        json!(if LEVELS.contains(&level.as_str()) {
            level
        } else {
            "info".into()
        }),
    );
    let sound = o.get("sound").and_then(Value::as_str).unwrap_or("none");
    let upload_ok = sound.strip_prefix("upload:").is_some_and(valid_id);
    if !SOUNDS.contains(&sound) && !upload_ok {
        return Err(AutomationError::Invalid(format!(
            "`sound` must be one of {} or upload:<id>",
            SOUNDS.join(", ")
        )));
    }
    n.insert("sound".into(), json!(sound));
    let vibrate = match o.get("vibrate") {
        None | Some(Value::Null) => json!("none"),
        Some(Value::String(s)) if VIBRATE.contains(&s.as_str()) => json!(s),
        Some(Value::Array(a))
            if a.len() <= 10 && a.iter().all(|x| x.as_u64().is_some_and(|m| m <= 2000)) =>
        {
            json!(a)
        }
        Some(_) => return Err(AutomationError::Invalid(
            "`vibrate` must be none, short, long, double, sos or up to 10 durations (0 to 2000 ms)"
                .into(),
        )),
    };
    n.insert("vibrate".into(), vibrate);
    let secs = o
        .get("seconds")
        .and_then(Value::as_u64)
        .unwrap_or(5)
        .clamp(1, 120);
    n.insert("seconds".into(), json!(secs));
    n.insert(
        "wake".into(),
        json!(o.get("wake").and_then(Value::as_bool).unwrap_or(false)),
    );
    n.insert(
        "inbox".into(),
        json!(o.get("inbox").and_then(Value::as_bool).unwrap_or(true)),
    );
    if let Some(p) = o.get("page").and_then(Value::as_str) {
        if !valid_id(p) {
            return Err(AutomationError::Invalid(
                "`page` is not a valid page id".into(),
            ));
        }
        n.insert("page".into(), json!(p));
    }
    Ok(n)
}

#[cfg(test)]
mod tests;

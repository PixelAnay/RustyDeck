//! Action registry (BLUEPRINT 7.5, 10): the phone sends an action id and small typed args, never a command, a path
//! or a URL. What an id does is defined on the PC, in the `actions` config section.
//!
//! Checks run in this order: known id, trusted caller, enabled, rate limits, hold nonce (dangerous only), then the
//! [`Executor`]. [`StubExecutor`] only knows `noop`, `test` and a `launch` stub that reports `not_available`; the
//! real executor is `platform::PlatformExecutor`.

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};

/// Pseudo action that starts a hold on a dangerous action and returns a single-use nonce.
pub const HOLD_BEGIN: &str = "hold.begin";
/// Actions per second one session may send over all ids.
pub const SESSION_RATE: u32 = 20;
/// A hold must last at least this long before its nonce is accepted.
pub const MIN_HOLD: Duration = Duration::from_millis(500);
/// A nonce stops working after this long.
pub const NONCE_TTL: Duration = Duration::from_secs(30);
const EXEC_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_NONCES: usize = 64;

/// Result of a boxed async executor call.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    /// Media and volume. Runs at once.
    Safe,
    /// Visible side effects (launch, lock). Runs at once; the panel may ask for a tap to confirm.
    Confirm,
    /// Power, kill, run task. Off until enabled in config, and needs a hold nonce.
    Dangerous,
}

fn default_kind() -> String {
    "noop".into()
}

/// One entry of `actions.toml`.
#[derive(Debug, Clone, Deserialize)]
pub struct ActionSpec {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default = "default_risk")]
    pub risk: Risk,
    /// Which executor branch handles it: `noop`, `test`, `launch`, `media`, ...
    #[serde(default = "default_kind")]
    pub kind: String,
    /// Dangerous actions are disabled unless this is `true`; the others are enabled unless it is `false`.
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub max_per_sec: Option<u32>,
    /// Executor-specific settings (for `launch`: `program`, `args`).
    #[serde(default)]
    pub options: Value,
}

fn default_risk() -> Risk {
    Risk::Safe
}

impl ActionSpec {
    pub fn is_enabled(&self) -> bool {
        self.enabled.unwrap_or(self.risk != Risk::Dangerous)
    }

    /// Per-session limit for this action in calls per second.
    pub fn rate_limit(&self) -> u32 {
        self.max_per_sec.unwrap_or(match self.risk {
            Risk::Safe => 10,
            Risk::Confirm => 4,
            Risk::Dangerous => 1,
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("`actions` must be an array of tables")]
    NotAnArray,
    #[error("action #{index}: {message}")]
    Entry { index: usize, message: String },
    #[error("duplicate action id `{0}`")]
    Duplicate(String),
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Strict parse of the `actions` config section (`{"actions": [...]}`).
pub fn parse_registry(data: &Value) -> Result<Vec<ActionSpec>, RegistryError> {
    let list = match data.get("actions") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(a)) => a,
        Some(_) => return Err(RegistryError::NotAnArray),
    };
    let mut out: Vec<ActionSpec> = Vec::with_capacity(list.len());
    for (index, v) in list.iter().enumerate() {
        let mut spec: ActionSpec =
            serde_json::from_value(v.clone()).map_err(|e| RegistryError::Entry {
                index,
                message: e.to_string(),
            })?;
        if !valid_id(&spec.id) || spec.id == HOLD_BEGIN {
            return Err(RegistryError::Entry {
                index,
                message: format!("invalid id `{}`", spec.id),
            });
        }
        if out.iter().any(|s| s.id == spec.id) {
            return Err(RegistryError::Duplicate(spec.id));
        }
        // Launching programs and sending keys have visible side effects: never below `confirm`, which also gives
        // them the lower per-session rate limit.
        if spec.risk == Risk::Safe && crate::platform::shortcuts::handles(&spec.kind) {
            spec.risk = Risk::Confirm;
        }
        out.push(spec);
    }
    Ok(out)
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ActionError {
    #[error("unknown action `{0}`")]
    UnknownAction(String),
    #[error("{0}")]
    NotAllowed(String),
    #[error("too many requests")]
    RateLimited,
    #[error("this action needs a hold")]
    HoldRequired,
    #[error("{0}")]
    InvalidArgs(String),
    #[error("{0}")]
    NotAvailable(String),
    #[error("{0}")]
    Failed(String),
    #[error("the action took too long")]
    Timeout,
}

impl ActionError {
    /// Stable wire code (BLUEPRINT 7.5, plus `unknown_action`, `rate_limited` and `hold_required`).
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownAction(_) => "unknown_action",
            Self::NotAllowed(_) => "not_allowed",
            Self::RateLimited => "rate_limited",
            Self::HoldRequired => "hold_required",
            Self::InvalidArgs(_) => "invalid_args",
            Self::NotAvailable(_) => "not_available",
            Self::Failed(_) => "failed",
            Self::Timeout => "timeout",
        }
    }
}

/// Runs a validated action. Implementations never see a client-supplied command.
pub trait Executor: Send + Sync + 'static {
    fn execute<'a>(
        &'a self,
        spec: &'a ActionSpec,
        args: &'a Value,
    ) -> BoxFuture<'a, Result<(), ActionError>>;
}

/// Executor used until the OS adapters land.
#[derive(Debug, Default)]
pub struct StubExecutor;

impl Executor for StubExecutor {
    fn execute<'a>(
        &'a self,
        spec: &'a ActionSpec,
        _args: &'a Value,
    ) -> BoxFuture<'a, Result<(), ActionError>> {
        Box::pin(async move {
            match spec.kind.as_str() {
                "noop" | "test" => Ok(()),
                "launch" => {
                    let program = spec.options.get("program").and_then(Value::as_str);
                    if program.is_none_or(str::is_empty) {
                        return Err(ActionError::Failed(
                            "launch needs options.program in the actions file".into(),
                        ));
                    }
                    Err(ActionError::NotAvailable(
                        "launching programs is not implemented yet".into(),
                    ))
                }
                other => Err(ActionError::NotAvailable(format!(
                    "`{other}` actions are not implemented yet"
                ))),
            }
        })
    }
}

/// Who is asking. `trusted` is false for a connection that did not authenticate (no listener builds one today;
/// unpaired Wi-Fi sockets are refused before a session exists).
#[derive(Debug, Clone, Copy)]
pub struct Caller {
    pub session: u64,
    pub trusted: bool,
    /// May run `dangerous` actions. False for browser panels (BLUEPRINT 8.6); they cannot even start a hold.
    pub dangerous: bool,
}

struct Nonce {
    session: u64,
    action: String,
    issued: Instant,
}

#[derive(Default)]
struct State {
    hits: HashMap<(u64, String), VecDeque<Instant>>,
    nonces: HashMap<String, Nonce>,
}

impl State {
    /// Sliding one second window. Returns `false` when `max` calls already happened inside it.
    fn hit(&mut self, session: u64, key: &str, now: Instant, max: u32) -> bool {
        let q = self.hits.entry((session, key.to_string())).or_default();
        while q
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= Duration::from_secs(1))
        {
            q.pop_front();
        }
        if q.len() >= max as usize {
            return false;
        }
        q.push_back(now);
        true
    }
}

pub struct Actions {
    registry: RwLock<HashMap<String, ActionSpec>>,
    /// Actions registered by code (plugins, approvals). The config registry wins on equal ids.
    extra: RwLock<HashMap<String, ActionSpec>>,
    /// The groups extra is built from, so one group can be replaced without touching the others.
    extra_groups: Mutex<HashMap<String, Vec<ActionSpec>>>,
    executor: Arc<dyn Executor>,
    state: Mutex<State>,
}

impl Actions {
    pub fn new(executor: Arc<dyn Executor>) -> Self {
        Self {
            registry: RwLock::new(HashMap::new()),
            extra: RwLock::new(HashMap::new()),
            extra_groups: Mutex::new(HashMap::new()),
            executor,
            state: Mutex::new(State::default()),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Replace the registry (config load or save).
    pub fn set_registry(&self, specs: Vec<ActionSpec>) {
        let map = specs.into_iter().map(|s| (s.id.clone(), s)).collect();
        *self
            .registry
            .write()
            .unwrap_or_else(PoisonError::into_inner) = map;
    }

    /// Replace the code-registered actions of the group code (plugins and approvals); the config file is not
    /// touched and other groups stay.
    pub fn set_extra(&self, specs: Vec<ActionSpec>) {
        self.set_extra_group("code", specs);
    }

    /// Replace one named group of code-registered actions (for example integrations). Groups do not affect each
    /// other; on equal ids the group named last in alphabetical order wins, and the config registry wins over all.
    pub fn set_extra_group(&self, group: &str, specs: Vec<ActionSpec>) {
        let mut groups = self
            .extra_groups
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if specs.is_empty() {
            groups.remove(group);
        } else {
            groups.insert(group.to_owned(), specs);
        }
        let mut names: Vec<&String> = groups.keys().collect();
        names.sort();
        let mut map = HashMap::new();
        for n in names {
            for s in &groups[n] {
                map.insert(s.id.clone(), s.clone());
            }
        }
        *self.extra.write().unwrap_or_else(PoisonError::into_inner) = map;
    }
    pub fn len(&self) -> usize {
        self.registry
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn spec(&self, id: &str) -> Option<ActionSpec> {
        self.registry
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
            .or_else(|| {
                self.extra
                    .read()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get(id)
                    .cloned()
            })
            .or_else(|| crate::platform::builtin_spec(id))
    }

    /// Drop limiter history and unused nonces of a closed session.
    pub fn forget_session(&self, session: u64) {
        let mut st = self.state();
        st.hits.retain(|(s, _), _| *s != session);
        st.nonces.retain(|_, n| n.session != session);
    }

    /// Validate and run one `act` request. `Ok(Some(data))` carries reply data (only `hold.begin` has any).
    pub async fn invoke(
        &self,
        caller: Caller,
        id: &str,
        args: &Value,
        now: Instant,
    ) -> Result<Option<Value>, ActionError> {
        if id == HOLD_BEGIN {
            return self.begin_hold(caller, args, now).map(Some);
        }
        let spec = self
            .spec(id)
            .ok_or_else(|| ActionError::UnknownAction(id.to_string()))?;
        Self::check_caller(caller, &spec)?;
        {
            let mut st = self.state();
            if !st.hit(caller.session, "*", now, SESSION_RATE)
                || !st.hit(caller.session, &spec.id, now, spec.rate_limit())
            {
                return Err(ActionError::RateLimited);
            }
        }
        if spec.risk == Risk::Dangerous {
            self.consume_nonce(caller, &spec, args, now)?;
        }
        tracing::info!(action = %spec.id, session = caller.session, "running action");
        match tokio::time::timeout(EXEC_TIMEOUT, self.executor.execute(&spec, args)).await {
            Ok(r) => r.map(|()| None),
            Err(_) => Err(ActionError::Timeout),
        }
    }

    fn check_caller(caller: Caller, spec: &ActionSpec) -> Result<(), ActionError> {
        if !caller.trusted {
            return Err(ActionError::NotAllowed(
                "this connection is not allowed to run actions yet".into(),
            ));
        }
        if !spec.is_enabled() {
            return Err(ActionError::NotAllowed(
                "this action is turned off in the actions file".into(),
            ));
        }
        if spec.risk == Risk::Dangerous && !caller.dangerous {
            return Err(ActionError::NotAllowed(
                "this device is not allowed to run dangerous actions".into(),
            ));
        }
        Ok(())
    }

    fn begin_hold(&self, caller: Caller, args: &Value, now: Instant) -> Result<Value, ActionError> {
        let target = args
            .get("action")
            .and_then(Value::as_str)
            .ok_or_else(|| ActionError::InvalidArgs("args.action is required".into()))?;
        let spec = self
            .spec(target)
            .ok_or_else(|| ActionError::UnknownAction(target.to_string()))?;
        Self::check_caller(caller, &spec)?;
        if spec.risk != Risk::Dangerous {
            return Err(ActionError::InvalidArgs(
                "this action does not need a hold".into(),
            ));
        }
        let mut st = self.state();
        if !st.hit(caller.session, "*", now, SESSION_RATE)
            || !st.hit(caller.session, HOLD_BEGIN, now, 2)
        {
            return Err(ActionError::RateLimited);
        }
        st.nonces
            .retain(|_, n| now.saturating_duration_since(n.issued) < NONCE_TTL);
        if st.nonces.len() >= MAX_NONCES {
            return Err(ActionError::RateLimited);
        }
        let nonce = random_nonce().map_err(|e| ActionError::Failed(e.to_string()))?;
        st.nonces.insert(
            nonce.clone(),
            Nonce {
                session: caller.session,
                action: spec.id,
                issued: now,
            },
        );
        Ok(json!({
            "nonce": nonce,
            "minHoldMs": MIN_HOLD.as_millis() as u64,
            "ttlMs": NONCE_TTL.as_millis() as u64,
        }))
    }

    /// Single use: the nonce is removed whether or not it is accepted.
    fn consume_nonce(
        &self,
        caller: Caller,
        spec: &ActionSpec,
        args: &Value,
        now: Instant,
    ) -> Result<(), ActionError> {
        let given = args
            .get("nonce")
            .and_then(Value::as_str)
            .ok_or(ActionError::HoldRequired)?;
        let found = self.state().nonces.remove(given);
        let n = found.ok_or_else(|| ActionError::NotAllowed("the hold is not valid".into()))?;
        if n.session != caller.session || n.action != spec.id {
            return Err(ActionError::NotAllowed("the hold is not valid".into()));
        }
        let age = now.saturating_duration_since(n.issued);
        if age < MIN_HOLD {
            return Err(ActionError::NotAllowed("the hold was too short".into()));
        }
        if age >= NONCE_TTL {
            return Err(ActionError::NotAllowed("the hold expired".into()));
        }
        Ok(())
    }
}

fn random_nonce() -> Result<String, getrandom::Error> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b)?;
    let mut s = String::with_capacity(32);
    for x in b {
        let _ = write!(s, "{x:02x}");
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> Actions {
        let a = Actions::new(Arc::new(StubExecutor));
        let data = json!({"actions": [
            {"id": "t.safe", "kind": "test", "risk": "safe", "max_per_sec": 3},
            {"id": "t.danger", "kind": "test", "risk": "dangerous", "enabled": true, "max_per_sec": 100},
            {"id": "t.off", "kind": "test", "risk": "dangerous"},
            {"id": "t.launch", "kind": "launch", "risk": "confirm", "options": {"program": "notepad"}},
            {"id": "t.media", "kind": "media"},
        ]});
        a.set_registry(parse_registry(&data).expect("registry"));
        a
    }

    const C: Caller = Caller {
        session: 1,
        trusted: true,
        dangerous: true,
    };

    async fn run(
        a: &Actions,
        id: &str,
        args: Value,
        now: Instant,
    ) -> Result<Option<Value>, ActionError> {
        a.invoke(C, id, &args, now).await
    }

    #[tokio::test]
    async fn unknown_id_is_rejected() {
        let a = registry();
        let e = run(&a, "rm -rf", Value::Null, Instant::now()).await;
        assert_eq!(e, Err(ActionError::UnknownAction("rm -rf".into())));
        assert_eq!(e.unwrap_err().code(), "unknown_action");
    }

    #[tokio::test]
    async fn safe_action_runs_and_rate_limits_per_action() {
        let a = registry();
        let t = Instant::now();
        for _ in 0..3 {
            assert_eq!(run(&a, "t.safe", Value::Null, t).await, Ok(None));
        }
        assert_eq!(
            run(&a, "t.safe", Value::Null, t).await,
            Err(ActionError::RateLimited)
        );
        // The window slides: a second later it works again.
        let later = t + Duration::from_millis(1001);
        assert_eq!(run(&a, "t.safe", Value::Null, later).await, Ok(None));
    }

    #[tokio::test]
    async fn session_wide_limit_applies_over_all_ids() {
        let a = Actions::new(Arc::new(StubExecutor));
        let specs: Vec<Value> = (0..30)
            .map(|i| json!({"id": format!("a{i}"), "kind": "noop"}))
            .collect();
        a.set_registry(parse_registry(&json!({ "actions": specs })).expect("registry"));
        let t = Instant::now();
        for i in 0..20 {
            assert!(run(&a, &format!("a{i}"), Value::Null, t).await.is_ok());
        }
        assert_eq!(
            run(&a, "a21", Value::Null, t).await,
            Err(ActionError::RateLimited)
        );
        // Another session has its own budget.
        let other = Caller {
            session: 2,
            trusted: true,
            dangerous: true,
        };
        assert!(a.invoke(other, "a21", &Value::Null, t).await.is_ok());
    }

    #[tokio::test]
    async fn dangerous_requires_hold_nonce() {
        let a = registry();
        let t = Instant::now();
        assert_eq!(
            run(&a, "t.danger", Value::Null, t).await,
            Err(ActionError::HoldRequired)
        );
        let begin = run(&a, HOLD_BEGIN, json!({"action": "t.danger"}), t)
            .await
            .expect("begin")
            .expect("data");
        let nonce = begin["nonce"].as_str().expect("nonce").to_string();
        let args = json!({ "nonce": nonce });
        // Too early.
        let early = t + Duration::from_millis(100);
        assert!(matches!(
            run(&a, "t.danger", args.clone(), early).await,
            Err(ActionError::NotAllowed(_))
        ));
        // The nonce was spent by the failed try.
        let ok_time = t + Duration::from_millis(600) + Duration::from_secs(2);
        assert!(run(&a, "t.danger", args, ok_time).await.is_err());
        // A fresh nonce after a proper hold works once.
        let t2 = ok_time + Duration::from_secs(2);
        let n2 = run(&a, HOLD_BEGIN, json!({"action": "t.danger"}), t2)
            .await
            .expect("begin")
            .expect("data")["nonce"]
            .as_str()
            .expect("nonce")
            .to_string();
        let args = json!({ "nonce": n2 });
        let t3 = t2 + Duration::from_millis(700);
        assert_eq!(run(&a, "t.danger", args.clone(), t3).await, Ok(None));
        let t4 = t3 + Duration::from_secs(2);
        assert!(run(&a, "t.danger", args, t4).await.is_err());
    }

    #[tokio::test]
    async fn nonce_is_bound_to_session_and_action_and_expires() {
        let a = registry();
        let t = Instant::now();
        let n = run(&a, HOLD_BEGIN, json!({"action": "t.danger"}), t)
            .await
            .expect("begin")
            .expect("data")["nonce"]
            .as_str()
            .expect("nonce")
            .to_string();
        let thief = Caller {
            session: 9,
            trusted: true,
            dangerous: true,
        };
        let r = a
            .invoke(
                thief,
                "t.danger",
                &json!({"nonce": n}),
                t + Duration::from_secs(1),
            )
            .await;
        assert!(matches!(r, Err(ActionError::NotAllowed(_))));
        let n = run(
            &a,
            HOLD_BEGIN,
            json!({"action": "t.danger"}),
            t + Duration::from_secs(5),
        )
        .await
        .expect("begin")
        .expect("data")["nonce"]
            .as_str()
            .expect("nonce")
            .to_string();
        let r = run(
            &a,
            "t.danger",
            json!({"nonce": n}),
            t + Duration::from_secs(5) + NONCE_TTL,
        )
        .await;
        assert!(matches!(r, Err(ActionError::NotAllowed(_))));
    }

    #[tokio::test]
    async fn disabled_untrusted_and_hold_on_safe_are_refused() {
        let a = registry();
        let t = Instant::now();
        assert!(matches!(
            run(&a, "t.off", Value::Null, t).await,
            Err(ActionError::NotAllowed(_))
        ));
        assert!(matches!(
            run(&a, HOLD_BEGIN, json!({"action": "t.off"}), t).await,
            Err(ActionError::NotAllowed(_))
        ));
        assert!(matches!(
            run(&a, HOLD_BEGIN, json!({"action": "t.safe"}), t).await,
            Err(ActionError::InvalidArgs(_))
        ));
        let lan = Caller {
            session: 3,
            trusted: false,
            dangerous: true,
        };
        assert!(matches!(
            a.invoke(lan, "t.safe", &Value::Null, t).await,
            Err(ActionError::NotAllowed(_))
        ));
    }

    #[tokio::test]
    async fn stub_executor_reports_what_it_cannot_do() {
        let a = registry();
        let t = Instant::now();
        let e = run(&a, "t.launch", Value::Null, t).await.unwrap_err();
        assert_eq!(e.code(), "not_available");
        let e = run(&a, "t.media", Value::Null, t).await.unwrap_err();
        assert_eq!(e.code(), "not_available");
    }

    #[test]
    fn registry_parse_rejects_bad_entries() {
        assert!(parse_registry(&json!({"actions": [{"id": "a b"}]})).is_err());
        assert!(parse_registry(&json!({"actions": [{"id": "a"}, {"id": "a"}]})).is_err());
        assert!(parse_registry(&json!({"actions": [{"id": "hold.begin"}]})).is_err());
        assert!(parse_registry(&json!({"actions": [{"id": "a", "risk": "huge"}]})).is_err());
        assert!(parse_registry(&json!({"actions": "x"})).is_err());
        assert!(parse_registry(&json!({})).expect("empty").is_empty());
    }
}

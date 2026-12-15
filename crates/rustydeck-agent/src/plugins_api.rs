//! Plugins on the agent (BLUEPRINT 16, M9): the hub adapter, the action routing, `/api/plugins/*` and the approval
//! hook route. Local listener only: every route here sits behind the local session auth.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use rd_plugins::approvals::{self, Decision, Request as ApprovalRequest, RiskLevel};
use rd_plugins::bus::{Bus, MemorySecrets, Notice, SecretStore};
use rd_plugins::declarative::UreqClient;
use rd_plugins::manager::{ActionSink, HostInfo, PluginAction, PluginManager};
use rd_plugins::store::PluginStore;
use rd_plugins::PluginError;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::watch;

use crate::actions::{ActionError, ActionSpec, Actions, BoxFuture, Executor, Risk};
use crate::hub::Hub;
use crate::server::AppState;
use crate::supervisor::{RestartPolicy, Supervisor, TaskHandle};

const MAX_ZIP_BODY: usize = 26 * 1024 * 1024;
const MAX_JSON_BODY: usize = 64 * 1024;

/// Filled once the plugin manager exists; the executor is built before it.
pub type Cell = Arc<OnceLock<Arc<PluginManager>>>;

/// The hub as plugins see it.
pub struct HubBus {
    pub hub: Arc<Hub>,
    /// Where a plugin's `notify` goes (toast and inbox). Without it the notice is only logged.
    pub notifier: Option<Arc<crate::automation::Automation>>,
}

impl HubBus {
    pub fn new(hub: Arc<Hub>, notifier: Option<Arc<crate::automation::Automation>>) -> Self {
        Self { hub, notifier }
    }
}

impl Bus for HubBus {
    fn publish(&self, topic: &str, value: Value) {
        self.hub.publish(topic, value);
    }

    fn unavailable(&self, topic: &str, reason: &str) {
        self.hub.set_unavailable(topic, reason);
    }

    fn rate(&self, topic: &str) -> Option<Duration> {
        self.hub.rate(topic)
    }

    fn watching(&self, topic: &str) -> bool {
        self.hub.is_demanded(topic)
    }

    fn changes(&self) -> watch::Receiver<u64> {
        self.hub.changes()
    }

    fn has_sessions(&self) -> bool {
        self.hub.has_sessions()
    }

    fn notify(&self, n: Notice) {
        tracing::info!(plugin = %n.plugin, level = %n.level, "plugin notice: {}", n.title);
        if let Some(auto) = &self.notifier {
            let body = json!({"title": n.title, "text": n.text, "level": n.level});
            if let Err(e) = auto.notify(&body, crate::automation::now_ms()) {
                tracing::warn!(plugin = %n.plugin, error = %e, "a plugin notification was refused");
            }
        }
    }
}

/// Routes `plugin` and `approval` actions to the plugin manager; everything else goes to `inner`.
pub struct PluginExecutor {
    inner: Arc<dyn Executor>,
    cell: Cell,
}

impl PluginExecutor {
    pub fn new(inner: Arc<dyn Executor>, cell: Cell) -> Self {
        Self { inner, cell }
    }
}

fn map_err(e: PluginError) -> ActionError {
    match e {
        PluginError::Invalid(m) => ActionError::InvalidArgs(m),
        PluginError::NotFound(m) => ActionError::NotAvailable(m),
        PluginError::Denied(m) => ActionError::NotAllowed(m),
        other => ActionError::Failed(other.to_string()),
    }
}

impl Executor for PluginExecutor {
    fn execute<'a>(
        &'a self,
        spec: &'a ActionSpec,
        args: &'a Value,
    ) -> BoxFuture<'a, Result<(), ActionError>> {
        Box::pin(async move {
            match spec.kind.as_str() {
                "plugin" => {
                    let mgr = self.cell.get().ok_or_else(|| {
                        ActionError::NotAvailable("plugins are not running".into())
                    })?;
                    let plugin = spec
                        .options
                        .get("plugin")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let action = spec
                        .options
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    mgr.act(plugin, action, args.clone())
                        .await
                        .map(|_| ())
                        .map_err(map_err)
                }
                "approval" => {
                    let mgr = self.cell.get().ok_or_else(|| {
                        ActionError::NotAvailable("plugins are not running".into())
                    })?;
                    answer_approval(mgr, spec, args)
                }
                _ => self.inner.execute(spec, args).await,
            }
        })
    }
}

/// `approval.answer` (normal) and `approval.answerHigh` (dangerous id: the agent has already checked the hold).
fn answer_approval(
    mgr: &PluginManager,
    spec: &ActionSpec,
    args: &Value,
) -> Result<(), ActionError> {
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| ActionError::InvalidArgs("args.id is required".into()))?;
    let allow = match args.get("decision").and_then(Value::as_str) {
        Some("allow") => true,
        Some("deny") => false,
        _ => {
            return Err(ActionError::InvalidArgs(
                "args.decision must be allow or deny".into(),
            ))
        }
    };
    let held = spec.id == approvals::ANSWER_HIGH_ACTION;
    mgr.approvals.answer(id, allow, held).map_err(|e| match e {
        approvals::AnswerError::HoldRequired => ActionError::HoldRequired,
        approvals::AnswerError::Unknown => ActionError::NotAvailable(e.to_string()),
    })
}

fn approval_specs() -> Vec<ActionSpec> {
    let mk = |id: &str, risk: Risk, enabled: Option<bool>| ActionSpec {
        id: id.into(),
        label: None,
        risk,
        kind: "approval".into(),
        enabled,
        max_per_sec: Some(4),
        options: Value::Null,
    };
    vec![
        mk(approvals::ANSWER_ACTION, Risk::Safe, None),
        // Dangerous, so the agent demands a hold nonce. Browser panels cannot run it: the high-risk allow only works on a phone.
        mk(approvals::ANSWER_HIGH_ACTION, Risk::Dangerous, Some(true)),
    ]
}

/// Keeps the plugin action list in the action registry.
struct Registry(Arc<Actions>);

impl ActionSink for Registry {
    fn set_plugin_actions(&self, list: Vec<PluginAction>) {
        let mut specs = approval_specs();
        specs.extend(list.into_iter().map(|a| ActionSpec {
            id: a.id,
            label: Some(a.label),
            risk: match a.risk {
                rd_plugins::manifest::Risk::Safe => Risk::Safe,
                rd_plugins::manifest::Risk::Confirm => Risk::Confirm,
                rd_plugins::manifest::Risk::Dangerous => Risk::Dangerous,
            },
            kind: "plugin".into(),
            enabled: None,
            max_per_sec: Some(4),
            options: json!({"plugin": a.plugin, "action": a.action}),
        }));
        self.0.set_extra(specs);
    }
}

pub struct PluginsHandle {
    pub manager: Arc<PluginManager>,
    _task: TaskHandle,
}

/// Open the store under `<dir>/plugins`, start the manager as one supervised task and register actions.
pub fn start(
    cell: &Cell,
    dir: &Path,
    hub: Arc<Hub>,
    actions: Arc<Actions>,
    supervisor: &Supervisor,
    port: u16,
    notifier: Option<Arc<crate::automation::Automation>>,
) -> Option<PluginsHandle> {
    let store = match PluginStore::open(&dir.join("plugins")) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            tracing::error!(error = %e, "plugins are unavailable");
            return None;
        }
    };
    #[cfg(windows)]
    let secrets: Arc<dyn SecretStore> = Arc::new(rd_plugins::keyring_store::KeyringSecrets);
    #[cfg(not(windows))]
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecrets::default());
    #[cfg(windows)]
    let _ = MemorySecrets::default;
    let host = HostInfo {
        port,
        config_dir: dir.to_path_buf(),
        token_file: dir.join("local-token"),
        exe_dir: std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from)),
    };
    let mgr = PluginManager::new(
        store,
        Arc::new(HubBus::new(hub, notifier)),
        secrets,
        Arc::new(UreqClient),
        host,
    );
    let sink = Arc::new(Registry(actions));
    sink.set_plugin_actions(Vec::new());
    mgr.set_action_sink(sink);
    let _ = cell.set(mgr.clone());
    let runner = mgr.clone();
    let task = supervisor.spawn("plugins", RestartPolicy::default(), move |cancel| {
        let m = runner.clone();
        async move {
            m.run(cancel).await;
            Ok::<(), std::convert::Infallible>(())
        }
    });
    Some(PluginsHandle {
        manager: mgr,
        _task: task,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// REST

fn err_response(e: &PluginError) -> Response {
    let status = match e {
        PluginError::Invalid(_) | PluginError::Denied(_) => StatusCode::UNPROCESSABLE_ENTITY,
        PluginError::NotFound(_) => StatusCode::NOT_FOUND,
        PluginError::Conflict(_) => StatusCode::CONFLICT,
        PluginError::Failed(_) | PluginError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, Json(json!({"error": e.to_string()}))).into_response()
}

fn json_error(status: StatusCode, m: &str) -> Response {
    (status, Json(json!({"error": m}))).into_response()
}

fn manager(st: &AppState) -> Result<Arc<PluginManager>, Response> {
    st.plugins
        .clone()
        .ok_or_else(|| json_error(StatusCode::SERVICE_UNAVAILABLE, "plugins are not available"))
}

/// Run blocking file work (hashing, copying) off the async threads.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, PluginError> + Send + 'static,
) -> Result<T, PluginError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| PluginError::failed(e.to_string()))?
}

pub fn local_routes() -> Router<AppState> {
    Router::new()
        .route("/plugins", get(list))
        .route(
            "/plugins/install",
            post(install_folder).layer(DefaultBodyLimit::max(MAX_JSON_BODY)),
        )
        .route(
            "/plugins/install-zip",
            post(install_zip).layer(DefaultBodyLimit::max(MAX_ZIP_BODY)),
        )
        .route("/plugins/{id}", get(detail).delete(uninstall))
        .route("/plugins/{id}/enable", post(enable))
        .route("/plugins/{id}/disable", post(disable))
        .route(
            "/plugins/{id}/settings",
            get(get_settings).put(put_settings),
        )
        .route(
            "/plugins/{id}/secrets/{key}",
            put(put_secret).delete(delete_secret),
        )
        .route("/plugins/{id}/actions/{action}", post(run_action))
        .route("/approvals", get(pending_approvals))
        .route(
            "/hooks/{plugin}/permission",
            post(hook_permission).layer(DefaultBodyLimit::max(MAX_JSON_BODY)),
        )
}

async fn list(State(st): State<AppState>) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    let store = mgr.store.clone();
    let running = mgr.running_ids();
    match blocking(move || Ok(store.list())).await {
        Ok(list) => Json(json!({"plugins": list, "running": running})).into_response(),
        Err(e) => err_response(&e),
    }
}

#[derive(Deserialize)]
struct InstallBody {
    path: String,
}

async fn install_folder(State(st): State<AppState>, Json(body): Json<InstallBody>) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    let store = mgr.store.clone();
    let path = PathBuf::from(body.path);
    match blocking(move || store.install_folder(&path)).await {
        Ok(o) => {
            mgr.reload();
            Json(o).into_response()
        }
        Err(e) => err_response(&e),
    }
}

async fn install_zip(State(st): State<AppState>, body: axum::body::Bytes) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    let store = mgr.store.clone();
    match blocking(move || store.install_zip(&body)).await {
        Ok(o) => {
            mgr.reload();
            Json(o).into_response()
        }
        Err(e) => err_response(&e),
    }
}

async fn detail(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    let store = mgr.store.clone();
    let secrets = mgr.secrets().clone();
    let running = mgr.running_ids().contains(&id);
    let r = blocking(move || {
        let review = store.review(&id)?;
        let settings = store.settings(&id)?;
        let secret_state: Vec<Value> = review
            .secrets
            .iter()
            .map(|k| json!({"key": k, "set": secrets.get(&id, k).is_some()}))
            .collect();
        Ok(json!({"review": review, "settings": settings, "secrets": secret_state, "running": running}))
    })
    .await;
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_response(&e),
    }
}

async fn uninstall(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    let store = mgr.store.clone();
    let secrets = mgr.secrets().clone();
    let r = blocking(move || {
        let review = store.review(&id)?;
        store.uninstall(&id)?;
        for k in &review.secrets {
            let _ = secrets.delete(&id, k);
        }
        Ok(())
    })
    .await;
    mgr.reload();
    match r {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => err_response(&e),
    }
}

#[derive(Deserialize)]
struct EnableBody {
    hash: String,
}

async fn enable(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<EnableBody>,
) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    let store = mgr.store.clone();
    let r = blocking(move || store.enable(&id, &body.hash)).await;
    mgr.reload();
    match r {
        Ok(review) => Json(review).into_response(),
        Err(e) => err_response(&e),
    }
}

async fn disable(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    let store = mgr.store.clone();
    let r = blocking(move || store.disable(&id)).await;
    mgr.reload();
    match r {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => err_response(&e),
    }
}

async fn get_settings(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    match mgr.store.settings(&id) {
        Ok(s) => Json(json!({"settings": s})).into_response(),
        Err(e) => err_response(&e),
    }
}

#[derive(Deserialize)]
struct SettingsBody {
    settings: std::collections::BTreeMap<String, Value>,
}

async fn put_settings(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<SettingsBody>,
) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    match mgr.store.put_settings(&id, &body.settings) {
        Ok(()) => {
            mgr.reload();
            match mgr.store.settings(&id) {
                Ok(s) => Json(json!({"settings": s})).into_response(),
                Err(e) => err_response(&e),
            }
        }
        Err(e) => err_response(&e),
    }
}

#[derive(Deserialize)]
struct SecretBody {
    value: String,
}

async fn put_secret(
    State(st): State<AppState>,
    UrlPath((id, key)): UrlPath<(String, String)>,
    Json(body): Json<SecretBody>,
) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    match mgr.store.is_secret_key(&id, &key) {
        Ok(true) => {}
        Ok(false) => {
            return json_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "that is not a secret setting of this plugin",
            )
        }
        Err(e) => return err_response(&e),
    }
    if body.value.is_empty() || body.value.len() > 4096 {
        return json_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "the secret must be 1 to 4096 characters",
        );
    }
    match mgr.secrets().set(&id, &key, &body.value) {
        Ok(()) => Json(json!({"key": key, "set": true})).into_response(),
        Err(m) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("cannot store the secret: {m}"),
        ),
    }
}

async fn delete_secret(
    State(st): State<AppState>,
    UrlPath((id, key)): UrlPath<(String, String)>,
) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    match mgr.store.is_secret_key(&id, &key) {
        Ok(true) => {}
        Ok(false) => {
            return json_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "that is not a secret setting of this plugin",
            )
        }
        Err(e) => return err_response(&e),
    }
    match mgr.secrets().delete(&id, &key) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(m) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &m),
    }
}

/// Run a plugin action from the editor and return its data. Dangerous actions are refused here: they need the
/// hold on a phone.
async fn run_action(
    State(st): State<AppState>,
    UrlPath((id, action)): UrlPath<(String, String)>,
    body: Option<Json<Value>>,
) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    let risky = mgr.actions().iter().any(|a| {
        a.plugin == id && a.action == action && a.risk == rd_plugins::manifest::Risk::Dangerous
    });
    if risky {
        return json_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "dangerous actions need a hold on the phone",
        );
    }
    let args = body.map_or(Value::Null, |b| b.0);
    match mgr.act(&id, &action, args).await {
        Ok(data) => Json(json!({"ok": true, "data": data})).into_response(),
        Err(e) => err_response(&e),
    }
}

async fn pending_approvals(State(st): State<AppState>) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    Json(json!({"pending": mgr.approvals.pending_count()})).into_response()
}

#[derive(Deserialize)]
struct HookBody {
    tool: String,
    #[serde(default)]
    input: Value,
    #[serde(default)]
    session: Option<String>,
}

/// One line about a tool call: the command, or the file path.
fn summarize(input: &Value) -> Option<String> {
    ["command", "file_path", "path", "url", "pattern"]
        .iter()
        .find_map(|k| input.get(k))
        .and_then(|v| match v {
            Value::String(s) => Some(s.clone()),
            Value::Array(a) => Some(
                a.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            _ => None,
        })
}

/// `POST /api/hooks/<plugin>/permission`: a tool hook asks, the panel answers. Waits up to the approval timeout.
/// The reply is `{decision: allow|deny|ask, reason}`. Timeouts deny; no connected panel answers `ask`.
async fn hook_permission(
    State(st): State<AppState>,
    UrlPath(plugin): UrlPath<String>,
    Json(body): Json<HookBody>,
) -> Response {
    let mgr = match manager(&st) {
        Ok(m) => m,
        Err(r) => return r,
    };
    if !mgr.running_ids().contains(&plugin) {
        return json_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "this plugin is not enabled",
        );
    }
    let show = mgr
        .store
        .settings(&plugin)
        .ok()
        .and_then(|s| s.get("showPrompt").and_then(Value::as_bool))
        .unwrap_or(false);
    let _ = body.session;
    let risk = approvals::classify(&body.tool, &body.input);
    let req = ApprovalRequest {
        plugin: plugin.clone(),
        title: format!("{} wants to use {}", plugin_label(&plugin), body.tool),
        tool: body.tool,
        detail: summarize(&body.input),
        show_detail: show,
        risk,
    };
    debug_assert!(matches!(risk, RiskLevel::Normal | RiskLevel::High));
    let o = mgr.approvals.request(req).await;
    let decision = match o.decision {
        Decision::Allow => "allow",
        Decision::Deny => "deny",
        Decision::Ask => "ask",
    };
    Json(json!({"decision": decision, "reason": o.reason})).into_response()
}

fn plugin_label(id: &str) -> &str {
    match id {
        "ai-claude-code" => "Claude Code",
        "ai-codex" => "Codex",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rd_plugins::bus::MemoryBus;

    #[test]
    fn summarize_prefers_command_then_path() {
        assert_eq!(summarize(&json!({"command": "ls"})).as_deref(), Some("ls"));
        assert_eq!(
            summarize(&json!({"file_path": "a.rs"})).as_deref(),
            Some("a.rs")
        );
        assert_eq!(summarize(&json!({"x": 1})), None);
    }

    #[test]
    fn approval_specs_are_split_by_risk() {
        let s = approval_specs();
        assert_eq!(s[0].risk, Risk::Safe);
        assert_eq!(s[1].risk, Risk::Dangerous);
        assert_eq!(s[1].enabled, Some(true));
    }

    #[test]
    fn a_plugin_notice_lands_in_the_inbox() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Arc::new(Hub::new());
        let actions = Arc::new(Actions::new(Arc::new(crate::actions::StubExecutor)));
        let auto = crate::automation::Automation::open(dir.path(), hub.clone(), actions);
        let bus = HubBus::new(hub.clone(), Some(auto));
        bus.notify(Notice {
            plugin: "p".into(),
            title: "Build done".into(),
            text: "all green".into(),
            level: "ok".into(),
        });
        let (_, inbox) = hub.snapshot("inbox").expect("inbox topic");
        assert_eq!(inbox["count"], 1);
        assert_eq!(inbox["items"][0]["title"], "Build done");
        assert_eq!(inbox["items"][0]["level"], "ok");
        // Without an automation the notice is only logged.
        HubBus::new(hub, None).notify(Notice {
            plugin: "p".into(),
            title: "x".into(),
            text: String::new(),
            level: "info".into(),
        });
    }

    #[test]
    fn hub_bus_publishes_to_the_hub() {
        let hub = Arc::new(Hub::new());
        let bus = HubBus::new(hub.clone(), None);
        bus.publish("plugin.x.y", json!({"a": 1}));
        assert_eq!(hub.snapshot("plugin.x.y").unwrap().1, json!({"a": 1}));
        assert!(!bus.watching("plugin.x.y") && bus.rate("plugin.x.y").is_none());
        let _ = MemoryBus::default;
    }
}

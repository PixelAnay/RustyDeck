//! Runs the enabled plugins: demand-driven start and stop (BLUEPRINT 16.3), polling for declarative and command
//! providers, a host process for process providers, actions.
//!
//! One task per enabled plugin, owned here (handles kept, aborted on removal). A plugin runs only while one of its
//! topics is watched, or for a grace period after the last watcher or action.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::approvals::Approvals;
use crate::bus::{Bus, SecretStore};
use crate::declarative::{Declarative, HttpClient, Vars};
use crate::error::PluginError;
use crate::manifest::{ActionDef, Kind, Manifest, Risk, TopicDef, API_VERSION, MIN_POLL_SECS};
use crate::process::{ProcessHost, Spawn};
use crate::runner;
use crate::store::{Loaded, PluginStore};

pub const DEFAULT_GRACE: Duration = Duration::from_secs(10);
const MAX_ACT_ARGS: usize = 16 * 1024;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
const COMMAND_CAP: usize = 256 * 1024;
const MAX_BACKOFF: Duration = Duration::from_secs(300);

/// Facts about this agent given to process providers at `initialize` (never secrets, except the path of the
/// local token file, which only the user's own programs can read).
#[derive(Debug, Clone, Default)]
pub struct HostInfo {
    pub port: u16,
    pub config_dir: PathBuf,
    pub token_file: PathBuf,
    pub exe_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginAction {
    /// `plugin.<id>.<action>`
    pub id: String,
    pub plugin: String,
    pub action: String,
    pub risk: Risk,
    pub label: String,
}

/// Receives the action list whenever the set of running plugins changes.
pub trait ActionSink: Send + Sync + 'static {
    fn set_plugin_actions(&self, actions: Vec<PluginAction>);
}

struct Runtime {
    loaded: Loaded,
    slot: tokio::sync::Mutex<Option<Arc<ProcessHost>>>,
    last_active: Mutex<Instant>,
}

impl Runtime {
    fn touch(&self) {
        *self
            .last_active
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    fn idle_for(&self) -> Duration {
        self.last_active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
    }
}

struct Task {
    signature: String,
    rt: Arc<Runtime>,
    cancel: CancellationToken,
    handle: JoinHandle<()>,
}

pub struct PluginManager {
    pub store: Arc<PluginStore>,
    pub approvals: Arc<Approvals>,
    bus: Arc<dyn Bus>,
    secrets: Arc<dyn SecretStore>,
    http: Arc<dyn HttpClient>,
    host: HostInfo,
    grace: Duration,
    reload: Notify,
    runtimes: Mutex<HashMap<String, Arc<Runtime>>>,
    sink: Mutex<Option<Arc<dyn ActionSink>>>,
}

fn signature(l: &Loaded) -> String {
    format!(
        "{}|{}",
        l.manifest.version,
        serde_json::to_string(&l.settings).unwrap_or_default()
    )
}

impl PluginManager {
    pub fn new(
        store: Arc<PluginStore>,
        bus: Arc<dyn Bus>,
        secrets: Arc<dyn SecretStore>,
        http: Arc<dyn HttpClient>,
        host: HostInfo,
    ) -> Arc<Self> {
        Arc::new(Self {
            approvals: Approvals::new(bus.clone()),
            store,
            bus,
            secrets,
            http,
            host,
            grace: DEFAULT_GRACE,
            reload: Notify::new(),
            runtimes: Mutex::default(),
            sink: Mutex::new(None),
        })
    }

    /// Same, with another idle grace period (tests).
    #[must_use]
    pub fn with_grace(self: Arc<Self>, grace: Duration) -> Arc<Self> {
        match Arc::try_unwrap(self) {
            Ok(mut m) => {
                m.grace = grace;
                Arc::new(m)
            }
            Err(a) => a,
        }
    }

    pub fn set_action_sink(&self, sink: Arc<dyn ActionSink>) {
        *self.sink.lock().unwrap_or_else(PoisonError::into_inner) = Some(sink);
    }

    pub fn secrets(&self) -> &Arc<dyn SecretStore> {
        &self.secrets
    }

    pub fn host_info(&self) -> &HostInfo {
        &self.host
    }

    /// Re-read the store: call after install, enable, disable, uninstall or a settings change.
    pub fn reload(&self) {
        self.reload.notify_one();
    }

    fn rts(&self) -> MutexGuard<'_, HashMap<String, Arc<Runtime>>> {
        self.runtimes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ids of plugins that are loaded now.
    pub fn running_ids(&self) -> Vec<String> {
        let mut v: Vec<String> = self.rts().keys().cloned().collect();
        v.sort();
        v
    }

    pub fn actions(&self) -> Vec<PluginAction> {
        let mut out = Vec::new();
        for rt in self.rts().values() {
            let m = &rt.loaded.manifest;
            for a in m.provider.iter().flat_map(|p| p.actions.iter()) {
                out.push(PluginAction {
                    id: m.action_name(&a.id),
                    plugin: m.id.clone(),
                    action: a.id.clone(),
                    risk: a.risk,
                    label: a.label.clone().unwrap_or_else(|| a.id.clone()),
                });
            }
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    fn push_actions(&self) {
        let sink = self
            .sink
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(s) = sink {
            s.set_plugin_actions(self.actions());
        }
    }

    /// Main loop. Run it as one supervised task; it returns when `cancel` fires.
    pub async fn run(self: Arc<Self>, cancel: CancellationToken) {
        let mut tasks: HashMap<String, Task> = HashMap::new();
        loop {
            let store = self.store.clone();
            let loaded = tokio::task::spawn_blocking(move || store.load_enabled())
                .await
                .unwrap_or_default();
            let ids: BTreeSet<String> = loaded.iter().map(|l| l.manifest.id.clone()).collect();
            let gone: Vec<String> = tasks
                .keys()
                .filter(|k| !ids.contains(*k))
                .cloned()
                .collect();
            for l in loaded {
                let id = l.manifest.id.clone();
                let sig = signature(&l);
                if tasks.get(&id).is_some_and(|t| t.signature == sig) {
                    continue;
                }
                if let Some(old) = tasks.remove(&id) {
                    self.stop_task(old).await;
                }
                let rt = Arc::new(Runtime {
                    loaded: l,
                    slot: tokio::sync::Mutex::new(None),
                    last_active: Mutex::new(Instant::now()),
                });
                self.rts().insert(id.clone(), rt.clone());
                let token = cancel.child_token();
                let handle = tokio::spawn(self.clone().run_plugin(rt.clone(), token.clone()));
                tasks.insert(
                    id,
                    Task {
                        signature: sig,
                        rt,
                        cancel: token,
                        handle,
                    },
                );
            }
            for id in gone {
                if let Some(t) = tasks.remove(&id) {
                    self.stop_task(t).await;
                }
                self.rts().remove(&id);
            }
            self.push_actions();
            tokio::select! {
                () = cancel.cancelled() => break,
                () = self.reload.notified() => {}
            }
        }
        for (_, t) in tasks.drain() {
            self.stop_task(t).await;
        }
        self.approvals.deny_all();
    }

    async fn stop_task(&self, t: Task) {
        t.cancel.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(5), t.handle).await;
        // The task stops its host on cancel; make sure of it if it was aborted early.
        if let Some(h) = t.rt.slot.lock().await.take() {
            h.shutdown().await;
        }
        for topic in Self::topics(&t.rt.loaded.manifest) {
            self.bus.unavailable(
                &t.rt.loaded.manifest.topic_name(&topic.id),
                "plugin stopped",
            );
        }
        self.rts().remove(&t.rt.loaded.manifest.id);
    }

    fn topics(m: &Manifest) -> Vec<&TopicDef> {
        m.provider.iter().flat_map(|p| p.topics.iter()).collect()
    }

    /// `(local topic id, requested rate)` for every topic of the plugin.
    fn demand_of(&self, m: &Manifest) -> Vec<(String, Option<Duration>)> {
        Self::topics(m)
            .into_iter()
            .map(|t| {
                let name = m.topic_name(&t.id);
                let rate = if self.bus.watching(&name) {
                    self.bus.rate(&name).or(Some(Duration::ZERO))
                } else {
                    None
                };
                (t.id.clone(), rate)
            })
            .collect()
    }

    async fn run_plugin(self: Arc<Self>, rt: Arc<Runtime>, cancel: CancellationToken) {
        match rt.loaded.manifest.kind() {
            Some(Kind::Process) => self.run_process(&rt, &cancel).await,
            Some(Kind::Declarative | Kind::Command) => self.run_poll(&rt, &cancel).await,
            None => cancel.cancelled().await,
        }
    }

    fn tick(&self) -> Duration {
        (self.grace / 4).clamp(Duration::from_millis(25), Duration::from_secs(1))
    }

    fn vars(&self, m: &Manifest) -> Vars {
        let mut v = Vars::default();
        if let Ok(s) = self.store.settings(&m.id) {
            for (k, val) in s {
                let text = match val {
                    Value::String(s) => s,
                    Value::Null => continue,
                    other => other.to_string(),
                };
                v.settings.insert(k, text);
            }
        }
        for s in m.settings.iter().filter(|s| s.kind == "secret") {
            if let Some(x) = self.secrets.get(&m.id, &s.key) {
                v.secrets.insert(s.key.clone(), x);
            }
        }
        v
    }

    async fn ensure_host(&self, rt: &Runtime) -> Result<Arc<ProcessHost>, PluginError> {
        let mut slot = rt.slot.lock().await;
        if let Some(h) = slot.as_ref() {
            if h.is_alive() {
                return Ok(h.clone());
            }
        }
        let m = &rt.loaded.manifest;
        let p = m
            .provider
            .as_ref()
            .ok_or_else(|| PluginError::failed("no provider"))?;
        let command = p.command.as_deref().unwrap_or_default();
        let program =
            runner::resolve_command(&rt.loaded.dir, command, self.host.exe_dir.as_deref())?;
        let vars = self.vars(m);
        let init = json!({
            "api": API_VERSION,
            "settings": vars.settings,
            "secrets": vars.secrets,
            "locale": "en",
            "host": {
                "port": self.host.port,
                "configDir": self.host.config_dir,
                "tokenFile": self.host.token_file,
            },
        });
        let host = ProcessHost::start(
            Spawn {
                plugin_id: &m.id,
                program: &program,
                args: &p.args,
                cwd: &rt.loaded.dir,
                topics: p.topics.iter().map(|t| t.id.clone()).collect(),
                init,
            },
            self.bus.clone(),
        )
        .await?;
        *slot = Some(host.clone());
        Ok(host)
    }

    async fn run_process(&self, rt: &Arc<Runtime>, cancel: &CancellationToken) {
        let m = &rt.loaded.manifest;
        let mut changes = self.bus.changes();
        let mut sent: BTreeMap<String, Option<u64>> = BTreeMap::new();
        let mut crashes = 0u32;
        let mut retry_at = Instant::now();
        loop {
            let dem = self.demand_of(m);
            let any = dem.iter().any(|d| d.1.is_some());
            if any {
                rt.touch();
            }
            let current = rt.slot.lock().await.clone();
            if let Some(h) = &current {
                if h.is_alive() {
                    for (topic, rate) in &dem {
                        let ms = rate.map(|r| r.as_millis() as u64);
                        if sent.get(topic) != Some(&ms) {
                            h.demand(topic, ms).await;
                            sent.insert(topic.clone(), ms);
                        }
                    }
                    if !any && rt.idle_for() >= self.grace {
                        tracing::debug!(plugin = %m.id, "idle, stopping the provider");
                        h.shutdown().await;
                        *rt.slot.lock().await = None;
                        sent.clear();
                        crashes = 0;
                    }
                } else {
                    *rt.slot.lock().await = None;
                    sent.clear();
                    crashes += 1;
                    let wait =
                        Duration::from_secs(1 << crashes.min(6)).min(Duration::from_secs(60));
                    retry_at = Instant::now() + wait;
                    for (topic, _) in &dem {
                        self.bus
                            .unavailable(&m.topic_name(topic), "the plugin stopped; restarting");
                    }
                    tracing::warn!(plugin = %m.id, ?wait, "provider exited");
                }
            } else if any && Instant::now() >= retry_at {
                if let Err(e) = self.ensure_host(rt).await {
                    crashes += 1;
                    retry_at = Instant::now() + Duration::from_secs(1 << crashes.min(6));
                    tracing::warn!(plugin = %m.id, error = %e, "cannot start the provider");
                    for (topic, _) in &dem {
                        self.bus
                            .unavailable(&m.topic_name(topic), "the plugin cannot start");
                    }
                } else {
                    continue;
                }
            }
            tokio::select! {
                () = cancel.cancelled() => {
                    if let Some(h) = rt.slot.lock().await.take() {
                        h.shutdown().await;
                    }
                    return;
                }
                _ = changes.changed() => {}
                () = tokio::time::sleep(self.tick()) => {}
            }
        }
    }

    async fn poll_once(&self, rt: &Runtime, topic: &TopicDef) -> Result<Value, PluginError> {
        let m = &rt.loaded.manifest;
        match m.kind() {
            Some(Kind::Declarative) => {
                let d = Declarative {
                    manifest: m,
                    client: self.http.as_ref(),
                };
                d.poll(topic, &self.vars(m)).await
            }
            _ => {
                let p = m
                    .provider
                    .as_ref()
                    .ok_or_else(|| PluginError::failed("no provider"))?;
                let program = runner::resolve_command(
                    &rt.loaded.dir,
                    p.command.as_deref().unwrap_or_default(),
                    self.host.exe_dir.as_deref(),
                )?;
                let args = if topic.args.is_empty() {
                    &p.args
                } else {
                    &topic.args
                };
                let out = runner::run(&program, args, &rt.loaded.dir, COMMAND_TIMEOUT, COMMAND_CAP)
                    .await?;
                if out.truncated {
                    return Err(PluginError::failed("the program printed too much"));
                }
                if out.code != Some(0) {
                    return Err(PluginError::failed(format!(
                        "the program exited with {:?}",
                        out.code
                    )));
                }
                serde_json::from_str(out.stdout.trim())
                    .map_err(|_| PluginError::failed("the program did not print JSON"))
            }
        }
    }

    async fn run_poll(&self, rt: &Arc<Runtime>, cancel: &CancellationToken) {
        let m = &rt.loaded.manifest;
        let mut changes = self.bus.changes();
        let mut due: HashMap<String, Instant> = HashMap::new();
        let mut fails: HashMap<String, u32> = HashMap::new();
        loop {
            let dem = self.demand_of(m);
            let any = dem.iter().any(|d| d.1.is_some());
            if any {
                rt.touch();
            } else if rt.idle_for() >= self.grace {
                due.clear();
            }
            let now = Instant::now();
            for (id, rate) in dem.iter().filter_map(|(i, r)| r.map(|r| (i, r))) {
                if due.get(id).is_some_and(|d| *d > now) {
                    continue;
                }
                let Some(topic) = Self::topics(m).into_iter().find(|t| &t.id == id) else {
                    continue;
                };
                let name = m.topic_name(id);
                let base =
                    Duration::from_secs(topic.every.unwrap_or(60).max(MIN_POLL_SECS)).max(rate);
                let wait = match self.poll_once(rt, topic).await {
                    Ok(v) => {
                        fails.remove(id);
                        self.bus.publish(&name, v);
                        base
                    }
                    Err(e) => {
                        let n = fails.entry(id.clone()).or_insert(0);
                        *n += 1;
                        tracing::warn!(plugin = %m.id, topic = %id, error = %e, "poll failed");
                        self.bus.unavailable(&name, &e.to_string());
                        (base * 2u32.saturating_pow((*n).min(6))).min(MAX_BACKOFF)
                    }
                };
                due.insert(id.clone(), Instant::now() + wait);
            }
            let next = due
                .values()
                .min()
                .map_or(self.tick(), |d| d.saturating_duration_since(Instant::now()));
            tokio::select! {
                () = cancel.cancelled() => return,
                _ = changes.changed() => {}
                () = tokio::time::sleep(next.min(Duration::from_secs(1)).max(Duration::from_millis(20))) => {}
            }
        }
    }

    fn runtime(&self, id: &str) -> Result<Arc<Runtime>, PluginError> {
        self.rts()
            .get(id)
            .cloned()
            .ok_or_else(|| PluginError::Denied(format!("plugin `{id}` is not enabled")))
    }

    /// Run a plugin action. Starts a process provider if needed.
    pub async fn act(&self, plugin: &str, action: &str, args: Value) -> Result<Value, PluginError> {
        if args.to_string().len() > MAX_ACT_ARGS {
            return Err(PluginError::invalid("the action arguments are too large"));
        }
        let rt = self.runtime(plugin)?;
        let m = &rt.loaded.manifest;
        let def: &ActionDef = m
            .provider
            .iter()
            .flat_map(|p| p.actions.iter())
            .find(|a| a.id == action)
            .ok_or_else(|| {
                PluginError::invalid(format!("plugin `{plugin}` has no action `{action}`"))
            })?;
        rt.touch();
        match m.kind() {
            Some(Kind::Process) => self.ensure_host(&rt).await?.act(action, args).await,
            Some(Kind::Declarative) => {
                Declarative {
                    manifest: m,
                    client: self.http.as_ref(),
                }
                .act(def, &self.vars(m))
                .await?;
                Ok(Value::Null)
            }
            _ => Err(PluginError::Denied("this plugin cannot run actions".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::{MemoryBus, MemorySecrets};
    use crate::declarative::UreqClient;

    fn setup(
        dir: &std::path::Path,
        manifest: &str,
    ) -> (Arc<PluginManager>, Arc<MemoryBus>, String) {
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("plugin.toml"), manifest).unwrap();
        let store = Arc::new(PluginStore::open(&dir.join("plugins")).unwrap());
        let o = store.install_folder(&src).unwrap();
        store.enable(&o.id, &o.review.hash).unwrap();
        let bus = Arc::new(MemoryBus::default());
        let mgr = PluginManager::new(
            store,
            bus.clone(),
            Arc::new(MemorySecrets::default()),
            Arc::new(UreqClient),
            HostInfo::default(),
        )
        .with_grace(Duration::from_millis(100));
        (mgr, bus, o.id)
    }

    #[tokio::test]
    async fn loads_enabled_plugin_lists_actions_and_unloads_on_disable() {
        let d = tempfile::tempdir().unwrap();
        let (mgr, _bus, id) = setup(
            d.path(),
            "id = \"p1\"\nname = \"P\"\nversion = \"1.0.0\"\napi = 1\n[provider]\nkind = \"process\"\ncommand = \"x\"\n[[provider.actions]]\nid = \"go\"\nrisk = \"confirm\"\n",
        );
        let cancel = CancellationToken::new();
        let h = tokio::spawn(mgr.clone().run(cancel.clone()));
        for _ in 0..100 {
            if !mgr.running_ids().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(mgr.running_ids(), vec![id.clone()]);
        let a = mgr.actions();
        assert_eq!(a[0].id, "plugin.p1.go");
        assert_eq!(a[0].risk, Risk::Confirm);
        assert!(mgr.act("p1", "nope", Value::Null).await.is_err());
        mgr.store.disable(&id).unwrap();
        mgr.reload();
        for _ in 0..100 {
            if mgr.running_ids().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(mgr.running_ids(), Vec::<String>::new());
        assert!(mgr.act("p1", "go", Value::Null).await.is_err());
        cancel.cancel();
        h.await.unwrap();
    }
}

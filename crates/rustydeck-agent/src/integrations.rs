//! Wave 1 integrations on the agent (BLUEPRINT M10, docs/topics-m10.md): Home Assistant, MQTT, OBS, GitHub,
//! calendar and feeds.
//!
//! The `rd-integrations` crate holds the clients. This module turns them into sources and actions:
//!
//! * Every integration is off until `integrations.toml` has `enabled = true` for it. A disabled or broken one leaves
//!   its topic unavailable (`not_configured` or `invalid_config`) and opens no connection.
//! * Each topic has one source behind the usual demand tracking (`demand.rs`): it runs only while a panel or a rule
//!   watches the topic, and stops after the grace period.
//! * Secrets (Home Assistant token, MQTT and OBS passwords, calendar URLs) come from the OS keyring. The editor sets
//!   them through `PUT /api/integrations/secrets/<name>` and can never read them back.
//! * Actions (`ha.toggle`, `mqtt.publish`, `obs.setScene`, `obs.record`, `obs.stream`) exist only for the integrations
//!   that are on. The phone sends ids and small typed arguments, never URLs or topics.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use futures_util::future::BoxFuture;
use rd_integrations::calendar::{self, CalendarClient, CalendarConfig};
use rd_integrations::feeds::{self, FeedsClient, FeedsConfig};
use rd_integrations::github::{self, GithubClient, GithubConfig};
use rd_integrations::ha::{self, HaClient, HaConfig, ToggleArgs};
use rd_integrations::mqtt::{self, MqttConfig, MqttHandle, MqttTopic};
use rd_integrations::net::HostPolicy;
use rd_integrations::obs::{self, ObsConfig, ObsSession, ObsTopic, OutputMode};
use rd_integrations::secrets::{keys, MemoryStore, SecretStore};
use rd_integrations::IntegrationError;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::actions::{ActionError, ActionSpec, Actions, Executor, Risk};
use crate::demand;
use crate::hub::Hub;
use crate::links;
use crate::server::AppState;
use crate::source::{Source, SourceCtx, SourceError, TopicSpec};
use crate::sources::state as phone_state;
use crate::supervisor::{Supervisor, TaskHandle};

/// Filled once the integrations exist; the executor is built before them.
pub type Cell = Arc<OnceLock<Arc<Integrations>>>;

/// How long a source waits before it tries an unreachable service again.
const RETRY: Duration = Duration::from_secs(5);
const MAX_SECRET: usize = 4096;
const MAX_CALENDAR_URL: usize = 2048;
const MAX_OPML: usize = 1024 * 1024;

// ---------------------------------------------------------------------------------------------------------------
// Configuration

/// The `integrations` config section, parsed section by section so one broken table does not switch off the rest.
#[derive(Debug, Clone, Default)]
pub struct IntegrationsConfig {
    pub ha: HaConfig,
    pub mqtt: MqttConfig,
    pub obs: ObsConfig,
    pub github: GithubConfig,
    pub calendar: CalendarConfig,
    pub feeds: FeedsConfig,
    /// Table name to the reason it is not usable. Such a table counts as off.
    pub problems: BTreeMap<&'static str, String>,
}

fn section<T: DeserializeOwned + Default>(
    data: &Value,
    name: &'static str,
    problems: &mut BTreeMap<&'static str, String>,
) -> T {
    match data.get(name) {
        None | Some(Value::Null) => T::default(),
        Some(v) => serde_json::from_value(v.clone()).unwrap_or_else(|e| {
            problems.insert(name, e.to_string());
            T::default()
        }),
    }
}

impl IntegrationsConfig {
    /// Parse the section. Unknown tables and keys are ignored; a table of the wrong shape is a problem.
    pub fn parse(data: &Value) -> Self {
        let mut problems = BTreeMap::new();
        let mut cfg = Self {
            ha: section(data, "home_assistant", &mut problems),
            mqtt: section(data, "mqtt", &mut problems),
            obs: section(data, "obs", &mut problems),
            github: section(data, "github", &mut problems),
            calendar: section(data, "calendar", &mut problems),
            feeds: section(data, "feeds", &mut problems),
            problems,
        };
        // Enabled tables whose settings cannot work are problems too, so the editor can say why.
        let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        let mut more: Vec<(&'static str, String)> = Vec::new();
        if cfg.ha.enabled && !cfg.problems.contains_key("home_assistant") {
            if let Err(e) = HaClient::new(cfg.ha.clone(), secrets.clone()) {
                more.push(("home_assistant", e.to_string()));
            }
        }
        if cfg.mqtt.enabled && !cfg.problems.contains_key("mqtt") {
            if let Err(e) = cfg.mqtt.validate() {
                more.push(("mqtt", e.to_string()));
            }
        }
        if cfg.obs.enabled && !cfg.problems.contains_key("obs") {
            if let Err(e) = check_obs(&cfg.obs) {
                more.push(("obs", e.to_string()));
            }
        }
        if cfg.github.enabled && !cfg.problems.contains_key("github") {
            if let Err(e) = GithubClient::system(cfg.github.clone()) {
                more.push(("github", e.to_string()));
            }
        }
        if cfg.calendar.enabled && !cfg.problems.contains_key("calendar") {
            if let Err(e) = CalendarClient::new(cfg.calendar.clone(), secrets) {
                more.push(("calendar", e.to_string()));
            }
        }
        if cfg.feeds.enabled && !cfg.problems.contains_key("feeds") {
            if let Err(e) = FeedsClient::new(cfg.feeds.clone()) {
                more.push(("feeds", e.to_string()));
            }
        }
        cfg.problems.extend(more);
        cfg
    }

    fn usable(&self, name: &'static str, enabled: bool) -> bool {
        enabled && !self.problems.contains_key(name)
    }
}

fn check_obs(cfg: &ObsConfig) -> Result<(), IntegrationError> {
    if cfg.port == 0 {
        return Err(IntegrationError::Config("obs.port must not be 0".into()));
    }
    HostPolicy::local()
        .with_allowed([cfg.host.clone()])
        .check_host_literal(&cfg.host)
        .map(|_| ())
}

/// Check a whole `integrations` section for the config API: a table of the wrong shape or settings that cannot work
/// make the save fail with the reason.
pub fn validate(data: &Value) -> Result<(), String> {
    let cfg = IntegrationsConfig::parse(data);
    match cfg.problems.iter().next() {
        Some((name, why)) => Err(format!("{name}: {why}")),
        None => Ok(()),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Shared state

/// What the sources, the actions and the HTTP routes share.
pub struct Integrations {
    cfg: watch::Sender<Arc<IntegrationsConfig>>,
    secrets: Arc<dyn SecretStore>,
    actions: Arc<Actions>,
    /// Set while the MQTT source runs.
    mqtt: Mutex<Option<MqttHandle>>,
    /// Set while the OBS source holds a session.
    obs: tokio::sync::Mutex<Option<ObsSession>>,
    /// Item id to URL per topic, from the last payload each source published (link.open).
    links: Mutex<std::collections::HashMap<String, links::LinkTable>>,
    opener: Mutex<Arc<dyn links::LinkOpener>>,
}

impl Integrations {
    pub fn new(secrets: Arc<dyn SecretStore>, actions: Arc<Actions>) -> Arc<Self> {
        let (cfg, _) = watch::channel(Arc::new(IntegrationsConfig::default()));
        Arc::new(Self {
            cfg,
            secrets,
            actions,
            mqtt: Mutex::new(None),
            obs: tokio::sync::Mutex::new(None),
            links: Mutex::new(std::collections::HashMap::new()),
            opener: Mutex::new(Arc::new(links::SystemOpener)),
        })
    }

    /// Replace how link.open opens a URL (tests).
    pub fn set_link_opener(&self, opener: Arc<dyn links::LinkOpener>) {
        *self.opener.lock().unwrap_or_else(PoisonError::into_inner) = opener;
    }

    /// Strip the URLs out of a payload about to be published and remember them for link.open.
    fn publish_value(&self, topic: &str, mut value: Value) -> Value {
        if links::TOPICS.contains(&topic) {
            let table = links::prepare(topic, &mut value);
            self.links
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(topic.to_owned(), table);
        }
        value
    }

    /// The current configuration.
    pub fn config(&self) -> Arc<IntegrationsConfig> {
        self.cfg.borrow().clone()
    }

    /// Take a new `integrations` section: sources restart on it and the action list follows.
    pub fn apply(&self, data: &Value) {
        let cfg = Arc::new(IntegrationsConfig::parse(data));
        for (name, why) in &cfg.problems {
            tracing::warn!(integration = name, error = %why, "integration settings are not usable; it stays off");
        }
        self.actions
            .set_extra_group("integrations", action_specs(&cfg));
        self.cfg.send_replace(cfg);
    }

    fn secrets(&self) -> Arc<dyn SecretStore> {
        self.secrets.clone()
    }

    async fn obs_step(&self, cfg: &ObsConfig) -> Result<ObsTopic, IntegrationError> {
        let mut guard = self.obs.lock().await;
        if guard.is_none() {
            *guard = Some(ObsSession::connect(cfg, self.secrets.as_ref()).await?);
        }
        let Some(session) = guard.as_mut() else {
            return Err(IntegrationError::Failed("no OBS session".into()));
        };
        match session.poll().await {
            Ok(t) => Ok(t),
            Err(e) => {
                *guard = None;
                Err(e)
            }
        }
    }

    /// link.open: find the URL in the agent's own last payload and open it on this PC.
    async fn open_link(&self, args: &Value) -> Result<(), ActionError> {
        let url = {
            let tables = self.links.lock().unwrap_or_else(PoisonError::into_inner);
            links::resolve(args, &tables)?
        };
        let opener = self
            .opener
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        tokio::task::spawn_blocking(move || opener.open(&url))
            .await
            .map_err(|e| ActionError::Failed(e.to_string()))?
            .map_err(ActionError::Failed)
    }

    fn mqtt_handle(&self) -> Option<MqttHandle> {
        self.mqtt
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set_mqtt_handle(&self, h: Option<MqttHandle>) {
        *self.mqtt.lock().unwrap_or_else(PoisonError::into_inner) = h;
    }
}

fn spec(id: &str, risk: Risk) -> ActionSpec {
    ActionSpec {
        id: id.into(),
        label: None,
        risk,
        kind: "integration".into(),
        enabled: None,
        max_per_sec: Some(4),
        options: Value::Null,
    }
}

/// The actions of the integrations that are on. `system` in docs/topics-m10.md is `confirm` here: a visible side
/// effect on another device, but not dangerous.
fn action_specs(cfg: &IntegrationsConfig) -> Vec<ActionSpec> {
    let mut v = Vec::new();
    if cfg.usable("home_assistant", cfg.ha.enabled) {
        v.push(spec(ha::ACTION_TOGGLE, Risk::Confirm));
    }
    if cfg.usable("mqtt", cfg.mqtt.enabled) && !cfg.mqtt.publishes.is_empty() {
        v.push(spec(mqtt::ACTION_PUBLISH, Risk::Confirm));
    }
    if cfg.usable("obs", cfg.obs.enabled) {
        v.push(spec(obs::ACTION_SET_SCENE, Risk::Safe));
        v.push(spec(obs::ACTION_RECORD, Risk::Confirm));
        v.push(spec(obs::ACTION_STREAM, Risk::Confirm));
    }
    v
}

// ---------------------------------------------------------------------------------------------------------------
// Polling sources

/// One poll of a client. The value is the topic payload.
trait Poll: Send + Sync + 'static {
    fn poll(&self) -> BoxFuture<'_, Value>;
}

fn to_value(v: &impl serde::Serialize) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// Home Assistant keeps the last good entities when a poll fails, so the panel does not flash empty.
struct HaPoll {
    client: HaClient,
    last: Mutex<Option<Value>>,
}

impl Poll for HaPoll {
    fn poll(&self) -> BoxFuture<'_, Value> {
        Box::pin(async move {
            let topic = self.client.poll().await;
            let mut v = to_value(&topic);
            let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
            if topic.ok {
                *last = Some(v["entities"].clone());
            } else if let (Some(old), Some(obj)) = (last.as_ref(), v.as_object_mut()) {
                obj.insert("entities".into(), old.clone());
            }
            v
        })
    }
}

struct GithubPoll(GithubClient<github::SystemGh>);

impl Poll for GithubPoll {
    fn poll(&self) -> BoxFuture<'_, Value> {
        Box::pin(async move { to_value(&self.0.poll().await) })
    }
}

struct CalendarPoll(CalendarClient);

impl Poll for CalendarPoll {
    fn poll(&self) -> BoxFuture<'_, Value> {
        Box::pin(async move { to_value(&self.0.poll_now().await) })
    }
}

struct FeedsPoll(FeedsClient);

impl Poll for FeedsPoll {
    fn poll(&self) -> BoxFuture<'_, Value> {
        Box::pin(async move { to_value(&self.0.poll().await) })
    }
}

type Make = fn(&Integrations, &IntegrationsConfig) -> Result<Option<Arc<dyn Poll>>, String>;

fn make_ha(host: &Integrations, cfg: &IntegrationsConfig) -> Result<Option<Arc<dyn Poll>>, String> {
    if !cfg.usable("home_assistant", cfg.ha.enabled) {
        return Ok(None);
    }
    let client = HaClient::new(cfg.ha.clone(), host.secrets()).map_err(|e| e.to_string())?;
    Ok(Some(Arc::new(HaPoll {
        client,
        last: Mutex::new(None),
    })))
}

fn make_github(
    _: &Integrations,
    cfg: &IntegrationsConfig,
) -> Result<Option<Arc<dyn Poll>>, String> {
    if !cfg.usable("github", cfg.github.enabled) {
        return Ok(None);
    }
    let client = GithubClient::system(cfg.github.clone()).map_err(|e| e.to_string())?;
    Ok(Some(Arc::new(GithubPoll(client))))
}

fn make_calendar(
    host: &Integrations,
    cfg: &IntegrationsConfig,
) -> Result<Option<Arc<dyn Poll>>, String> {
    if !cfg.usable("calendar", cfg.calendar.enabled) {
        return Ok(None);
    }
    let client =
        CalendarClient::new(cfg.calendar.clone(), host.secrets()).map_err(|e| e.to_string())?;
    Ok(Some(Arc::new(CalendarPoll(client))))
}

fn make_feeds(_: &Integrations, cfg: &IntegrationsConfig) -> Result<Option<Arc<dyn Poll>>, String> {
    if !cfg.usable("feeds", cfg.feeds.enabled) {
        return Ok(None);
    }
    let client = FeedsClient::new(cfg.feeds.clone()).map_err(|e| e.to_string())?;
    Ok(Some(Arc::new(FeedsPoll(client))))
}

/// A source that polls one client at the demanded rate and rebuilds it when the configuration changes.
struct PollSource {
    id: &'static str,
    specs: [TopicSpec; 1],
    host: Arc<Integrations>,
    make: Make,
}

/// Wait for a configuration change. `false` means the source was cancelled (or the host is gone).
async fn config_changed(
    ctx: &SourceCtx,
    rx: &mut watch::Receiver<Arc<IntegrationsConfig>>,
) -> bool {
    tokio::select! {
        r = rx.changed() => r.is_ok(),
        () = ctx.cancelled().cancelled_owned() => false,
    }
}

fn mark_off(ctx: &SourceCtx, topic: &str, why: Option<&str>) {
    match why {
        None => ctx.unavailable(topic, "not_configured"),
        Some(w) => {
            tracing::warn!(topic, error = %w, "integration settings are not usable");
            ctx.unavailable(topic, "invalid_config");
        }
    }
}

impl Source for PollSource {
    fn id(&self) -> &'static str {
        self.id
    }

    fn topics(&self) -> &[TopicSpec] {
        &self.specs
    }

    fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
        let (host, make, topic) = (self.host.clone(), self.make, self.specs[0].name);
        Box::pin(async move {
            let mut rx = host.cfg.subscribe();
            loop {
                let cfg = rx.borrow_and_update().clone();
                match make(&host, &cfg) {
                    Ok(None) => {
                        mark_off(&ctx, topic, None);
                        if !config_changed(&ctx, &mut rx).await {
                            return Ok(());
                        }
                    }
                    Err(why) => {
                        mark_off(&ctx, topic, Some(&why));
                        if !config_changed(&ctx, &mut rx).await {
                            return Ok(());
                        }
                    }
                    Ok(Some(client)) => loop {
                        let value = tokio::select! {
                            v = client.poll() => v,
                            () = ctx.cancelled().cancelled_owned() => return Ok(()),
                        };
                        ctx.publish(topic, host.publish_value(topic, value));
                        tokio::select! {
                            () = tokio::time::sleep(ctx.interval()) => {}
                            r = rx.changed() => {
                                if r.is_err() {
                                    return Ok(());
                                }
                                break;
                            }
                            () = ctx.cancelled().cancelled_owned() => return Ok(()),
                        }
                    },
                }
            }
        })
    }
}

// ---------------------------------------------------------------------------------------------------------------
// MQTT and OBS (long-lived connections)

struct MqttSource {
    host: Arc<Integrations>,
}

const MQTT_SPECS: [TopicSpec; 1] = [TopicSpec {
    name: mqtt::TOPIC_VALUES,
    min_interval: Duration::from_secs(1),
}];

impl Source for MqttSource {
    fn id(&self) -> &'static str {
        "integrations.mqtt"
    }

    fn topics(&self) -> &[TopicSpec] {
        &MQTT_SPECS
    }

    fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
        let host = self.host.clone();
        Box::pin(async move {
            let topic = mqtt::TOPIC_VALUES;
            let mut rx = host.cfg.subscribe();
            loop {
                let cfg = rx.borrow_and_update().clone();
                if !cfg.usable("mqtt", cfg.mqtt.enabled) {
                    mark_off(&ctx, topic, cfg.problems.get("mqtt").map(String::as_str));
                    if !config_changed(&ctx, &mut rx).await {
                        return Ok(());
                    }
                    continue;
                }
                let (handle, requests) = mqtt::channel(&cfg.mqtt);
                host.set_mqtt_handle(Some(handle));
                let (tx, mut out) = watch::channel(MqttTopic::default());
                let stop = CancellationToken::new();
                let session = mqtt::run(
                    cfg.mqtt.clone(),
                    host.secrets(),
                    tx,
                    requests,
                    stop.clone().cancelled_owned(),
                );
                tokio::pin!(session);
                let (keep_going, failed) = loop {
                    tokio::select! {
                        r = &mut session => break (true, r.err()),
                        changed = out.changed() => {
                            if changed.is_ok() {
                                let value = to_value(&*out.borrow_and_update());
                                ctx.publish(topic, value);
                            }
                        }
                        r = rx.changed() => break (r.is_ok(), None),
                        () = ctx.cancelled().cancelled_owned() => break (false, None),
                    }
                };
                if failed.is_none() {
                    stop.cancel();
                    // Let the client say goodbye; it ends at once when cancelled.
                    let _ = tokio::time::timeout(Duration::from_secs(2), &mut session).await;
                }
                host.set_mqtt_handle(None);
                if let Some(e) = failed {
                    let t = MqttTopic {
                        connected: false,
                        error: Some(e.to_string()),
                        values: BTreeMap::new(),
                    };
                    ctx.publish(topic, to_value(&t));
                    if !ctx.sleep(RETRY).await {
                        return Ok(());
                    }
                } else if !keep_going {
                    return Ok(());
                }
            }
        })
    }
}

struct ObsSource {
    host: Arc<Integrations>,
}

const OBS_SPECS: [TopicSpec; 1] = [TopicSpec {
    name: obs::TOPIC_STATE,
    min_interval: Duration::from_secs(1),
}];

impl Source for ObsSource {
    fn id(&self) -> &'static str {
        "integrations.obs"
    }

    fn topics(&self) -> &[TopicSpec] {
        &OBS_SPECS
    }

    fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
        let host = self.host.clone();
        Box::pin(async move {
            let topic = obs::TOPIC_STATE;
            let mut rx = host.cfg.subscribe();
            loop {
                let cfg = rx.borrow_and_update().clone();
                if !cfg.usable("obs", cfg.obs.enabled) {
                    mark_off(&ctx, topic, cfg.problems.get("obs").map(String::as_str));
                    if !config_changed(&ctx, &mut rx).await {
                        return Ok(());
                    }
                    continue;
                }
                let keep_going = loop {
                    let step = tokio::select! {
                        r = host.obs_step(&cfg.obs) => r,
                        () = ctx.cancelled().cancelled_owned() => break false,
                    };
                    let (payload, wait) = match step {
                        Ok(t) => (t, ctx.interval()),
                        Err(e) => (ObsTopic::offline(e.to_string()), RETRY),
                    };
                    ctx.publish(topic, &payload);
                    tokio::select! {
                        () = tokio::time::sleep(wait) => {}
                        r = rx.changed() => break r.is_ok(),
                        () = ctx.cancelled().cancelled_owned() => break false,
                    }
                };
                *host.obs.lock().await = None;
                if !keep_going {
                    return Ok(());
                }
            }
        })
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Start-up

pub struct IntegrationsHandle {
    pub integrations: Arc<Integrations>,
    _controllers: Vec<TaskHandle>,
}

/// Create the integrations, register their sources (all idle until a topic is watched) and the phone report action.
pub fn start(
    cell: &Cell,
    hub: &Arc<Hub>,
    supervisor: &Supervisor,
    actions: Arc<Actions>,
    secrets: Arc<dyn SecretStore>,
    grace: Duration,
) -> IntegrationsHandle {
    actions.set_extra_group("phone", phone_state::phone_action_specs());
    actions.set_extra_group("links", vec![links::action_spec()]);
    let host = Integrations::new(secrets, actions);
    let _ = cell.set(host.clone());
    let poll = |id: &'static str, topic: &'static str, secs: u64, make: Make| -> Arc<dyn Source> {
        Arc::new(PollSource {
            id,
            specs: [TopicSpec {
                name: topic,
                min_interval: Duration::from_secs(secs),
            }],
            host: host.clone(),
            make,
        })
    };
    let sources: Vec<Arc<dyn Source>> = vec![
        poll("integrations.ha", ha::TOPIC_ENTITIES, 2, make_ha),
        poll("integrations.github", github::TOPIC_STATE, 60, make_github),
        poll(
            "integrations.calendar",
            calendar::TOPIC_AGENDA,
            30,
            make_calendar,
        ),
        poll("integrations.feeds", feeds::TOPIC_ITEMS, 60, make_feeds),
        Arc::new(MqttSource { host: host.clone() }),
        Arc::new(ObsSource { host: host.clone() }),
    ];
    let controllers = sources
        .into_iter()
        .map(|s| demand::register(supervisor, hub, s, grace))
        .collect();
    IntegrationsHandle {
        integrations: host,
        _controllers: controllers,
    }
}

/// The secret store of this platform: the Windows Credential Manager; elsewhere memory only, until their keyrings
/// are added (the same as plugin secrets).
pub fn default_secrets() -> Arc<dyn SecretStore> {
    #[cfg(windows)]
    {
        Arc::new(rd_integrations::secrets::KeyringStore)
    }
    #[cfg(not(windows))]
    {
        Arc::new(MemoryStore::default())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Actions

/// Routes `integration` and `phone` actions; everything else goes to `inner`.
pub struct IntegrationExecutor {
    inner: Arc<dyn Executor>,
    cell: Cell,
    hub: Arc<Hub>,
}

impl IntegrationExecutor {
    pub fn new(inner: Arc<dyn Executor>, cell: Cell, hub: Arc<Hub>) -> Self {
        Self { inner, cell, hub }
    }
}

#[allow(clippy::needless_pass_by_value)] // used as a map_err fn pointer
fn action_error(e: IntegrationError) -> ActionError {
    let m = e.to_string();
    match e.code() {
        "not_available" => ActionError::NotAvailable(m),
        "invalid_args" => ActionError::InvalidArgs(m),
        "timeout" => ActionError::Timeout,
        "not_allowed" => ActionError::NotAllowed(m),
        _ => ActionError::Failed(m),
    }
}

fn text_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, ActionError> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 200)
        .ok_or_else(|| ActionError::InvalidArgs(format!("args.{key} must be a short text")))
}

fn mode_arg(args: &Value) -> Result<OutputMode, ActionError> {
    match args.get("mode") {
        None | Some(Value::Null) => Ok(OutputMode::Toggle),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| {
            ActionError::InvalidArgs("args.mode must be toggle, start or stop".into())
        }),
    }
}

impl IntegrationExecutor {
    async fn run(
        &self,
        host: &Integrations,
        spec: &ActionSpec,
        args: &Value,
    ) -> Result<(), ActionError> {
        let cfg = host.config();
        match spec.id.as_str() {
            ha::ACTION_TOGGLE => {
                let args: ToggleArgs = serde_json::from_value(args.clone())
                    .map_err(|e| ActionError::InvalidArgs(e.to_string()))?;
                if !cfg.usable("home_assistant", cfg.ha.enabled) {
                    return Err(ActionError::NotAvailable("Home Assistant is off".into()));
                }
                let client = HaClient::new(cfg.ha.clone(), host.secrets()).map_err(action_error)?;
                client.toggle(&args).await.map_err(action_error)
            }
            mqtt::ACTION_PUBLISH => {
                let id = text_arg(args, "id")?;
                let handle = host.mqtt_handle().ok_or_else(|| {
                    ActionError::NotAvailable(
                        "MQTT is not connected (it connects while a page that uses it is open)"
                            .into(),
                    )
                })?;
                handle.publish(id).map_err(action_error)
            }
            obs::ACTION_SET_SCENE | obs::ACTION_RECORD | obs::ACTION_STREAM => {
                let scene = if spec.id == obs::ACTION_SET_SCENE {
                    Some(text_arg(args, "scene")?)
                } else {
                    None
                };
                let mode = if scene.is_none() {
                    mode_arg(args)?
                } else {
                    OutputMode::Toggle
                };
                let mut guard = host.obs.lock().await;
                let Some(session) = guard.as_mut() else {
                    return Err(ActionError::NotAvailable(
                        "OBS is not connected (it connects while a page that uses it is open)"
                            .into(),
                    ));
                };
                let result = match (spec.id.as_str(), scene) {
                    (obs::ACTION_SET_SCENE, Some(s)) => session.set_scene(s).await,
                    (obs::ACTION_RECORD, _) => session.record(mode).await,
                    _ => session.stream(mode).await,
                };
                result.map_err(action_error)
            }
            other => Err(ActionError::NotAvailable(format!(
                "unknown integration action {other}"
            ))),
        }
    }
}

impl Executor for IntegrationExecutor {
    fn execute<'a>(
        &'a self,
        spec: &'a ActionSpec,
        args: &'a Value,
    ) -> crate::actions::BoxFuture<'a, Result<(), ActionError>> {
        Box::pin(async move {
            match spec.kind.as_str() {
                "integration" => {
                    let host = self.cell.get().ok_or_else(|| {
                        ActionError::NotAvailable("integrations are not running".into())
                    })?;
                    self.run(host, spec, args).await
                }
                "phone" => phone_state::run_phone_action(&self.hub, spec, args),
                "link" => {
                    let host = self.cell.get().ok_or_else(|| {
                        ActionError::NotAvailable("integrations are not running".into())
                    })?;
                    host.open_link(args).await
                }
                _ => self.inner.execute(spec, args).await,
            }
        })
    }
}

// ---------------------------------------------------------------------------------------------------------------
// HTTP (local listener only, behind the local session)

/// The keyring entry for a secret name the editor may set, or `None`.
fn secret_key(name: &str) -> Option<String> {
    match name {
        "ha.token" => Some(keys::HA_TOKEN.to_owned()),
        "mqtt.password" => Some(keys::MQTT_PASSWORD.to_owned()),
        "obs.password" => Some(keys::OBS_PASSWORD.to_owned()),
        other => other
            .strip_prefix("calendar.url.")
            .filter(|id| valid_source_id(id))
            .map(|id| format!("{}{id}", keys::CALENDAR_URL_PREFIX)),
    }
}

fn valid_source_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn json_error(status: StatusCode, m: &str) -> Response {
    (status, Json(json!({"error": m}))).into_response()
}

fn integrations(st: &AppState) -> Result<Arc<Integrations>, Response> {
    st.integrations.clone().ok_or_else(|| {
        json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "integrations are not available",
        )
    })
}

pub fn local_routes() -> Router<AppState> {
    Router::new()
        .route("/integrations", get(overview))
        .route(
            "/integrations/secrets/{name}",
            put(put_secret)
                .delete(delete_secret)
                .layer(DefaultBodyLimit::max(MAX_SECRET + 256)),
        )
        .route(
            "/integrations/feeds/import-opml",
            post(import_opml).layer(DefaultBodyLimit::max(MAX_OPML)),
        )
}

/// Which integrations are on, why one is not usable, and which secrets are set (never their values).
async fn overview(State(st): State<AppState>) -> Response {
    let host = match integrations(&st) {
        Ok(h) => h,
        Err(r) => return r,
    };
    let cfg = host.config();
    let row = |name: &'static str, enabled: bool| json!({"enabled": enabled, "error": cfg.problems.get(name)});
    let mut names = vec![
        "ha.token".to_owned(),
        "mqtt.password".into(),
        "obs.password".into(),
    ];
    names.extend(
        cfg.calendar
            .sources
            .iter()
            .filter(|s| valid_source_id(&s.id))
            .map(|s| format!("calendar.url.{}", s.id)),
    );
    let secrets = host.secrets();
    let set = tokio::task::spawn_blocking(move || {
        names
            .into_iter()
            .map(|n| {
                let have = secret_key(&n)
                    .and_then(|k| secrets.get(&k).ok().flatten())
                    .is_some_and(|v| !v.is_empty());
                (n, Value::Bool(have))
            })
            .collect::<serde_json::Map<String, Value>>()
    })
    .await
    .unwrap_or_default();
    Json(json!({
        "integrations": {
            "home_assistant": row("home_assistant", cfg.ha.enabled),
            "mqtt": row("mqtt", cfg.mqtt.enabled),
            "obs": row("obs", cfg.obs.enabled),
            "github": row("github", cfg.github.enabled),
            "calendar": row("calendar", cfg.calendar.enabled),
            "feeds": row("feeds", cfg.feeds.enabled),
        },
        "secrets": set,
    }))
    .into_response()
}

#[derive(serde::Deserialize)]
struct SecretBody {
    value: String,
}

async fn put_secret(
    State(st): State<AppState>,
    UrlPath(name): UrlPath<String>,
    Json(body): Json<SecretBody>,
) -> Response {
    let host = match integrations(&st) {
        Ok(h) => h,
        Err(r) => return r,
    };
    let Some(key) = secret_key(&name) else {
        return json_error(StatusCode::NOT_FOUND, "there is no secret with that name");
    };
    let value = body.value.trim().to_owned();
    if value.is_empty() || value.len() > MAX_SECRET {
        return json_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "the secret must be 1 to 4096 characters",
        );
    }
    if name.starts_with("calendar.url.") {
        let ok = ["https://", "http://", "webcal://"]
            .iter()
            .any(|p| value.len() > p.len() && value[..p.len()].eq_ignore_ascii_case(p));
        if !ok || value.len() > MAX_CALENDAR_URL {
            return json_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "a calendar link starts with https://, http:// or webcal:// and is at most 2048 characters",
            );
        }
    }
    let secrets = host.secrets();
    let r = tokio::task::spawn_blocking(move || secrets.set(&key, &value)).await;
    match r {
        Ok(Ok(())) => {
            // A changed secret restarts the sources, which read it again.
            host.cfg.send_modify(|_| {});
            Json(json!({"name": name, "set": true})).into_response()
        }
        _ => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "cannot store the secret in the system keyring",
        ),
    }
}

async fn delete_secret(State(st): State<AppState>, UrlPath(name): UrlPath<String>) -> Response {
    let host = match integrations(&st) {
        Ok(h) => h,
        Err(r) => return r,
    };
    let Some(key) = secret_key(&name) else {
        return json_error(StatusCode::NOT_FOUND, "there is no secret with that name");
    };
    let secrets = host.secrets();
    match tokio::task::spawn_blocking(move || secrets.delete(&key)).await {
        Ok(Ok(())) => {
            host.cfg.send_modify(|_| {});
            StatusCode::NO_CONTENT.into_response()
        }
        _ => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "cannot remove the secret from the system keyring",
        ),
    }
}

/// `POST /api/integrations/feeds/import-opml` with the OPML file as the body: the feeds it lists, ready to store in
/// `feeds.feeds`. Nothing is saved here.
async fn import_opml(body: axum::body::Bytes) -> Response {
    let Ok(text) = std::str::from_utf8(&body) else {
        return json_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "the file is not UTF-8 text",
        );
    };
    match feeds::import_opml(text) {
        Ok(list) => Json(json!({"feeds": list})).into_response(),
        Err(e) => json_error(StatusCode::UNPROCESSABLE_ENTITY, &e.to_string()),
    }
}

//! HTTP and WebSocket listeners. Each listener has its own router and its own auth layer (BLUEPRINT 8, 10).
//!
//! - [`local_router`]: loopback only. Host and Origin are pinned (DNS rebinding, CSRF); `/api/*` needs the local
//!   session cookie or the bearer token. Serves the panel at `/panel/`, the editor at `/editor/` and artwork at
//!   `/asset/<id>` (local, USB and, for paired devices, Wi-Fi). Fonts at `/asset/font/<id>` are served on all three.
//! - [`lan_router`]: the Wi-Fi listener (HTTPS, served by `wifi`). `/ws` for paired devices only (device token or
//!   browser cookie), `POST /pair/claim`, `/healthz`, and the panel at `/panel/` while the browser panel is on. No
//!   `/api`, so the editor can never be reached from the network. Host header is pinned to this PC's addresses.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rd_protocol::{ClientMsg, ErrorBody, ServerMsg, PROTO};
use serde::Deserialize;
use serde_json::json;
use tower_http::services::ServeDir;

use crate::actions::{Actions, Caller, StubExecutor};
use crate::auth::{LocalAuth, COOKIE_NAME};
use crate::config_api::{ApiError, ConfigApi, Section};
use crate::hub::{Hub, Session};
use crate::logging::LogRing;
use crate::onboarding::{self, Onboarding};
use crate::pairing::store::Authed;
use crate::pairing::{self, Pairing};
use crate::platform::AssetStore;
use crate::supervisor::Supervisor;
use crate::wifi::WifiService;

#[derive(Clone)]
pub struct AppState {
    pub hub: Arc<Hub>,
    pub host: String,
    pub supervisor: Supervisor,
    pub auth: Arc<LocalAuth>,
    pub logs: LogRing,
    pub started: Instant,
    pub demo: bool,
    pub config: Option<Arc<ConfigApi>>,
    pub actions: Arc<Actions>,
    /// Artwork served at `/asset/<id>` on the local listener.
    pub assets: Arc<AssetStore>,
    /// First-run helpers behind `/api/onboarding/*` (local listener only). `None` answers 503.
    pub onboarding: Option<Arc<Onboarding>>,
    /// Paired devices and one-time codes (the Wi-Fi listener and `/api/devices`). `None` answers 503 or 401.
    pub pairing: Option<Arc<Pairing>>,
    /// Runtime control of the Wi-Fi listener (`/api/wifi`).
    pub wifi: Option<Arc<WifiService>>,
    /// Push values, notifications, inbox and rules (`/api/push`, `/hook/*`, ...). `None` answers 503.
    pub automation: Option<Arc<crate::automation::Automation>>,
    /// Plugin store and runtime (`/api/plugins`, `/api/hooks`). `None` answers 503.
    pub plugins: Option<Arc<rd_plugins::manager::PluginManager>>,
    /// Integrations wave 1 (`/api/integrations`). `None` answers 503.
    pub integrations: Option<Arc<crate::integrations::Integrations>>,
    /// Custom fonts (`/api/fonts`, `/asset/font/<id>`). `None` answers 503 or 404.
    pub fonts: Option<Arc<crate::fonts::Fonts>>,
    /// Weather provider and place search (`/api/weather/search`). `None` answers 503.
    pub weather: Option<Arc<crate::weather::Weather>>,
}

/// What a session may do. Every session that reaches the hub is authenticated; browsers lack dangerous actions.
#[derive(Debug, Clone, Copy)]
struct Access {
    dangerous: bool,
}

impl Access {
    const FULL: Self = Self { dangerous: true };
}

impl AppState {
    pub fn new(hub: Arc<Hub>, supervisor: Supervisor, auth: Arc<LocalAuth>, logs: LogRing) -> Self {
        Self {
            hub,
            host: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "rustydeck".into()),
            supervisor,
            auth,
            logs,
            started: Instant::now(),
            demo: false,
            config: None,
            actions: Arc::new(Actions::new(Arc::new(StubExecutor))),
            assets: Arc::new(AssetStore::default()),
            onboarding: None,
            pairing: None,
            wifi: None,
            automation: None,
            plugins: None,
            integrations: None,
            fonts: None,
            weather: None,
        }
    }

    #[must_use]
    pub fn with_demo(mut self, demo: bool) -> Self {
        self.demo = demo;
        self
    }

    #[must_use]
    pub fn with_config(mut self, config: Arc<ConfigApi>) -> Self {
        self.config = Some(config);
        self
    }

    #[must_use]
    pub fn with_assets(mut self, assets: Arc<AssetStore>) -> Self {
        self.assets = assets;
        self
    }

    #[must_use]
    pub fn with_onboarding(mut self, onboarding: Arc<Onboarding>) -> Self {
        self.onboarding = Some(onboarding);
        self
    }

    #[must_use]
    pub fn with_pairing(mut self, pairing: Arc<Pairing>) -> Self {
        self.pairing = Some(pairing);
        self
    }

    #[must_use]
    pub fn with_automation(mut self, automation: Arc<crate::automation::Automation>) -> Self {
        self.automation = Some(automation);
        self
    }

    #[must_use]
    pub fn with_plugins(mut self, plugins: Arc<rd_plugins::manager::PluginManager>) -> Self {
        self.plugins = Some(plugins);
        self
    }

    #[must_use]
    pub fn with_integrations(mut self, i: Arc<crate::integrations::Integrations>) -> Self {
        self.integrations = Some(i);
        self
    }

    #[must_use]
    pub fn with_weather(mut self, weather: Arc<crate::weather::Weather>) -> Self {
        self.weather = Some(weather);
        self
    }

    #[must_use]
    pub fn with_fonts(mut self, fonts: Arc<crate::fonts::Fonts>) -> Self {
        self.fonts = Some(fonts);
        self
    }

    #[must_use]
    pub fn with_wifi(mut self, wifi: Arc<WifiService>) -> Self {
        self.wifi = Some(wifi);
        self
    }

    #[must_use]
    pub fn with_actions(mut self, actions: Arc<Actions>) -> Self {
        self.actions = actions;
        self
    }
}

/// Router for the loopback listener bound on `port`, without the editor.
pub fn local_router(state: AppState, panel_dir: PathBuf, port: u16) -> Router {
    local_router_with_editor(state, panel_dir, None, port)
}

/// True when `dir` holds a built web app.
fn has_index(dir: &std::path::Path) -> bool {
    dir.join("index.html").is_file()
}

/// Like [`local_router`], and serves the built editor at `/editor/` when `editor_dir` has an `index.html`. The root
/// path then redirects to the editor, else to the panel.
pub fn local_router_with_editor(
    state: AppState,
    panel_dir: PathBuf,
    editor_dir: Option<PathBuf>,
    port: u16,
) -> Router {
    // Loopback is the machine owner; Host and Origin are pinned below.
    let api = Router::new()
        .route("/diagnostics", get(diagnostics))
        .route(
            "/config/{*section}",
            get(get_config)
                .put(put_config)
                .layer(DefaultBodyLimit::max(MAX_CONFIG_BODY)),
        )
        .route("/onboarding/status", get(onboarding::status))
        .route(
            "/onboarding/install-app",
            post(onboarding::install_app).layer(DefaultBodyLimit::max(onboarding::MAX_BODY)),
        )
        .merge(pairing::http::local_routes())
        .merge(crate::automation::webhook::local_routes())
        .merge(crate::plugins_api::local_routes())
        .merge(crate::integrations::local_routes())
        .merge(crate::fonts::local_routes())
        .merge(crate::weather::local_routes())
        .layer(middleware::from_fn_with_state(state.clone(), require_auth))
        // Session bootstrap takes no cookie: GET reports whether there is one, POST trades the token for it.
        .route("/session", post(login).get(session_info))
        // Webhook calls carry their own auth (open to local programs unless `requireKey`).
        .merge(crate::automation::webhook::local_hook_routes(state.clone()));
    let editor_dir = editor_dir.filter(|d| has_index(d));
    let home = if editor_dir.is_some() {
        "/editor/"
    } else {
        "/panel/"
    };
    let mut app = Router::new()
        .route("/", get(move || async move { Redirect::temporary(home) }))
        .route("/ws", get(ws_local))
        .route("/healthz", get(|| async { "ok" }))
        .route("/asset/{id}", get(asset))
        .route("/asset/font/{id}", get(crate::fonts::serve))
        .nest("/api", api)
        .nest_service(
            "/panel",
            ServeDir::new(panel_dir).append_index_html_on_directories(true),
        );
    if let Some(dir) = editor_dir {
        app = app.nest_service(
            "/editor",
            ServeDir::new(dir).append_index_html_on_directories(true),
        );
    }
    app.layer(middleware::from_fn(origin_guard))
        .layer(middleware::from_fn_with_state(Arc::new(port), host_guard))
        .with_state(state)
}

/// `GET /asset/<id>`: artwork from the in-memory store. Local, USB and (device auth, read only) Wi-Fi.
async fn asset(State(st): State<AppState>, Path(id): Path<String>) -> Response {
    st.assets.response(&id)
}

/// Router for the Wi-Fi listener (served over TLS by [`crate::wifi`]). Its own auth layers: the Host header must be
/// one of this PC's addresses or names; `/ws` needs a device token or the browser cookie; `/pair/claim` needs a
/// one-time code; the panel is served only while the browser panel is switched on. Nothing else exists here.
pub fn lan_router(state: AppState, panel_dir: PathBuf) -> Router {
    let ws = Router::new()
        .route("/ws", get(lan_ws))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            pairing::http::device_auth,
        ));
    // Custom fonts and artwork for the panel: the same device auth, read only, ids from the agent's own stores.
    let fonts = Router::new()
        .route("/asset/{id}", get(asset))
        .route("/asset/font/{id}", get(crate::fonts::serve))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            pairing::http::device_auth_read,
        ));
    let claim = Router::new()
        .route("/pair/claim", post(pairing::http::claim))
        .layer(DefaultBodyLimit::max(pairing::http::MAX_BODY));
    let panel = Router::new()
        .route("/", get(|| async { Redirect::temporary("/panel/") }))
        .nest_service(
            "/panel",
            ServeDir::new(panel_dir).append_index_html_on_directories(true),
        )
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            browser_panel_gate,
        ));
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .merge(ws)
        .merge(fonts)
        .merge(claim)
        .merge(panel)
        // Webhook key auth, off until switched on (docs/topics-m7.md, automation/webhook.rs).
        .nest_service(
            "/hook",
            crate::automation::webhook::lan_hook_router(state.clone()),
        )
        .layer(middleware::from_fn(lan_headers))
        .layer(middleware::from_fn(origin_guard))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            lan_host_guard,
        ))
        .with_state(state)
}

/// DNS rebinding on the Wi-Fi listener: `Host` must be one of this PC's own addresses or names.
async fn lan_host_guard(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let ok = match (&st.pairing, header_str(req.headers(), header::HOST)) {
        (Some(p), Some(h)) => p.hosts.allows(h),
        _ => false,
    };
    if ok {
        next.run(req).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

/// The panel is a browser feature and off by default: while it is off the paths do not exist.
async fn browser_panel_gate(State(st): State<AppState>, req: Request, next: Next) -> Response {
    if st.pairing.as_ref().is_some_and(|p| p.browser_panel()) {
        next.run(req).await
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

async fn lan_headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    res
}
fn header_str(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// DNS rebinding: the loopback listener only answers to `127.0.0.1:<port>`, `localhost:<port>` and `[::1]:<port>`.
async fn host_guard(State(port): State<Arc<u16>>, req: Request, next: Next) -> Response {
    let ok = header_str(req.headers(), header::HOST).is_some_and(|h| {
        let h = h.to_ascii_lowercase();
        [
            format!("127.0.0.1:{port}"),
            format!("localhost:{port}"),
            format!("[::1]:{port}"),
        ]
        .contains(&h)
    });
    if ok {
        next.run(req).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

/// CSRF: a request that carries `Origin` must come from the page served by this very host. Browsers that send
/// `Sec-Fetch-Site` must report `same-origin` or `none` (typed URL, bookmark).
async fn origin_guard(req: Request, next: Next) -> Response {
    let h = req.headers();
    let origin_ok = match h.get(header::ORIGIN) {
        None => true,
        Some(o) => {
            let host = header_str(h, header::HOST);
            let o = o.to_str().unwrap_or_default();
            let stripped = o
                .strip_prefix("http://")
                .or_else(|| o.strip_prefix("https://"));
            host.is_some() && stripped == host
        }
    };
    let fetch_ok = match header_str(h, header::HeaderName::from_static("sec-fetch-site")) {
        None => true,
        Some(v) => v == "same-origin" || v == "none",
    };
    if origin_ok && fetch_ok {
        next.run(req).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

const MAX_CONFIG_BODY: usize = 1024 * 1024;

pub(crate) fn is_authenticated(st: &AppState, h: &HeaderMap) -> bool {
    let bearer = header_str(h, header::AUTHORIZATION)
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| st.auth.token_matches(t));
    let cookie = header_str(h, header::COOKIE)
        .and_then(LocalAuth::cookie_value)
        .is_some_and(|c| st.auth.session_valid(c));
    bearer || cookie
}

/// `/api` needs the session cookie or `Authorization: Bearer <local-token>`.
async fn require_auth(State(st): State<AppState>, req: Request, next: Next) -> Response {
    if is_authenticated(&st, req.headers()) {
        next.run(req).await
    } else {
        StatusCode::UNAUTHORIZED.into_response()
    }
}

#[derive(Deserialize)]
struct LoginBody {
    token: String,
}

async fn login(State(st): State<AppState>, Json(body): Json<LoginBody>) -> Response {
    if !st.auth.token_matches(&body.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let session = match st.auth.mint_session() {
        Ok(s) => s,
        Err(e) => {
            tracing::error!(error = %e, "cannot create a session");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let cookie = format!("{COOKIE_NAME}={session}; HttpOnly; SameSite=Strict; Path=/");
    match HeaderValue::from_str(&cookie) {
        Ok(v) => (StatusCode::NO_CONTENT, [(header::SET_COOKIE, v)]).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn session_info(State(st): State<AppState>, headers: HeaderMap) -> Json<serde_json::Value> {
    Json(json!({
        "authenticated": is_authenticated(&st, &headers),
        "agentVersion": env!("CARGO_PKG_VERSION"),
        "demo": st.demo,
    }))
}

fn json_error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

fn versioned_response(status: StatusCode, v: &crate::config_api::Versioned) -> Response {
    match HeaderValue::from_str(&format!("\"{}\"", v.revision)) {
        Ok(tag) => (status, [(header::ETAG, tag)], Json(v)).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn api_error_response(e: ApiError) -> Response {
    match e {
        ApiError::InvalidSection(_) => json_error(StatusCode::BAD_REQUEST, "invalid section"),
        ApiError::NotFound(_) => json_error(StatusCode::NOT_FOUND, "unknown section"),
        ApiError::Invalid(m) => json_error(StatusCode::BAD_REQUEST, &m),
        ApiError::Conflict(current) => versioned_response(StatusCode::CONFLICT, &current),
        ApiError::Config(err) => {
            tracing::error!(error = %err, "config request failed");
            json_error(StatusCode::INTERNAL_SERVER_ERROR, "config error")
        }
    }
}

#[allow(clippy::result_large_err)]
fn config_of(st: &AppState) -> Result<Arc<ConfigApi>, Response> {
    st.config
        .clone()
        .ok_or_else(|| json_error(StatusCode::SERVICE_UNAVAILABLE, "config is not available"))
}

async fn get_config(State(st): State<AppState>, Path(section): Path<String>) -> Response {
    let cfg = match config_of(&st) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let section = match Section::parse(&section) {
        Ok(s) => s,
        Err(e) => return api_error_response(e),
    };
    match tokio::task::spawn_blocking(move || cfg.get(&section)).await {
        Ok(Ok(v)) => versioned_response(StatusCode::OK, &v),
        Ok(Err(e)) => api_error_response(e),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn put_config(
    State(st): State<AppState>,
    Path(section): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let cfg = match config_of(&st) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let section = match Section::parse(&section) {
        Ok(s) => s,
        Err(e) => return api_error_response(e),
    };
    let Some(expected) = header_str(&headers, header::IF_MATCH) else {
        return json_error(StatusCode::PRECONDITION_REQUIRED, "If-Match is required");
    };
    let expected = expected
        .trim()
        .trim_start_matches("W/")
        .trim_matches('"')
        .to_string();
    let Ok(data) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return json_error(StatusCode::BAD_REQUEST, "the body is not valid JSON");
    };
    match tokio::task::spawn_blocking(move || cfg.put(&section, &expected, &data)).await {
        Ok(Ok(v)) => versioned_response(StatusCode::OK, &v),
        Ok(Err(e)) => api_error_response(e),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// Basic diagnostics. Nothing secret goes in here: the token is a `Secret` and never reaches a topic or a log.
async fn diagnostics(State(st): State<AppState>) -> Json<serde_json::Value> {
    Json(json!({
        "agent": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "host": st.host,
        "uptimeSecs": st.started.elapsed().as_secs(),
        "sessions": st.hub.session_count(),
        "topics": st.hub.stats(),
        "tasks": st.supervisor.health(),
        "recentLogs": st.logs.lines(),
    }))
}

const MAX_FRAME: usize = 256 * 1024;

/// `/ws` on the loopback listener (editor preview, PC-side panel).
async fn ws_local(State(st): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.max_frame_size(MAX_FRAME)
        .on_upgrade(move |socket| run_session(socket, st, Access::FULL))
}

/// `/ws` on the Wi-Fi listener. `device_auth` has already put the [`Authed`] device in the request.
async fn lan_ws(
    State(st): State<AppState>,
    axum::Extension(auth): axum::Extension<Authed>,
    ws: WebSocketUpgrade,
) -> Response {
    let Some(p) = st.pairing.clone() else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    ws.max_frame_size(MAX_FRAME)
        .on_upgrade(move |socket| run_lan_session(socket, st, p, auth))
}

/// A paired device's session. Revoking, blocking or turning Wi-Fi off cancels it: the client gets `bye` `revoked`.
async fn run_lan_session(mut socket: WebSocket, st: AppState, p: Arc<Pairing>, auth: Authed) {
    let Some(guard) = p.register(&auth) else {
        let _ = socket.send(Message::Close(None)).await;
        return;
    };
    let access = Access {
        dangerous: auth.kind.may_run_dangerous(),
    };
    let session = st.hub.open_session();
    let cancel = guard.cancelled();
    let revoked = {
        let run = run_session_loop(&mut socket, &st, &session, access);
        tokio::select! {
            () = run => false,
            () = cancel.cancelled() => true,
        }
    };
    if revoked {
        let _ = send(
            &mut socket,
            &ServerMsg::Bye {
                reason: "revoked".into(),
            },
        )
        .await;
        let _ = socket.send(Message::Close(None)).await;
        // Finish the close handshake: dropping a socket with unread data resets the connection and can eat `bye`.
        let _ = tokio::time::timeout(Duration::from_secs(1), async {
            while let Some(Ok(_)) = socket.recv().await {}
        })
        .await;
    }
    st.actions.forget_session(session.id());
    drop(session);
    drop(guard);
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

async fn send(socket: &mut WebSocket, msg: &ServerMsg) -> bool {
    match serde_json::to_string(msg) {
        Ok(s) => socket.send(Message::text(s)).await.is_ok(),
        Err(e) => {
            tracing::error!("serialize failed: {e}");
            true
        }
    }
}

/// Session handler for the USB listener. The USB router has already checked the device key and the pinned
/// certificate, so ct is trusted here.
pub fn usb_session_handler(state: AppState) -> crate::usb::SessionHandler {
    Arc::new(move |socket| {
        let st = state.clone();
        Box::pin(run_session(socket, st, Access::FULL))
    })
}

async fn run_session(mut socket: WebSocket, st: AppState, access: Access) {
    let session = st.hub.open_session();
    run_session_loop(&mut socket, &st, &session, access).await;
    st.actions.forget_session(session.id());
}

async fn run_session_loop(
    socket: &mut WebSocket,
    st: &AppState,
    session: &Session,
    access: Access,
) {
    let mut ping = tokio::time::interval(Duration::from_secs(15));
    loop {
        tokio::select! {
            _ = ping.tick() => {
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() { return; }
            }
            msg = session.next() => {
                if !send(socket, &msg).await { return; }
            }
            incoming = socket.recv() => {
                let Some(Ok(incoming)) = incoming else { return };
                let Message::Text(text) = incoming else {
                    if matches!(incoming, Message::Close(_)) { return; }
                    continue;
                };
                let Ok(cmsg) = serde_json::from_str::<ClientMsg>(&text) else {
                    tracing::debug!("ignoring unparseable client message");
                    continue;
                };
                if !handle(socket, st, session, access, cmsg).await { return; }
            }
        }
    }
}

/// Returns `false` when the connection should close.
async fn handle(
    socket: &mut WebSocket,
    st: &AppState,
    session: &Session,
    access: Access,
    msg: ClientMsg,
) -> bool {
    match msg {
        ClientMsg::Hello { proto, .. } => {
            if proto != PROTO {
                let _ = send(
                    socket,
                    &ServerMsg::Bye {
                        reason: "update".into(),
                    },
                )
                .await;
                return false;
            }
            session.enqueue(ServerMsg::Welcome {
                proto: PROTO,
                agent: env!("CARGO_PKG_VERSION").into(),
                host: st.host.clone(),
                session: format!("s_{:x}", now_ms()),
                time: now_ms(),
                caps: vec![],
            });
        }
        ClientMsg::Sub { req, topics } => {
            for t in topics {
                session.subscribe(&t.topic, t.every);
            }
            if let Some(req) = req {
                session.enqueue(ServerMsg::Res {
                    req,
                    ok: true,
                    error: None,
                    data: None,
                });
            }
        }
        ClientMsg::Unsub { topics } => {
            for t in topics {
                session.unsubscribe(&t);
            }
        }
        ClientMsg::Resync { topic } => session.resync(&topic),
        ClientMsg::Act { req, action, args } => {
            let caller = Caller {
                session: session.id(),
                trusted: true,
                dangerous: access.dangerous,
            };
            let reply = match st
                .actions
                .invoke(caller, &action, &args, Instant::now())
                .await
            {
                Ok(data) => ServerMsg::Res {
                    req,
                    ok: true,
                    error: None,
                    data,
                },
                Err(e) => ServerMsg::Res {
                    req,
                    ok: false,
                    error: Some(ErrorBody {
                        code: e.code().into(),
                        message: e.to_string(),
                    }),
                    data: None,
                },
            };
            session.enqueue(reply);
        }
        ClientMsg::Ack { .. } => {}
        ClientMsg::Bye { .. } => return false,
    }
    true
}

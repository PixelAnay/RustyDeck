//! HTTP and WebSocket listeners. Each listener has its own router and its own auth layer (BLUEPRINT 8, 10).
//!
//! - [`local_router`]: loopback only. Host and Origin are pinned (DNS rebinding, CSRF); `/api/*` needs the local
//!   session cookie or the bearer token. Serves the panel at `/panel/`, the editor at `/editor/` and artwork at
//!   `/asset/<id>` (also on the USB listener, never on the Wi-Fi one).
//! - [`lan_router`]: the browser-on-Wi-Fi listener. Panel and `/ws` only. No `/api`, so the editor can never be
//!   reached from the network. Device auth for this listener arrives with pairing (M5).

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
use crate::platform::AssetStore;
use crate::supervisor::Supervisor;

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
    /// Set by the router constructors: whether `act` on this listener comes from an authenticated device.
    trusted: bool,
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
            trusted: false,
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
    mut state: AppState,
    panel_dir: PathBuf,
    editor_dir: Option<PathBuf>,
    port: u16,
) -> Router {
    // Loopback is the machine owner; Host and Origin are pinned below.
    state.trusted = true;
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
        .layer(middleware::from_fn_with_state(state.clone(), require_auth))
        // Session bootstrap takes no cookie: GET reports whether there is one, POST trades the token for it.
        .route("/session", post(login).get(session_info));
    let editor_dir = editor_dir.filter(|d| has_index(d));
    let home = if editor_dir.is_some() {
        "/editor/"
    } else {
        "/panel/"
    };
    let mut app = Router::new()
        .route("/", get(move || async move { Redirect::temporary(home) }))
        .route("/ws", get(ws_handler))
        .route("/healthz", get(|| async { "ok" }))
        .route("/asset/{id}", get(asset))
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

/// `GET /asset/<id>`: artwork from the in-memory store. Local and USB listeners only.
async fn asset(State(st): State<AppState>, Path(id): Path<String>) -> Response {
    st.assets.response(&id)
}

/// Router for the Wi-Fi browser listener. Panel and WebSocket only.
pub fn lan_router(mut state: AppState, panel_dir: PathBuf) -> Router {
    // No device auth yet (pairing, M5): `act` is refused on this listener.
    state.trusted = false;
    Router::new()
        .route("/", get(|| async { Redirect::temporary("/panel/") }))
        .route("/ws", get(ws_handler))
        .route("/healthz", get(|| async { "ok" }))
        .nest_service(
            "/panel",
            ServeDir::new(panel_dir).append_index_html_on_directories(true),
        )
        .layer(middleware::from_fn(origin_guard))
        .with_state(state)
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

fn is_authenticated(st: &AppState, h: &HeaderMap) -> bool {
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

async fn ws_handler(State(st): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.max_frame_size(256 * 1024)
        .on_upgrade(move |socket| run_session(socket, st))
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
pub fn usb_session_handler(mut state: AppState) -> crate::usb::SessionHandler {
    state.trusted = true;
    Arc::new(move |socket| {
        let st = state.clone();
        Box::pin(run_session(socket, st))
    })
}

async fn run_session(mut socket: WebSocket, st: AppState) {
    let session = st.hub.open_session();
    run_session_loop(&mut socket, &st, &session).await;
    st.actions.forget_session(session.id());
}

async fn run_session_loop(socket: &mut WebSocket, st: &AppState, session: &Session) {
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
                if !handle(socket, st, session, cmsg).await { return; }
            }
        }
    }
}

/// Returns `false` when the connection should close.
async fn handle(socket: &mut WebSocket, st: &AppState, session: &Session, msg: ClientMsg) -> bool {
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
                trusted: st.trusted,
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

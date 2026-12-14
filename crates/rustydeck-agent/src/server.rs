//! HTTP and WebSocket listeners. Each listener has its own router and its own auth layer (BLUEPRINT 8, 10).
//!
//! - [`local_router`]: loopback only. Host and Origin are pinned (DNS rebinding, CSRF); `/api/*` needs the local
//!   session cookie or the bearer token.
//! - [`lan_router`]: the browser-on-Wi-Fi listener. Panel and `/ws` only. No `/api`, so the editor can never be
//!   reached from the network. Device auth for this listener arrives with pairing (M5).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rd_protocol::{ClientMsg, ErrorBody, ServerMsg, PROTO};
use serde::Deserialize;
use serde_json::json;
use tower_http::services::ServeDir;

use crate::auth::{LocalAuth, COOKIE_NAME};
use crate::hub::{Hub, Session};
use crate::logging::LogRing;
use crate::supervisor::Supervisor;

#[derive(Clone)]
pub struct AppState {
    pub hub: Arc<Hub>,
    pub host: String,
    pub supervisor: Supervisor,
    pub auth: Arc<LocalAuth>,
    pub logs: LogRing,
    pub started: Instant,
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
        }
    }
}

/// Router for the loopback listener bound on `port`.
pub fn local_router(state: AppState, panel_dir: PathBuf, port: u16) -> Router {
    let api = Router::new()
        .route("/diagnostics", get(diagnostics))
        .layer(middleware::from_fn_with_state(state.clone(), require_auth))
        // Login is the one `/api` route that takes no cookie yet.
        .route("/session", post(login));
    Router::new()
        .route("/", get(|| async { Redirect::temporary("/panel/") }))
        .route("/ws", get(ws_handler))
        .route("/healthz", get(|| async { "ok" }))
        .nest("/api", api)
        .nest_service(
            "/panel",
            ServeDir::new(panel_dir).append_index_html_on_directories(true),
        )
        .layer(middleware::from_fn(origin_guard))
        .layer(middleware::from_fn_with_state(Arc::new(port), host_guard))
        .with_state(state)
}

/// Router for the Wi-Fi browser listener. Panel and WebSocket only.
pub fn lan_router(state: AppState, panel_dir: PathBuf) -> Router {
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

/// `/api` needs the session cookie or `Authorization: Bearer <local-token>`.
async fn require_auth(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let h = req.headers();
    let bearer = header_str(h, header::AUTHORIZATION)
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| st.auth.token_matches(t));
    let cookie = header_str(h, header::COOKIE)
        .and_then(LocalAuth::cookie_value)
        .is_some_and(|c| st.auth.session_valid(c));
    if bearer || cookie {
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

async fn run_session(mut socket: WebSocket, st: AppState) {
    let session = st.hub.open_session();
    let mut ping = tokio::time::interval(Duration::from_secs(15));
    loop {
        tokio::select! {
            _ = ping.tick() => {
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() { return; }
            }
            msg = session.next() => {
                if !send(&mut socket, &msg).await { return; }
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
                if !handle(&mut socket, &st, &session, cmsg).await { return; }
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
                });
            }
        }
        ClientMsg::Unsub { topics } => {
            for t in topics {
                session.unsubscribe(&t);
            }
        }
        ClientMsg::Resync { topic } => session.resync(&topic),
        ClientMsg::Act { req, action, .. } => {
            // Actions are not wired yet; answer honestly instead of pretending.
            tracing::info!(%action, "action requested");
            session.enqueue(ServerMsg::Res {
                req,
                ok: false,
                error: Some(ErrorBody {
                    code: "not_available".into(),
                    message: "Actions are not available yet.".into(),
                }),
            });
        }
        ClientMsg::Ack { .. } => {}
        ClientMsg::Bye { .. } => return false,
    }
    true
}

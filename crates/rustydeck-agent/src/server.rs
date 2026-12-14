//! Local HTTP and WebSocket server.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::Router;
use rd_protocol::{ClientMsg, ErrorBody, ServerMsg, PROTO};
use tokio::sync::broadcast::error::RecvError;
use tower_http::services::ServeDir;

use crate::hub::Hub;

#[derive(Clone)]
pub struct AppState {
    pub hub: Arc<Hub>,
    pub host: String,
}

pub fn router(hub: Arc<Hub>, panel_dir: PathBuf) -> Router {
    let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "rustydeck".into());
    Router::new()
        .route("/", get(|| async { Redirect::temporary("/panel/") }))
        .route("/ws", get(ws_handler))
        .route("/healthz", get(|| async { "ok" }))
        .nest_service(
            "/panel",
            ServeDir::new(panel_dir).append_index_html_on_directories(true),
        )
        .with_state(AppState { hub, host })
}

/// A browser sends `Origin`; it must match `Host`, or another site could drive the agent.
fn origin_allowed(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Some(host) = headers.get(header::HOST).and_then(|h| h.to_str().ok()) else {
        return false;
    };
    let origin = origin.to_str().unwrap_or_default();
    origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        == Some(host)
}

async fn ws_handler(
    State(st): State<AppState>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    if !origin_allowed(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    ws.max_frame_size(256 * 1024)
        .on_upgrade(move |socket| session(socket, st))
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

async fn send_snap(
    socket: &mut WebSocket,
    st: &AppState,
    topic: &str,
    revs: &mut HashMap<String, u64>,
) -> bool {
    if let Some((rev, data)) = st.hub.snapshot(topic) {
        revs.insert(topic.to_owned(), rev);
        return send(
            socket,
            &ServerMsg::Snap {
                topic: topic.to_owned(),
                rev,
                data,
            },
        )
        .await;
    }
    true
}

async fn session(mut socket: WebSocket, st: AppState) {
    st.hub.session_opened();
    run_session(&mut socket, &st).await;
    st.hub.session_closed();
}

async fn run_session(socket: &mut WebSocket, st: &AppState) {
    let mut rx = st.hub.subscribe();
    // Subscribed topics and the revision the client holds (0 = nothing sent yet).
    let mut revs: HashMap<String, u64> = HashMap::new();
    let mut ping = tokio::time::interval(Duration::from_secs(15));
    loop {
        tokio::select! {
            _ = ping.tick() => {
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() { return; }
            }
            upd = rx.recv() => match upd {
                Ok(u) => {
                    let Some(held) = revs.get(&u.topic).copied() else { continue };
                    let ok = if held != 0 && held == u.base {
                        revs.insert(u.topic.clone(), u.rev);
                        send(socket, &ServerMsg::Patch { topic: u.topic, base: u.base, rev: u.rev, data: u.patch }).await
                    } else {
                        send_snap(socket, st, &u.topic, &mut revs).await
                    };
                    if !ok { return; }
                }
                Err(RecvError::Lagged(_)) => {
                    let topics: Vec<String> = revs.keys().cloned().collect();
                    for t in topics {
                        if !send_snap(socket, st, &t, &mut revs).await { return; }
                    }
                }
                Err(RecvError::Closed) => return,
            },
            msg = socket.recv() => {
                let Some(Ok(msg)) = msg else { return };
                let Message::Text(text) = msg else {
                    if matches!(msg, Message::Close(_)) { return; }
                    continue;
                };
                let Ok(cmsg) = serde_json::from_str::<ClientMsg>(&text) else {
                    tracing::debug!("ignoring unparseable client message");
                    continue;
                };
                if !handle(socket, st, &mut revs, cmsg).await { return; }
            }
        }
    }
}

async fn handle(
    socket: &mut WebSocket,
    st: &AppState,
    revs: &mut HashMap<String, u64>,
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
            send(
                socket,
                &ServerMsg::Welcome {
                    proto: PROTO,
                    agent: env!("CARGO_PKG_VERSION").into(),
                    host: st.host.clone(),
                    session: format!("s_{:x}", now_ms()),
                    time: now_ms(),
                    caps: vec![],
                },
            )
            .await
        }
        ClientMsg::Sub { req, topics } => {
            for t in topics {
                revs.insert(t.topic.clone(), 0);
                if !send_snap(socket, st, &t.topic, revs).await {
                    return false;
                }
            }
            match req {
                Some(req) => {
                    send(
                        socket,
                        &ServerMsg::Res {
                            req,
                            ok: true,
                            error: None,
                        },
                    )
                    .await
                }
                None => true,
            }
        }
        ClientMsg::Unsub { topics } => {
            for t in topics {
                revs.remove(&t);
            }
            true
        }
        ClientMsg::Resync { topic } => {
            if revs.contains_key(&topic) {
                send_snap(socket, st, &topic, revs).await
            } else {
                true
            }
        }
        ClientMsg::Act { req, action, .. } => {
            // Actions are not wired yet; answer honestly instead of pretending.
            tracing::info!(%action, "action requested");
            send(
                socket,
                &ServerMsg::Res {
                    req,
                    ok: false,
                    error: Some(ErrorBody {
                        code: "not_available".into(),
                        message: "Actions are not available yet.".into(),
                    }),
                },
            )
            .await
        }
        ClientMsg::Ack { .. } => true,
        ClientMsg::Bye { .. } => false,
    }
}

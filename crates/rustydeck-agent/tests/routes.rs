//! M5.8 (start): which routes each listener exposes. Adding a route to a non-local listener must change this table
//! on purpose.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use rustydeck_agent::actions::{Actions, StubExecutor};
use rustydeck_agent::auth::LocalAuth;
use rustydeck_agent::config_api::ConfigApi;
use rustydeck_agent::hub::Hub;
use rustydeck_agent::logging::LogRing;
use rustydeck_agent::server::{self, AppState};
use rustydeck_agent::supervisor::Supervisor;
use tower::ServiceExt;

const PORT: u16 = 47600;
const LAN_PORT: u16 = 47601;
const TOKEN: &str = "test-token";

/// (method, path, exposed on the local listener, exposed on the LAN listener)
///
/// `/asset/<id>` is local and USB only and answers 404 for an unknown id, so this table cannot tell it from a
/// missing route; `tests/assets_http.rs` covers it with a stored asset on all three listeners.
const TABLE: &[(&str, &str, bool, bool)] = &[
    ("GET", "/", true, true),
    ("GET", "/healthz", true, true),
    ("GET", "/ws", true, true),
    ("GET", "/panel/", true, true),
    ("GET", "/api/session", true, false),
    ("POST", "/api/session", true, false),
    ("GET", "/api/diagnostics", true, false),
    ("GET", "/api/config/settings", true, false),
    ("PUT", "/api/config/settings", true, false),
    ("GET", "/api/config/layouts/default", true, false),
    ("PUT", "/api/config/layouts/default", true, false),
    ("GET", "/api/config/actions", true, false),
    ("GET", "/api/onboarding/status", true, false),
    ("POST", "/api/onboarding/install-app", true, false),
    ("GET", "/api", false, false),
    ("GET", "/api/", false, false),
    ("GET", "/api/anything", false, false),
    ("GET", "/api/config", false, false),
    ("GET", "/editor/", false, false),
];

fn routers() -> (Router, Router, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("dir");
    std::fs::write(dir.path().join("index.html"), "<html></html>").expect("index");
    let hub = Arc::new(Hub::new());
    let actions = Arc::new(Actions::new(Arc::new(StubExecutor)));
    let cfg_dir = tempfile::tempdir().expect("cfg");
    let cfg = ConfigApi::open(cfg_dir.path(), hub.clone(), actions.clone()).expect("config");
    // Keep the config directory alive for the test by leaking it into the router's lifetime.
    std::mem::forget(cfg_dir);
    let state = AppState::new(
        hub,
        Supervisor::new(),
        Arc::new(LocalAuth::with_token(TOKEN.into())),
        LogRing::default(),
    )
    .with_config(cfg)
    .with_actions(actions);
    let local = server::local_router(state.clone(), dir.path().to_path_buf(), PORT);
    let lan = server::lan_router(state, dir.path().to_path_buf());
    (local, lan, dir)
}

async fn status(app: &Router, method: &str, path: &str, host: &str) -> StatusCode {
    let method = Method::from_bytes(method.as_bytes()).expect("method");
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, host)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .expect("req");
    app.clone().oneshot(req).await.expect("response").status()
}

/// Exposed means the router has a handler: anything but the router's own 404 or 405.
fn exposed(s: StatusCode) -> bool {
    s != StatusCode::NOT_FOUND && s != StatusCode::METHOD_NOT_ALLOWED
}

#[tokio::test]
async fn each_listener_exposes_exactly_its_routes() {
    let (local, lan, _dir) = routers();
    for (method, path, on_local, on_lan) in TABLE {
        let s = status(&local, method, path, &format!("127.0.0.1:{PORT}")).await;
        assert_eq!(exposed(s), *on_local, "local {method} {path} -> {s}");
        let s = status(&lan, method, path, &format!("192.168.1.5:{LAN_PORT}")).await;
        assert_eq!(exposed(s), *on_lan, "lan {method} {path} -> {s}");
    }
}

#[tokio::test]
async fn lan_listener_has_no_api_even_with_a_valid_token() {
    let (_local, lan, _dir) = routers();
    for path in ["/api/session", "/api/diagnostics", "/api/config/settings"] {
        let s = status(&lan, "GET", path, "192.168.1.5:47601").await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn editor_is_local_only_when_built() {
    let dir = tempfile::tempdir().expect("dir");
    std::fs::write(dir.path().join("index.html"), "<html></html>").expect("index");
    let editor = tempfile::tempdir().expect("editor");
    std::fs::write(editor.path().join("index.html"), "editor").expect("index");
    let hub = Arc::new(Hub::new());
    let actions = Arc::new(Actions::new(Arc::new(StubExecutor)));
    let cfg_dir = tempfile::tempdir().expect("cfg");
    let cfg = ConfigApi::open(cfg_dir.path(), hub.clone(), actions.clone()).expect("config");
    let state = AppState::new(
        hub,
        Supervisor::new(),
        Arc::new(LocalAuth::with_token(TOKEN.into())),
        LogRing::default(),
    )
    .with_config(cfg)
    .with_actions(actions);
    let local = server::local_router_with_editor(
        state.clone(),
        dir.path().to_path_buf(),
        Some(editor.path().to_path_buf()),
        PORT,
    );
    let lan = server::lan_router(state, dir.path().to_path_buf());
    let local_host = format!("127.0.0.1:{PORT}");
    let lan_host = format!("192.168.1.5:{LAN_PORT}");
    assert!(exposed(
        status(&local, "GET", "/editor/", &local_host).await
    ));
    assert_eq!(
        status(&local, "GET", "/", &local_host).await,
        StatusCode::TEMPORARY_REDIRECT
    );
    for path in [
        "/editor/",
        "/editor/index.html",
        "/api/session",
        "/api/config/settings",
    ] {
        let s = status(&lan, "GET", path, &lan_host).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "lan {path}");
    }
}

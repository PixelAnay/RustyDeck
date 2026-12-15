//! `/api/integrations/*` through the local router: secrets are write-only, names are checked, the overview never
//! carries a value.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use rd_integrations::secrets::{keys, MemoryStore, SecretStore};
use rustydeck_agent::actions::{Actions, StubExecutor};
use rustydeck_agent::auth::LocalAuth;
use rustydeck_agent::hub::Hub;
use rustydeck_agent::integrations::{self, Cell, IntegrationExecutor};
use rustydeck_agent::logging::LogRing;
use rustydeck_agent::server::{self, AppState};
use rustydeck_agent::supervisor::Supervisor;
use serde_json::{json, Value};
use tower::ServiceExt;

const PORT: u16 = 47691;

struct Rig {
    app: Router,
    secrets: Arc<MemoryStore>,
    integrations: Arc<integrations::Integrations>,
    _handle: integrations::IntegrationsHandle,
    _dir: tempfile::TempDir,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let hub = Arc::new(Hub::new());
    let sup = Supervisor::new();
    let cell = Cell::default();
    let actions = Arc::new(Actions::new(Arc::new(IntegrationExecutor::new(
        Arc::new(StubExecutor),
        cell.clone(),
        hub.clone(),
    ))));
    let secrets = Arc::new(MemoryStore::default());
    let handle = integrations::start(
        &cell,
        &hub,
        &sup,
        actions.clone(),
        secrets.clone() as Arc<dyn SecretStore>,
        Duration::from_millis(100),
    );
    let state = AppState::new(
        hub,
        sup,
        Arc::new(LocalAuth::with_token("t".into())),
        LogRing::default(),
    )
    .with_actions(actions)
    .with_integrations(handle.integrations.clone());
    Rig {
        app: server::local_router(state, dir.path().to_path_buf(), PORT),
        secrets,
        integrations: handle.integrations.clone(),
        _handle: handle,
        _dir: dir,
    }
}

async fn call(
    app: &Router,
    method: &str,
    path: &str,
    auth: bool,
    body: Option<Body>,
    json_body: bool,
) -> (StatusCode, Value) {
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, format!("127.0.0.1:{PORT}"));
    if auth {
        b = b.header(header::AUTHORIZATION, "Bearer t");
    }
    if json_body {
        b = b.header(header::CONTENT_TYPE, "application/json");
    }
    let res = app
        .clone()
        .oneshot(b.body(body.unwrap_or_else(Body::empty)).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn json_call(app: &Router, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    call(
        app,
        method,
        path,
        true,
        Some(Body::from(body.to_string())),
        true,
    )
    .await
}

#[tokio::test]
async fn routes_need_the_local_session() {
    let r = rig();
    for (m, p) in [
        ("GET", "/api/integrations"),
        ("PUT", "/api/integrations/secrets/ha.token"),
        ("DELETE", "/api/integrations/secrets/ha.token"),
        ("POST", "/api/integrations/feeds/import-opml"),
    ] {
        let (s, _) = call(&r.app, m, p, false, None, false).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{m} {p}");
    }
}

#[tokio::test]
async fn secrets_are_write_only_and_checked() {
    let r = rig();
    let (s, v) = json_call(
        &r.app,
        "PUT",
        "/api/integrations/secrets/ha.token",
        json!({"value": "  super-secret-token  "}),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v, json!({"name": "ha.token", "set": true}));
    assert_eq!(
        r.secrets.get(keys::HA_TOKEN).unwrap().as_deref(),
        Some("super-secret-token"),
        "stored trimmed in the keyring store"
    );

    // The overview says which secrets exist and never what they are.
    r.integrations.apply(&json!({"calendar": {
        "enabled": true, "sources": [{"id": "work", "name": "Work"}]}}));
    let (s, v) = call(&r.app, "GET", "/api/integrations", true, None, false).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["secrets"]["ha.token"], true);
    assert_eq!(v["secrets"]["mqtt.password"], false);
    assert_eq!(v["secrets"]["calendar.url.work"], false);
    assert_eq!(v["integrations"]["calendar"]["enabled"], true);
    assert_eq!(v["integrations"]["obs"]["enabled"], false);
    assert!(!v.to_string().contains("super-secret"));

    // Calendar links are checked and stored under the source id.
    let ok = json_call(
        &r.app,
        "PUT",
        "/api/integrations/secrets/calendar.url.work",
        json!({"value": "webcal://example.com/secret/basic.ics"}),
    )
    .await;
    assert_eq!(ok.0, StatusCode::OK);
    assert!(r
        .secrets
        .get("integrations.calendar.url.work")
        .unwrap()
        .is_some());
    for bad in ["ftp://example.com/x.ics", "javascript:alert(1)", "", "   "] {
        let (s, _) = json_call(
            &r.app,
            "PUT",
            "/api/integrations/secrets/calendar.url.work",
            json!({"value": bad}),
        )
        .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{bad:?}");
    }

    // Only the known names exist: no path tricks into other keyring entries.
    for name in [
        "unknown",
        "calendar.url.",
        "calendar.url.a%2Fb",
        "calendar.url.has%20space",
        "plugins.x",
    ] {
        let (s, _) = json_call(
            &r.app,
            "PUT",
            &format!("/api/integrations/secrets/{name}"),
            json!({"value": "x"}),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{name}");
    }
    let too_long = "x".repeat(5000);
    let (s, _) = json_call(
        &r.app,
        "PUT",
        "/api/integrations/secrets/obs.password",
        json!({"value": too_long}),
    )
    .await;
    assert!(
        s == StatusCode::UNPROCESSABLE_ENTITY || s == StatusCode::PAYLOAD_TOO_LARGE,
        "{s}"
    );

    let (s, _) = call(
        &r.app,
        "DELETE",
        "/api/integrations/secrets/ha.token",
        true,
        None,
        false,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(r.secrets.get(keys::HA_TOKEN).unwrap(), None);
}

#[tokio::test]
async fn opml_import_returns_feeds_and_drops_unsafe_urls() {
    let r = rig();
    let opml = r#"<?xml version="1.0"?><opml version="2.0"><body>
      <outline text="Blog" title="Blog" type="rss" xmlUrl="https://example.com/feed.xml"/>
      <outline text="Bad" type="rss" xmlUrl="file:///etc/passwd"/>
    </body></opml>"#;
    let (s, v) = call(
        &r.app,
        "POST",
        "/api/integrations/feeds/import-opml",
        true,
        Some(Body::from(opml)),
        false,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let feeds = v["feeds"].as_array().unwrap();
    assert_eq!(feeds.len(), 1, "{v}");
    assert_eq!(feeds[0]["url"], "https://example.com/feed.xml");
    let (s, _) = call(
        &r.app,
        "POST",
        "/api/integrations/feeds/import-opml",
        true,
        Some(Body::from(vec![0xff, 0xfe, 0x00])),
        false,
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn the_overview_names_the_reason_an_integration_is_off() {
    let r = rig();
    r.integrations
        .apply(&json!({"mqtt": {"enabled": true, "host": ""}}));
    let (_, v) = call(&r.app, "GET", "/api/integrations", true, None, false).await;
    assert_eq!(v["integrations"]["mqtt"]["enabled"], true);
    assert!(v["integrations"]["mqtt"]["error"].is_string(), "{v}");
    assert_eq!(v["integrations"]["feeds"]["error"], Value::Null);
}

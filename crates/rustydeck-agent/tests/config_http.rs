//! M4.2: `/api/config/<section>` and `/api/session` on the loopback router.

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
use serde_json::{json, Value};
use tower::ServiceExt;

const PORT: u16 = 47600;
const TOKEN: &str = "test-token";
const HOST: &str = "127.0.0.1:47600";

struct Fixture {
    app: Router,
    hub: Arc<Hub>,
    dir: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("dir");
    let hub = Arc::new(Hub::new());
    let actions = Arc::new(Actions::new(Arc::new(StubExecutor)));
    let cfg = ConfigApi::open(dir.path(), hub.clone(), actions.clone()).expect("config");
    let state = AppState::new(
        hub.clone(),
        Supervisor::new(),
        Arc::new(LocalAuth::with_token(TOKEN.into())),
        LogRing::default(),
    )
    .with_config(cfg)
    .with_actions(actions)
    .with_demo(true);
    let app = server::local_router(state, std::env::temp_dir(), PORT);
    Fixture { app, hub, dir }
}

fn req(method: Method, path: &str, if_match: Option<&str>, body: Option<&Value>) -> Request<Body> {
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, HOST)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"));
    if let Some(m) = if_match {
        b = b.header(header::IF_MATCH, m);
    }
    match body {
        Some(v) => b
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string())),
        None => b.body(Body::empty()),
    }
    .expect("request")
}

async fn call(app: &Router, r: Request<Body>) -> (StatusCode, Value) {
    let resp = app.clone().oneshot(r).await.expect("response");
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body");
    let v = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, v)
}

#[tokio::test]
async fn session_reports_auth_state_without_a_cookie() {
    let f = fixture();
    let anon = Request::builder()
        .uri("/api/session")
        .header(header::HOST, HOST)
        .body(Body::empty())
        .expect("req");
    let (s, v) = call(&f.app, anon).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["authenticated"], false);
    assert_eq!(v["demo"], true);
    assert!(v["agentVersion"].is_string());
    let (s, v) = call(&f.app, req(Method::GET, "/api/session", None, None)).await;
    assert_eq!((s, &v["authenticated"]), (StatusCode::OK, &json!(true)));
}

#[tokio::test]
async fn config_requires_auth() {
    let f = fixture();
    let r = Request::builder()
        .uri("/api/config/settings")
        .header(header::HOST, HOST)
        .body(Body::empty())
        .expect("req");
    assert_eq!(call(&f.app, r).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn get_default_layout_and_settings_on_first_run() {
    let f = fixture();
    let (s, v) = call(
        &f.app,
        req(Method::GET, "/api/config/layouts/default", None, None),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(v["revision"].as_str().is_some_and(|r| r.len() == 16));
    assert_eq!(v["data"]["pages"][0]["widgets"][0]["type"], "clock");
    let (s, v) = call(&f.app, req(Method::GET, "/api/config/settings", None, None)).await;
    assert_eq!((s, &v["data"]["units"]), (StatusCode::OK, &json!("metric")));
}

#[tokio::test]
async fn put_flow_ok_conflict_and_missing_if_match() {
    let f = fixture();
    let (_, cur) = call(&f.app, req(Method::GET, "/api/config/settings", None, None)).await;
    let rev = cur["revision"].as_str().expect("rev").to_string();
    let mut data = cur["data"].clone();
    data["units"] = json!("imperial");

    let (s, _) = call(
        &f.app,
        req(Method::PUT, "/api/config/settings", None, Some(&data)),
    )
    .await;
    assert_eq!(s, StatusCode::PRECONDITION_REQUIRED);

    let tag = format!("\"{rev}\"");
    let (s, saved) = call(
        &f.app,
        req(Method::PUT, "/api/config/settings", Some(&tag), Some(&data)),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(saved["data"]["units"], "imperial");
    assert_ne!(saved["revision"], cur["revision"]);

    // Same stale revision again: 409 with the current copy.
    let (s, conflict) = call(
        &f.app,
        req(Method::PUT, "/api/config/settings", Some(&tag), Some(&data)),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(conflict["revision"], saved["revision"]);
    assert_eq!(conflict["data"]["units"], "imperial");

    // Live topic follows.
    let (_, public) = f.hub.snapshot("settings.public").expect("topic");
    assert_eq!(public["units"], "imperial");
    let text = std::fs::read_to_string(f.dir.path().join("settings.toml")).expect("file");
    assert!(text.contains("units = \"imperial\""));
}

#[tokio::test]
async fn layout_put_publishes_to_the_layout_topic() {
    let f = fixture();
    let (_, cur) = call(
        &f.app,
        req(Method::GET, "/api/config/layouts/default", None, None),
    )
    .await;
    let tag = format!("\"{}\"", cur["revision"].as_str().expect("rev"));
    let mut data = cur["data"].clone();
    data["pages"][0]["title"] = json!("Desk");
    let (s, _) = call(
        &f.app,
        req(
            Method::PUT,
            "/api/config/layouts/default",
            Some(&tag),
            Some(&data),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (_, layout) = f.hub.snapshot("layout").expect("topic");
    assert_eq!(layout["pages"][0]["title"], "Desk");
}

#[tokio::test]
async fn bad_sections_and_bodies_are_400() {
    let f = fixture();
    for path in [
        "/api/config/unknown",
        "/api/config/layouts",
        "/api/config/layouts/a/b",
        "/api/config/layouts/%2e%2e",
        "/api/config/layouts/..%2fsettings",
        "/api/config/Settings",
        "/api/config/settings.toml",
        "/api/config/layouts/default%5c..",
    ] {
        let (s, _) = call(&f.app, req(Method::GET, path, None, None)).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{path}");
    }
    let (_, cur) = call(&f.app, req(Method::GET, "/api/config/settings", None, None)).await;
    let tag = format!("\"{}\"", cur["revision"].as_str().expect("rev"));
    let r = Request::builder()
        .method(Method::PUT)
        .uri("/api/config/settings")
        .header(header::HOST, HOST)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(header::IF_MATCH, &tag)
        .body(Body::from("{not json"))
        .expect("req");
    assert_eq!(call(&f.app, r).await.0, StatusCode::BAD_REQUEST);
    let (s, _) = call(
        &f.app,
        req(
            Method::PUT,
            "/api/config/settings",
            Some(&tag),
            Some(&json!([1, 2])),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // Unknown layout profile is not created by a GET.
    let (s, _) = call(
        &f.app,
        req(Method::GET, "/api/config/layouts/kitchen", None, None),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(!f.dir.path().join("layouts/kitchen.toml").exists());
}

async fn put_get_layout(f: &Fixture, layout: &Value) -> Value {
    let path = "/api/config/layouts/default";
    let (_, cur) = call(&f.app, req(Method::GET, path, None, None)).await;
    let tag = format!("\"{}\"", cur["revision"].as_str().expect("rev"));
    let (s, put) = call(&f.app, req(Method::PUT, path, Some(&tag), Some(layout))).await;
    assert_eq!(s, StatusCode::OK, "{put}");
    let (s, got) = call(&f.app, req(Method::GET, path, None, None)).await;
    assert_eq!(s, StatusCode::OK);
    // The file on disk is what GET reads; the live topic must carry the same data.
    assert_eq!(f.hub.snapshot("layout").expect("topic").1, got["data"]);
    got["data"].clone()
}

#[tokio::test]
async fn editor_layout_shape_round_trips_through_put_and_get() {
    let f = fixture();
    // Exactly what the editor writes: schema, grid, pages with `hidden`, `at` as an object, nulls already stripped.
    let layout = json!({
        "schema": 1,
        "grid": {"cols": 12, "rows": 6},
        "pages": [
            {"id": "home", "title": "Home", "widgets": [
                {"id": "w1", "type": "clock", "at": {"x": 0, "y": 0, "w": 4, "h": 2}, "options": {"seconds": false}},
                {"id": "w2", "type": "metric", "at": {"x": 4, "y": 0, "w": 4, "h": 3},
                 "options": {"metric": "sys.cpu.usage", "style": "gauge", "warnAt": 70}}
            ]},
            {"id": "spare", "title": "Spare", "hidden": true, "widgets": []}
        ]
    });
    assert_eq!(put_get_layout(&f, &layout).await, layout);
}

#[tokio::test]
async fn legacy_layouts_without_a_grid_stay_readable() {
    let f = fixture();
    let legacy = json!({
        "schema": 1,
        "pages": [{"id": "home", "title": "Home", "widgets": [
            {"id": "clock", "type": "clock", "x": 0, "y": 0, "w": 2, "h": 1},
            {"id": "cpu", "type": "metric", "topic": "sys.cpu", "x": 2, "y": 0, "w": 2, "h": 1},
            {"id": "old", "type": "net", "at": [0, 1, 3, 1]}
        ]}]
    });
    assert_eq!(put_get_layout(&f, &legacy).await, legacy);
}

//! M1.10: local session token and editor auth on the loopback router.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use rustydeck_agent::auth::LocalAuth;
use rustydeck_agent::hub::Hub;
use rustydeck_agent::logging::LogRing;
use rustydeck_agent::server::{self, AppState};
use rustydeck_agent::supervisor::Supervisor;
use tower::ServiceExt;

const PORT: u16 = 47600;
const TOKEN: &str = "test-token";
const HOST: &str = "127.0.0.1:47600";

fn app() -> Router {
    let state = AppState::new(
        Arc::new(Hub::new()),
        Supervisor::new(),
        Arc::new(LocalAuth::with_token(TOKEN.into())),
        LogRing::default(),
    );
    server::local_router(state, std::env::temp_dir(), PORT)
}

fn get(path: &str) -> axum::http::request::Builder {
    Request::builder().uri(path).header(header::HOST, HOST)
}

async fn status(app: &Router, req: Request<Body>) -> StatusCode {
    app.clone().oneshot(req).await.expect("response").status()
}

#[tokio::test]
async fn api_without_cookie_is_401() {
    let app = app();
    let req = get("/api/diagnostics").body(Body::empty()).expect("req");
    assert_eq!(status(&app, req).await, StatusCode::UNAUTHORIZED);
    let req = get("/api/diagnostics")
        .header(header::COOKIE, "rd_session=forged")
        .body(Body::empty())
        .expect("req");
    assert_eq!(status(&app, req).await, StatusCode::UNAUTHORIZED);
    let req = get("/api/diagnostics")
        .header(header::AUTHORIZATION, "Bearer wrong")
        .body(Body::empty())
        .expect("req");
    assert_eq!(status(&app, req).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn wrong_origin_is_403_even_with_valid_token() {
    let app = app();
    let req = get("/api/diagnostics")
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(header::ORIGIN, "http://evil.example")
        .body(Body::empty())
        .expect("req");
    assert_eq!(status(&app, req).await, StatusCode::FORBIDDEN);
    let req = get("/api/diagnostics")
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header("sec-fetch-site", "cross-site")
        .body(Body::empty())
        .expect("req");
    assert_eq!(status(&app, req).await, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn wrong_host_is_403() {
    let app = app();
    for host in ["evil.example", "127.0.0.1:1", "localhost"] {
        let req = Request::builder()
            .uri("/api/diagnostics")
            .header(header::HOST, host)
            .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
            .body(Body::empty())
            .expect("req");
        assert_eq!(
            status(&app, req).await,
            StatusCode::FORBIDDEN,
            "host {host}"
        );
    }
    let req = Request::builder()
        .uri("/healthz")
        .header(header::HOST, "rebind.example:47600")
        .body(Body::empty())
        .expect("req");
    assert_eq!(status(&app, req).await, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn bearer_token_is_accepted_and_open_routes_stay_open() {
    let app = app();
    let req = get("/api/diagnostics")
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::empty())
        .expect("req");
    assert_eq!(status(&app, req).await, StatusCode::OK);
    let req = get("/healthz").body(Body::empty()).expect("req");
    assert_eq!(status(&app, req).await, StatusCode::OK);
    let req = Request::builder()
        .uri("/healthz")
        .header(header::HOST, "localhost:47600")
        .body(Body::empty())
        .expect("req");
    assert_eq!(status(&app, req).await, StatusCode::OK);
}

#[tokio::test]
async fn login_sets_strict_httponly_cookie_that_unlocks_the_api() {
    let app = app();
    let login = |token: &str| {
        get("/api/session")
            .method("POST")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ORIGIN, format!("http://{HOST}"))
            .body(Body::from(format!(r#"{{"token":"{token}"}}"#)))
            .expect("req")
    };
    assert_eq!(status(&app, login("wrong")).await, StatusCode::UNAUTHORIZED);

    let res = app.clone().oneshot(login(TOKEN)).await.expect("response");
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let set = res
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .expect("cookie")
        .to_owned();
    assert!(
        set.contains("HttpOnly") && set.contains("SameSite=Strict"),
        "{set}"
    );
    let cookie = set.split(';').next().expect("pair");

    let req = get("/api/diagnostics")
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .expect("req");
    assert_eq!(status(&app, req).await, StatusCode::OK);
}

#[tokio::test]
async fn diagnostics_has_health_and_no_token() {
    let app = app();
    let req = get("/api/diagnostics")
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::empty())
        .expect("req");
    let res = app.oneshot(req).await.expect("response");
    let body = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .expect("body");
    let text = String::from_utf8(body.to_vec()).expect("utf8");
    let v: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert!(v["agent"].is_string() && v["tasks"].is_array() && v["topics"].is_array());
    assert!(!text.contains(TOKEN));
}

#[tokio::test]
async fn lan_router_has_no_api() {
    let state = AppState::new(
        Arc::new(Hub::new()),
        Supervisor::new(),
        Arc::new(LocalAuth::with_token(TOKEN.into())),
        LogRing::default(),
    );
    let app = server::lan_router(state, std::env::temp_dir());
    let req = Request::builder()
        .uri("/api/diagnostics")
        .header(header::HOST, "192.168.1.5:7879")
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::empty())
        .expect("req");
    assert_eq!(status(&app, req).await, StatusCode::NOT_FOUND);
}

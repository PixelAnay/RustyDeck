//! `/api/fonts` and `/asset/font/<id>` through the local router.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use rustydeck_agent::auth::LocalAuth;
use rustydeck_agent::fonts::Fonts;
use rustydeck_agent::hub::Hub;
use rustydeck_agent::logging::LogRing;
use rustydeck_agent::server::{self, AppState};
use rustydeck_agent::supervisor::Supervisor;
use serde_json::Value;
use tower::ServiceExt;

const PORT: u16 = 47692;

fn app(dir: &std::path::Path) -> Router {
    let state = AppState::new(
        Arc::new(Hub::new()),
        Supervisor::new(),
        Arc::new(LocalAuth::with_token("t".into())),
        LogRing::default(),
    )
    .with_fonts(Arc::new(Fonts::open(&dir.join("fonts")).unwrap()));
    server::local_router(state, dir.to_path_buf(), PORT)
}

async fn call(
    app: &Router,
    method: &str,
    path: &str,
    auth: bool,
    body: Vec<u8>,
) -> (StatusCode, header::HeaderMap, Vec<u8>) {
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, format!("127.0.0.1:{PORT}"));
    if auth {
        b = b.header(header::AUTHORIZATION, "Bearer t");
    }
    let res = app
        .clone()
        .oneshot(b.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, headers, bytes.to_vec())
}

fn woff2() -> Vec<u8> {
    let mut v = b"wOF2".to_vec();
    v.extend_from_slice(&[1; 60]);
    v
}

#[tokio::test]
async fn upload_list_serve_and_delete() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path());
    let (s, ..) = call(&app, "GET", "/api/fonts", false, vec![]).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, ..) = call(&app, "POST", "/api/fonts/Fira%20Sans", false, woff2()).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let (s, _, body) = call(&app, "POST", "/api/fonts/Fira%20Sans", true, woff2()).await;
    assert_eq!(s, StatusCode::OK);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["id"], "fira-sans");
    assert_eq!(v["family"], "Fira Sans");
    assert_eq!(v["bytes"], 64);

    let (_, _, body) = call(&app, "GET", "/api/fonts", true, vec![]).await;
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["fonts"][0]["id"], "fira-sans");

    // The font file needs no session: the panel loads it like artwork, with Host pinned.
    let (s, h, body) = call(&app, "GET", "/asset/font/fira-sans", false, vec![]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "font/woff2");
    assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(body, woff2());
    let (s, ..) = call(&app, "GET", "/asset/font/nope", false, vec![]).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, ..) = call(&app, "POST", "/api/fonts/fira-sans/delete", true, vec![]).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, ..) = call(&app, "POST", "/api/fonts/fira-sans/delete", true, vec![]).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, ..) = call(&app, "GET", "/asset/font/fira-sans", false, vec![]).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn refusals_are_422_or_413_never_403() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path());
    for (name, body) in [
        ("Evil", b"<html><script>alert(1)</script>".to_vec()),
        ("Empty", Vec::new()),
        ("..%2Fx", woff2()),
        ("a%2Fb", woff2()),
    ] {
        let (s, _, b) = call(&app, "POST", &format!("/api/fonts/{name}"), true, body).await;
        assert!(
            s == StatusCode::UNPROCESSABLE_ENTITY || s == StatusCode::NOT_FOUND,
            "{name}: {s}"
        );
        if s == StatusCode::UNPROCESSABLE_ENTITY {
            let v: Value = serde_json::from_slice(&b).unwrap();
            assert!(v["error"].is_string());
        }
    }
    let mut big = woff2();
    big.resize(5 * 1024 * 1024, 0);
    let (s, ..) = call(&app, "POST", "/api/fonts/Big", true, big).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        std::fs::read_dir(dir.path().join("fonts")).unwrap().count(),
        0,
        "nothing was stored"
    );
}

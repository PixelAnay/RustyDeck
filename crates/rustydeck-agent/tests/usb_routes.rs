//! The USB router exposes `/ws` and nothing else.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use rustydeck_agent::usb::{usb_router, DeviceKeys, KEY_HEADER};
use tower::ServiceExt;

mod usb_support;
use usb_support::{echo_handler, KEY};

fn router() -> axum::Router {
    let keys = Arc::new(DeviceKeys::new());
    assert!(keys.trust("serial", KEY));
    usb_router(keys, echo_handler())
}

async fn status(path: &str, method: &str, key: Option<&str>) -> StatusCode {
    let mut b = Request::builder().method(method).uri(path);
    if let Some(k) = key {
        b = b.header(KEY_HEADER, k);
    }
    router()
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn every_path_but_ws_is_404() {
    for path in [
        "/",
        "/healthz",
        "/api/diagnostics",
        "/api/session",
        "/api/onboarding/status",
        "/api/onboarding/install-app",
        "/api/devices",
        "/api/devices/d_0123456789ab/revoke",
        "/api/pairing/start",
        "/api/wifi",
        "/pair/claim",
        "/asset/art-00ff",
        "/app/apk",
        "/editor/",
        "/panel/",
        "/panel/index.html",
        "/ws/",
        "/WS",
        "/a/../ws2",
    ] {
        for method in ["GET", "POST"] {
            // Even with a valid key, nothing but /ws exists.
            assert_eq!(
                status(path, method, Some(KEY)).await,
                StatusCode::NOT_FOUND,
                "{method} {path}"
            );
        }
    }
}

#[tokio::test]
async fn ws_needs_the_device_key_before_anything_else() {
    assert_eq!(status("/ws", "GET", None).await, StatusCode::UNAUTHORIZED);
    let wrong = KEY.replace('0', "f");
    assert_eq!(
        status("/ws", "GET", Some(&wrong)).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        status("/ws", "GET", Some("short")).await,
        StatusCode::UNAUTHORIZED
    );
    // Right key but not an upgrade request: past auth, refused by the WebSocket extractor.
    assert_ne!(
        status("/ws", "GET", Some(KEY)).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn web_page_origin_is_refused() {
    let req = Request::builder()
        .uri("/ws")
        .header(KEY_HEADER, KEY)
        .header("origin", "http://evil.example")
        .body(Body::empty())
        .unwrap();
    let res = router().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}

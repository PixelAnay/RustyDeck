//! `/asset/<id>` (artwork) and `/editor/`: which listeners serve them.
//! Artwork is on the local and USB listeners only. The Wi-Fi browser listener never serves it.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use rustydeck_agent::auth::LocalAuth;
use rustydeck_agent::hub::Hub;
use rustydeck_agent::logging::LogRing;
use rustydeck_agent::platform::AssetStore;
use rustydeck_agent::server::{self, AppState};
use rustydeck_agent::supervisor::Supervisor;
use rustydeck_agent::usb::{usb_router_with_assets, DeviceKeys, KEY_HEADER};
use tower::ServiceExt;

mod pairing_support;
mod usb_support;
use usb_support::{echo_handler, KEY};

const PORT: u16 = 47600;
const PNG: [u8; 8] = [0x89, b'P', b'N', b'G', 13, 10, 26, 10];

fn state(assets: Arc<AssetStore>) -> AppState {
    AppState::new(
        Arc::new(Hub::new()),
        Supervisor::new(),
        Arc::new(LocalAuth::with_token("t".into())),
        LogRing::default(),
    )
    .with_assets(assets)
}

async fn get(
    app: &Router,
    path: &str,
    host: &str,
    key: Option<&str>,
) -> (StatusCode, Vec<(String, String)>) {
    let mut b = Request::builder().uri(path).header(header::HOST, host);
    if let Some(k) = key {
        b = b.header(KEY_HEADER, k);
    }
    let res = app
        .clone()
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let headers = res
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or_default().to_string()))
        .collect();
    (res.status(), headers)
}

fn header_of<'a>(h: &'a [(String, String)], name: &str) -> Option<&'a str> {
    h.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

#[tokio::test]
async fn local_serves_artwork_and_lan_needs_a_paired_device() {
    let assets = Arc::new(AssetStore::default());
    let id = assets.put("application/x-lie", PNG.to_vec()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let st = state(assets);
    let local = server::local_router(st.clone(), dir.path().to_path_buf(), PORT);
    let lan = pairing_support::rig(false).lan;

    let host = format!("127.0.0.1:{PORT}");
    let (s, h) = get(&local, &format!("/asset/{id}"), &host, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(header_of(&h, "content-type"), Some("image/png"));
    assert!(header_of(&h, "cache-control")
        .unwrap()
        .contains("immutable"));
    let (s, _) = get(&local, "/asset/art-00ff", &host, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = get(&local, &format!("/asset/{id}"), "evil.example:47600", None).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "host guard still applies");

    for path in [format!("/asset/{id}"), "/asset/art-00ff".to_string()] {
        let (s, _) = get(&lan, &path, "192.168.1.5:47601", None).await;
        assert_eq!(
            s,
            StatusCode::UNAUTHORIZED,
            "lan {path} without a paired device"
        );
    }
}

#[tokio::test]
async fn usb_serves_artwork_only_with_the_device_key() {
    let assets = Arc::new(AssetStore::default());
    let id = assets.put("image/png", PNG.to_vec()).unwrap();
    let keys = Arc::new(DeviceKeys::new());
    assert!(keys.trust("serial", KEY));
    let app = usb_router_with_assets(keys.clone(), echo_handler(), Some(assets));
    let path = format!("/asset/{id}");
    assert_eq!(
        get(&app, &path, "x", None).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (s, h) = get(&app, &path, "x", Some(KEY)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(header_of(&h, "content-type"), Some("image/png"));
    assert_eq!(
        get(&app, "/asset/art-00ff", "x", Some(KEY)).await.0,
        StatusCode::NOT_FOUND
    );
    // Without a store the route does not exist.
    let bare = usb_router_with_assets(keys, echo_handler(), None);
    assert_eq!(
        get(&bare, &path, "x", Some(KEY)).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn editor_is_served_and_root_redirects_to_it_when_built() {
    let panel = tempfile::tempdir().unwrap();
    std::fs::write(panel.path().join("index.html"), "panel").unwrap();
    let editor = tempfile::tempdir().unwrap();
    std::fs::write(editor.path().join("index.html"), "editor").unwrap();
    let host = format!("127.0.0.1:{PORT}");
    let st = state(Arc::new(AssetStore::default()));

    let with = server::local_router_with_editor(
        st.clone(),
        panel.path().to_path_buf(),
        Some(editor.path().to_path_buf()),
        PORT,
    );
    let (s, h) = get(&with, "/editor/", &host, None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(header_of(&h, "content-type")
        .unwrap()
        .starts_with("text/html"));
    let (s, h) = get(&with, "/", &host, None).await;
    assert!(s.is_redirection());
    assert_eq!(header_of(&h, "location"), Some("/editor/"));

    // Missing build: no /editor, and the root goes to the panel.
    let missing = tempfile::tempdir().unwrap();
    for dir in [
        Some(missing.path().join("nope")),
        Some(missing.path().to_path_buf()),
        None,
    ] {
        let without =
            server::local_router_with_editor(st.clone(), panel.path().to_path_buf(), dir, PORT);
        assert_eq!(
            get(&without, "/editor/", &host, None).await.0,
            StatusCode::NOT_FOUND
        );
        let (_, h) = get(&without, "/", &host, None).await;
        assert_eq!(header_of(&h, "location"), Some("/panel/"));
    }
}

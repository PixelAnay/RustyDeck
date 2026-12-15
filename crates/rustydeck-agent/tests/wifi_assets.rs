//! Artwork on the Wi-Fi listener: read-only, paired devices and the paired browser cookie only, ids from the
//! agent's own asset store, same content-type rules and `nosniff` as the local and USB routes.

use std::sync::Arc;

use axum::http::StatusCode;
use rustydeck_agent::platform::AssetStore;
use rustydeck_agent::server;

mod pairing_support;
use pairing_support::{call, rig, PC_IP};

/// ASCII-only GIF header so the body survives the lossy text field of the test reply.
const GIF: &[u8] = b"GIF89a-artwork-bytes";

#[tokio::test]
async fn paired_devices_read_artwork_and_nobody_else_does() {
    let r = rig(true);
    let store = Arc::new(AssetStore::default());
    let id = store.put("image/gif", GIF.to_vec()).expect("put");
    let secret = store
        .put("text/html", b"<script>alert(1)</script>".to_vec())
        .expect("put");
    let lan = server::lan_router(
        r.state.clone().with_assets(store),
        r.panel.path().to_path_buf(),
    );
    let (_, token) = r.pair_android("Phone").await;
    let (_, cookie) = r.pair_browser("Browser").await;
    let host = format!("{PC_IP}:{}", r.pairing.port());
    let get = |extra: Vec<(&'static str, String)>, path: String| {
        let (lan, host) = (lan.clone(), host.clone());
        async move {
            let extra: Vec<(&str, &str)> = extra.iter().map(|(k, v)| (*k, v.as_str())).collect();
            call(&lan, "GET", &path, &host, &extra, None, "192.168.1.20").await
        }
    };
    let bearer = vec![("authorization", format!("Bearer {token}"))];

    // No credential: 401, also for an id that exists.
    assert_eq!(
        get(vec![], format!("/asset/{id}")).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        get(
            vec![("authorization", "Bearer wrong".into())],
            format!("/asset/{id}")
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    // A paired device gets the bytes with a sniffed type and nosniff.
    let ok = get(bearer.clone(), format!("/asset/{id}")).await;
    assert_eq!(ok.status, StatusCode::OK);
    assert_eq!(ok.text.as_bytes(), GIF);
    assert_eq!(ok.headers["content-type"], "image/gif");
    assert_eq!(ok.headers["x-content-type-options"], "nosniff");
    // The paired browser cookie reads it too (a same-origin image fetch sends no Origin header).
    let browser = get(
        vec![("cookie", format!("__Host-rd-browser={cookie}"))],
        format!("/asset/{id}"),
    )
    .await;
    assert_eq!(browser.status, StatusCode::OK);
    // Non-image bytes are never served as HTML.
    let other = get(bearer.clone(), format!("/asset/{secret}")).await;
    assert_eq!(other.status, StatusCode::OK);
    assert_eq!(other.headers["content-type"], "application/octet-stream");
    // Unknown or malformed ids and traversal attempts: 404, never a file.
    for bad in [
        "/asset/art-0000000000000000",
        "/asset/nope",
        "/asset/..%2f..%2fCargo.toml",
        "/asset/%2e%2e%2f%2e%2e%2fCargo.toml",
        "/asset/art-..%5c..%5cCargo.toml",
        "/asset/C:%5cWindows%5cwin.ini",
    ] {
        let res = get(bearer.clone(), bad.to_string()).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{bad}");
    }
    // Read only: no write method exists on the route.
    let put = call(
        &lan,
        "PUT",
        &format!("/asset/{id}"),
        &host,
        &[("authorization", &format!("Bearer {token}"))],
        None,
        "192.168.1.20",
    )
    .await;
    assert_eq!(put.status, StatusCode::METHOD_NOT_ALLOWED);
}

#[test]
fn size_cap_keeps_big_images_out_of_the_store() {
    let store = AssetStore::new(16, 2);
    assert!(store.put("image/gif", vec![b'G'; 17]).is_err());
    assert!(store.put("image/gif", Vec::new()).is_err());
    // Nothing was stored, so no id can serve it.
    assert!(store.is_empty());
}

//! Custom fonts on the Wi-Fi listener: read-only, paired devices only, no artwork route next to them.

use std::sync::Arc;

use axum::http::StatusCode;
use rustydeck_agent::fonts::Fonts;
use rustydeck_agent::server;

mod pairing_support;
use pairing_support::{call, rig, PC_IP};

#[tokio::test]
async fn paired_devices_read_fonts_and_nobody_else_does() {
    let r = rig(true);
    let fonts = Arc::new(Fonts::open(&r.dir.path().join("fonts")).expect("fonts"));
    let mut woff = b"wOF2".to_vec();
    woff.extend_from_slice(&[0; 16]);
    fonts.put("Fira Sans", &woff).expect("put");
    let lan = server::lan_router(
        r.state.clone().with_fonts(fonts),
        r.panel.path().to_path_buf(),
    );
    let (_, token) = r.pair_android("Phone").await;
    let (_, cookie) = r.pair_browser("Browser").await;
    let host = format!("{PC_IP}:{}", r.pairing.port());
    let get = |extra: Vec<(&'static str, String)>, path: &'static str| {
        let (lan, host) = (lan.clone(), host.clone());
        async move {
            let extra: Vec<(&str, &str)> = extra.iter().map(|(k, v)| (*k, v.as_str())).collect();
            call(&lan, "GET", path, &host, &extra, None, "192.168.1.20").await
        }
    };

    assert_eq!(
        get(vec![], "/asset/font/fira-sans").await.status,
        StatusCode::UNAUTHORIZED
    );
    let ok = get(
        vec![("authorization", format!("Bearer {token}"))],
        "/asset/font/fira-sans",
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK);
    assert_eq!(ok.headers["content-type"], "font/woff2");
    // A same-origin font fetch carries the cookie and no Origin header.
    let browser = get(
        vec![("cookie", format!("__Host-rd-browser={cookie}"))],
        "/asset/font/fira-sans",
    )
    .await;
    assert_eq!(browser.status, StatusCode::OK);
    // A cookie never opens the writable or artwork routes; there are none on this listener.
    let art = get(
        vec![("authorization", format!("Bearer {token}"))],
        "/asset/abc",
    )
    .await;
    assert_eq!(art.status, StatusCode::NOT_FOUND);
    let missing = get(
        vec![("authorization", format!("Bearer {token}"))],
        "/asset/font/nope",
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
}

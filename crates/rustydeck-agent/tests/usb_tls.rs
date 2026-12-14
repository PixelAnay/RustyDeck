//! End to end over real TLS: pin check and device key check on the USB listener.

use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use rustydeck_agent::hub::Hub;
use rustydeck_agent::supervisor::Supervisor;
use rustydeck_agent::usb::{self, UsbConfig, UsbHandle, UsbIdentity, KEY_HEADER};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

mod usb_support;
use usb_support::{echo_handler, pinned_client, KEY};

struct Rig {
    handle: UsbHandle,
    _sup: Supervisor,
    _dir: std::path::PathBuf,
}

async fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("rd-usb-tls-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let sup = Supervisor::new();
    let mut cfg = UsbConfig::new(&dir);
    // Nothing listens here; the device loop just retries in the background.
    cfg.adb_addr = "127.0.0.1:1".into();
    let handle = usb::spawn(&sup, Arc::new(Hub::new()), echo_handler(), cfg)
        .await
        .unwrap();
    assert!(handle.keys().trust("phone", KEY));
    Rig {
        handle,
        _sup: sup,
        _dir: dir,
    }
}

type Ws = tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<TcpStream>>;

async fn connect(
    rig: &Rig,
    pin: &str,
    key: Option<&str>,
    origin: Option<&str>,
) -> Result<Ws, String> {
    let tcp = TcpStream::connect(("127.0.0.1", rig.handle.port()))
        .await
        .map_err(|e| e.to_string())?;
    let tls = TlsConnector::from(pinned_client(pin))
        .connect("127.0.0.1".try_into().unwrap(), tcp)
        .await
        .map_err(|e| e.to_string())?;
    let mut req = "ws://127.0.0.1:47600/ws".into_client_request().unwrap();
    if let Some(k) = key {
        req.headers_mut().insert(KEY_HEADER, k.parse().unwrap());
    }
    if let Some(o) = origin {
        req.headers_mut().insert("origin", o.parse().unwrap());
    }
    let (ws, _) = tokio_tungstenite::client_async(req, tls)
        .await
        .map_err(|e| e.to_string())?;
    Ok(ws)
}

#[tokio::test]
async fn right_pin_and_key_reach_the_session() {
    let r = rig("ok").await;
    let mut ws = connect(&r, r.handle.fingerprint(), Some(KEY), None)
        .await
        .unwrap();
    ws.send(Message::text("hi")).await.unwrap();
    let got = ws.next().await.unwrap().unwrap();
    assert_eq!(got.into_text().unwrap().as_str(), "echo:hi");
}

#[tokio::test]
async fn wrong_pin_fails_the_handshake() {
    let r = rig("pin").await;
    let wrong = "ab".repeat(32);
    let err = connect(&r, &wrong, Some(KEY), None).await.err().unwrap();
    assert!(
        err.contains("pin mismatch") || err.contains("certificate"),
        "{err}"
    );
}

#[tokio::test]
async fn wrong_or_missing_key_is_rejected() {
    let r = rig("key").await;
    let fp = r.handle.fingerprint().to_owned();
    let wrong = KEY.replace('0', "f");
    for key in [Some(wrong.as_str()), Some("nope"), None] {
        let err = connect(&r, &fp, key, None).await.err().unwrap();
        assert!(err.contains("401"), "{key:?}: {err}");
    }
    let err = connect(&r, &fp, Some(KEY), Some("https://evil.example"))
        .await
        .err()
        .unwrap();
    assert!(err.contains("403"), "{err}");
}

#[tokio::test]
async fn revoked_key_stops_working() {
    let r = rig("revoke").await;
    r.handle.keys().revoke("phone");
    let err = connect(&r, r.handle.fingerprint(), Some(KEY), None)
        .await
        .err()
        .unwrap();
    assert!(err.contains("401"), "{err}");
}

#[tokio::test]
async fn identity_is_stable_across_restarts_and_key_is_not_printed() {
    let dir = std::env::temp_dir().join(format!("rd-usb-id-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let a = UsbIdentity::load_or_create(&dir).unwrap();
    let b = UsbIdentity::load_or_create(&dir).unwrap();
    assert_eq!(a.fingerprint(), b.fingerprint());
    assert_eq!(a.fingerprint().len(), 64);
    assert!(!format!("{a:?}").contains("PRIVATE"));
    // A corrupt pair is replaced rather than failing the agent.
    std::fs::write(dir.join("usb-key.pem"), "junk").unwrap();
    let c = UsbIdentity::load_or_create(&dir).unwrap();
    assert_ne!(a.fingerprint(), c.fingerprint());
}

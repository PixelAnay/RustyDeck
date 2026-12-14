//! M5.1 / M5.5: the Wi-Fi listener over real TLS: device tokens, the browser cookie, revoke and block closing live
//! sessions, and turning the listener off.

use std::time::Duration;

use axum::http::StatusCode;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

mod pairing_support;
mod usb_support;
use pairing_support::{rig, Rig};
use usb_support::pinned_client;

type Ws = tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<TcpStream>>;

enum Cred<'a> {
    None,
    Bearer(&'a str),
    Cookie(&'a str, Option<&'a str>),
}

async fn connect(rig: &Rig, pin: &str, cred: &Cred<'_>) -> Result<Ws, String> {
    let port = rig.wifi.port();
    let tcp = TcpStream::connect(("127.0.0.1", port))
        .await
        .map_err(|e| e.to_string())?;
    let tls = TlsConnector::from(pinned_client(pin))
        .connect("127.0.0.1".try_into().unwrap(), tcp)
        .await
        .map_err(|e| e.to_string())?;
    let mut req = format!("wss://127.0.0.1:{port}/ws")
        .into_client_request()
        .unwrap();
    match cred {
        Cred::None => {}
        Cred::Bearer(t) => {
            req.headers_mut()
                .insert("authorization", format!("Bearer {t}").parse().unwrap());
        }
        Cred::Cookie(v, origin) => {
            req.headers_mut()
                .insert("cookie", format!("__Host-rd-browser={v}").parse().unwrap());
            if let Some(o) = origin {
                req.headers_mut().insert("origin", o.parse().unwrap());
            }
        }
    }
    let (ws, _) = tokio_tungstenite::client_async(req, tls)
        .await
        .map_err(|e| e.to_string())?;
    Ok(ws)
}

async fn recv(ws: &mut Ws) -> Option<Value> {
    loop {
        let m = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("timeout")?;
        match m {
            Ok(Message::Text(t)) => return Some(serde_json::from_str(&t).expect("json")),
            Ok(Message::Close(_)) | Err(_) => return None,
            Ok(_) => {}
        }
    }
}

async fn hello(ws: &mut Ws) {
    ws.send(Message::text(json!({"t":"hello","proto":1}).to_string()))
        .await
        .unwrap();
    let v = recv(ws).await.expect("welcome");
    assert_eq!(v["t"], "welcome");
}

async fn act(ws: &mut Ws, req: u64, action: &str, args: Value) -> Value {
    ws.send(Message::text(
        json!({"t":"act","req":req,"action":action,"args":args}).to_string(),
    ))
    .await
    .unwrap();
    loop {
        let v = recv(ws).await.expect("open");
        if v["t"] == "res" && v["req"] == req {
            return v;
        }
    }
}

async fn running() -> Rig {
    let r = rig(true);
    r.wifi.enable(true).await.expect("enable");
    r
}

#[tokio::test]
async fn unpaired_and_mismatched_credentials_cannot_connect() {
    let r = running().await;
    let fp = r.identity.fingerprint().to_owned();
    let (_, token) = r.pair_android("Phone").await;
    let (_, cookie) = r.pair_browser("Browser").await;
    let origin = format!("https://127.0.0.1:{}", r.wifi.port());

    let err = connect(&r, &fp, &Cred::None).await.err().unwrap();
    assert!(err.contains("401"), "{err}");
    let err = connect(&r, &fp, &Cred::Bearer("nope")).await.err().unwrap();
    assert!(err.contains("401"), "{err}");
    let err = connect(&r, &fp, &Cred::Bearer(&cookie))
        .await
        .err()
        .unwrap();
    assert!(
        err.contains("401"),
        "a browser token is no bearer token: {err}"
    );
    let err = connect(&r, &fp, &Cred::Cookie(&token, Some(&origin)))
        .await
        .err()
        .unwrap();
    assert!(err.contains("401"), "a phone token is no cookie: {err}");
    let err = connect(&r, &fp, &Cred::Cookie(&cookie, None))
        .await
        .err()
        .unwrap();
    assert!(err.contains("403"), "cookie without Origin: {err}");
    let err = connect(
        &r,
        &fp,
        &Cred::Cookie(&cookie, Some("https://evil.example")),
    )
    .await
    .err()
    .unwrap();
    assert!(err.contains("403"), "foreign Origin: {err}");
    let wrong_pin = "ab".repeat(32);
    let err = connect(&r, &wrong_pin, &Cred::Bearer(&token))
        .await
        .err()
        .unwrap();
    assert!(
        err.contains("pin mismatch") || err.contains("certificate"),
        "{err}"
    );

    assert!(connect(&r, &fp, &Cred::Bearer(&token)).await.is_ok());
    assert!(connect(&r, &fp, &Cred::Cookie(&cookie, Some(&origin)))
        .await
        .is_ok());
}

#[tokio::test]
async fn a_paired_phone_runs_actions_and_dangerous_ones_need_a_hold() {
    let r = running().await;
    let (_, token) = r.pair_android("Phone").await;
    let mut ws = connect(&r, r.identity.fingerprint(), &Cred::Bearer(&token))
        .await
        .unwrap();
    hello(&mut ws).await;
    assert_eq!(act(&mut ws, 1, "t.safe", Value::Null).await["ok"], true);
    assert_eq!(
        act(&mut ws, 2, "t.danger", Value::Null).await["error"]["code"],
        "hold_required"
    );
    let begin = act(&mut ws, 3, "hold.begin", json!({"action": "t.danger"})).await;
    let nonce = begin["data"]["nonce"].as_str().unwrap().to_owned();
    tokio::time::sleep(Duration::from_millis(650)).await;
    assert_eq!(
        act(&mut ws, 4, "t.danger", json!({"nonce": nonce})).await["ok"],
        true
    );
    assert_eq!(
        act(&mut ws, 5, "format.c", Value::Null).await["error"]["code"],
        "unknown_action"
    );

    // The device list shows it online while connected, and records lastSeen after.
    let list = r.api("GET", "/api/devices", None).await.body;
    assert_eq!(list[0]["online"], true);
    drop(ws);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let list = r.api("GET", "/api/devices", None).await.body;
    assert_eq!(list[0]["online"], false);
    assert!(list[0]["lastSeen"].is_u64());
}

#[tokio::test]
async fn a_browser_cannot_run_or_hold_dangerous_actions() {
    let r = running().await;
    let (_, cookie) = r.pair_browser("Browser").await;
    let origin = format!("https://127.0.0.1:{}", r.wifi.port());
    let mut ws = connect(
        &r,
        r.identity.fingerprint(),
        &Cred::Cookie(&cookie, Some(&origin)),
    )
    .await
    .unwrap();
    hello(&mut ws).await;
    assert_eq!(
        act(&mut ws, 1, "t.safe", Value::Null).await["ok"],
        true,
        "safe actions work"
    );
    let r1 = act(&mut ws, 2, "hold.begin", json!({"action": "t.danger"})).await;
    assert_eq!(
        (&r1["ok"], &r1["error"]["code"]),
        (&json!(false), &json!("not_allowed"))
    );
    let r2 = act(&mut ws, 3, "t.danger", json!({"nonce": "0".repeat(32)})).await;
    assert_eq!(r2["error"]["code"], "not_allowed");
    assert!(r2["error"]["message"]
        .as_str()
        .unwrap()
        .contains("dangerous"));
}

#[tokio::test]
async fn revoking_closes_the_live_session_and_the_token_is_dead() {
    let r = running().await;
    let fp = r.identity.fingerprint().to_owned();
    let (id, token) = r.pair_android("Phone").await;
    let mut ws = connect(&r, &fp, &Cred::Bearer(&token)).await.unwrap();
    hello(&mut ws).await;
    assert_eq!(r.pairing.live_count(), 1);

    let res = r
        .api("POST", &format!("/api/devices/{id}/revoke"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    let bye = recv(&mut ws).await.expect("bye");
    assert_eq!(bye, json!({"t": "bye", "reason": "revoked"}));
    assert!(recv(&mut ws).await.is_none(), "the socket closes");
    let err = connect(&r, &fp, &Cred::Bearer(&token)).await.err().unwrap();
    assert!(err.contains("401"), "{err}");
    // The agent waits briefly for the client to finish the close handshake, then forgets the session.
    for _ in 0..40 {
        if r.pairing.live_count() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(r.pairing.live_count(), 0);
}

#[tokio::test]
async fn blocking_closes_the_session_and_unblocking_lets_the_token_back_in() {
    let r = running().await;
    let fp = r.identity.fingerprint().to_owned();
    let (id, token) = r.pair_android("Phone").await;
    let mut ws = connect(&r, &fp, &Cred::Bearer(&token)).await.unwrap();
    hello(&mut ws).await;
    let res = r
        .api("POST", &format!("/api/devices/{id}/block"), None)
        .await;
    assert_eq!(res.body["blocked"], true);
    assert_eq!(recv(&mut ws).await.expect("bye")["reason"], "revoked");
    let err = connect(&r, &fp, &Cred::Bearer(&token)).await.err().unwrap();
    assert!(err.contains("401"), "{err}");
    r.api(
        "POST",
        &format!("/api/devices/{id}/block"),
        Some(&json!({"blocked": false})),
    )
    .await;
    assert!(connect(&r, &fp, &Cred::Bearer(&token)).await.is_ok());
}

#[tokio::test]
async fn turning_wifi_off_drops_sessions_and_the_listener() {
    let r = running().await;
    let fp = r.identity.fingerprint().to_owned();
    let (_, token) = r.pair_android("Phone").await;
    let port = r.wifi.port();
    let mut ws = connect(&r, &fp, &Cred::Bearer(&token)).await.unwrap();
    hello(&mut ws).await;
    r.wifi.enable(false).await.unwrap();
    let _ = recv(&mut ws).await; // `bye` or a plain close
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        TcpStream::connect(("127.0.0.1", port)).await.is_err(),
        "the port is closed"
    );
    assert!(!r.wifi.is_running());
    // And back on, without a restart; the saved token still works.
    r.wifi.enable(true).await.unwrap();
    assert!(connect(&r, &fp, &Cred::Bearer(&token)).await.is_ok());
}

#[tokio::test]
async fn the_port_in_use_is_reported_not_swallowed() {
    let squatter = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = squatter.local_addr().unwrap().port();
    let r = rig(true);
    let wifi = rustydeck_agent::wifi::WifiService::bound_to(
        r.pairing.clone(),
        r.identity.clone(),
        r.supervisor.clone(),
        [127, 0, 0, 1].into(),
        port,
    );
    wifi.set_router(r.lan.clone());
    let err = wifi.enable(true).await.err().unwrap();
    assert!(err.to_string().contains(&port.to_string()), "{err}");
    assert!(!wifi.is_running());
    assert!(wifi.status()["error"].is_string());
}

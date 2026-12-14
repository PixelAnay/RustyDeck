use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rd_protocol::apply;
use rustydeck_agent::{hub::Hub, server, sources};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

async fn start() -> String {
    let hub = Arc::new(Hub::new());
    tokio::spawn(sources::run(hub.clone(), true));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    let app = server::router(hub, std::env::temp_dir());
    tokio::spawn(async move { axum::serve(listener, app).await });
    addr.to_string()
}

async fn next_json<S>(ws: &mut S) -> Value
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        let m = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("timeout")
            .expect("open")
            .expect("ok");
        if let Message::Text(t) = m {
            return serde_json::from_str(&t).expect("json");
        }
    }
}

#[tokio::test]
async fn hello_sub_snap_patch_flow() {
    let addr = start().await;
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws"))
        .await
        .expect("connect");
    ws.send(Message::text(
        json!({"t":"hello","proto":1,"client":{"kind":"test"}}).to_string(),
    ))
    .await
    .expect("send");
    let w = next_json(&mut ws).await;
    assert_eq!(w["t"], "welcome");
    ws.send(Message::text(
        json!({"t":"sub","req":1,"topics":[{"topic":"sys.cpu"}]}).to_string(),
    ))
    .await
    .expect("send");

    let mut value = Value::Null;
    let mut rev = 0;
    let mut patches = 0;
    while patches < 2 {
        let m = next_json(&mut ws).await;
        match m["t"].as_str() {
            Some("snap") if m["topic"] == "sys.cpu" => {
                value = m["data"].clone();
                rev = m["rev"].as_u64().expect("rev");
            }
            Some("patch") => {
                assert_eq!(m["base"].as_u64(), Some(rev));
                apply(&mut value, &m["data"]);
                rev = m["rev"].as_u64().expect("rev");
                patches += 1;
            }
            _ => {}
        }
    }
    assert!(value["usage"].is_number());
}

#[tokio::test]
async fn foreign_origin_is_rejected() {
    let addr = start().await;
    let mut req = format!("ws://{addr}/ws")
        .into_client_request()
        .expect("req");
    req.headers_mut()
        .insert("Origin", "http://evil.example".parse().expect("hdr"));
    let res = tokio_tungstenite::connect_async(req).await;
    assert!(res.is_err());
}

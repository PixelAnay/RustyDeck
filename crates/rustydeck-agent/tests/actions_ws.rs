//! M6.1: `act` over the WebSocket goes through the registry.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rustydeck_agent::actions::{parse_registry, Actions, StubExecutor};
use rustydeck_agent::auth::LocalAuth;
use rustydeck_agent::hub::Hub;
use rustydeck_agent::logging::LogRing;
use rustydeck_agent::server::{self, AppState};
use rustydeck_agent::supervisor::Supervisor;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

fn state() -> AppState {
    let actions = Arc::new(Actions::new(Arc::new(StubExecutor)));
    actions.set_registry(
        parse_registry(&json!({"actions": [
            {"id": "t.safe", "kind": "test"},
            {"id": "t.danger", "kind": "test", "risk": "dangerous", "enabled": true, "max_per_sec": 50},
            {"id": "t.media", "kind": "media"},
        ]}))
        .expect("registry"),
    );
    AppState::new(
        Arc::new(Hub::new()),
        Supervisor::new(),
        Arc::new(LocalAuth::with_token("t".into())),
        LogRing::default(),
    )
    .with_actions(actions)
}

async fn serve(lan: bool) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    let app = if lan {
        server::lan_router(state(), std::env::temp_dir())
    } else {
        server::local_router(state(), std::env::temp_dir(), addr.port())
    };
    tokio::spawn(async move { axum::serve(listener, app).await });
    addr.to_string()
}

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(addr: &str) -> Ws {
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws"))
        .await
        .expect("connect");
    ws.send(Message::text(json!({"t":"hello","proto":1}).to_string()))
        .await
        .expect("send");
    ws
}

/// Send an `act` and wait for its `res`.
async fn act(ws: &mut Ws, req: u64, action: &str, args: Value) -> Value {
    ws.send(Message::text(
        json!({"t":"act","req":req,"action":action,"args":args}).to_string(),
    ))
    .await
    .expect("send");
    loop {
        let m = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("timeout")
            .expect("open")
            .expect("ok");
        if let Message::Text(t) = m {
            let v: Value = serde_json::from_str(&t).expect("json");
            if v["t"] == "res" && v["req"] == req {
                return v;
            }
        }
    }
}

#[tokio::test]
async fn local_session_runs_known_actions_and_refuses_the_rest() {
    let addr = serve(false).await;
    let mut ws = connect(&addr).await;
    assert_eq!(act(&mut ws, 1, "t.safe", Value::Null).await["ok"], true);
    let r = act(&mut ws, 2, "format.c", Value::Null).await;
    assert_eq!(
        (&r["ok"], &r["error"]["code"]),
        (&json!(false), &json!("unknown_action"))
    );
    let r = act(&mut ws, 3, "t.media", Value::Null).await;
    assert_eq!(r["error"]["code"], "not_available");
    let r = act(&mut ws, 4, "t.danger", Value::Null).await;
    assert_eq!(r["error"]["code"], "hold_required");
}

#[tokio::test]
async fn dangerous_action_runs_after_a_hold_and_only_once() {
    let addr = serve(false).await;
    let mut ws = connect(&addr).await;
    let begin = act(&mut ws, 1, "hold.begin", json!({"action": "t.danger"})).await;
    assert_eq!(begin["ok"], true);
    let nonce = begin["data"]["nonce"].as_str().expect("nonce").to_string();
    tokio::time::sleep(Duration::from_millis(650)).await;
    let r = act(&mut ws, 2, "t.danger", json!({"nonce": nonce})).await;
    assert_eq!(r["ok"], true, "{r}");
    let r = act(&mut ws, 3, "t.danger", json!({"nonce": nonce})).await;
    assert_eq!(r["error"]["code"], "not_allowed");
}

#[tokio::test]
async fn lan_listener_refuses_actions_until_pairing_exists() {
    let addr = serve(true).await;
    let mut ws = connect(&addr).await;
    let r = act(&mut ws, 1, "t.safe", Value::Null).await;
    assert_eq!(
        (&r["ok"], &r["error"]["code"]),
        (&json!(false), &json!("not_allowed"))
    );
}

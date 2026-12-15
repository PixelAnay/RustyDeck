use std::sync::Arc;
use std::time::Instant;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use super::*;
use crate::actions::StubExecutor;
use crate::auth::LocalAuth;
use crate::logging::LogRing;
use crate::server::AppState;
use crate::supervisor::Supervisor;

fn setup(dir: &std::path::Path) -> (Arc<Hub>, Arc<Automation>, AppState) {
    let hub = Arc::new(Hub::new());
    let actions = Arc::new(Actions::new(Arc::new(StubExecutor)));
    let auto = Automation::open(dir, hub.clone(), actions);
    let state = AppState::new(
        hub.clone(),
        Supervisor::new(),
        Arc::new(LocalAuth::generate().unwrap()),
        LogRing::default(),
    )
    .with_automation(auto.clone());
    (hub, auto, state)
}

async fn call(
    app: axum::Router,
    method: &str,
    uri: &str,
    key: Option<&str>,
    body: &str,
) -> StatusCode {
    let mut b = Request::builder().method(method).uri(uri);
    if let Some(k) = key {
        b = b.header("authorization", format!("Bearer {k}"));
    }
    app.oneshot(b.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap()
        .status()
}

#[test]
fn push_bodies_plain_number_json_and_ttl() {
    let p = parse_push_body(b"21.5", 1000).unwrap();
    assert_eq!(p["value"], json!(21.5));
    assert_eq!(
        parse_push_body(b"hello", 1).unwrap()["value"],
        json!("hello")
    );
    let p = parse_push_body(
        br#"{"value": 3, "title": "T", "level": "WARN", "progress": 250, "ttl": 10, "junk": 1}"#,
        5000,
    )
    .unwrap();
    assert_eq!(p["level"], "warn");
    assert_eq!(p["progress"], json!(100.0));
    assert_eq!(p["expiresMs"], json!(15_000));
    assert!(!p.contains_key("junk"));
    assert!(parse_push_body(b"", 1).is_err());
    assert!(parse_push_body(br#"{"ttl": 0}"#, 1).is_err());
    assert!(parse_push_body(br#"{"items": "x"}"#, 1).is_err());
}

#[test]
fn push_keys_are_validated_and_limited() {
    let d = tempfile::tempdir().unwrap();
    let (hub, a, _) = setup(d.path());
    assert!(matches!(
        a.push_body("Bad Key", b"1", 1),
        Err(AutomationError::InvalidKey)
    ));
    a.push_body("cpu.temp", b"55", 10).unwrap();
    assert_eq!(hub.snapshot("push.cpu.temp").unwrap().1["value"], json!(55));
    for i in 0..MAX_PUSH_KEYS - 1 {
        a.push_value(&format!("k{i}"), json!(i), 1).unwrap();
    }
    assert!(matches!(
        a.push_value("one-too-many", json!(1), 1),
        Err(AutomationError::TooMany)
    ));
    a.push_value("cpu.temp", json!(1), 2).unwrap(); // existing keys can still change
}

#[test]
fn state_survives_a_restart_and_ttl_expires() {
    let d = tempfile::tempdir().unwrap();
    {
        let (_, a, _) = setup(d.path());
        a.push_body("t", br#"{"value": 7, "ttl": 5}"#, 1000)
            .unwrap();
        a.notify(&json!({"title": "Deploy"}), 1000).unwrap();
        a.flush();
    }
    let (hub, a, _) = setup(d.path());
    assert_eq!(hub.snapshot("push.t").unwrap().1["value"], json!(7));
    assert_eq!(hub.snapshot("inbox").unwrap().1["count"], json!(1));
    a.expire(7000);
    assert_eq!(hub.snapshot("push.t").unwrap().1["value"], Value::Null);
    assert_eq!(hub.snapshot("push.t").unwrap().1["expired"], json!(true));
}

#[test]
fn notify_normalises_emits_and_fills_the_inbox() {
    let d = tempfile::tempdir().unwrap();
    let (hub, a, _) = setup(d.path());
    let seq = a
        .notify(&json!({"title": " Done ", "level": "ok", "sound": "ding", "vibrate": [100, 50], "seconds": 999, "wake": true, "page": "home"}), 77)
        .unwrap();
    assert_eq!(seq, 1);
    let ev = hub.snapshot("notify").unwrap().1;
    let n = &ev["items"][0];
    assert_eq!(n["kind"], "notify");
    assert_eq!(n["data"]["title"], "Done");
    assert_eq!(n["data"]["seconds"], json!(120));
    assert_eq!(n["data"]["vibrate"], json!([100, 50]));
    assert_eq!(hub.snapshot("events").unwrap().1["seq"], json!(1));
    let inbox = hub.snapshot("inbox").unwrap().1;
    assert_eq!(inbox["items"][0]["id"], "n1");
    assert!(a.inbox_dismiss("n1"));
    assert_eq!(hub.snapshot("inbox").unwrap().1["count"], json!(0));
    assert!(a.notify(&json!({"text": "no title"}), 1).is_err());
    assert!(a
        .notify(&json!({"title": "x", "sound": "../../evil"}), 1)
        .is_err());
    assert!(a
        .notify(&json!({"title": "x", "vibrate": [5000]}), 1)
        .is_err());
    // inbox:false still emits the event
    a.notify(&json!({"title": "quiet", "inbox": false}), 2)
        .unwrap();
    assert_eq!(hub.snapshot("inbox").unwrap().1["count"], json!(0));
    assert_eq!(hub.snapshot("events").unwrap().1["seq"], json!(2));
}

#[test]
fn event_ring_is_bounded() {
    let d = tempfile::tempdir().unwrap();
    let (hub, a, _) = setup(d.path());
    for i in 0..80 {
        a.emit("refresh", &Value::Null, i);
    }
    let ev = hub.snapshot("events").unwrap().1;
    assert_eq!(ev["seq"], json!(80));
    assert_eq!(ev["items"].as_array().unwrap().len(), EVENT_RING);
}

#[test]
fn webhook_key_is_hashed_and_checked() {
    let d = tempfile::tempdir().unwrap();
    let (_, a, _) = setup(d.path());
    assert!(!a.key_matches("anything"));
    let key = a.rotate_key().unwrap();
    assert!(key.starts_with("wh_") && key.len() == 67);
    assert!(a.key_matches(&key));
    assert!(!a.key_matches("wh_nope"));
    a.flush();
    let saved = std::fs::read_to_string(d.path().join("state/webhook.json")).unwrap();
    assert!(!saved.contains(&key), "the plain key is never stored");
    let (_, a2, _) = setup(d.path());
    assert!(a2.key_matches(&key));
}

#[tokio::test]
async fn lan_hooks_are_off_then_keyed_then_rate_limited() {
    let d = tempfile::tempdir().unwrap();
    let (hub, a, st) = setup(d.path());
    let key = a.rotate_key().unwrap();
    let app = || super::webhook::lan_hook_router(st.clone());
    // off by default: the path does not exist
    assert_eq!(
        call(app(), "POST", "/push/x", Some(&key), "1").await,
        StatusCode::NOT_FOUND
    );
    a.set_webhook(Some(true), None);
    assert_eq!(
        call(app(), "POST", "/push/x", None, "1").await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(app(), "POST", "/push/x", Some("wh_wrong"), "1").await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(app(), "POST", "/push/x", Some(&key), "42").await,
        StatusCode::OK
    );
    assert_eq!(hub.snapshot("push.x").unwrap().1["value"], json!(42));
    assert_eq!(
        call(app(), "POST", "/notify", Some(&key), r#"{"title":"hi"}"#).await,
        StatusCode::OK
    );
    assert_eq!(
        call(app(), "POST", "/push/BAD", Some(&key), "1").await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(app(), "DELETE", "/push/x", Some(&key), "").await,
        StatusCode::OK
    );
    assert_eq!(
        call(app(), "DELETE", "/push/x", Some(&key), "").await,
        StatusCode::NOT_FOUND
    );
    // a local session token is not a webhook key
    assert_eq!(
        call(
            app(),
            "POST",
            "/push/x",
            Some(st.auth.token().expose()),
            "1"
        )
        .await,
        StatusCode::UNAUTHORIZED
    );
    // ten bad keys lock the routes, even for the right key
    let now = Instant::now();
    for _ in 0..10 {
        a.lan_failed(now);
    }
    assert_eq!(
        call(app(), "POST", "/push/x", Some(&key), "1").await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn local_hooks_open_by_default_and_keyed_on_request() {
    let d = tempfile::tempdir().unwrap();
    let (_, a, st) = setup(d.path());
    let app = || super::webhook::local_hook_routes(st.clone()).with_state(st.clone());
    assert_eq!(
        call(app(), "POST", "/push/a", None, "5").await,
        StatusCode::OK
    );
    a.set_webhook(None, Some(true));
    assert_eq!(
        call(app(), "POST", "/push/a", None, "5").await,
        StatusCode::UNAUTHORIZED
    );
    let key = a.rotate_key().unwrap();
    assert_eq!(
        call(app(), "POST", "/push/a", Some(&key), "5").await,
        StatusCode::OK
    );
    assert_eq!(
        call(
            app(),
            "POST",
            "/push/a",
            Some(st.auth.token().expose()),
            "5"
        )
        .await,
        StatusCode::OK,
        "the local token still works"
    );
}

#[tokio::test]
async fn a_rule_fires_runs_its_actions_and_undoes() {
    let d = tempfile::tempdir().unwrap();
    let (hub, a, _) = setup(d.path());
    a.set_rules(&json!({"rules": [{
        "id": "hot", "when": {"type": "push_compare", "key": "temp", "op": ">", "value": 30},
        "then": [{"type": "night_mode", "on": true}, {"type": "set_push", "key": "alarm", "value": 1},
                 {"type": "run_shortcut", "id": "noop-action"}, {"type": "notify", "title": "Hot"}],
        "while_active": true
    }]}));
    assert_eq!(
        hub.snapshot("rules.state").unwrap().1["rules"][0]["active"],
        json!(false)
    );
    a.push_body("temp", b"20", now_ms()).unwrap();
    runtime::step(&a, &hub).await;
    assert!(hub.snapshot("push.alarm").is_none());
    a.push_body("temp", b"35", now_ms()).unwrap();
    runtime::step(&a, &hub).await;
    assert_eq!(hub.snapshot("push.alarm").unwrap().1["value"], json!(1));
    assert_eq!(hub.snapshot("inbox").unwrap().1["count"], json!(1));
    let st = hub.snapshot("rules.state").unwrap().1;
    assert_eq!(st["rules"][0]["active"], json!(true));
    assert!(st["errors"]["hot"]
        .as_str()
        .unwrap()
        .contains("unknown_action"));
    let night = hub.snapshot("events").unwrap().1;
    assert!(night["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "night" && e["data"]["on"] == json!(true)));
    a.push_body("temp", b"20", now_ms()).unwrap();
    runtime::step(&a, &hub).await;
    let night = hub.snapshot("events").unwrap().1;
    assert!(night["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "night" && e["data"]["on"] == json!(false)));
    // pause all
    a.pause_rules(60, now_ms());
    assert_eq!(
        hub.snapshot("rules.state").unwrap().1["paused"],
        json!(true)
    );
    // an invalid file keeps the old rules
    a.set_rules(&json!({"rules": [{"id": "bad"}]}));
    assert_eq!(
        hub.snapshot("rules.state").unwrap().1["rules"][0]["id"],
        "hot"
    );
    assert!(Automation::validate_rules(&json!({"rules": [{"id": "bad"}]})).is_err());
}

#[test]
fn webhook_json_does_not_deadlock() {
    // GET /api/webhooks locked the state twice in one statement and hung the whole agent.
    let dir = tempfile::tempdir().unwrap();
    let (_hub, auto, _state) = setup(dir.path());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        tx.send(auto.webhook_json()).ok();
    });
    let v = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("webhook_json returned");
    assert_eq!(v["keySet"], false);
}

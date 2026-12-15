//! Wave 1 integrations on the agent: config-gated sources and actions, with local mock servers only (no real
//! keyring, no network beyond 127.0.0.1).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use rd_integrations::secrets::{keys, MemoryStore, SecretStore};
use rustydeck_agent::actions::{ActionError, Actions, Caller, StubExecutor};
use rustydeck_agent::hub::Hub;
use rustydeck_agent::integrations::{
    self, Cell, IntegrationExecutor, IntegrationsConfig, IntegrationsHandle,
};
use rustydeck_agent::supervisor::Supervisor;
use serde_json::{json, Value};

const C: Caller = Caller {
    session: 1,
    trusted: true,
    dangerous: true,
};

struct Rig {
    hub: Arc<Hub>,
    actions: Arc<Actions>,
    handle: IntegrationsHandle,
    secrets: Arc<MemoryStore>,
    _sup: Supervisor,
}

fn rig() -> Rig {
    let hub = Arc::new(Hub::new());
    let sup = Supervisor::new();
    let cell = Cell::default();
    let actions = Arc::new(Actions::new(Arc::new(IntegrationExecutor::new(
        Arc::new(StubExecutor),
        cell.clone(),
        hub.clone(),
    ))));
    let secrets = Arc::new(MemoryStore::default());
    let handle = integrations::start(
        &cell,
        &hub,
        &sup,
        actions.clone(),
        secrets.clone() as Arc<dyn SecretStore>,
        Duration::from_millis(200),
    );
    Rig {
        hub,
        actions,
        handle,
        secrets,
        _sup: sup,
    }
}

async fn act(r: &Rig, id: &str, args: Value) -> Result<Option<Value>, ActionError> {
    r.actions.invoke(C, id, &args, Instant::now()).await
}

async fn until(mut f: impl FnMut() -> bool) -> bool {
    for _ in 0..200 {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    false
}

fn unused_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

#[derive(Default)]
struct Mock {
    toggles: Mutex<Vec<(String, Value)>>,
    /// While set, `/api/states` answers HTTP 500.
    fail: std::sync::atomic::AtomicBool,
}

async fn spawn_ha() -> (u16, Arc<Mock>) {
    let mock = Arc::new(Mock::default());
    let app = Router::new()
        .route(
            "/api/states",
            get(
                |State(m): State<Arc<Mock>>, headers: HeaderMap| async move {
                    if m.fail.load(std::sync::atomic::Ordering::SeqCst) {
                        return (
                            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                            Json(json!([])),
                        );
                    }
                    if headers.get("authorization").and_then(|v| v.to_str().ok())
                        != Some("Bearer secret-token")
                    {
                        return (axum::http::StatusCode::UNAUTHORIZED, Json(json!([])));
                    }
                    (
                        axum::http::StatusCode::OK,
                        Json(json!([
                            {"entity_id": "light.desk", "state": "on",
                             "attributes": {"friendly_name": "Desk lamp"}},
                            {"entity_id": "light.hidden", "state": "off", "attributes": {}}
                        ])),
                    )
                },
            ),
        )
        .route(
            "/api/services/{domain}/{service}",
            post(
                |State(m): State<Arc<Mock>>,
                 axum::extract::Path((d, s)): axum::extract::Path<(String, String)>,
                 Json(body): Json<Value>| async move {
                    m.toggles.lock().unwrap().push((format!("{d}/{s}"), body));
                    Json(json!([]))
                },
            ),
        )
        .with_state(mock.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = axum::serve(l, app).await;
    });
    (port, mock)
}

fn watch(r: &Rig, topic: &str) -> rustydeck_agent::hub::Session {
    let s = r.hub.open_session();
    s.subscribe(topic, Some(1000));
    s
}

#[tokio::test]
async fn home_assistant_is_config_gated_and_toggles_a_listed_entity() {
    let r = rig();
    let (port, mock) = spawn_ha().await;
    r.secrets.set(keys::HA_TOKEN, "secret-token").unwrap();

    // Off by default: the action does not exist.
    let e = act(&r, "ha.toggle", json!({"entity_id": "light.desk"})).await;
    assert_eq!(e, Err(ActionError::UnknownAction("ha.toggle".into())));

    r.handle.integrations.apply(&json!({"home_assistant": {
        "enabled": true,
        "base_url": format!("http://127.0.0.1:{port}"),
        "entities": ["light.desk"],
    }}));
    let _session = watch(&r, "ha.entities");
    assert!(
        until(|| r.hub.snapshot("ha.entities").is_some()).await,
        "no ha.entities"
    );
    let (_, v) = r.hub.snapshot("ha.entities").unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(
        v["entities"].as_array().unwrap().len(),
        1,
        "only listed ids"
    );
    assert_eq!(v["entities"][0]["id"], "light.desk");
    assert_eq!(v["entities"][0]["name"], "Desk lamp");
    assert_eq!(v["entities"][0]["on"], true);
    assert!(!v.to_string().contains("secret-token"));

    act(&r, "ha.toggle", json!({"entity_id": "light.desk"}))
        .await
        .unwrap();
    {
        let calls = mock.toggles.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "light/toggle");
        assert_eq!(calls[0].1, json!({"entity_id": "light.desk"}));
    }
    // An id outside the list and a malformed body are refused before any request.
    let e = act(&r, "ha.toggle", json!({"entity_id": "light.hidden"})).await;
    assert!(matches!(e, Err(ActionError::InvalidArgs(_))), "{e:?}");
    let e = act(&r, "ha.toggle", json!({"mode": "on"})).await;
    assert!(matches!(e, Err(ActionError::InvalidArgs(_))), "{e:?}");
    assert_eq!(mock.toggles.lock().unwrap().len(), 1);

    // Switching it off removes the action again.
    r.handle
        .integrations
        .apply(&json!({"home_assistant": {"enabled": false}}));
    let e = act(&r, "ha.toggle", json!({"entity_id": "light.desk"})).await;
    assert_eq!(e, Err(ActionError::UnknownAction("ha.toggle".into())));
}

#[tokio::test]
async fn home_assistant_keeps_the_last_entities_when_a_poll_fails() {
    let r = rig();
    let (port, mock) = spawn_ha().await;
    r.secrets.set(keys::HA_TOKEN, "secret-token").unwrap();
    r.handle.integrations.apply(&json!({"home_assistant": {
        "enabled": true,
        "base_url": format!("http://127.0.0.1:{port}"),
        "entities": ["light.desk"],
    }}));
    let _s = watch(&r, "ha.entities");
    assert!(
        until(|| r
            .hub
            .snapshot("ha.entities")
            .is_some_and(|(_, v)| v["ok"] == true))
        .await
    );
    mock.fail.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(
        until(|| r
            .hub
            .snapshot("ha.entities")
            .is_some_and(|(_, v)| v["ok"] == false))
        .await,
        "the failure never showed"
    );
    let (_, v) = r.hub.snapshot("ha.entities").unwrap();
    assert!(v["error"].is_string());
    assert_eq!(
        v["entities"][0]["id"], "light.desk",
        "the last good list stays"
    );
    mock.fail.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(
        until(|| r
            .hub
            .snapshot("ha.entities")
            .is_some_and(|(_, v)| v["ok"] == true))
        .await
    );
}
#[tokio::test]
async fn disabled_integrations_mark_their_topics_and_open_nothing() {
    let r = rig();
    let _a = watch(&r, "github.state");
    let _b = watch(&r, "feeds.items");
    let _c = watch(&r, "mqtt.values");
    assert!(
        until(|| {
            ["github.state", "feeds.items", "mqtt.values"]
                .iter()
                .all(|t| r.hub.snapshot(t).is_none())
        })
        .await
    );
    // Nothing was published for them; the source only marked them unavailable.
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(r.hub.snapshot("github.state").is_none());
    assert!(r.handle.integrations.config().problems.is_empty());
}

#[tokio::test]
async fn calendar_reads_a_local_ics_file_without_any_secret() {
    let r = rig();
    let dir = tempfile::tempdir().unwrap();
    let ics = dir.path().join("work.ics");
    std::fs::write(
        &ics,
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:daily@x\r\nDTSTART:20200101T090000Z\r\n\
         DTEND:20200101T093000Z\r\nRRULE:FREQ=DAILY\r\nSUMMARY:Standup\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    )
    .unwrap();
    r.handle.integrations.apply(&json!({"calendar": {
        "enabled": true, "days_ahead": 3, "timezone": "UTC",
        "sources": [{"id": "work", "name": "Work", "path": ics.to_str().unwrap()}],
    }}));
    let _s = watch(&r, "calendar.agenda");
    assert!(until(|| r.hub.snapshot("calendar.agenda").is_some()).await);
    let (_, v) = r.hub.snapshot("calendar.agenda").unwrap();
    assert_eq!(v["ok"], true, "{v}");
    assert!(v["days"].as_array().unwrap().len() >= 3, "{v}");
    assert_eq!(v["days"][0]["events"][0]["title"], "Standup");
    assert!(v["next_up"].is_object() || v["next_up"].is_null());
}

#[tokio::test]
async fn obs_and_mqtt_report_an_unreachable_service_and_their_actions_say_not_available() {
    let r = rig();
    let port = unused_port();
    r.handle.integrations.apply(&json!({
        "obs": {"enabled": true, "host": "127.0.0.1", "port": port},
        "mqtt": {"enabled": true, "host": "127.0.0.1", "port": port,
                 "subscribe": ["a/#"],
                 "publishes": [{"id": "lamp", "label": "Lamp", "topic": "cmd/lamp", "payload": "ON"}]},
    }));
    // Not connected yet: nothing watches the topics.
    let e = act(&r, "obs.setScene", json!({"scene": "Game"})).await;
    assert!(matches!(e, Err(ActionError::NotAvailable(_))), "{e:?}");
    let e = act(&r, "mqtt.publish", json!({"id": "lamp"})).await;
    assert!(matches!(e, Err(ActionError::NotAvailable(_))), "{e:?}");

    let _o = watch(&r, "obs.state");
    let _m = watch(&r, "mqtt.values");
    assert!(until(|| r.hub.snapshot("obs.state").is_some()).await);
    let (_, o) = r.hub.snapshot("obs.state").unwrap();
    assert_eq!(o["connected"], false);
    assert!(o["error"].is_string());
    assert_eq!(o["scenes"], json!([]));
    assert_eq!(o["recording"], Value::Null, "unknown is null, never false");

    assert!(
        until(|| r
            .hub
            .snapshot("mqtt.values")
            .is_some_and(|(_, v)| v["error"].is_string()))
        .await
    );
    let (_, m) = r.hub.snapshot("mqtt.values").unwrap();
    assert_eq!(m["connected"], false);

    // The MQTT source is running now, so a known publish id queues and an unknown one is refused.
    act(&r, "mqtt.publish", json!({"id": "lamp"}))
        .await
        .unwrap();
    let e = act(&r, "mqtt.publish", json!({"id": "other"})).await;
    assert!(matches!(e, Err(ActionError::InvalidArgs(_))), "{e:?}");
    // A bad mode is refused first; a good one finds no OBS session.
    let e = act(&r, "obs.record", json!({"mode": "explode"})).await;
    assert!(matches!(e, Err(ActionError::InvalidArgs(_))), "{e:?}");
    let e = act(&r, "obs.record", json!({"mode": "start"})).await;
    assert!(matches!(e, Err(ActionError::NotAvailable(_))), "{e:?}");
}

#[tokio::test]
async fn bad_settings_turn_one_integration_off_and_keep_the_rest() {
    let r = rig();
    let data = json!({
        "obs": "not a table",
        "mqtt": {"enabled": true, "host": ""},
        "home_assistant": {"enabled": true, "base_url": "http://127.0.0.1:1", "entities": ["light.ok"]},
    });
    let cfg = IntegrationsConfig::parse(&data);
    assert!(cfg.problems.contains_key("obs"));
    assert!(cfg.problems.contains_key("mqtt"));
    assert!(!cfg.problems.contains_key("home_assistant"));
    assert!(integrations::validate(&data).is_err());
    assert!(integrations::validate(&json!({"home_assistant": {"enabled": false}})).is_ok());
    assert!(integrations::validate(&json!({})).is_ok());

    r.handle.integrations.apply(&data);
    r.secrets.set(keys::HA_TOKEN, "t").unwrap();
    let e = act(&r, "obs.setScene", json!({"scene": "x"})).await;
    assert_eq!(e, Err(ActionError::UnknownAction("obs.setScene".into())));
    let e = act(&r, "mqtt.publish", json!({"id": "x"})).await;
    assert_eq!(e, Err(ActionError::UnknownAction("mqtt.publish".into())));
    // Home Assistant is on, so its action exists and is refused for the unknown entity, not for a missing action.
    let e = act(&r, "ha.toggle", json!({"entity_id": "light.other"})).await;
    assert!(matches!(e, Err(ActionError::InvalidArgs(_))), "{e:?}");
}

#[tokio::test]
async fn the_phone_reports_its_battery_through_an_action() {
    let r = rig();
    assert!(r.hub.snapshot("phone.battery").is_none());
    act(&r, "phone.battery", json!({"level": 23, "charging": false}))
        .await
        .unwrap();
    let (_, v) = r.hub.snapshot("phone.battery").unwrap();
    assert_eq!(v, json!({"level": 23, "charging": false}));
    let e = act(&r, "phone.battery", json!({"level": 140})).await;
    assert!(matches!(e, Err(ActionError::InvalidArgs(_))), "{e:?}");
    assert_eq!(r.hub.snapshot("phone.battery").unwrap().1["level"], 23);
}

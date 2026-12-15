//! Integrations end to end through the agent: the real config API, hub, demand tracking, local WebSocket and action
//! registry, against local mock services (Home Assistant REST, an MQTT broker, obs-websocket, a fake `gh`, an `.ics`
//! file and URL, an RSS feed). No keyring, no network beyond 127.0.0.1.
#![allow(clippy::many_single_char_names)]

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use rd_integrations::obs::auth_string;
use rd_integrations::secrets::{keys, MemoryStore, SecretStore};
use rustydeck_agent::actions::{Actions, StubExecutor};
use rustydeck_agent::auth::LocalAuth;
use rustydeck_agent::config_api::{ConfigApi, Section};
use rustydeck_agent::hub::Hub;
use rustydeck_agent::integrations::{self, Cell, IntegrationExecutor, IntegrationsHandle};
use rustydeck_agent::links::LinkOpener;
use rustydeck_agent::logging::LogRing;
use rustydeck_agent::server::{self, AppState};
use rustydeck_agent::supervisor::Supervisor;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;

const GRACE: Duration = Duration::from_millis(300);

// ---------------------------------------------------------------------------------------------------------------
// The agent under test

#[derive(Default)]
struct Opened(Mutex<Vec<String>>);

impl LinkOpener for Opened {
    fn open(&self, url: &str) -> Result<(), String> {
        self.0.lock().unwrap().push(url.to_owned());
        Ok(())
    }
}

struct Agent {
    addr: String,
    cfg: Arc<ConfigApi>,
    secrets: Arc<MemoryStore>,
    opened: Arc<Opened>,
    _handle: IntegrationsHandle,
    _sup: Supervisor,
    _dir: tempfile::TempDir,
}

async fn agent() -> Agent {
    let dir = tempfile::tempdir().unwrap();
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
        GRACE,
    );
    let opened = Arc::new(Opened::default());
    handle.integrations.set_link_opener(opened.clone());
    let cfg = ConfigApi::open(dir.path(), hub.clone(), actions.clone()).unwrap();
    let integ = handle.integrations.clone();
    cfg.set_integrations_hook(Box::new(move |v| integ.apply(v)));
    let state = AppState::new(
        hub,
        sup.clone(),
        Arc::new(LocalAuth::with_token("t".into())),
        LogRing::default(),
    )
    .with_actions(actions)
    .with_integrations(handle.integrations.clone())
    .with_config(cfg.clone());
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let app = server::local_router(state, std::env::temp_dir(), addr.port());
    tokio::spawn(async move { axum::serve(l, app).await });
    Agent {
        addr: addr.to_string(),
        cfg,
        secrets,
        opened,
        _handle: handle,
        _sup: sup,
        _dir: dir,
    }
}

impl Agent {
    /// Save the `integrations` section through the config API, as the editor does.
    fn save(&self, data: &Value) {
        let s = Section::parse("integrations").unwrap();
        let rev = self.cfg.get(&s).unwrap().revision;
        self.cfg.put(&s, &rev, data).expect("config saved");
    }

    async fn client(&self) -> Client {
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{}/ws", self.addr))
            .await
            .unwrap();
        ws.send(Message::text(
            json!({"t":"hello","proto":1,"client":{"kind":"test"}}).to_string(),
        ))
        .await
        .unwrap();
        Client {
            ws,
            topics: HashMap::new(),
            next_req: 1,
        }
    }
}

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

struct Client {
    ws: Ws,
    topics: HashMap<String, Value>,
    next_req: u64,
}

impl Client {
    fn absorb(&mut self, m: &Value) {
        match m["t"].as_str() {
            Some("snap") => {
                self.topics
                    .insert(m["topic"].as_str().unwrap().to_owned(), m["data"].clone());
            }
            Some("patch") => {
                let t = m["topic"].as_str().unwrap().to_owned();
                let v = self.topics.entry(t).or_insert(Value::Null);
                rd_protocol::apply(v, &m["data"]);
            }
            _ => {}
        }
    }

    async fn read(&mut self) -> Value {
        loop {
            let m = tokio::time::timeout(Duration::from_secs(10), self.ws.next())
                .await
                .expect("no message in 10 s")
                .expect("socket open")
                .expect("socket ok");
            if let Message::Text(t) = m {
                let v: Value = serde_json::from_str(&t).unwrap();
                self.absorb(&v);
                return v;
            }
        }
    }

    async fn sub(&mut self, topic: &str) {
        let req = self.next_req;
        self.next_req += 1;
        self.ws
            .send(Message::text(
                json!({"t":"sub","req":req,"topics":[{"topic":topic,"every":100}]}).to_string(),
            ))
            .await
            .unwrap();
    }

    /// Read until `pred` holds for the topic's current value.
    async fn until(&mut self, topic: &str, pred: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..400 {
            if let Some(v) = self.topics.get(topic) {
                if pred(v) {
                    return v.clone();
                }
            }
            self.read().await;
        }
        panic!(
            "{topic} never matched; last value: {:?}",
            self.topics.get(topic)
        );
    }

    async fn act(&mut self, action: &str, args: Value) -> Value {
        if action == "link.open" {
            // The action is limited to 4 per second per action.
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        let req = self.next_req;
        self.next_req += 1;
        self.ws
            .send(Message::text(
                json!({"t":"act","req":req,"action":action,"args":args}).to_string(),
            ))
            .await
            .unwrap();
        loop {
            let m = self.read().await;
            if m["t"] == "res" && m["req"] == req {
                return m;
            }
        }
    }
}

async fn eventually(mut f: impl FnMut() -> bool) -> bool {
    for _ in 0..200 {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

async fn serve_http(app: Router) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(l, app).await });
    port
}

// ---------------------------------------------------------------------------------------------------------------
// Home Assistant

#[derive(Default)]
struct HaMock {
    polls: AtomicUsize,
    calls: Mutex<Vec<(String, Value)>>,
}

async fn ha_mock() -> (u16, Arc<HaMock>) {
    let mock = Arc::new(HaMock::default());
    let app = Router::new()
        .route(
            "/api/states",
            get(|State(m): State<Arc<HaMock>>, h: HeaderMap| async move {
                m.polls.fetch_add(1, Ordering::SeqCst);
                if h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok())
                    != Some("Bearer ha-secret")
                {
                    return (StatusCode::UNAUTHORIZED, Json(json!([])));
                }
                (
                    StatusCode::OK,
                    Json(json!([
                        {"entity_id": "light.desk", "state": "on",
                         "attributes": {"friendly_name": "Desk lamp"}},
                        {"entity_id": "sensor.room_temp", "state": "21.5",
                         "attributes": {"friendly_name": "Room", "unit_of_measurement": "C",
                                        "device_class": "temperature"}},
                        {"entity_id": "light.hidden", "state": "off", "attributes": {}}
                    ])),
                )
            }),
        )
        .route(
            "/api/services/{domain}/{service}",
            post(
                |State(m): State<Arc<HaMock>>,
                 axum::extract::Path((d, s)): axum::extract::Path<(String, String)>,
                 Json(body): Json<Value>| async move {
                    m.calls.lock().unwrap().push((format!("{d}/{s}"), body));
                    Json(json!([]))
                },
            ),
        )
        .with_state(mock.clone());
    (serve_http(app).await, mock)
}

#[tokio::test]
async fn home_assistant_through_the_agent() {
    let a = agent().await;
    let (port, mock) = ha_mock().await;
    let mut c = a.client().await;

    // Off by default: no action, no polling.
    let r = c.act("ha.toggle", json!({"entity_id": "light.desk"})).await;
    assert_eq!(r["error"]["code"], "unknown_action");

    a.secrets.set(keys::HA_TOKEN, "ha-secret").unwrap();
    a.save(&json!({"home_assistant": {
        "enabled": true,
        "base_url": format!("http://127.0.0.1:{port}"),
        "entities": ["light.desk", "sensor.room_temp"],
    }}));
    c.sub("ha.entities").await;
    let v = c
        .until("ha.entities", |v| {
            v["ok"] == true && v["entities"].is_array()
        })
        .await;
    let ents = v["entities"].as_array().unwrap();
    assert_eq!(ents.len(), 2, "{v}");
    assert_eq!(ents[0]["id"], "light.desk");
    assert_eq!(ents[0]["on"], true);
    assert_eq!(ents[0]["can_toggle"], true);
    assert_eq!(ents[1]["id"], "sensor.room_temp");
    assert_eq!(ents[1]["state"], "21.5");
    assert_eq!(ents[1]["on"], Value::Null);
    assert_eq!(ents[1]["device_class"], "temperature");
    assert!(!v.to_string().contains("ha-secret"));

    let r = c.act("ha.toggle", json!({"entity_id": "light.desk"})).await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        mock.calls.lock().unwrap().clone(),
        vec![(
            "light/toggle".to_owned(),
            json!({"entity_id": "light.desk"})
        )]
    );
    let r = c
        .act(
            "ha.toggle",
            json!({"entity_id": "light.desk", "mode": "off"}),
        )
        .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(mock.calls.lock().unwrap()[1].0, "light/turn_off");
    // Not in the configured list, and not a toggle-able domain: refused before any request.
    let r = c
        .act("ha.toggle", json!({"entity_id": "light.hidden"}))
        .await;
    assert_eq!(r["error"]["code"], "invalid_args");
    let r = c
        .act("ha.toggle", json!({"entity_id": "sensor.room_temp"}))
        .await;
    assert_eq!(r["error"]["code"], "invalid_args");
    assert_eq!(mock.calls.lock().unwrap().len(), 2);

    // Demand: when the last panel goes away the source stops polling.
    drop(c);
    tokio::time::sleep(GRACE + Duration::from_millis(600)).await;
    let n = mock.polls.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(2600)).await;
    assert_eq!(mock.polls.load(Ordering::SeqCst), n, "polling went on");
}

#[tokio::test]
async fn a_missing_home_assistant_token_is_reported_not_hidden() {
    let a = agent().await;
    let (port, _mock) = ha_mock().await;
    a.save(&json!({"home_assistant": {
        "enabled": true, "base_url": format!("http://127.0.0.1:{port}"), "entities": ["light.desk"],
    }}));
    let mut c = a.client().await;
    c.sub("ha.entities").await;
    let v = c.until("ha.entities", |v| v["ok"] == false).await;
    assert!(v["error"].is_string(), "{v}");
    // Setting the token restarts the source and it recovers by itself.
    a.secrets.set(keys::HA_TOKEN, "ha-secret").unwrap();
    a.save(&json!({"home_assistant": {
        "enabled": true, "base_url": format!("http://127.0.0.1:{port}"), "entities": ["light.desk"],
    }}));
    c.until("ha.entities", |v| v["ok"] == true).await;
}

// ---------------------------------------------------------------------------------------------------------------
// MQTT

#[derive(Default)]
struct BrokerState {
    connections: AtomicUsize,
    open: AtomicUsize,
    publishes: Mutex<Vec<(String, Vec<u8>, bool)>>,
    subscribed: Mutex<Vec<String>>,
}

async fn read_packet(s: &mut TcpStream) -> Option<(u8, Vec<u8>)> {
    let mut b = [0u8; 1];
    s.read_exact(&mut b).await.ok()?;
    let (mut len, mut shift) = (0usize, 0);
    loop {
        let mut x = [0u8; 1];
        s.read_exact(&mut x).await.ok()?;
        len |= usize::from(x[0] & 0x7f) << shift;
        if x[0] & 0x80 == 0 {
            break;
        }
        shift += 7;
    }
    let mut body = vec![0u8; len];
    s.read_exact(&mut body).await.ok()?;
    Some((b[0], body))
}

async fn broker() -> (u16, Arc<BrokerState>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let st = Arc::new(BrokerState::default());
    let shared = st.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = l.accept().await else {
                return;
            };
            let st = shared.clone();
            st.connections.fetch_add(1, Ordering::SeqCst);
            st.open.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                while let Some((first, body)) = read_packet(&mut s).await {
                    match first >> 4 {
                        1 => s.write_all(&[0x20, 2, 0, 0]).await.unwrap(),
                        8 => {
                            // SUBSCRIBE: id, then (len, filter, qos) entries.
                            let tl = usize::from(body[2]) << 8 | usize::from(body[3]);
                            let filter = String::from_utf8_lossy(&body[4..4 + tl]).into_owned();
                            st.subscribed.lock().unwrap().push(filter);
                            s.write_all(&[0x90, 3, body[0], body[1], 0]).await.unwrap();
                            let (topic, payload) = (b"sensors/temp", b"21.5");
                            let mut p = vec![
                                0x30,
                                (2 + topic.len() + payload.len()) as u8,
                                0,
                                topic.len() as u8,
                            ];
                            p.extend_from_slice(topic);
                            p.extend_from_slice(payload);
                            s.write_all(&p).await.unwrap();
                        }
                        3 => {
                            let qos = (first >> 1) & 3;
                            let tl = usize::from(body[0]) << 8 | usize::from(body[1]);
                            let topic = String::from_utf8(body[2..2 + tl].to_vec()).unwrap();
                            let mut at = 2 + tl;
                            if qos > 0 {
                                s.write_all(&[0x40, 2, body[at], body[at + 1]])
                                    .await
                                    .unwrap();
                                at += 2;
                            }
                            st.publishes.lock().unwrap().push((
                                topic,
                                body[at..].to_vec(),
                                first & 1 == 1,
                            ));
                        }
                        12 => s.write_all(&[0xD0, 0]).await.unwrap(),
                        14 => break,
                        _ => {}
                    }
                }
                st.open.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    (port, st)
}

#[tokio::test]
async fn mqtt_through_the_agent() {
    let a = agent().await;
    let (port, b) = broker().await;
    let mut c = a.client().await;
    a.save(&json!({"mqtt": {
        "enabled": true, "host": "127.0.0.1", "port": port,
        "subscribe": ["sensors/#"],
        "publishes": [{"id": "lamp", "label": "Lamp", "topic": "cmd/lamp", "payload": "ON", "retain": false}],
    }}));
    // No panel watches mqtt.values yet: no connection.
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(b.connections.load(Ordering::SeqCst), 0);

    c.sub("mqtt.values").await;
    let v = c
        .until("mqtt.values", |v| v["values"]["sensors/temp"] == "21.5")
        .await;
    assert_eq!(v["connected"], true, "{v}");
    assert_eq!(*b.subscribed.lock().unwrap(), vec!["sensors/#".to_owned()]);

    let r = c.act("mqtt.publish", json!({"id": "lamp"})).await;
    assert_eq!(r["ok"], true, "{r}");
    assert!(eventually(|| !b.publishes.lock().unwrap().is_empty()).await);
    assert_eq!(
        b.publishes.lock().unwrap()[0],
        ("cmd/lamp".to_owned(), b"ON".to_vec(), false)
    );
    // The phone names an id; a topic of its own is not an id.
    let r = c.act("mqtt.publish", json!({"id": "cmd/other"})).await;
    assert_eq!(r["error"]["code"], "invalid_args");

    // Demand: the connection closes after the last panel leaves.
    drop(c);
    assert!(
        eventually(|| b.open.load(Ordering::SeqCst) == 0).await,
        "the broker connection stayed open"
    );
    // No publish without a connection.
    let mut c2 = a.client().await;
    let r = c2.act("mqtt.publish", json!({"id": "lamp"})).await;
    assert_eq!(r["error"]["code"], "not_available", "{r}");
}

// ---------------------------------------------------------------------------------------------------------------
// OBS

type ObsLog = Arc<Mutex<Vec<(String, Value)>>>;

async fn obs_mock(password: &'static str) -> (u16, ObsLog) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let log: ObsLog = Arc::default();
    let shared = log.clone();
    tokio::spawn(async move {
        loop {
            let Ok((s, _)) = l.accept().await else { return };
            let log = shared.clone();
            tokio::spawn(async move {
                let Ok(mut ws) = tokio_tungstenite::accept_async(s).await else {
                    return;
                };
                let (salt, challenge) = ("salty", "challenging");
                let hello = json!({"op": 0, "d": {"obsWebSocketVersion": "5.5.0", "rpcVersion": 1,
                    "authentication": {"salt": salt, "challenge": challenge}}});
                ws.send(Message::text(hello.to_string())).await.unwrap();
                let Some(Ok(Message::Text(t))) = ws.next().await else {
                    return;
                };
                let ident: Value = serde_json::from_str(t.as_str()).unwrap();
                if ident["d"]["authentication"] != auth_string(password, salt, challenge).as_str() {
                    let _ = ws.close(None).await;
                    return;
                }
                ws.send(Message::text(
                    json!({"op": 2, "d": {"negotiatedRpcVersion": 1}}).to_string(),
                ))
                .await
                .unwrap();
                while let Some(Ok(Message::Text(t))) = ws.next().await {
                    let v: Value = serde_json::from_str(t.as_str()).unwrap();
                    let kind = v["d"]["requestType"].as_str().unwrap().to_owned();
                    log.lock()
                        .unwrap()
                        .push((kind.clone(), v["d"]["requestData"].clone()));
                    let data = match kind.as_str() {
                        "GetSceneList" => json!({"currentProgramSceneName": "Game",
                            "scenes": [{"sceneName": "Chat"}, {"sceneName": "Game"}]}),
                        "GetRecordStatus" => json!({"outputActive": true, "outputPaused": false}),
                        "GetStreamStatus" => json!({"outputActive": false}),
                        _ => json!({}),
                    };
                    let resp = json!({"op": 7, "d": {"requestType": kind,
                        "requestId": v["d"]["requestId"],
                        "requestStatus": {"result": true, "code": 100}, "responseData": data}});
                    ws.send(Message::text(resp.to_string())).await.unwrap();
                }
            });
        }
    });
    (port, log)
}

#[tokio::test]
async fn obs_through_the_agent() {
    let a = agent().await;
    let (port, log) = obs_mock("obs-pw").await;
    a.secrets.set(keys::OBS_PASSWORD, "obs-pw").unwrap();
    a.save(&json!({"obs": {"enabled": true, "host": "127.0.0.1", "port": port}}));
    let mut c = a.client().await;
    c.sub("obs.state").await;
    let v = c.until("obs.state", |v| v["connected"] == true).await;
    // Dock order, the other way round from OBS's own list.
    assert_eq!(v["scenes"], json!(["Game", "Chat"]), "{v}");
    assert_eq!(v["current_scene"], "Game");
    assert_eq!(v["recording"], true);
    assert_eq!(v["streaming"], false);

    let r = c.act("obs.setScene", json!({"scene": "Chat"})).await;
    assert_eq!(r["ok"], true, "{r}");
    assert!(log.lock().unwrap().contains(&(
        "SetCurrentProgramScene".to_owned(),
        json!({"sceneName": "Chat"})
    )));
    let r = c.act("obs.setScene", json!({"scene": "Not a scene"})).await;
    assert_eq!(r["error"]["code"], "invalid_args");
    let r = c.act("obs.record", json!({"mode": "stop"})).await;
    assert_eq!(r["ok"], true, "{r}");
    assert!(log.lock().unwrap().iter().any(|(k, _)| k == "StopRecord"));
}

#[tokio::test]
async fn obs_with_a_wrong_password_says_so() {
    let a = agent().await;
    let (port, _log) = obs_mock("right").await;
    a.secrets.set(keys::OBS_PASSWORD, "wrong").unwrap();
    a.save(&json!({"obs": {"enabled": true, "host": "127.0.0.1", "port": port}}));
    let mut c = a.client().await;
    c.sub("obs.state").await;
    let v = c.until("obs.state", |v| v["error"].is_string()).await;
    assert_eq!(v["connected"], false);
}

// ---------------------------------------------------------------------------------------------------------------
// GitHub through a fake `gh`

const PRS: &str = r#"[
 {"number":42,"title":"Fix it","url":"https://github.com/o/r/pull/42","repository":{"nameWithOwner":"o/r"},
  "author":{"login":"ann"},"updatedAt":"2026-01-02T03:04:05Z","isDraft":false},
 {"number":43,"title":"Evil","url":"javascript:alert(1)","repository":{"nameWithOwner":"o/r"},
  "author":{"login":"eve"},"updatedAt":"2026-01-02T03:04:05Z","isDraft":false}]"#;
const RUNS: &str = r#"[
 {"status":"completed","conclusion":"failure","name":"CI","workflowName":"CI","headBranch":"main",
  "url":"https://github.com/o/r/actions/runs/1","createdAt":"2026-01-02T03:04:05Z"}]"#;

/// A `gh` replacement: prints `prs.json` for `gh search ...` and `runs.json` for `gh run ...`.
fn fake_gh(dir: &Path) -> String {
    std::fs::write(dir.join("prs.json"), PRS).unwrap();
    std::fs::write(dir.join("runs.json"), RUNS).unwrap();
    #[cfg(windows)]
    {
        let p = dir.join("gh.cmd");
        std::fs::write(
            &p,
            "@echo off\r\nif \"%1\"==\"search\" (type \"%~dp0prs.json\" & exit /b 0)\r\n\
             if \"%1\"==\"run\" (type \"%~dp0runs.json\" & exit /b 0)\r\nexit /b 1\r\n",
        )
        .unwrap();
        p.to_string_lossy().into_owned()
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join("gh");
        std::fs::write(
            &p,
            "#!/bin/sh\nd=$(dirname \"$0\")\ncase \"$1\" in search) cat \"$d/prs.json\";; \
             run) cat \"$d/runs.json\";; *) exit 1;; esac\n",
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p.to_string_lossy().into_owned()
    }
}

#[tokio::test]
async fn github_items_have_ids_no_urls_and_open_only_by_id() {
    let a = agent().await;
    let dir = tempfile::tempdir().unwrap();
    let gh = fake_gh(dir.path());
    a.save(&json!({"github": {"enabled": true, "gh_path": gh, "repos": ["o/r"]}}));
    let mut c = a.client().await;
    c.sub("github.state").await;
    let v = c
        .until("github.state", |v| {
            v["review_requests"].is_array() && v["ok"] == true
        })
        .await;
    let first = &v["review_requests"][0];
    assert_eq!(first["id"], "pr:o/r#42", "{v}");
    assert_eq!(first["number"], 42);
    assert_eq!(first["linked"], true);
    assert_eq!(
        v["review_requests"][1]["linked"], false,
        "javascript: is not a link"
    );
    assert_eq!(v["ci"][0]["id"], "ci:o/r:CI:main");
    assert_eq!(v["ci"][0]["state"], "failing");
    assert_eq!(v["my_prs"][0]["id"], "pr:o/r#42");
    assert!(
        !v.to_string().contains("http"),
        "no URL reaches the phone: {v}"
    );

    let r = c
        .act(
            "link.open",
            json!({"topic": "github.state", "id": "pr:o/r#42"}),
        )
        .await;
    assert_eq!(r["ok"], true, "{r}");
    let r = c
        .act(
            "link.open",
            json!({"topic": "github.state", "id": "ci:o/r:CI:main"}),
        )
        .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        *a.opened.0.lock().unwrap(),
        vec![
            "https://github.com/o/r/pull/42".to_owned(),
            "https://github.com/o/r/actions/runs/1".to_owned()
        ]
    );
    let before = a.opened.0.lock().unwrap().len();
    for (topic, id) in [
        ("github.state", "pr:o/r#43"),  // its URL is javascript:, never stored
        ("github.state", "pr:o/r#999"), // never published
        ("github.state", "https://evil.example/"),
        ("feeds.items", "pr:o/r#42"), // an id of another topic
        ("sys.cpu", "pr:o/r#42"),
        ("github.state", ""),
    ] {
        let r = c.act("link.open", json!({"topic": topic, "id": id})).await;
        assert_eq!(r["ok"], false, "{topic} {id}: {r}");
    }
    let r = c
        .act("link.open", json!({"url": "https://evil.example/"}))
        .await;
    assert_eq!(r["error"]["code"], "invalid_args");
    assert_eq!(
        a.opened.0.lock().unwrap().len(),
        before,
        "a refused link was opened"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Calendar (a local file and a keyring URL) and feeds (a local HTTP RSS feed)

const ICS: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:daily@x\r\n\
DTSTART:20200101T090000Z\r\nDTEND:20200101T093000Z\r\nRRULE:FREQ=DAILY\r\nSUMMARY:Standup\r\n\
URL:https://meet.example.com/standup\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:bad@x\r\n\
DTSTART:20200101T100000Z\r\nDTEND:20200101T103000Z\r\nRRULE:FREQ=DAILY\r\nSUMMARY:Bad link\r\n\
URL:javascript:alert(1)\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

#[tokio::test]
async fn calendar_from_a_file_and_a_keyring_url_with_links() {
    let a = agent().await;
    let dir = tempfile::tempdir().unwrap();
    let ics = dir.path().join("work.ics");
    std::fs::write(&ics, ICS).unwrap();
    let remote = ICS
        .replace("Standup", "Remote standup")
        .replace("daily@x", "r@x");
    let port = serve_http(Router::new().route(
        "/cal.ics",
        get(move || {
            let body = remote.clone();
            async move { ([(header::CONTENT_TYPE, "text/calendar")], body) }
        }),
    ))
    .await;
    a.secrets
        .set(
            &format!("{}remote", keys::CALENDAR_URL_PREFIX),
            &format!("http://127.0.0.1:{port}/cal.ics"),
        )
        .unwrap();
    a.save(&json!({"calendar": {
        "enabled": true, "days_ahead": 3, "timezone": "UTC", "allow_private_hosts": true,
        "sources": [
            {"id": "work", "name": "Work", "path": ics.to_str().unwrap()},
            {"id": "remote", "name": "Remote"},
        ],
    }}));
    let mut c = a.client().await;
    c.sub("calendar.agenda").await;
    let v = c
        .until("calendar.agenda", |v| {
            v["days"][0]["events"]
                .as_array()
                .is_some_and(|e| e.iter().any(|e| e["title"] == "Remote standup"))
        })
        .await;
    assert_eq!(v["ok"], true, "{v}");
    assert!(v["days"].as_array().unwrap().len() >= 3);
    let events = v["days"][0]["events"].as_array().unwrap();
    let work = events
        .iter()
        .find(|e| e["title"] == "Standup")
        .expect("work event");
    assert_eq!(work["calendar"], "Work");
    assert_eq!(work["linked"], true);
    assert!(work["id"].as_str().unwrap().starts_with("ev:"));
    let bad = events
        .iter()
        .find(|e| e["title"] == "Bad link")
        .expect("bad event");
    assert_eq!(bad["linked"], false);
    assert!(!v.to_string().contains("meet.example.com"), "{v}");
    assert!(!v.to_string().contains("javascript"), "{v}");

    let id = work["id"].as_str().unwrap().to_owned();
    let r = c
        .act("link.open", json!({"topic": "calendar.agenda", "id": id}))
        .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        *a.opened.0.lock().unwrap(),
        vec!["https://meet.example.com/standup".to_owned()]
    );
    let bad_id = bad["id"].as_str().unwrap().to_owned();
    let r = c
        .act(
            "link.open",
            json!({"topic": "calendar.agenda", "id": bad_id}),
        )
        .await;
    assert_eq!(r["error"]["code"], "invalid_args");
    assert_eq!(a.opened.0.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn feeds_from_a_local_rss_server_open_by_id() {
    let a = agent().await;
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    let port_cell = Arc::new(std::sync::OnceLock::<u16>::new());
    let cell = port_cell.clone();
    let port = serve_http(Router::new().route(
        "/feed.xml",
        get(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            let port = cell.get().copied().unwrap_or(0);
            async move {
                format!(
                    "<?xml version=\"1.0\"?><rss version=\"2.0\"><channel><title>Mock Blog</title>\
                     <item><title>First post</title><link>http://127.0.0.1:{port}/post/1</link>\
                     <pubDate>Tue, 06 Jan 2026 08:00:00 GMT</pubDate><description>Hello world</description></item>\
                     <item><title>Evil</title><link>javascript:alert(1)</link></item></channel></rss>"
                )
            }
        }),
    ))
    .await;
    port_cell.set(port).unwrap();
    a.save(&json!({"feeds": {"enabled": true, "allow_private_hosts": true,
        "feeds": [{"id": "blog", "title": "Blog", "url": format!("http://127.0.0.1:{port}/feed.xml")}]}}));
    let mut c = a.client().await;
    c.sub("feeds.items").await;
    let v = c
        .until("feeds.items", |v| {
            v["items"].as_array().is_some_and(|i| !i.is_empty())
        })
        .await;
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["feeds"][0]["id"], "blog");
    let items = v["items"].as_array().unwrap();
    let first = items
        .iter()
        .find(|i| i["title"] == "First post")
        .expect("item");
    assert_eq!(first["linked"], true);
    assert_eq!(first["summary"], "Hello world");
    assert_eq!(first["published"], "2026-01-06T08:00:00Z");
    let evil = items.iter().find(|i| i["title"] == "Evil").expect("item");
    assert_eq!(evil["linked"], false);
    assert!(!v.to_string().contains("127.0.0.1"), "{v}");

    let id = first["id"].as_str().unwrap().to_owned();
    let r = c
        .act("link.open", json!({"topic": "feeds.items", "id": id}))
        .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        *a.opened.0.lock().unwrap(),
        vec![format!("http://127.0.0.1:{port}/post/1")]
    );
    let r = c
        .act(
            "link.open",
            json!({"topic": "feeds.items", "id": evil["id"]}),
        )
        .await;
    assert_eq!(r["ok"], false);
    let r = c
        .act(
            "link.open",
            json!({"topic": "feeds.items", "id": "item:000000000000"}),
        )
        .await;
    assert_eq!(r["error"]["code"], "invalid_args");

    // Private hosts stay refused unless the config says otherwise.
    a.save(&json!({"feeds": {"enabled": true,
        "feeds": [{"id": "blog", "title": "Blog", "url": format!("http://127.0.0.1:{port}/feed.xml")}]}}));
    let v = c.until("feeds.items", |v| v["ok"] == false).await;
    assert!(v["error"].is_string(), "{v}");
}

#[tokio::test]
async fn link_open_before_anything_was_published_is_not_available() {
    let a = agent().await;
    let mut c = a.client().await;
    let r = c
        .act(
            "link.open",
            json!({"topic": "github.state", "id": "pr:o/r#1"}),
        )
        .await;
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"]["code"], "not_available", "{r}");
}

// ---------------------------------------------------------------------------------------------------------------
// Config keys as documented, switching off, a missing `gh`

/// The "Config summary" block of docs/topics-m10.md must be a usable configuration, key for key.
#[test]
fn the_documented_config_example_is_accepted() {
    let doc = include_str!("../../../docs/topics-m10.md");
    let block = doc
        .split("```toml")
        .nth(1)
        .and_then(|s| s.split("```").next())
        .expect("toml block in the docs");
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("integrations.toml"),
        format!("schema = 1\n{block}"),
    )
    .unwrap();
    let hub = Arc::new(Hub::new());
    let actions = Arc::new(Actions::new(Arc::new(StubExecutor)));
    let cfg = ConfigApi::open(dir.path(), hub, actions).unwrap();
    let data = cfg
        .get(&Section::parse("integrations").unwrap())
        .unwrap()
        .data;
    let parsed = integrations::IntegrationsConfig::parse(&data);
    assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
    assert!(parsed.ha.enabled && parsed.mqtt.enabled && parsed.obs.enabled);
    assert!(parsed.github.enabled && parsed.calendar.enabled && parsed.feeds.enabled);
    assert_eq!(parsed.ha.entities, ["light.desk", "sensor.room_temp"]);
    assert_eq!(parsed.mqtt.publishes[0].id, "lamp");
    assert_eq!(parsed.github.repos, ["PixelAnay/RustyDeck"]);
    assert_eq!(parsed.calendar.sources[0].id, "work");
    assert_eq!(parsed.feeds.feeds[0].id, "blog");
}

#[tokio::test]
async fn switching_an_integration_off_removes_its_actions_and_marks_the_topic() {
    let a = agent().await;
    let (port, _log) = obs_mock("pw").await;
    a.secrets.set(keys::OBS_PASSWORD, "pw").unwrap();
    a.save(&json!({"obs": {"enabled": true, "host": "127.0.0.1", "port": port}}));
    let mut c = a.client().await;
    c.sub("obs.state").await;
    c.until("obs.state", |v| v["connected"] == true).await;
    a.save(&json!({"obs": {"enabled": false}}));
    // The scene action is gone at once.
    let r = c.act("obs.setScene", json!({"scene": "Chat"})).await;
    assert_eq!(r["error"]["code"], "unknown_action", "{r}");
    // The source dropped its session, so nothing is left to talk to even if the action came back.
    a.save(&json!({"obs": {"enabled": true, "host": "127.0.0.1", "port": port}}));
    c.until("obs.state", |v| v["connected"] == true).await;
}

#[tokio::test]
async fn a_missing_gh_is_an_error_message_not_a_crash() {
    let a = agent().await;
    a.save(&json!({"github": {"enabled": true, "gh_path": "C:/definitely/not/here/gh"}}));
    let mut c = a.client().await;
    c.sub("github.state").await;
    let v = c.until("github.state", |v| v["ok"] == false).await;
    assert!(v["error"].as_str().unwrap().contains("gh"), "{v}");
    assert_eq!(v["review_requests"], json!([]));
}

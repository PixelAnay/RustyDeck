//! OBS Studio (M10.3) over obs-websocket v5: scenes, recording and streaming.
//!
//! Polling, no event subscription: the agent calls [`ObsSession::poll`] at the demanded rate and keeps
//! the session open only while `obs.state` has demand. Actions name a scene or a mode, never a request type.

use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::net::HostPolicy;
use crate::secrets::{keys, SecretStore};
use crate::IntegrationError;

pub const TOPIC_STATE: &str = "obs.state";
pub const ACTION_SET_SCENE: &str = "obs.setScene";
pub const ACTION_RECORD: &str = "obs.record";
pub const ACTION_STREAM: &str = "obs.stream";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_SCENES: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ObsConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
}

impl Default for ObsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: "127.0.0.1".into(),
            port: 4455,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ObsTopic {
    pub connected: bool,
    pub error: Option<String>,
    pub scenes: Vec<String>,
    pub current_scene: Option<String>,
    pub recording: Option<bool>,
    pub record_paused: Option<bool>,
    pub streaming: Option<bool>,
}

impl ObsTopic {
    /// The state when OBS cannot be reached.
    #[must_use]
    pub fn offline(reason: impl Into<String>) -> Self {
        Self {
            error: Some(reason.into()),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputMode {
    Toggle,
    Start,
    Stop,
}

/// Authentication string for the `Identify` message (obs-websocket 5 protocol, section "Creating an authentication string").
#[must_use]
pub fn auth_string(password: &str, salt: &str, challenge: &str) -> String {
    let secret = STANDARD.encode(Sha256::digest(format!("{password}{salt}")));
    STANDARD.encode(Sha256::digest(format!("{secret}{challenge}")))
}

pub struct ObsSession {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    next_id: u64,
    /// Scene names from the last poll. `setScene` only accepts these.
    scenes: Vec<String>,
}

async fn recv_json(
    ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
) -> Result<Value, IntegrationError> {
    loop {
        let msg = tokio::time::timeout(REQUEST_TIMEOUT, ws.next())
            .await
            .map_err(|_| IntegrationError::Timeout("OBS"))?
            .ok_or_else(|| IntegrationError::Network("OBS closed the connection".into()))?
            .map_err(|e| IntegrationError::Network(e.to_string()))?;
        match msg {
            Message::Text(t) => {
                return serde_json::from_str(t.as_str())
                    .map_err(|e| IntegrationError::Protocol(e.to_string()));
            }
            Message::Close(_) => {
                return Err(IntegrationError::Network(
                    "OBS closed the connection".into(),
                ))
            }
            _ => {}
        }
    }
}

impl ObsSession {
    /// Connect and identify. The host must be the configured one (local policy).
    pub async fn connect(
        cfg: &ObsConfig,
        secrets: &dyn SecretStore,
    ) -> Result<Self, IntegrationError> {
        HostPolicy::local()
            .with_allowed([cfg.host.clone()])
            .check_host_literal(&cfg.host)?;
        let host = if cfg.host.contains(':') && !cfg.host.starts_with('[') {
            format!("[{}]", cfg.host)
        } else {
            cfg.host.clone()
        };
        let url = format!("ws://{host}:{}", cfg.port);
        let (mut ws, _) =
            tokio::time::timeout(REQUEST_TIMEOUT, tokio_tungstenite::connect_async(url))
                .await
                .map_err(|_| IntegrationError::Timeout("OBS connect"))?
                .map_err(|e| IntegrationError::Network(e.to_string()))?;

        let hello = recv_json(&mut ws).await?;
        if hello["op"] != 0 {
            return Err(IntegrationError::Protocol("expected Hello from OBS".into()));
        }
        let mut identify = json!({ "rpcVersion": 1, "eventSubscriptions": 0 });
        if let Some(a) = hello["d"].get("authentication").filter(|a| a.is_object()) {
            let pw = secrets
                .get(keys::OBS_PASSWORD)?
                .ok_or(IntegrationError::NotConfigured("OBS password"))?;
            let salt = a["salt"].as_str().unwrap_or_default();
            let challenge = a["challenge"].as_str().unwrap_or_default();
            identify["authentication"] = Value::String(auth_string(&pw, salt, challenge));
        }
        ws.send(Message::text(json!({ "op": 1, "d": identify }).to_string()))
            .await
            .map_err(|e| IntegrationError::Network(e.to_string()))?;
        match recv_json(&mut ws).await {
            Ok(v) if v["op"] == 2 => Ok(Self {
                ws,
                next_id: 1,
                scenes: Vec::new(),
            }),
            Ok(_) => Err(IntegrationError::Protocol(
                "expected Identified from OBS".into(),
            )),
            // OBS closes the socket with code 4009 on a wrong password.
            Err(IntegrationError::Network(_)) => {
                Err(IntegrationError::Auth("OBS rejected the password".into()))
            }
            Err(e) => Err(e),
        }
    }

    async fn request(
        &mut self,
        kind: &str,
        data: Option<Value>,
    ) -> Result<Value, IntegrationError> {
        let id = self.next_id.to_string();
        self.next_id += 1;
        let mut d = json!({ "requestType": kind, "requestId": id });
        if let Some(data) = data {
            d["requestData"] = data;
        }
        self.ws
            .send(Message::text(json!({ "op": 6, "d": d }).to_string()))
            .await
            .map_err(|e| IntegrationError::Network(e.to_string()))?;
        loop {
            let v = recv_json(&mut self.ws).await?;
            if v["op"] == 7 && v["d"]["requestId"] == id.as_str() {
                let st = &v["d"]["requestStatus"];
                if st["result"] == true {
                    return Ok(v["d"]["responseData"].clone());
                }
                let comment = st["comment"].as_str().unwrap_or("request failed");
                return Err(IntegrationError::Failed(format!("OBS: {comment}")));
            }
        }
    }

    /// Read scenes, record and stream state.
    pub async fn poll(&mut self) -> Result<ObsTopic, IntegrationError> {
        let scenes = self.request("GetSceneList", None).await?;
        let rec = self.request("GetRecordStatus", None).await?;
        let stream = self.request("GetStreamStatus", None).await?;
        // OBS lists scenes bottom-up; the panel wants the dock order.
        let mut names: Vec<String> = scenes["scenes"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|s| s["sceneName"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        names.reverse();
        names.truncate(MAX_SCENES);
        self.scenes.clone_from(&names);
        Ok(ObsTopic {
            connected: true,
            error: None,
            scenes: names,
            current_scene: scenes["currentProgramSceneName"]
                .as_str()
                .map(str::to_owned),
            recording: rec["outputActive"].as_bool(),
            record_paused: rec["outputPaused"].as_bool(),
            streaming: stream["outputActive"].as_bool(),
        })
    }

    /// `obs.setScene`: `scene` must be a scene seen in the last poll.
    pub async fn set_scene(&mut self, scene: &str) -> Result<(), IntegrationError> {
        if !self.scenes.iter().any(|s| s == scene) {
            return Err(IntegrationError::InvalidArgs(format!(
                "unknown scene {scene}"
            )));
        }
        self.request(
            "SetCurrentProgramScene",
            Some(json!({ "sceneName": scene })),
        )
        .await
        .map(|_| ())
    }

    /// `obs.record`.
    pub async fn record(&mut self, mode: OutputMode) -> Result<(), IntegrationError> {
        let kind = match mode {
            OutputMode::Toggle => "ToggleRecord",
            OutputMode::Start => "StartRecord",
            OutputMode::Stop => "StopRecord",
        };
        self.request(kind, None).await.map(|_| ())
    }

    /// `obs.stream`. Starting a stream goes live: the action registry gives it a `system` risk level.
    pub async fn stream(&mut self, mode: OutputMode) -> Result<(), IntegrationError> {
        let kind = match mode {
            OutputMode::Toggle => "ToggleStream",
            OutputMode::Start => "StartStream",
            OutputMode::Stop => "StopStream",
        };
        self.request(kind, None).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemoryStore;
    use tokio::net::TcpListener;

    #[test]
    fn auth_string_matches_protocol_example() {
        // Example from the obs-websocket 5.x protocol documentation.
        assert_eq!(
            auth_string(
                "supersecretpassword",
                "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
                "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY="
            ),
            "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4="
        );
    }

    /// Minimal OBS: optional auth, answers the requests the session uses, records the request types.
    async fn mock_obs(
        password: Option<&'static str>,
    ) -> (u16, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
            let (salt, challenge) = ("salty", "challenging");
            let mut d = json!({ "obsWebSocketVersion": "5.5.0", "rpcVersion": 1 });
            if password.is_some() {
                d["authentication"] = json!({ "salt": salt, "challenge": challenge });
            }
            ws.send(Message::text(json!({ "op": 0, "d": d }).to_string()))
                .await
                .unwrap();
            let Some(Ok(Message::Text(t))) = ws.next().await else {
                return;
            };
            let ident: Value = serde_json::from_str(t.as_str()).unwrap();
            if let Some(pw) = password {
                if ident["d"]["authentication"] != auth_string(pw, salt, challenge).as_str() {
                    let _ = ws.close(None).await;
                    return;
                }
            }
            ws.send(Message::text(
                json!({ "op": 2, "d": { "negotiatedRpcVersion": 1 } }).to_string(),
            ))
            .await
            .unwrap();
            while let Some(Ok(Message::Text(t))) = ws.next().await {
                let v: Value = serde_json::from_str(t.as_str()).unwrap();
                let kind = v["d"]["requestType"].as_str().unwrap().to_owned();
                tx.send(format!("{kind} {}", v["d"]["requestData"]))
                    .unwrap();
                let data = match kind.as_str() {
                    "GetSceneList" => json!({
                        "currentProgramSceneName": "Game",
                        "scenes": [{ "sceneName": "Chat" }, { "sceneName": "Game" }]
                    }),
                    "GetRecordStatus" => json!({ "outputActive": true, "outputPaused": false }),
                    "GetStreamStatus" => json!({ "outputActive": false }),
                    _ => json!({}),
                };
                let resp = json!({ "op": 7, "d": {
                    "requestType": kind, "requestId": v["d"]["requestId"],
                    "requestStatus": { "result": true, "code": 100 }, "responseData": data } });
                ws.send(Message::text(resp.to_string())).await.unwrap();
            }
        });
        (port, rx)
    }

    #[tokio::test]
    async fn polls_and_acts_with_auth() {
        let (port, mut seen) = mock_obs(Some("pw")).await;
        let store = MemoryStore::default();
        store.set(keys::OBS_PASSWORD, "pw").unwrap();
        let cfg = ObsConfig {
            enabled: true,
            port,
            ..ObsConfig::default()
        };
        let mut s = ObsSession::connect(&cfg, &store).await.unwrap();
        let t = s.poll().await.unwrap();
        assert_eq!(t.scenes, ["Game", "Chat"]);
        assert_eq!(t.current_scene.as_deref(), Some("Game"));
        assert_eq!(t.recording, Some(true));
        assert_eq!(t.streaming, Some(false));

        assert_eq!(
            s.set_scene("Nope").await.unwrap_err().code(),
            "invalid_args"
        );
        s.set_scene("Chat").await.unwrap();
        s.record(OutputMode::Stop).await.unwrap();
        s.stream(OutputMode::Toggle).await.unwrap();
        let mut log = Vec::new();
        while let Ok(l) = seen.try_recv() {
            log.push(l);
        }
        assert!(
            log.contains(&r#"SetCurrentProgramScene {"sceneName":"Chat"}"#.to_owned()),
            "{log:?}"
        );
        assert!(log.iter().any(|l| l.starts_with("StopRecord")));
        assert!(log.iter().any(|l| l.starts_with("ToggleStream")));
        assert!(!log.iter().any(|l| l.contains("Nope")));
    }

    #[tokio::test]
    async fn wrong_password_is_an_auth_error() {
        let (port, _seen) = mock_obs(Some("right")).await;
        let store = MemoryStore::default();
        store.set(keys::OBS_PASSWORD, "wrong").unwrap();
        let cfg = ObsConfig {
            port,
            ..ObsConfig::default()
        };
        let err = ObsSession::connect(&cfg, &store).await.err().unwrap();
        assert_eq!(err.code(), "not_allowed", "{err}");
    }

    #[tokio::test]
    async fn missing_password_is_reported() {
        let (port, _seen) = mock_obs(Some("right")).await;
        let cfg = ObsConfig {
            port,
            ..ObsConfig::default()
        };
        let err = ObsSession::connect(&cfg, &MemoryStore::default())
            .await
            .err()
            .unwrap();
        assert_eq!(err.code(), "not_available");
    }
}

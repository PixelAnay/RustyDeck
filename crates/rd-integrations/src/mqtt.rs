//! MQTT (M10.2): subscribe to topic filters, publish named messages (pure-Rust `rumqttc`).
//!
//! * Topic `mqtt.values`: last payload per received topic.
//! * Action `mqtt.publish`: the panel sends a publish **id**; topic, payload and retain flag are
//!   defined on the PC in `MqttConfig::publishes`.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};

use crate::net::HostPolicy;
use crate::secrets::{keys, SecretStore};
use crate::IntegrationError;

pub const TOPIC_VALUES: &str = "mqtt.values";
pub const ACTION_PUBLISH: &str = "mqtt.publish";
const MAX_TRACKED_TOPICS: usize = 200;
const MAX_PAYLOAD_SHOWN: usize = 512;
const MAX_FILTERS: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MqttPublish {
    pub id: String,
    pub label: String,
    pub topic: String,
    pub payload: String,
    #[serde(default)]
    pub retain: bool,
}

/// Non-secret settings (`integrations.toml`, table `mqtt`). The password is in the keyring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MqttConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub client_id: String,
    pub username: String,
    /// Topic filters (`home/+/temp`, `devices/#`).
    pub subscribe: Vec<String>,
    pub publishes: Vec<MqttPublish>,
}

impl Default for MqttConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: String::new(),
            port: 1883,
            tls: false,
            client_id: "rustydeck".into(),
            username: String::new(),
            subscribe: Vec::new(),
            publishes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct MqttTopic {
    pub connected: bool,
    pub error: Option<String>,
    /// Topic name to last payload (lossy UTF-8, cut at 512 bytes).
    pub values: BTreeMap<String, String>,
}

/// A valid subscription filter: no empty string, `#` only as the last level, `+` and `#` fill a whole level.
#[must_use]
pub fn valid_filter(f: &str) -> bool {
    if f.is_empty() || f.len() > 512 || f.contains('\0') {
        return false;
    }
    let levels: Vec<&str> = f.split('/').collect();
    levels.iter().enumerate().all(|(i, l)| match *l {
        "#" => i == levels.len() - 1,
        "+" => true,
        other => !other.contains(['+', '#']),
    })
}

/// A topic name to publish to: no wildcards, no NUL, not empty.
#[must_use]
pub fn valid_publish_topic(t: &str) -> bool {
    !t.is_empty() && t.len() <= 512 && !t.contains(['+', '#', '\0'])
}

/// MQTT filter match. Topics starting with `$` do not match a leading wildcard.
#[must_use]
pub fn topic_matches(filter: &str, topic: &str) -> bool {
    if topic.starts_with('$') && (filter.starts_with('+') || filter.starts_with('#')) {
        return false;
    }
    let mut f = filter.split('/');
    let mut t = topic.split('/');
    loop {
        match (f.next(), t.next()) {
            (Some("#"), _) => return true,
            (Some("+"), Some(_)) => {}
            (Some(a), Some(b)) if a == b => {}
            (None, None) => return true,
            _ => return false,
        }
    }
}

impl MqttConfig {
    pub fn validate(&self) -> Result<(), IntegrationError> {
        if self.host.trim().is_empty() {
            return Err(IntegrationError::Config("mqtt host is empty".into()));
        }
        if self.client_id.is_empty() || self.client_id.len() > 64 {
            return Err(IntegrationError::Config(
                "mqtt client_id must be 1 to 64 characters".into(),
            ));
        }
        if self.subscribe.len() > MAX_FILTERS {
            return Err(IntegrationError::Config(format!(
                "at most {MAX_FILTERS} subscriptions"
            )));
        }
        if let Some(f) = self.subscribe.iter().find(|f| !valid_filter(f)) {
            return Err(IntegrationError::Config(format!("bad topic filter: {f}")));
        }
        for p in &self.publishes {
            if p.id.is_empty() || !valid_publish_topic(&p.topic) {
                return Err(IntegrationError::Config(format!(
                    "bad publish entry: {}",
                    p.id
                )));
            }
        }
        HostPolicy::local()
            .with_allowed([self.host.clone()])
            .check_host_literal(&self.host)?;
        Ok(())
    }
}

/// Pure state: applies incoming messages and caps the number of tracked topics.
#[derive(Debug, Default)]
pub struct MqttState {
    pub topic: MqttTopic,
}

impl MqttState {
    pub fn on_message(&mut self, filters: &[String], name: &str, payload: &[u8]) {
        if !filters.iter().any(|f| topic_matches(f, name)) {
            return;
        }
        if !self.topic.values.contains_key(name) && self.topic.values.len() >= MAX_TRACKED_TOPICS {
            return;
        }
        let cut = &payload[..payload.len().min(MAX_PAYLOAD_SHOWN)];
        self.topic
            .values
            .insert(name.to_owned(), String::from_utf8_lossy(cut).into_owned());
    }
}

/// Request sent to the running session by the action handler.
#[derive(Debug)]
pub struct PublishRequest {
    pub id: String,
}

#[derive(Clone)]
pub struct MqttHandle {
    tx: mpsc::Sender<PublishRequest>,
    known: Arc<Vec<String>>,
}

impl MqttHandle {
    /// The `mqtt.publish` action. `id` must be one of the configured publishes.
    pub fn publish(&self, id: &str) -> Result<(), IntegrationError> {
        if !self.known.iter().any(|k| k == id) {
            return Err(IntegrationError::InvalidArgs(format!(
                "unknown publish id {id}"
            )));
        }
        self.tx
            .try_send(PublishRequest { id: id.to_owned() })
            .map_err(|_| IntegrationError::NotConfigured("MQTT connection"))
    }
}

/// Create the channel pair. Give the receiver to [`run`] and keep the handle for the action.
#[must_use]
pub fn channel(cfg: &MqttConfig) -> (MqttHandle, mpsc::Receiver<PublishRequest>) {
    let (tx, rx) = mpsc::channel(16);
    let known = Arc::new(cfg.publishes.iter().map(|p| p.id.clone()).collect());
    (MqttHandle { tx, known }, rx)
}

/// Connect and keep the topic updated until `cancel` completes. Reconnects with backoff (1 s to 30 s).
/// Run it only while `mqtt.values` has demand (the agent's `Source` does this).
pub async fn run(
    cfg: MqttConfig,
    secrets: Arc<dyn SecretStore>,
    out: watch::Sender<MqttTopic>,
    mut requests: mpsc::Receiver<PublishRequest>,
    cancel: impl Future<Output = ()>,
) -> Result<(), IntegrationError> {
    cfg.validate()?;
    let mut opts = MqttOptions::new(cfg.client_id.clone(), cfg.host.clone(), cfg.port);
    opts.set_keep_alive(Duration::from_secs(30));
    if !cfg.username.is_empty() {
        let pw = secrets.get(keys::MQTT_PASSWORD)?.unwrap_or_default();
        opts.set_credentials(cfg.username.clone(), pw);
    }
    if cfg.tls {
        opts.set_transport(rumqttc::Transport::tls_with_default_config());
    }
    let (client, mut eventloop) = AsyncClient::new(opts, 32);
    let mut state = MqttState::default();
    let mut backoff = Duration::from_secs(1);
    tokio::pin!(cancel);
    loop {
        tokio::select! {
            () = &mut cancel => {
                let _ = client.disconnect().await;
                state.topic.connected = false;
                let _ = out.send(state.topic.clone());
                return Ok(());
            }
            Some(req) = requests.recv() => {
                if let Some(p) = cfg.publishes.iter().find(|p| p.id == req.id) {
                    if let Err(e) = client.publish(p.topic.clone(), QoS::AtMostOnce, p.retain, p.payload.clone().into_bytes()).await {
                        tracing::warn!(error = %e, "mqtt publish failed");
                    }
                }
            }
            ev = eventloop.poll() => match ev {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    backoff = Duration::from_secs(1);
                    state.topic.connected = true;
                    state.topic.error = None;
                    for f in &cfg.subscribe {
                        if let Err(e) = client.subscribe(f.clone(), QoS::AtMostOnce).await {
                            tracing::warn!(error = %e, filter = %f, "mqtt subscribe failed");
                        }
                    }
                    let _ = out.send(state.topic.clone());
                }
                Ok(Event::Incoming(Packet::Publish(p))) => {
                    state.on_message(&cfg.subscribe, &p.topic, &p.payload);
                    let _ = out.send(state.topic.clone());
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!(error = %e, "mqtt connection error");
                    state.topic.connected = false;
                    state.topic.error = Some(e.to_string());
                    let _ = out.send(state.topic.clone());
                    tokio::select! {
                        () = &mut cancel => return Ok(()),
                        () = tokio::time::sleep(backoff) => {}
                    }
                    backoff = (backoff * 2).min(Duration::from_secs(30));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemoryStore;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn filter_validation() {
        for ok in ["a/b", "a/+/c", "#", "a/#", "+", "$SYS/#"] {
            assert!(valid_filter(ok), "{ok}");
        }
        for bad in ["", "a/#/b", "a+/b", "a/b#", "a\0"] {
            assert!(!valid_filter(bad), "{bad:?}");
        }
        assert!(valid_publish_topic("home/light/set"));
        assert!(!valid_publish_topic("home/+/set"));
    }

    #[test]
    fn filter_matching() {
        assert!(topic_matches("a/b", "a/b"));
        assert!(!topic_matches("a/b", "a/b/c"));
        assert!(topic_matches("a/+/c", "a/x/c"));
        assert!(!topic_matches("a/+/c", "a/x/y/c"));
        assert!(topic_matches("a/#", "a/x/y"));
        assert!(topic_matches("a/#", "a"));
        assert!(topic_matches("#", "x/y"));
        assert!(!topic_matches("#", "$SYS/x"));
        assert!(topic_matches("$SYS/#", "$SYS/x"));
        assert!(!topic_matches("+/x", "$SYS/x"));
    }

    #[test]
    fn state_caps_and_filters() {
        let f = vec!["t/#".to_owned()];
        let mut s = MqttState::default();
        s.on_message(&f, "other/x", b"1");
        assert!(s.topic.values.is_empty());
        s.on_message(&f, "t/a", &[b'x'; 2000]);
        assert_eq!(s.topic.values["t/a"].len(), MAX_PAYLOAD_SHOWN);
        for i in 0..400 {
            s.on_message(&f, &format!("t/{i}"), b"1");
        }
        assert_eq!(s.topic.values.len(), MAX_TRACKED_TOPICS);
        s.on_message(&f, "t/a", b"new");
        assert_eq!(s.topic.values["t/a"], "new");
    }

    #[test]
    fn config_validation() {
        let mut c = MqttConfig {
            host: "192.168.1.5".into(),
            ..MqttConfig::default()
        };
        assert!(c.validate().is_ok());
        c.subscribe.push("a/#/b".into());
        assert!(c.validate().is_err());
        c.subscribe.clear();
        c.publishes.push(MqttPublish {
            id: "x".into(),
            label: "X".into(),
            topic: "a/+".into(),
            payload: String::new(),
            retain: false,
        });
        assert!(c.validate().is_err());
        assert!(MqttConfig::default().validate().is_err());
    }

    #[test]
    fn unknown_publish_id_is_rejected() {
        let cfg = MqttConfig::default();
        let (h, _rx) = channel(&cfg);
        assert_eq!(h.publish("nope").unwrap_err().code(), "invalid_args");
    }

    /// Reads one MQTT packet: returns (first byte, body).
    async fn read_packet(s: &mut tokio::net::TcpStream) -> Option<(u8, Vec<u8>)> {
        let mut b = [0u8; 1];
        s.read_exact(&mut b).await.ok()?;
        let mut len = 0usize;
        let mut shift = 0;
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

    #[tokio::test]
    async fn talks_to_a_minimal_broker() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let (seen_tx, mut seen_rx) = mpsc::unbounded_channel::<(String, Vec<u8>)>();
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            while let Some((first, body)) = read_packet(&mut s).await {
                match first >> 4 {
                    1 => s.write_all(&[0x20, 2, 0, 0]).await.unwrap(),
                    8 => {
                        s.write_all(&[0x90, 3, body[0], body[1], 0]).await.unwrap();
                        let topic = b"sensors/temp";
                        let payload = b"21.5";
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
                        let tl = usize::from(body[0]) << 8 | usize::from(body[1]);
                        let topic = String::from_utf8(body[2..2 + tl].to_vec()).unwrap();
                        seen_tx.send((topic, body[2 + tl..].to_vec())).unwrap();
                    }
                    _ => {}
                }
            }
        });

        let cfg = MqttConfig {
            enabled: true,
            host: "127.0.0.1".into(),
            port,
            subscribe: vec!["sensors/#".into()],
            publishes: vec![MqttPublish {
                id: "lamp".into(),
                label: "Lamp".into(),
                topic: "cmd/lamp".into(),
                payload: "ON".into(),
                retain: false,
            }],
            ..MqttConfig::default()
        };
        let (handle, rx) = channel(&cfg);
        let (out_tx, mut out_rx) = watch::channel(MqttTopic::default());
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let task = tokio::spawn(run(
            cfg,
            Arc::new(MemoryStore::default()),
            out_tx,
            rx,
            async {
                let _ = stop_rx.await;
            },
        ));

        let got = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                out_rx.changed().await.unwrap();
                let v = out_rx.borrow().clone();
                if v.values.contains_key("sensors/temp") {
                    return v;
                }
            }
        })
        .await
        .expect("value arrives");
        assert!(got.connected);
        assert_eq!(got.values["sensors/temp"], "21.5");

        handle.publish("lamp").unwrap();
        let (topic, payload) = tokio::time::timeout(Duration::from_secs(5), seen_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(topic, "cmd/lamp");
        assert_eq!(payload, b"ON");

        stop_tx.send(()).unwrap();
        task.await.unwrap().unwrap();
    }
}

//! Home Assistant (M10.1): entity states over the REST API and a toggle action by entity ID.
//!
//! The panel never sends a URL or a service name. It sends an entity id from the configured list;
//! the agent maps the domain to a fixed service. The long-lived token comes from the keyring.

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::net::{self, HostPolicy, HttpRequest};
use crate::secrets::{keys, SecretStore};
use crate::IntegrationError;

pub const TOPIC_ENTITIES: &str = "ha.entities";
pub const ACTION_TOGGLE: &str = "ha.toggle";
const MAX_STATES_BODY: usize = 16 * 1024 * 1024;

/// Non-secret settings (`integrations.toml`, table `home_assistant`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HaConfig {
    pub enabled: bool,
    /// For example `http://homeassistant.local:8123`.
    pub base_url: String,
    /// Entity ids the panel may show and toggle. Empty means nothing is exposed.
    pub entities: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HaEntity {
    pub id: String,
    pub name: String,
    pub domain: String,
    /// Raw HA state, e.g. `on`, `off`, `23.5`, `unavailable`.
    pub state: String,
    /// `Some(true/false)` for on/off style states, `None` for sensors and unavailable entities.
    pub on: Option<bool>,
    pub unit: Option<String>,
    pub device_class: Option<String>,
    pub can_toggle: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HaTopic {
    pub ok: bool,
    pub entities: Vec<HaEntity>,
    /// Why the data is missing, for the UI. `None` when `ok`.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToggleMode {
    Toggle,
    On,
    Off,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ToggleArgs {
    pub entity_id: String,
    #[serde(default = "default_mode")]
    pub mode: ToggleMode,
}

fn default_mode() -> ToggleMode {
    ToggleMode::Toggle
}

/// `domain.object_id`, lowercase ASCII letters, digits and underscores only.
#[must_use]
pub fn valid_entity_id(id: &str) -> bool {
    let Some((domain, object)) = id.split_once('.') else {
        return false;
    };
    let ok = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    ok(domain) && ok(object) && id.len() <= 255
}

fn domain_of(id: &str) -> &str {
    id.split_once('.').map_or("", |(d, _)| d)
}

/// The fixed service for a domain and mode, or `None` when the domain cannot be switched.
#[must_use]
pub fn service_for(domain: &str, mode: ToggleMode) -> Option<(&'static str, &'static str)> {
    match domain {
        "light" | "switch" | "input_boolean" | "fan" | "automation" | "group" | "siren"
        | "humidifier" => {
            let svc = match mode {
                ToggleMode::Toggle => "toggle",
                ToggleMode::On => "turn_on",
                ToggleMode::Off => "turn_off",
            };
            Some((static_domain(domain), svc))
        }
        // Scenes and scripts only run. `off` has no meaning for them.
        "scene" | "script" if mode != ToggleMode::Off => Some((static_domain(domain), "turn_on")),
        "button" | "input_button" if mode != ToggleMode::Off => {
            Some((static_domain(domain), "press"))
        }
        "cover" => Some((
            "cover",
            match mode {
                ToggleMode::Toggle => "toggle",
                ToggleMode::On => "open_cover",
                ToggleMode::Off => "close_cover",
            },
        )),
        "lock" => Some((
            "lock",
            match mode {
                // Locks are `dangerous`-adjacent. Toggle is refused: say which way.
                ToggleMode::Toggle => return None,
                ToggleMode::On => "lock",
                ToggleMode::Off => "unlock",
            },
        )),
        _ => None,
    }
}

fn static_domain(d: &str) -> &'static str {
    match d {
        "light" => "light",
        "switch" => "switch",
        "input_boolean" => "input_boolean",
        "fan" => "fan",
        "automation" => "automation",
        "group" => "homeassistant",
        "siren" => "siren",
        "humidifier" => "humidifier",
        "scene" => "scene",
        "script" => "script",
        "button" => "button",
        _ => "input_button",
    }
}

fn on_state(state: &str) -> Option<bool> {
    match state {
        "on" | "open" | "unlocked" | "playing" | "home" | "heat" | "cool" => Some(true),
        "off" | "closed" | "locked" | "paused" | "idle" | "not_home" | "standby" => Some(false),
        _ => None,
    }
}

/// Parse the body of `GET /api/states`, keeping only `wanted` entities, in the configured order.
pub fn parse_states(body: &[u8], wanted: &[String]) -> Result<Vec<HaEntity>, IntegrationError> {
    let all: Vec<Value> = serde_json::from_slice(body)
        .map_err(|e| IntegrationError::Parse(format!("states: {e}")))?;
    let mut out = Vec::with_capacity(wanted.len());
    for id in wanted {
        let Some(v) = all
            .iter()
            .find(|v| v.get("entity_id").and_then(Value::as_str) == Some(id))
        else {
            out.push(HaEntity {
                id: id.clone(),
                name: id.clone(),
                domain: domain_of(id).to_owned(),
                state: "unavailable".into(),
                on: None,
                unit: None,
                device_class: None,
                can_toggle: false,
            });
            continue;
        };
        let attrs = v.get("attributes");
        let text = |k: &str| {
            attrs
                .and_then(|a| a.get(k))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let state = v
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();
        let domain = domain_of(id).to_owned();
        out.push(HaEntity {
            id: id.clone(),
            name: text("friendly_name").unwrap_or_else(|| id.clone()),
            on: on_state(&state),
            unit: text("unit_of_measurement"),
            device_class: text("device_class"),
            can_toggle: state != "unavailable" && service_for(&domain, ToggleMode::On).is_some(),
            domain,
            state,
        });
    }
    Ok(out)
}

pub struct HaClient {
    cfg: HaConfig,
    secrets: std::sync::Arc<dyn SecretStore>,
    policy: HostPolicy,
}

impl HaClient {
    /// Fails when the URL is empty or malformed. The host policy is local: private addresses are fine
    /// for this integration, and only the configured host may be contacted.
    pub fn new(
        cfg: HaConfig,
        secrets: std::sync::Arc<dyn SecretStore>,
    ) -> Result<Self, IntegrationError> {
        let url = reqwest::Url::parse(cfg.base_url.trim_end_matches('/'))
            .map_err(|e| IntegrationError::Config(format!("base_url: {e}")))?;
        let host = url
            .host_str()
            .ok_or_else(|| IntegrationError::Config("base_url has no host".into()))?
            .to_ascii_lowercase();
        if let Some(bad) = cfg.entities.iter().find(|e| !valid_entity_id(e)) {
            return Err(IntegrationError::Config(format!("bad entity id: {bad}")));
        }
        let policy = HostPolicy::local()
            .with_allowed([host.trim_matches(|c| c == '[' || c == ']').to_owned()]);
        Ok(Self {
            cfg,
            secrets,
            policy,
        })
    }

    fn token(&self) -> Result<String, IntegrationError> {
        self.secrets
            .get(keys::HA_TOKEN)?
            .filter(|t| !t.is_empty())
            .ok_or(IntegrationError::NotConfigured("Home Assistant token"))
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.cfg.base_url.trim_end_matches('/'))
    }

    /// One poll of the topic. Errors become `ok: false` so the panel can show the reason and the
    /// agent keeps the last good value in its own state.
    pub async fn poll(&self) -> HaTopic {
        match self.fetch_entities().await {
            Ok(entities) => HaTopic {
                ok: true,
                entities,
                error: None,
            },
            Err(e) => HaTopic {
                ok: false,
                entities: Vec::new(),
                error: Some(e.to_string()),
            },
        }
    }

    pub async fn fetch_entities(&self) -> Result<Vec<HaEntity>, IntegrationError> {
        if self.cfg.entities.is_empty() {
            return Ok(Vec::new());
        }
        let token = self.token()?;
        let url = self.url("/api/states");
        let req = HttpRequest {
            bearer: Some(&token),
            max_body: MAX_STATES_BODY,
            redirects: 0,
            ..HttpRequest::get(&url)
        };
        let resp = net::send(&self.policy, &req).await?;
        check_status(resp.status)?;
        parse_states(&resp.body, &self.cfg.entities)
    }

    /// The `ha.toggle` action. The entity must be in the configured list.
    pub async fn toggle(&self, args: &ToggleArgs) -> Result<(), IntegrationError> {
        if !self.cfg.entities.contains(&args.entity_id) {
            return Err(IntegrationError::InvalidArgs(format!(
                "entity {} is not exposed",
                args.entity_id
            )));
        }
        let (domain, service) =
            service_for(domain_of(&args.entity_id), args.mode).ok_or_else(|| {
                IntegrationError::InvalidArgs(format!(
                    "{} cannot be switched this way",
                    args.entity_id
                ))
            })?;
        let token = self.token()?;
        let url = self.url(&format!("/api/services/{domain}/{service}"));
        let body = json!({ "entity_id": args.entity_id });
        let req = HttpRequest {
            method: Method::POST,
            bearer: Some(&token),
            json: Some(&body),
            redirects: 0,
            ..HttpRequest::get(&url)
        };
        let resp = net::send(&self.policy, &req).await?;
        check_status(resp.status)
    }
}

fn check_status(status: u16) -> Result<(), IntegrationError> {
    match status {
        200..=299 => Ok(()),
        401 | 403 => Err(IntegrationError::Auth(
            "Home Assistant rejected the token".into(),
        )),
        s => Err(IntegrationError::Failed(format!(
            "Home Assistant answered HTTP {s}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemoryStore;
    use axum::{
        extract::State,
        http::{HeaderMap, StatusCode},
        routing::{get, post},
        Json, Router,
    };
    use std::sync::{Arc, Mutex};

    const STATES: &str = r#"[
      {"entity_id":"light.desk","state":"on","attributes":{"friendly_name":"Desk lamp"}},
      {"entity_id":"sensor.temp","state":"21.5","attributes":{"friendly_name":"Room","unit_of_measurement":"°C","device_class":"temperature"}},
      {"entity_id":"lock.door","state":"locked","attributes":{}}
    ]"#;

    #[test]
    fn parses_and_filters_in_configured_order() {
        let wanted = [
            "sensor.temp".to_owned(),
            "light.desk".to_owned(),
            "light.gone".to_owned(),
        ];
        let e = parse_states(STATES.as_bytes(), &wanted).unwrap();
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].id, "sensor.temp");
        assert_eq!(e[0].unit.as_deref(), Some("°C"));
        assert_eq!(e[0].on, None);
        assert!(!e[0].can_toggle);
        assert_eq!(e[1].name, "Desk lamp");
        assert_eq!(e[1].on, Some(true));
        assert!(e[1].can_toggle);
        assert_eq!(e[2].state, "unavailable");
        assert!(!e[2].can_toggle);
    }

    #[test]
    fn rejects_malformed_json() {
        assert!(parse_states(b"{}", &[]).is_err());
    }

    #[test]
    fn entity_id_validation() {
        assert!(valid_entity_id("light.living_room_2"));
        for bad in [
            "light",
            "Light.x",
            "light.",
            ".x",
            "light.x/../y",
            "light.x y",
            "a.b.c",
        ] {
            assert!(!valid_entity_id(bad), "{bad}");
        }
    }

    #[test]
    fn service_mapping() {
        assert_eq!(
            service_for("light", ToggleMode::Toggle),
            Some(("light", "toggle"))
        );
        assert_eq!(
            service_for("scene", ToggleMode::Toggle),
            Some(("scene", "turn_on"))
        );
        assert_eq!(service_for("scene", ToggleMode::Off), None);
        assert_eq!(service_for("lock", ToggleMode::Toggle), None);
        assert_eq!(
            service_for("lock", ToggleMode::Off),
            Some(("lock", "unlock"))
        );
        assert_eq!(service_for("sensor", ToggleMode::On), None);
        assert_eq!(service_for("climate", ToggleMode::On), None);
    }

    type Calls = Arc<Mutex<Vec<(String, Value, String)>>>;

    async fn mock() -> (String, Calls) {
        let calls: Calls = Arc::default();
        let app = Router::new()
            .route(
                "/api/states",
                get(|h: HeaderMap| async move {
                    if h.get("authorization").and_then(|v| v.to_str().ok()) != Some("Bearer tok") {
                        return Err(StatusCode::UNAUTHORIZED);
                    }
                    Ok(Json(serde_json::from_str::<Value>(STATES).unwrap()))
                }),
            )
            .route(
                "/api/services/{domain}/{service}",
                post(
                    |State(c): State<Calls>,
                     axum::extract::Path((d, s)): axum::extract::Path<(String, String)>,
                     h: HeaderMap,
                     Json(b): Json<Value>| async move {
                        let auth = h
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_owned();
                        c.lock().unwrap().push((format!("{d}/{s}"), b, auth));
                        Json(json!([]))
                    },
                ),
            )
            .with_state(calls.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (format!("http://{addr}"), calls)
    }

    fn client(url: &str, token: Option<&str>) -> HaClient {
        let store = Arc::new(MemoryStore::default());
        if let Some(t) = token {
            store.set(keys::HA_TOKEN, t).unwrap();
        }
        HaClient::new(
            HaConfig {
                enabled: true,
                base_url: url.to_owned(),
                entities: vec!["light.desk".into(), "sensor.temp".into()],
            },
            store,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn polls_and_toggles_against_mock() {
        let (url, calls) = mock().await;
        let c = client(&url, Some("tok"));
        let t = c.poll().await;
        assert!(t.ok, "{:?}", t.error);
        assert_eq!(t.entities.len(), 2);

        c.toggle(&ToggleArgs {
            entity_id: "light.desk".into(),
            mode: ToggleMode::Toggle,
        })
        .await
        .unwrap();
        let calls = calls.lock().unwrap();
        assert_eq!(calls[0].0, "light/toggle");
        assert_eq!(calls[0].1, json!({"entity_id": "light.desk"}));
        assert_eq!(calls[0].2, "Bearer tok");
    }

    #[tokio::test]
    async fn refuses_unlisted_entities_and_bad_token() {
        let (url, calls) = mock().await;
        let c = client(&url, Some("tok"));
        let err = c
            .toggle(&ToggleArgs {
                entity_id: "lock.door".into(),
                mode: ToggleMode::Off,
            })
            .await
            .unwrap_err();
        assert_eq!(err.code(), "invalid_args");
        assert!(calls.lock().unwrap().is_empty());

        let bad = client(&url, Some("wrong"));
        let t = bad.poll().await;
        assert!(!t.ok);
        assert!(t.error.unwrap().contains("rejected"));

        let none = client(&url, None);
        assert_eq!(
            none.fetch_entities().await.unwrap_err().code(),
            "not_available"
        );
    }

    #[test]
    fn config_validation() {
        let s: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        let bad = HaConfig {
            base_url: "http://x:8123".into(),
            entities: vec!["Bad Id".into()],
            ..HaConfig::default()
        };
        assert!(HaClient::new(bad, s.clone()).is_err());
        assert!(HaClient::new(HaConfig::default(), s).is_err());
    }
}

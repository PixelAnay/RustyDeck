//! Shared rig for the pairing, Wi-Fi and route tests: a real device store in a temp dir, the local router, the LAN
//! router and (optionally) the runtime Wi-Fi service on loopback.
#![allow(dead_code, clippy::missing_panics_doc)]

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::connect_info::ConnectInfo;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use rustydeck_agent::actions::{parse_registry, Actions, StubExecutor};
use rustydeck_agent::auth::LocalAuth;
use rustydeck_agent::hub::Hub;
use rustydeck_agent::logging::LogRing;
use rustydeck_agent::pairing::{Pairing, PairingConfig};
use rustydeck_agent::server::{self, AppState};
use rustydeck_agent::supervisor::Supervisor;
use rustydeck_agent::usb::UsbIdentity;
use rustydeck_agent::wifi::WifiService;
use serde_json::{json, Value};
use tower::ServiceExt;

pub const LOCAL_PORT: u16 = 47600;
pub const LAN_PORT: u16 = 47601;
pub const TOKEN: &str = "test-token";
pub const LOCAL_HOST: &str = "127.0.0.1:47600";
pub const LAN_HOST: &str = "192.168.1.5:47601";
pub const PC_IP: &str = "192.168.1.5";

pub struct Rig {
    pub pairing: Arc<Pairing>,
    pub state: AppState,
    pub local: Router,
    pub lan: Router,
    pub wifi: Arc<WifiService>,
    pub identity: Arc<UsbIdentity>,
    pub hub: Arc<Hub>,
    pub dir: tempfile::TempDir,
    pub panel: tempfile::TempDir,
    pub supervisor: Supervisor,
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
    pub text: String,
}

/// With `wifi_in_state` the local router can start the Wi-Fi listener (`/api/wifi`, pairing start). Without it the
/// router tests keep the Host port at 47601.
pub fn rig(wifi_in_state: bool) -> Rig {
    let dir = tempfile::tempdir().expect("dir");
    let panel = tempfile::tempdir().expect("panel");
    std::fs::write(panel.path().join("index.html"), "<html>panel</html>").expect("index");
    let identity = Arc::new(UsbIdentity::load_or_create(dir.path()).expect("identity"));
    let hub = Arc::new(Hub::new());
    let supervisor = Supervisor::new();
    let pairing = Pairing::open(
        PairingConfig {
            dir: dir.path().to_path_buf(),
            pc_name: "TEST PC".into(),
            fingerprint: identity.fingerprint().to_owned(),
            port: LAN_PORT,
            addresses: Arc::new(|| {
                vec![PC_IP.parse().expect("ip"), "127.0.0.1".parse().expect("ip")]
            }),
        },
        hub.clone(),
    )
    .expect("pairing");
    let actions = Arc::new(Actions::new(Arc::new(StubExecutor)));
    actions.set_registry(
        parse_registry(&json!({"actions": [
            {"id": "t.safe", "kind": "test"},
            {"id": "t.danger", "kind": "test", "risk": "dangerous", "enabled": true, "max_per_sec": 50},
        ]}))
        .expect("registry"),
    );
    let wifi = WifiService::bound_to(
        pairing.clone(),
        identity.clone(),
        supervisor.clone(),
        IpAddr::from([127, 0, 0, 1]),
        0,
    );
    let mut state = AppState::new(
        hub.clone(),
        supervisor.clone(),
        Arc::new(LocalAuth::with_token(TOKEN.into())),
        LogRing::default(),
    )
    .with_automation(rustydeck_agent::automation::Automation::open(
        dir.path(),
        hub.clone(),
        actions.clone(),
    ))
    .with_actions(actions)
    .with_pairing(pairing.clone());
    if wifi_in_state {
        state = state.with_wifi(wifi.clone());
    }
    let lan = server::lan_router(state.clone(), panel.path().to_path_buf());
    wifi.set_router(lan.clone());
    let local = server::local_router(state.clone(), panel.path().to_path_buf(), LOCAL_PORT);
    Rig {
        pairing,
        state,
        local,
        lan,
        wifi,
        identity,
        hub,
        dir,
        panel,
        supervisor,
    }
}

/// One request through `app`. `peer` is the client address the LAN listener would see.
pub async fn call(
    app: &Router,
    method: &str,
    path: &str,
    host: &str,
    extra: &[(&str, &str)],
    body: Option<&Value>,
    peer: &str,
) -> Reply {
    let mut b = Request::builder()
        .method(Method::from_bytes(method.as_bytes()).expect("method"))
        .uri(path)
        .header(header::HOST, host);
    for (k, v) in extra {
        b = b.header(*k, *v);
    }
    let body = match body {
        Some(v) => {
            b = b.header(header::CONTENT_TYPE, "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let mut req = b.body(body).expect("req");
    let addr: SocketAddr = format!("{peer}:50000").parse().expect("peer");
    req.extensions_mut().insert(ConnectInfo(addr));
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .expect("body");
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let body = serde_json::from_str(&text).unwrap_or(Value::Null);
    Reply {
        status,
        headers,
        body,
        text,
    }
}

impl Rig {
    /// Authenticated call on the local router.
    pub async fn api(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let auth = format!("Bearer {TOKEN}");
        call(
            &self.local,
            method,
            path,
            LOCAL_HOST,
            &[("authorization", &auth)],
            body,
            "127.0.0.1",
        )
        .await
    }

    /// Call on the LAN router with a good Host.
    pub async fn lan_call(
        &self,
        method: &str,
        path: &str,
        extra: &[(&str, &str)],
        body: Option<&Value>,
        peer: &str,
    ) -> Reply {
        let host = format!("{PC_IP}:{}", self.pairing.port());
        call(&self.lan, method, path, &host, extra, body, peer).await
    }

    /// `POST /pair/claim` from `peer`.
    pub async fn claim(&self, code: &str, name: &str, kind: &str, peer: &str) -> Reply {
        self.lan_call(
            "POST",
            "/pair/claim",
            &[],
            Some(&json!({"code": code, "deviceName": name, "kind": kind})),
            peer,
        )
        .await
    }

    /// Start pairing through the local API and return the plain code (no dash).
    pub async fn start_code(&self, kind: &str) -> (String, Value) {
        let r = self
            .api("POST", "/api/pairing/start", Some(&json!({"kind": kind})))
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let code = r.body["code"].as_str().expect("code").replace('-', "");
        (code, r.body)
    }

    /// Pair an Android device and return `(deviceId, token)`.
    pub async fn pair_android(&self, name: &str) -> (String, String) {
        let (code, _) = self.start_code("android").await;
        let r = self.claim(&code, name, "android", "192.168.1.20").await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        (
            r.body["deviceId"].as_str().expect("id").to_owned(),
            r.body["token"].as_str().expect("token").to_owned(),
        )
    }

    /// Pair a browser and return `(deviceId, cookieValue)`.
    pub async fn pair_browser(&self, name: &str) -> (String, String) {
        let (code, _) = self.start_code("browser").await;
        let r = self.claim(&code, name, "browser", "192.168.1.21").await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let cookie = r
            .headers
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .expect("set-cookie")
            .to_owned();
        let value = cookie
            .strip_prefix("__Host-rd-browser=")
            .and_then(|r| r.split(';').next())
            .expect("cookie value")
            .to_owned();
        (r.body["deviceId"].as_str().expect("id").to_owned(), value)
    }
}

//! `/api/weather/search` and the `weather` config section, with a local mock in place of Open-Meteo.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use rustydeck_agent::actions::{Actions, StubExecutor};
use rustydeck_agent::auth::LocalAuth;
use rustydeck_agent::config_api::{ApiError, ConfigApi, Section};
use rustydeck_agent::hub::Hub;
use rustydeck_agent::logging::LogRing;
use rustydeck_agent::server::{self, AppState};
use rustydeck_agent::supervisor::Supervisor;
use rustydeck_agent::weather::{Weather, WeatherClient};
use serde_json::{json, Value};
use tower::ServiceExt;

const PORT: u16 = 47694;

/// Answers every request with `body` and records the request lines.
#[allow(clippy::needless_pass_by_value)] // callers pass a json!() literal
fn mock(body: Value) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let body = body.to_string();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut c) = conn else { continue };
            let mut buf = [0u8; 4096];
            let n = c.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]).to_string();
            log.lock()
                .unwrap()
                .push(head.lines().next().unwrap_or("").to_owned());
            let _ = write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (base, seen)
}

fn app(weather: Option<Arc<Weather>>, dir: &std::path::Path) -> Router {
    let mut state = AppState::new(
        Arc::new(Hub::new()),
        Supervisor::new(),
        Arc::new(LocalAuth::with_token("t".into())),
        LogRing::default(),
    );
    if let Some(w) = weather {
        state = state.with_weather(w);
    }
    server::local_router(state, dir.to_path_buf(), PORT)
}

async fn get(app: &Router, path: &str, auth: bool) -> (StatusCode, Value) {
    let mut b = Request::builder()
        .method(Method::GET)
        .uri(path)
        .header(header::HOST, format!("127.0.0.1:{PORT}"));
    if auth {
        b = b.header(header::AUTHORIZATION, "Bearer t");
    }
    let res = app
        .clone()
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn search_needs_the_local_session_and_a_sane_query() {
    let dir = tempfile::tempdir().unwrap();
    let (base, seen) = mock(json!({"results": [
        {"name": "Oslo", "latitude": 59.9, "longitude": 10.7, "country": "Norway", "admin1": "Oslo"}]}));
    let w = Weather::new(
        Arc::new(Hub::new()),
        Arc::new(WeatherClient::for_mock(&base)),
    );
    let app = app(Some(w), dir.path());

    let (s, _) = get(&app, "/api/weather/search?q=Oslo", false).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(
        seen.lock().unwrap().is_empty(),
        "no upstream call without auth"
    );

    for bad in [
        "",
        "/api/weather/search",
        "/api/weather/search?q=a",
        "/api/weather/search?q=%0A%0Aab",
    ] {
        let path = if bad.is_empty() {
            "/api/weather/search?q="
        } else {
            bad
        };
        let (s, _) = get(&app, path, true).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{path}");
    }
    let long = format!("/api/weather/search?q={}", "a".repeat(81));
    assert_eq!(get(&app, &long, true).await.0, StatusCode::BAD_REQUEST);
    assert!(
        seen.lock().unwrap().is_empty(),
        "rejected queries never leave the machine"
    );

    let (s, v) = get(&app, "/api/weather/search?q=Oslo%20city", true).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        v,
        json!([{"name": "Oslo", "region": "Oslo", "country": "Norway", "lat": 59.9, "lon": 10.7}])
    );
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        ["GET /v1/search?name=Oslo%20city&count=8&language=en&format=json HTTP/1.1"]
    );
}

#[tokio::test]
async fn search_is_rate_limited_and_503_without_weather() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        get(&app(None, dir.path()), "/api/weather/search?q=Oslo", true)
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    let (base, _) = mock(json!({}));
    let w = Weather::new(
        Arc::new(Hub::new()),
        Arc::new(WeatherClient::for_mock(&base)),
    );
    let app = app(Some(w), dir.path());
    let mut codes = Vec::new();
    for _ in 0..12 {
        codes.push(get(&app, "/api/weather/search?q=Oslo", true).await.0);
    }
    assert!(
        codes[..10].iter().all(|c| *c == StatusCode::OK),
        "{codes:?}"
    );
    assert_eq!(codes[10], StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn the_weather_section_is_validated_saved_and_applied() {
    let dir = tempfile::tempdir().unwrap();
    let hub = Arc::new(Hub::new());
    let actions = Arc::new(Actions::new(Arc::new(StubExecutor)));
    let cfg = ConfigApi::open(dir.path(), hub.clone(), actions).unwrap();
    let w = Weather::new(
        hub.clone(),
        Arc::new(WeatherClient::for_mock("http://127.0.0.1:1")),
    );
    let w2 = w.clone();
    cfg.set_weather_hook(Box::new(move |v| w2.apply(v)));
    // Off by default: the hook ran with the empty section and both topics say why.
    let stat = |t: &str| {
        hub.stats()
            .into_iter()
            .find(|s| s.topic == t)
            .and_then(|s| s.unavailable)
    };
    assert_eq!(stat("weather.now").as_deref(), Some("needs_setup"));

    let section = Section::parse("weather").unwrap();
    let cur = cfg.get(&section).unwrap();
    assert_eq!(cur.data["schema"], 1);
    for bad in [
        json!({"enabled": true, "place": {"name": "X", "lat": 91.0, "lon": 0.0}}),
        json!({"enabled": true, "place": {"name": "X", "lat": 0.0, "lon": -181.0}}),
        json!({"enabled": true, "place": {"name": "x".repeat(81), "lat": 0.0, "lon": 0.0}}),
        json!({"enabled": "yes"}),
    ] {
        assert!(
            matches!(
                cfg.put(&section, &cur.revision, &bad),
                Err(ApiError::Invalid(_))
            ),
            "{bad}"
        );
    }
    let good = json!({"enabled": true, "place": {"name": "Oslo", "lat": 59.91, "lon": 10.75}});
    let saved = cfg.put(&section, &cur.revision, &good).unwrap();
    assert_eq!(saved.data["place"]["name"], "Oslo");
    assert_eq!(saved.data["enabled"], true);
}

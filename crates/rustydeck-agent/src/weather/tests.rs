use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio_util::sync::CancellationToken;

use super::*;

#[derive(Clone)]
struct Reply {
    status: u16,
    retry_after: Option<u64>,
    body: String,
}

fn ok(body: &Value) -> Reply {
    Reply {
        status: 200,
        retry_after: None,
        body: body.to_string(),
    }
}

/// A local HTTP server that answers `/v1/search` and everything else from two switchable replies.
struct Mock {
    base: String,
    forecast: Arc<Mutex<Reply>>,
    #[allow(dead_code)]
    search: Arc<Mutex<Reply>>,
    paths: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Mock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(self.base.trim_start_matches("http://"));
    }
}

fn mock(forecast: Reply, search: Reply) -> Mock {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let forecast = Arc::new(Mutex::new(forecast));
    let search = Arc::new(Mutex::new(search));
    let paths = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let (f, s, p, st) = (
        forecast.clone(),
        search.clone(),
        paths.clone(),
        stop.clone(),
    );
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            if st.load(Ordering::SeqCst) {
                return;
            }
            let Ok(mut conn) = conn else { continue };
            let mut buf = [0u8; 4096];
            let n = conn.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
            let reply = if path.starts_with("/v1/search") {
                s.lock().unwrap().clone()
            } else {
                f.lock().unwrap().clone()
            };
            p.lock().unwrap().push(path);
            let retry = reply
                .retry_after
                .map(|r| format!("Retry-After: {r}\r\n"))
                .unwrap_or_default();
            let _ = write!(
                conn,
                "HTTP/1.1 {} X\r\nContent-Type: application/json\r\n{retry}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                reply.status,
                reply.body.len(),
                reply.body
            );
        }
    });
    Mock {
        base,
        forecast,
        search,
        paths,
        stop,
    }
}

fn forecast_body() -> Value {
    json!({
        "utc_offset_seconds": 3600,
        "current": {"time": "2024-03-10T12:00", "temperature_2m": 18.46, "weather_code": 2},
        "daily": {
            "time": ["2024-03-10", "2024-03-11", "2024-03-12"],
            "weather_code": [2, 61, 71],
            "temperature_2m_max": [21.04, 15.0, null],
            "temperature_2m_min": [12.26, 9.5, 3.0]
        }
    })
}

fn geo_body() -> Value {
    json!({"results": [
        {"id": 1, "name": "Berlin", "latitude": 52.52, "longitude": 13.41, "country": "Germany", "admin1": "Berlin"},
        {"id": 2, "name": "Berlin", "latitude": 44.47, "longitude": -71.18, "country": "United States", "admin1": "New Hampshire"},
        {"name": "Broken", "latitude": 999.0, "longitude": 1.0},
        {"name": "NoRegion", "latitude": 1.0, "longitude": 2.0}
    ]})
}

fn place() -> Place {
    Place {
        name: "Berlin".into(),
        lat: 52.52,
        lon: 13.41,
    }
}

fn on(p: &Place) -> Value {
    json!({"schema": 1, "enabled": true, "place": {"name": p.name, "lat": p.lat, "lon": p.lon}})
}

#[test]
fn config_validation() {
    assert!(validate(&json!({"schema": 1})).is_ok());
    assert!(validate(&on(&place())).is_ok());
    let bad = |v: Value| validate(&v).unwrap_err();
    let p = |name: &str, lat: f64, lon: f64| json!({"enabled": true, "place": {"name": name, "lat": lat, "lon": lon}});
    assert!(bad(p("X", 90.5, 0.0)).contains("lat"));
    assert!(bad(p("X", -91.0, 0.0)).contains("lat"));
    assert!(bad(p("X", 0.0, 180.5)).contains("lon"));
    assert!(bad(p("X", 0.0, -181.0)).contains("lon"));
    assert!(bad(p(&"x".repeat(81), 0.0, 0.0)).contains("name"));
    assert!(validate(&p(&"x".repeat(80), 90.0, -180.0)).is_ok());
    assert!(bad(p("  ", 0.0, 0.0)).contains("name"));
    assert!(validate(&json!({"enabled": "yes"})).is_err());
    assert!(validate(&json!({"place": {"name": "X"}})).is_err());
}

#[test]
fn wmo_codes_map_to_the_four_widget_conditions() {
    assert_eq!(condition(0), Some("clear"));
    assert_eq!(condition(2), Some("partly"));
    assert_eq!(condition(3), Some("cloudy"));
    assert_eq!(condition(45), Some("cloudy"));
    assert_eq!(condition(63), Some("rain"));
    assert_eq!(condition(95), Some("rain"));
    assert_eq!(condition(73), Some("cloudy"));
    assert_eq!(condition(1234), None);
}

#[test]
fn dates_become_noon_at_the_place() {
    assert_eq!(days_from_civil(1970, 1, 1), 0);
    assert_eq!(days_from_civil(2024, 3, 10), 19_792);
    assert_eq!(parse_date("2024-03-10"), Some(19_792));
    assert_eq!(parse_date("nonsense"), None);
    assert_eq!(parse_date("2024-13-01"), None);
}

#[test]
fn readings_have_the_widget_shapes() {
    let r = shape_reading(&forecast_body(), "Berlin", 1234).unwrap();
    assert_eq!(
        r.now,
        json!({"tempC": 18.5, "condition": "partly", "place": "Berlin", "highC": 21.0, "lowC": 12.3,
               "stale": false, "asOf": 1234})
    );
    // 2024-03-10 12:00 at UTC+1 is 11:00 UTC.
    let noon = (19_792_i64 * 86_400 - 3600 + 43_200) * 1000;
    assert_eq!(r.forecast["place"], "Berlin");
    assert_eq!(
        r.forecast["days"][0],
        json!({"at": noon, "highC": 21.0, "lowC": 12.3, "condition": "partly"})
    );
    assert_eq!(r.forecast["days"][1]["condition"], "rain");
    // Unknown stays null, never 0.
    assert!(r.forecast["days"][2]["highC"].is_null());
    assert_eq!(r.forecast["days"].as_array().unwrap().len(), 3);
}

#[test]
fn an_answer_without_current_is_an_error() {
    assert!(shape_reading(&json!({"daily": {}}), "x", 0).is_err());
    let r = shape_reading(&json!({"current": {}}), "x", 0).unwrap();
    assert!(r.now["tempC"].is_null() && r.now["highC"].is_null());
    assert_eq!(r.forecast["days"], json!([]));
}

#[test]
fn place_hits_are_cleaned_and_capped() {
    let hits = parse_hits(&geo_body()).unwrap();
    assert_eq!(hits.len(), 3, "the out-of-range hit is dropped");
    assert_eq!(hits[1].region.as_deref(), Some("New Hampshire"));
    assert_eq!(hits[2].country, None);
    assert_eq!(
        parse_hits(&json!({"generationtime_ms": 0.1})).unwrap(),
        vec![]
    );
    let many = json!({"results": (0..20).map(|i| json!({"name": format!("P{i}"), "latitude": 1.0, "longitude": 2.0})).collect::<Vec<_>>()});
    assert_eq!(parse_hits(&many).unwrap().len(), 8);
}

#[test]
fn query_text_is_percent_encoded() {
    assert_eq!(pct_encode("São Paulo&x=1"), "S%C3%A3o%20Paulo%26x%3D1");
}

#[test]
fn the_real_client_allows_only_the_two_open_meteo_hosts() {
    let c = WeatherClient::open_meteo();
    assert!(c.policy.check_host_literal(FORECAST_HOST).is_ok());
    assert!(c.policy.check_host_literal(GEOCODING_HOST).is_ok());
    assert!(c.policy.check_host_literal("evil.example").is_err());
    assert!(c.policy.check_host_literal("127.0.0.1").is_err());
    assert!(c.policy.check_host_literal("open-meteo.com").is_err());
}

#[tokio::test]
async fn fetch_asks_for_the_place_and_parses_the_answer() {
    let m = mock(ok(&forecast_body()), ok(&geo_body()));
    let c = WeatherClient::for_mock(&m.base);
    let r = c.fetch(&place(), 5).await.unwrap();
    assert_eq!(r.now["tempC"], 18.5);
    let paths = m.paths.lock().unwrap().clone();
    assert_eq!(paths.len(), 1);
    assert!(
        paths[0].starts_with("/v1/forecast?latitude=52.52&longitude=13.41&current="),
        "{}",
        paths[0]
    );
}

#[tokio::test]
async fn search_sends_only_the_text_and_returns_hits() {
    let m = mock(ok(&forecast_body()), ok(&geo_body()));
    let c = WeatherClient::for_mock(&m.base);
    let hits = c.search("Ber lin").await.unwrap();
    assert_eq!(hits[0].name, "Berlin");
    let paths = m.paths.lock().unwrap().clone();
    assert_eq!(
        paths,
        vec!["/v1/search?name=Ber%20lin&count=8&language=en&format=json"]
    );
}

#[tokio::test]
async fn http_errors_carry_retry_after() {
    let m = mock(
        Reply {
            status: 429,
            retry_after: Some(120),
            body: "{}".into(),
        },
        ok(&geo_body()),
    );
    let c = WeatherClient::for_mock(&m.base);
    match c.fetch(&place(), 0).await.unwrap_err() {
        WeatherError::Status(429, Some(d)) => assert_eq!(d, Duration::from_secs(120)),
        e => panic!("{e:?}"),
    }
}

#[tokio::test]
async fn oversized_and_malformed_answers_are_errors() {
    let m = mock(
        Reply {
            status: 200,
            retry_after: None,
            body: "x".repeat(MAX_BODY + 10),
        },
        Reply {
            status: 200,
            retry_after: None,
            body: "not json".into(),
        },
    );
    let c = WeatherClient::for_mock(&m.base);
    assert!(matches!(
        c.fetch(&place(), 0).await,
        Err(WeatherError::Net(_))
    ));
    assert!(matches!(
        c.search("Berlin").await,
        Err(WeatherError::Parse(_))
    ));
}

#[test]
fn searches_are_rate_limited() {
    let w = Weather::new(
        Arc::new(Hub::new()),
        Arc::new(WeatherClient::for_mock("http://127.0.0.1:1")),
    );
    for _ in 0..SEARCH_LIMIT {
        assert!(w.allow_search());
    }
    assert!(!w.allow_search());
}

async fn eventually(mut f: impl FnMut() -> bool) -> bool {
    for _ in 0..200 {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    false
}

fn reason(hub: &Hub, topic: &str) -> Option<String> {
    hub.stats()
        .into_iter()
        .find(|s| s.topic == topic)
        .and_then(|s| s.unavailable)
}

fn started(
    m: &Mock,
) -> (
    Arc<Hub>,
    Arc<Weather>,
    SourceCtx,
    tokio::task::JoinHandle<()>,
    CancellationToken,
) {
    let hub = Arc::new(Hub::new());
    let w = Weather::new(hub.clone(), Arc::new(WeatherClient::for_mock(&m.base)));
    let src = w.source(Duration::from_secs(3600), Duration::from_millis(100));
    let cancel = CancellationToken::new();
    let ctx = SourceCtx::new(hub.clone(), cancel.clone(), src.topics().to_vec());
    let fut = src.run(ctx.clone());
    let task = tokio::spawn(async move {
        let _ = fut.await;
    });
    (hub, w, ctx, task, cancel)
}

#[tokio::test]
async fn off_by_default_opens_no_connection_and_says_why() {
    let m = mock(ok(&forecast_body()), ok(&geo_body()));
    let (hub, w, _ctx, task, cancel) = started(&m);
    assert!(eventually(|| reason(&hub, TOPIC_NOW).as_deref() == Some("needs_setup")).await);
    assert_eq!(reason(&hub, TOPIC_FORECAST).as_deref(), Some("needs_setup"));
    // Enabled but without a place is still setup.
    w.apply(&json!({"enabled": true}));
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(m.paths.lock().unwrap().is_empty());
    cancel.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn enabling_publishes_then_disabling_clears_and_a_failure_keeps_the_last_value() {
    let m = mock(ok(&forecast_body()), ok(&geo_body()));
    let (hub, w, _ctx, task, cancel) = started(&m);
    w.apply(&on(&place()));
    assert!(
        eventually(|| hub.snapshot(TOPIC_NOW).is_some()).await,
        "now was not published"
    );
    let (_, now) = hub.snapshot(TOPIC_NOW).unwrap();
    assert_eq!(now["tempC"], 18.5);
    assert_eq!(now["stale"], false);
    assert_eq!(
        hub.snapshot(TOPIC_FORECAST).unwrap().1["days"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(reason(&hub, TOPIC_NOW), None);

    // The service goes away: the retry keeps the last good value and marks it stale.
    *m.forecast.lock().unwrap() = Reply {
        status: 500,
        retry_after: None,
        body: "{}".into(),
    };
    w.apply(&on(&Place {
        name: "Berlin".into(),
        ..place()
    }));
    // A re-apply of the same settings re-fetches at once.
    assert!(
        eventually(|| hub
            .snapshot(TOPIC_NOW)
            .is_some_and(|(_, v)| v["stale"] == true))
        .await
    );
    assert_eq!(hub.snapshot(TOPIC_NOW).unwrap().1["tempC"], 18.5);

    w.apply(&json!({"enabled": false, "place": {"name": "Berlin", "lat": 1.0, "lon": 2.0}}));
    assert!(eventually(|| reason(&hub, TOPIC_NOW).as_deref() == Some("needs_setup")).await);
    cancel.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn a_failure_without_a_last_value_is_offline() {
    let m = mock(
        Reply {
            status: 503,
            retry_after: None,
            body: "{}".into(),
        },
        ok(&geo_body()),
    );
    let (hub, w, _ctx, task, cancel) = started(&m);
    w.apply(&on(&place()));
    assert!(eventually(|| reason(&hub, TOPIC_NOW).as_deref() == Some("offline")).await);
    // The retry timer fires and a recovered service publishes.
    *m.forecast.lock().unwrap() = ok(&forecast_body());
    assert!(eventually(|| hub.snapshot(TOPIC_NOW).is_some()).await);
    cancel.cancel();
    task.await.unwrap();
}

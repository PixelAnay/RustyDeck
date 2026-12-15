//! Weather from Open-Meteo (no API key): the `weather.now` and `weather.forecast` topics and the place search behind
//! `GET /api/weather/search` (docs/topics-weather.md).
//!
//! * Opt-in and off by default. The `weather` config section (`enabled`, `place`) switches it on. Off or without a
//!   place, both topics are unavailable (`needs_setup`) and the agent opens no connection.
//! * Demand driven: the source runs only while a panel shows a weather widget (`demand.rs`) and polls every 10
//!   minutes. A failed fetch keeps the last good value and marks it `stale`.
//! * Only `api.open-meteo.com` and `geocoding-api.open-meteo.com` are contacted, through the shared HTTP helper
//!   (`rd_integrations::net`: host allow-list, SSRF guard, timeouts, body cap, `Retry-After`).
//! * Sent to Open-Meteo: the coordinates of the chosen place, and the text typed into the place search. See PRIVACY.md.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::future::BoxFuture;
use rd_integrations::net::{self, HostPolicy, HttpRequest};
use rd_integrations::IntegrationError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::watch;

use crate::demand;
use crate::hub::Hub;
use crate::server::AppState;
use crate::source::{Source, SourceCtx, SourceError, TopicSpec};
use crate::supervisor::{Supervisor, TaskHandle};

pub const TOPIC_NOW: &str = "weather.now";
pub const TOPIC_FORECAST: &str = "weather.forecast";
/// The only hosts this module talks to.
pub const FORECAST_HOST: &str = "api.open-meteo.com";
pub const GEOCODING_HOST: &str = "geocoding-api.open-meteo.com";
const FORECAST_BASE: &str = "https://api.open-meteo.com";
const GEOCODING_BASE: &str = "https://geocoding-api.open-meteo.com";

/// Poll period while a weather widget is shown.
pub const POLL: Duration = Duration::from_secs(600);
/// Wait before retrying after a failed fetch (a `Retry-After` header wins, up to [`MAX_RETRY`]).
const RETRY: Duration = Duration::from_secs(60);
const MAX_RETRY: Duration = Duration::from_secs(3600);
const MAX_BODY: usize = 256 * 1024;
pub const MAX_NAME: usize = 80;
const MIN_QUERY: usize = 2;
pub const MAX_QUERY: usize = 80;
const MAX_RESULTS: usize = 8;
/// Place searches allowed per window on the local route.
const SEARCH_LIMIT: usize = 10;
const SEARCH_WINDOW: Duration = Duration::from_secs(10);
const REASON_SETUP: &str = "needs_setup";
const REASON_OFFLINE: &str = "offline";

// ---------------------------------------------------------------------------------------------------------------
// Configuration

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

/// The `weather` config section.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct WeatherConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub place: Option<Place>,
}

impl WeatherConfig {
    /// Parse and check the section. Unknown keys (like `schema`) are ignored.
    pub fn parse(data: &Value) -> Result<Self, String> {
        let cfg: Self = serde_json::from_value(data.clone()).map_err(|e| e.to_string())?;
        if let Some(p) = &cfg.place {
            let name = p.name.trim();
            if name.is_empty() {
                return Err("place.name must not be empty".into());
            }
            if p.name.chars().count() > MAX_NAME {
                return Err(format!("place.name is longer than {MAX_NAME} characters"));
            }
            if !p.lat.is_finite() || !(-90.0..=90.0).contains(&p.lat) {
                return Err("place.lat must be between -90 and 90".into());
            }
            if !p.lon.is_finite() || !(-180.0..=180.0).contains(&p.lon) {
                return Err("place.lon must be between -180 and 180".into());
            }
        }
        Ok(cfg)
    }

    /// The place to fetch, when the provider is on and has one.
    fn active_place(&self) -> Option<&Place> {
        self.place.as_ref().filter(|_| self.enabled)
    }
}

/// Save-time check for the `weather` section (`config_api.rs`).
pub fn validate(data: &Value) -> Result<(), String> {
    WeatherConfig::parse(data).map(|_| ())
}

// ---------------------------------------------------------------------------------------------------------------
// Open-Meteo client

#[derive(Debug, thiserror::Error)]
pub enum WeatherError {
    #[error("{0}")]
    Net(#[from] IntegrationError),
    #[error("Open-Meteo answered HTTP {0}")]
    Status(u16, Option<Duration>),
    #[error("unexpected answer from Open-Meteo: {0}")]
    Parse(String),
}

impl WeatherError {
    fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::Status(_, d) => *d,
            _ => None,
        }
    }
}

/// One hit of the place search.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceHit {
    pub name: String,
    pub region: Option<String>,
    pub country: Option<String>,
    pub lat: f64,
    pub lon: f64,
}

/// What one successful fetch yields.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub now: Value,
    pub forecast: Value,
}

pub struct WeatherClient {
    policy: HostPolicy,
    forecast_base: String,
    geocoding_base: String,
}

impl WeatherClient {
    /// Production client: the two Open-Meteo hosts only.
    #[must_use]
    pub fn open_meteo() -> Self {
        Self {
            policy: HostPolicy::public()
                .with_allowed([FORECAST_HOST.to_owned(), GEOCODING_HOST.to_owned()]),
            forecast_base: FORECAST_BASE.into(),
            geocoding_base: GEOCODING_BASE.into(),
        }
    }

    /// A client for tests that points both services at a local mock.
    #[must_use]
    pub fn for_mock(base: &str) -> Self {
        Self {
            policy: HostPolicy::local(),
            forecast_base: base.into(),
            geocoding_base: base.into(),
        }
    }

    async fn get_json(&self, url: &str) -> Result<Value, WeatherError> {
        let mut req = HttpRequest::get(url);
        req.max_body = MAX_BODY;
        req.redirects = 0;
        let resp = net::send(&self.policy, &req).await?;
        if resp.status != 200 {
            return Err(WeatherError::Status(
                resp.status,
                resp.retry_after.map(|d| d.min(MAX_RETRY)),
            ));
        }
        serde_json::from_slice(&resp.body).map_err(|e| WeatherError::Parse(e.to_string()))
    }

    /// Current conditions and the 7-day forecast for `place`.
    pub async fn fetch(&self, place: &Place, now_ms: u64) -> Result<Reading, WeatherError> {
        let url = format!(
            "{}/v1/forecast?latitude={}&longitude={}&current=temperature_2m,weather_code\
             &daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7",
            self.forecast_base, place.lat, place.lon
        );
        let body = self.get_json(&url).await?;
        shape_reading(&body, &place.name, now_ms)
    }

    /// Up to eight places matching `text` (already checked by the caller).
    pub async fn search(&self, text: &str) -> Result<Vec<PlaceHit>, WeatherError> {
        let url = format!(
            "{}/v1/search?name={}&count={MAX_RESULTS}&language=en&format=json",
            self.geocoding_base,
            pct_encode(text)
        );
        parse_hits(&self.get_json(&url).await?)
    }
}

/// Percent-encode everything but unreserved characters (query value).
fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// WMO weather code to the four conditions the widgets have icons for. Snow and fog fall back to `cloudy`.
#[must_use]
pub fn condition(code: i64) -> Option<&'static str> {
    match code {
        0 | 1 => Some("clear"),
        2 => Some("partly"),
        3 | 45 | 48 | 71..=77 | 85 | 86 => Some("cloudy"),
        51..=67 | 80..=82 | 95..=99 => Some("rain"),
        _ => None,
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `YYYY-MM-DD` to the unix day number.
fn parse_date(s: &str) -> Option<i64> {
    let mut it = s.get(..10)?.split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.parse().ok()?;
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| days_from_civil(y, m, d))
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|f| f.is_finite())
}

/// Turn an Open-Meteo forecast answer into the two topic payloads (shapes: docs/topics-weather.md).
pub fn shape_reading(body: &Value, place: &str, now_ms: u64) -> Result<Reading, WeatherError> {
    let current = body
        .get("current")
        .filter(|c| c.is_object())
        .ok_or_else(|| WeatherError::Parse("no `current` block".into()))?;
    let daily = body.get("daily").unwrap_or(&Value::Null);
    let col = |name: &str| daily.get(name).and_then(Value::as_array);
    let at = |i: usize, name: &str| col(name).and_then(|a| a.get(i)).and_then(num);
    let code_at = |i: usize| {
        col("weather_code")
            .and_then(|a| a.get(i))
            .and_then(Value::as_i64)
            .and_then(condition)
    };
    let offset = body
        .get("utc_offset_seconds")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let mut days = Vec::new();
    for (i, t) in col("time").into_iter().flatten().enumerate().take(7) {
        // Noon at the place, so the weekday is right wherever the phone is.
        let at_ms = t
            .as_str()
            .and_then(parse_date)
            .map(|d| (d * 86_400 - offset + 43_200) * 1000);
        days.push(json!({
            "at": at_ms,
            "highC": at(i, "temperature_2m_max").map(round1),
            "lowC": at(i, "temperature_2m_min").map(round1),
            "condition": code_at(i),
        }));
    }
    let now = json!({
        "tempC": current.get("temperature_2m").and_then(num).map(round1),
        "condition": current.get("weather_code").and_then(Value::as_i64).and_then(condition),
        "place": place,
        "highC": at(0, "temperature_2m_max").map(round1),
        "lowC": at(0, "temperature_2m_min").map(round1),
        "stale": false,
        "asOf": now_ms,
    });
    Ok(Reading {
        now,
        forecast: json!({"place": place, "days": days}),
    })
}

fn parse_hits(body: &Value) -> Result<Vec<PlaceHit>, WeatherError> {
    let Some(results) = body.get("results") else {
        // Open-Meteo leaves `results` out when nothing matches.
        return Ok(Vec::new());
    };
    let list = results
        .as_array()
        .ok_or_else(|| WeatherError::Parse("`results` is not a list".into()))?;
    let text = |h: &Value, k: &str| {
        h.get(k)
            .and_then(Value::as_str)
            .map(|s| s.chars().take(MAX_NAME).collect::<String>())
            .filter(|s| !s.is_empty())
    };
    Ok(list
        .iter()
        .filter_map(|h| {
            let lat = h.get("latitude").and_then(num)?;
            let lon = h.get("longitude").and_then(num)?;
            if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
                return None;
            }
            Some(PlaceHit {
                name: text(h, "name")?,
                region: text(h, "admin1"),
                country: text(h, "country"),
                lat,
                lon,
            })
        })
        .take(MAX_RESULTS)
        .collect())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

// ---------------------------------------------------------------------------------------------------------------
// Shared state, source and routes

/// Config, client and search limiter. One per agent.
pub struct Weather {
    hub: Arc<Hub>,
    cfg: watch::Sender<Arc<WeatherConfig>>,
    client: Arc<WeatherClient>,
    searches: Mutex<VecDeque<Instant>>,
}

impl Weather {
    pub fn new(hub: Arc<Hub>, client: Arc<WeatherClient>) -> Arc<Self> {
        let (cfg, _) = watch::channel(Arc::new(WeatherConfig::default()));
        Arc::new(Self {
            hub,
            cfg,
            client,
            searches: Mutex::new(VecDeque::new()),
        })
    }

    /// Take a new `weather` section. A broken one counts as off (the save check already refuses it).
    pub fn apply(&self, data: &Value) {
        let cfg = WeatherConfig::parse(data).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "weather settings are invalid; weather is off");
            WeatherConfig::default()
        });
        if cfg.active_place().is_none() {
            self.mark_off();
        }
        self.cfg.send_replace(Arc::new(cfg));
    }

    fn mark_off(&self) {
        self.hub.set_unavailable(TOPIC_NOW, REASON_SETUP);
        self.hub.set_unavailable(TOPIC_FORECAST, REASON_SETUP);
    }

    /// Count a place search; `false` when the limit for the window is used up.
    fn allow_search(&self) -> bool {
        let mut q = self.searches.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        while q
            .front()
            .is_some_and(|t| now.duration_since(*t) > SEARCH_WINDOW)
        {
            q.pop_front();
        }
        if q.len() >= SEARCH_LIMIT {
            return false;
        }
        q.push_back(now);
        true
    }

    fn source(&self, period: Duration, retry: Duration) -> WeatherSource {
        WeatherSource {
            specs: [
                TopicSpec {
                    name: TOPIC_NOW,
                    min_interval: period,
                },
                TopicSpec {
                    name: TOPIC_FORECAST,
                    min_interval: period,
                },
            ],
            cfg: self.cfg.subscribe(),
            client: self.client.clone(),
            period,
            retry,
        }
    }
}

/// Register the weather source (demand tracked) and return the shared state.
pub fn start(
    hub: &Arc<Hub>,
    supervisor: &Supervisor,
    client: Arc<WeatherClient>,
    grace: Duration,
) -> (Arc<Weather>, TaskHandle) {
    let weather = Weather::new(hub.clone(), client);
    weather.mark_off();
    let handle = demand::register(
        supervisor,
        hub,
        Arc::new(weather.source(POLL, RETRY)),
        grace,
    );
    (weather, handle)
}

pub struct WeatherSource {
    specs: [TopicSpec; 2],
    cfg: watch::Receiver<Arc<WeatherConfig>>,
    client: Arc<WeatherClient>,
    period: Duration,
    retry: Duration,
}

impl Source for WeatherSource {
    fn id(&self) -> &'static str {
        "weather"
    }

    fn topics(&self) -> &[TopicSpec] {
        &self.specs
    }

    fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
        let mut cfg_rx = self.cfg.clone();
        let client = self.client.clone();
        let (period, retry) = (self.period, self.retry);
        Box::pin(async move {
            // Last good reading and the place it belongs to.
            let cancel = ctx.cancelled();
            let mut last: Option<(Place, Reading)> = None;
            loop {
                let cfg = cfg_rx.borrow_and_update().clone();
                let wait = match cfg.active_place() {
                    None => {
                        ctx.unavailable(TOPIC_NOW, REASON_SETUP);
                        ctx.unavailable(TOPIC_FORECAST, REASON_SETUP);
                        last = None;
                        None
                    }
                    Some(place) => {
                        if last.as_ref().is_some_and(|(p, _)| p != place) {
                            last = None;
                        }
                        match client.fetch(place, now_ms()).await {
                            Ok(r) => {
                                publish(&ctx, &r);
                                last = Some((place.clone(), r));
                                Some(period)
                            }
                            Err(e) => {
                                tracing::warn!(error = %e, "weather fetch failed");
                                if let Some((_, r)) = &mut last {
                                    r.now["stale"] = json!(true);
                                    publish(&ctx, r);
                                } else {
                                    ctx.unavailable(TOPIC_NOW, REASON_OFFLINE);
                                    ctx.unavailable(TOPIC_FORECAST, REASON_OFFLINE);
                                }
                                Some(e.retry_after().unwrap_or(retry))
                            }
                        }
                    }
                };
                let sleep = async {
                    match wait {
                        Some(d) => tokio::time::sleep(d).await,
                        None => std::future::pending().await,
                    }
                };
                tokio::select! {
                    () = sleep => {}
                    changed = cfg_rx.changed() => if changed.is_err() { return Ok(()) },
                    () = cancel.cancelled() => return Ok(()),
                }
            }
        })
    }
}

fn publish(ctx: &SourceCtx, r: &Reading) {
    ctx.publish(TOPIC_NOW, &r.now);
    ctx.publish(TOPIC_FORECAST, &r.forecast);
}

pub fn local_routes() -> Router<AppState> {
    Router::new().route("/weather/search", get(search))
}

#[derive(Deserialize)]
struct SearchQuery {
    q: Option<String>,
}

fn error(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({"error": msg}))).into_response()
}

/// `GET /api/weather/search?q=<text>`: up to 8 places from the Open-Meteo geocoder. The typed text is the only
/// thing sent. Local listener only, behind the local session.
async fn search(State(st): State<AppState>, Query(q): Query<SearchQuery>) -> Response {
    let Some(weather) = st.weather.clone() else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "weather is not available");
    };
    let text = q.q.unwrap_or_default();
    let text = text.trim();
    let len = text.chars().count();
    if !(MIN_QUERY..=MAX_QUERY).contains(&len) || text.chars().any(char::is_control) {
        return error(
            StatusCode::BAD_REQUEST,
            &format!("q must be {MIN_QUERY} to {MAX_QUERY} characters of plain text"),
        );
    }
    if !weather.allow_search() {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "too many searches, wait a few seconds",
        );
    }
    match weather.client.search(text).await {
        Ok(hits) => Json(hits).into_response(),
        Err(e) => {
            tracing::warn!(error = %e, "place search failed");
            error(
                StatusCode::BAD_GATEWAY,
                "the place search is not reachable right now",
            )
        }
    }
}

#[cfg(test)]
mod tests;

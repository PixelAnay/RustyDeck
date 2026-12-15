//! HTTP handlers for pairing. Shapes are documented at the top of [`super`].
//!
//! * [`local_routes`]: merged into the `/api` router of the loopback listener, behind the local session check.
//! * [`claim`] and [`device_auth`]: used by the Wi-Fi listener only.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::connect_info::ConnectInfo;
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Router};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

use super::codes::ClaimError;
use super::store::{clean_info, DeviceKind, StoreError};
use super::{check_code, ClaimFailure, Claimed, Pairing};
use crate::server::AppState;
use crate::wifi::WifiError;

/// Browser cookie name. The `__Host-` prefix makes browsers insist on Secure, Path=/ and no Domain.
pub const BROWSER_COOKIE: &str = "__Host-rd-browser";
/// Small bodies only: nothing here needs more.
pub const MAX_BODY: usize = 4 * 1024;

fn json_error(status: StatusCode, message: &str) -> Response {
    (status, axum::Json(json!({ "error": message }))).into_response()
}

fn claim_error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        axum::Json(json!({ "error": { "code": code, "message": message } })),
    )
        .into_response()
}

#[allow(clippy::result_large_err)]
fn pairing_of(st: &AppState) -> Result<Arc<Pairing>, Response> {
    st.pairing
        .clone()
        .ok_or_else(|| json_error(StatusCode::SERVICE_UNAVAILABLE, "pairing is not available"))
}

#[allow(clippy::result_large_err)]
fn body_of<T: DeserializeOwned + Default>(bytes: &Bytes) -> Result<T, Response> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    serde_json::from_slice(bytes).map_err(|_| {
        json_error(
            StatusCode::BAD_REQUEST,
            "the body is not valid for this request",
        )
    })
}

fn store_error(e: &StoreError) -> Response {
    match e {
        StoreError::NotFound => json_error(StatusCode::NOT_FOUND, "no such device"),
        StoreError::Invalid(m) => json_error(StatusCode::BAD_REQUEST, m),
        other => {
            tracing::error!(error = %other, "device store request failed");
            json_error(StatusCode::INTERNAL_SERVER_ERROR, "device store error")
        }
    }
}

/// Device ids look like `d_` plus 12 hex characters. Anything else is a 404 before the store is asked.
fn known_shape(id: &str) -> bool {
    id.len() <= 32
        && id
            .strip_prefix("d_")
            .is_some_and(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Routes for the local `/api` router.
pub fn local_routes() -> Router<AppState> {
    Router::new()
        .route("/devices", get(list_devices))
        .route("/devices/{id}/rename", post(rename))
        .route("/devices/{id}/block", post(block))
        .route("/devices/{id}/revoke", post(revoke))
        .route("/devices/{id}/layout", post(layout))
        .route("/pairing/start", post(start))
        .route("/pairing/status", get(status))
        .route("/pairing/cancel", post(cancel))
        .route("/wifi", get(wifi_get).post(wifi_set))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

async fn list_devices(State(st): State<AppState>) -> Response {
    match pairing_of(&st) {
        Ok(p) => axum::Json(p.devices_json()).into_response(),
        Err(r) => r,
    }
}

#[derive(Deserialize, Default)]
struct RenameBody {
    name: String,
}

async fn rename(State(st): State<AppState>, Path(id): Path<String>, body: Bytes) -> Response {
    let p = match pairing_of(&st) {
        Ok(p) => p,
        Err(r) => return r,
    };
    if !known_shape(&id) {
        return store_error(&StoreError::NotFound);
    }
    let b: RenameBody = match body_of(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    match p.rename(&id, &b.name) {
        Ok(d) => axum::Json(p.device_json(&d)).into_response(),
        Err(e) => store_error(&e),
    }
}

#[derive(Deserialize)]
struct BlockBody {
    #[serde(default = "yes")]
    blocked: bool,
}
impl Default for BlockBody {
    fn default() -> Self {
        Self { blocked: true }
    }
}
fn yes() -> bool {
    true
}

async fn block(State(st): State<AppState>, Path(id): Path<String>, body: Bytes) -> Response {
    let p = match pairing_of(&st) {
        Ok(p) => p,
        Err(r) => return r,
    };
    if !known_shape(&id) {
        return store_error(&StoreError::NotFound);
    }
    let b: BlockBody = match body_of(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    match p.set_blocked(&id, b.blocked) {
        Ok(d) => axum::Json(p.device_json(&d)).into_response(),
        Err(e) => store_error(&e),
    }
}

async fn revoke(State(st): State<AppState>, Path(id): Path<String>) -> Response {
    let p = match pairing_of(&st) {
        Ok(p) => p,
        Err(r) => return r,
    };
    if !known_shape(&id) {
        return store_error(&StoreError::NotFound);
    }
    match p.revoke(&id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => store_error(&e),
    }
}

#[derive(Deserialize, Default)]
struct LayoutBody {
    profile: Option<String>,
}

async fn layout(State(st): State<AppState>, Path(id): Path<String>, body: Bytes) -> Response {
    let p = match pairing_of(&st) {
        Ok(p) => p,
        Err(r) => return r,
    };
    if !known_shape(&id) {
        return store_error(&StoreError::NotFound);
    }
    let b: LayoutBody = match body_of(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    match p.set_layout_profile(&id, b.profile.as_deref()) {
        Ok(d) => axum::Json(p.device_json(&d)).into_response(),
        Err(e) => store_error(&e),
    }
}

#[derive(Deserialize, Default)]
struct StartBody {
    kind: Option<String>,
}

async fn start(State(st): State<AppState>, body: Bytes) -> Response {
    let p = match pairing_of(&st) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let b: StartBody = match body_of(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let kind = match b.kind.as_deref() {
        None => DeviceKind::Android,
        Some(k) => match DeviceKind::parse(k) {
            Some(k) => k,
            None => return json_error(StatusCode::BAD_REQUEST, "kind must be android or browser"),
        },
    };
    // The same click turns Wi-Fi on (BLUEPRINT 8.3).
    if let Some(wifi) = &st.wifi {
        if let Err(e) = wifi.enable(true).await {
            return wifi_error(&e);
        }
        if kind == DeviceKind::Browser && !p.browser_panel() {
            if let Err(e) = wifi.set_browser_panel(true) {
                return wifi_error(&e);
            }
        }
    }
    match p.start(kind, Instant::now()) {
        Ok(v) => no_store(axum::Json(v).into_response()),
        Err(e) => {
            tracing::error!(error = %e, "cannot start pairing");
            json_error(StatusCode::INTERNAL_SERVER_ERROR, "cannot start pairing")
        }
    }
}

fn no_store(mut r: Response) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

async fn status(State(st): State<AppState>) -> Response {
    match pairing_of(&st) {
        Ok(p) => no_store(axum::Json(p.status(Instant::now())).into_response()),
        Err(r) => r,
    }
}

async fn cancel(State(st): State<AppState>) -> Response {
    match pairing_of(&st) {
        Ok(p) => {
            p.cancel();
            no_store(axum::Json(p.status(Instant::now())).into_response())
        }
        Err(r) => r,
    }
}

fn wifi_error(e: &WifiError) -> Response {
    match e {
        WifiError::Bind { .. } => json_error(StatusCode::CONFLICT, &e.to_string()),
        WifiError::NotReady => json_error(StatusCode::SERVICE_UNAVAILABLE, &e.to_string()),
        other => {
            tracing::error!(error = %other, "wifi request failed");
            json_error(StatusCode::INTERNAL_SERVER_ERROR, "wifi error")
        }
    }
}

async fn wifi_get(State(st): State<AppState>) -> Response {
    match &st.wifi {
        Some(w) => axum::Json(w.status()).into_response(),
        None => json_error(StatusCode::SERVICE_UNAVAILABLE, "wifi is not available"),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct WifiBody {
    enabled: Option<bool>,
    browser_panel: Option<bool>,
    allowed_hosts: Option<Vec<String>>,
}

async fn wifi_set(State(st): State<AppState>, body: Bytes) -> Response {
    let Some(w) = st.wifi.clone() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "wifi is not available");
    };
    let b: WifiBody = match body_of(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    if let Some(hosts) = &b.allowed_hosts {
        if hosts.len() > 16 || !hosts.iter().all(|h| super::hosts::valid_host_name(h)) {
            return json_error(
                StatusCode::BAD_REQUEST,
                "allowedHosts takes up to 16 host names (letters, digits, dots, dashes)",
            );
        }
    }
    let result = async {
        if let Some(on) = b.browser_panel {
            w.set_browser_panel(on)?;
        }
        if let Some(h) = b.allowed_hosts {
            w.set_allowed_hosts(h)?;
        }
        if let Some(on) = b.enabled {
            w.enable(on).await?;
        }
        Ok::<(), WifiError>(())
    }
    .await;
    match result {
        Ok(()) => axum::Json(w.status()).into_response(),
        Err(e) => wifi_error(&e),
    }
}

// ---- Wi-Fi listener ----

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaimBody {
    code: String,
    device_name: String,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    public_info: Option<Value>,
}

fn peer_ip(peer: Option<Extension<ConnectInfo<SocketAddr>>>) -> IpAddr {
    peer.map_or(
        IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        |Extension(ConnectInfo(a))| a.ip(),
    )
}

fn retry_after(r: &mut Response, d: Duration) {
    if let Ok(v) = HeaderValue::from_str(&d.as_secs().max(1).to_string()) {
        r.headers_mut().insert(header::RETRY_AFTER, v);
    }
}

fn claim_refusal(e: ClaimError) -> Response {
    match e {
        ClaimError::InvalidCode => claim_error(
            StatusCode::FORBIDDEN,
            "invalid_code",
            "That code is not valid.",
        ),
        ClaimError::Expired => claim_error(
            StatusCode::GONE,
            "expired",
            "That code has expired. Start pairing again.",
        ),
        ClaimError::Locked { retry_after: wait } => {
            let mut res = claim_error(
                StatusCode::TOO_MANY_REQUESTS,
                "locked",
                "Too many wrong codes. Try again later.",
            );
            retry_after(&mut res, wait);
            res
        }
        ClaimError::RateLimited { retry_after: wait } => {
            let mut res = claim_error(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "Too many requests. Slow down.",
            );
            retry_after(&mut res, wait);
            res
        }
    }
}

fn claim_success(p: &Pairing, claimed: &Claimed, kind: DeviceKind) -> Response {
    let check = check_code(p.fingerprint());
    match kind {
        DeviceKind::Android => no_store(
            axum::Json(json!({
                "deviceId": claimed.device.id,
                "token": claimed.token.expose(),
                "pin": p.fingerprint(),
                "checkCode": check,
                "name": p.pc_name(),
                "port": p.port(),
                "hosts": p.candidate_hosts(),
            }))
            .into_response(),
        ),
        DeviceKind::Browser => {
            let cookie = format!(
                "{BROWSER_COOKIE}={}; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=31536000",
                claimed.token.expose()
            );
            let mut res = no_store(
                axum::Json(json!({
                    "deviceId": claimed.device.id,
                    "kind": "browser",
                    "name": p.pc_name(),
                    "checkCode": check,
                }))
                .into_response(),
            );
            match HeaderValue::from_str(&cookie) {
                Ok(v) => {
                    res.headers_mut().append(header::SET_COOKIE, v);
                    res
                }
                Err(_) => claim_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "unavailable",
                    "cannot set the cookie",
                ),
            }
        }
    }
}

/// `POST /pair/claim` on the Wi-Fi listener. No other auth: the one-time code is the credential.
pub async fn claim(
    State(st): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    body: Bytes,
) -> Response {
    let Some(pairing) = st.pairing.clone() else {
        return claim_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "pairing is not available",
        );
    };
    let Ok(req) = serde_json::from_slice::<ClaimBody>(&body) else {
        return claim_error(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "send {code, deviceName}",
        );
    };
    let kind = match req.kind.as_deref().map(DeviceKind::parse) {
        None => DeviceKind::Android,
        Some(Some(k)) => k,
        Some(None) => return claim_error(StatusCode::BAD_REQUEST, "bad_request", "unknown kind"),
    };
    let info = clean_info(req.public_info.as_ref());
    let ip = peer_ip(peer);
    match pairing.claim(ip, &req.code, &req.device_name, kind, info, Instant::now()) {
        Ok(claimed) => claim_success(&pairing, &claimed, kind),
        Err(ClaimFailure::Code(e)) => {
            tracing::info!(%ip, "pairing claim refused");
            claim_refusal(e)
        }
        Err(ClaimFailure::BadRequest(m)) => claim_error(StatusCode::BAD_REQUEST, "bad_request", &m),
        Err(ClaimFailure::Unavailable(m)) => {
            claim_error(StatusCode::SERVICE_UNAVAILABLE, "unavailable", &m)
        }
    }
}
fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header.split(';').find_map(|part| {
        part.trim()
            .strip_prefix(name)
            .and_then(|r| r.strip_prefix('='))
    })
}

/// Auth layer of the Wi-Fi `/ws`: a phone sends `Authorization: Bearer <token>`; a browser sends the cookie.
/// A token must match its channel (a browser device never authenticates by header, a phone never by cookie).
/// Cookie requests must carry an `Origin` header (browsers always send one on WebSocket upgrades).
pub async fn device_auth(State(st): State<AppState>, req: Request, next: Next) -> Response {
    authenticate(st, req, next, true).await
}

/// Like [`device_auth`] for read-only GETs of static data (fonts): a browser does not send `Origin` on a same-origin
/// font fetch, so the cookie is accepted without it. `origin_guard` has already refused cross-site fetches.
pub async fn device_auth_read(State(st): State<AppState>, req: Request, next: Next) -> Response {
    authenticate(st, req, next, false).await
}

async fn authenticate(st: AppState, mut req: Request, next: Next, need_origin: bool) -> Response {
    let Some(p) = st.pairing.clone() else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let h: &HeaderMap = req.headers();
    let bearer = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let (token, via_cookie) = match bearer {
        Some(t) => (t.to_owned(), false),
        None => {
            let c = h
                .get(header::COOKIE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| cookie_value(v, BROWSER_COOKIE));
            match c {
                Some(c) => (c.to_owned(), true),
                None => return StatusCode::UNAUTHORIZED.into_response(),
            }
        }
    };
    if via_cookie && need_origin && !h.contains_key(header::ORIGIN) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(auth) = p.authenticate(&token) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if via_cookie != (auth.kind == DeviceKind::Browser) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    req.extensions_mut().insert(auth);
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_shape() {
        assert!(known_shape("d_0a1b2c3d4e5f"));
        assert!(!known_shape("d_"));
        assert!(!known_shape("x_0a"));
        assert!(!known_shape("d_../../x"));
        assert!(!known_shape(&format!("d_{}", "a".repeat(40))));
    }

    #[test]
    fn cookie_parsing() {
        assert_eq!(
            cookie_value("a=1; __Host-rd-browser=abc; b=2", BROWSER_COOKIE),
            Some("abc")
        );
        assert_eq!(cookie_value("x__Host-rd-browser=abc", BROWSER_COOKIE), None);
        assert_eq!(cookie_value("a=1", BROWSER_COOKIE), None);
    }
}

//! HTTP routes for push values, notifications, page switches, the inbox and rules (BLUEPRINT 17).
//!
//! SECURITY DECISION (AGENTS.md section 7): this adds routes to the Wi-Fi listener, which until now had none that
//! change state without a device token. They live under `/hook/*`, exist only while the user switched them on
//! (`lanEnabled`, default off), and have their own auth layer: `Authorization: Bearer <webhook key>`. The key is
//! random (32 bytes), stored hashed, compared in constant time, shown once when created, and separate from device
//! tokens and the local token. The layer also rate limits (30 requests per second) and locks the routes for a
//! minute after ten bad keys. Bodies are capped at 16 KB. The Host and Origin guards of the Wi-Fi router apply.
//!
//! Two router groups on the loopback listener:
//! - [`local_routes`]: the editor's REST calls (`/api/webhooks`, `/api/inbox`, `/api/rules/*`), behind the local
//!   session like the rest of `/api`.
//! - [`local_hook_routes`]: the webhook calls (`/api/push/<key>`, `/api/notify`, `/api/goto/<page>`,
//!   `/api/refresh`). Open to local programs by default (BLUEPRINT 10.3); with `requireKey` they need the webhook
//!   key or the local session.

use std::sync::Arc;
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};

use super::{now_ms, runtime, Automation, AutomationError, MAX_BODY};
use crate::server::AppState;

fn err(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

fn ok() -> Response {
    Json(json!({ "ok": true })).into_response()
}

#[allow(clippy::result_large_err)]
fn auto(st: &AppState) -> Result<Arc<Automation>, Response> {
    st.automation.clone().ok_or_else(|| {
        err(
            StatusCode::SERVICE_UNAVAILABLE,
            "automation is not available",
        )
    })
}

fn fail(e: &AutomationError) -> Response {
    let status = match e {
        AutomationError::NotFound => StatusCode::NOT_FOUND,
        _ => StatusCode::BAD_REQUEST,
    };
    err(status, &e.to_string())
}

fn bearer(h: &HeaderMap) -> Option<&str> {
    h.get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

// ---- the webhook calls, shared by both listeners ----

fn hook_routes() -> Router<AppState> {
    Router::new()
        .route("/push/{key}", post(push_set).delete(push_delete))
        .route("/notify", post(notify))
        .route("/goto/{page}", post(goto))
        .route("/refresh", post(refresh))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

async fn push_set(State(st): State<AppState>, Path(key): Path<String>, body: Bytes) -> Response {
    let a = match auto(&st) {
        Ok(a) => a,
        Err(r) => return r,
    };
    match a.push_body(&key, &body, now_ms()) {
        Ok(()) => ok(),
        Err(e) => fail(&e),
    }
}

async fn push_delete(State(st): State<AppState>, Path(key): Path<String>) -> Response {
    let a = match auto(&st) {
        Ok(a) => a,
        Err(r) => return r,
    };
    match a.push_delete(&key, now_ms()) {
        Ok(()) => ok(),
        Err(e) => fail(&e),
    }
}

async fn notify(State(st): State<AppState>, body: Bytes) -> Response {
    let a = match auto(&st) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let Ok(v) = serde_json::from_slice::<Value>(&body) else {
        return err(StatusCode::BAD_REQUEST, "the body is not valid JSON");
    };
    match a.notify(&v, now_ms()) {
        Ok(seq) => Json(json!({"ok": true, "seq": seq})).into_response(),
        Err(e) => fail(&e),
    }
}

async fn goto(State(st): State<AppState>, Path(page): Path<String>) -> Response {
    let a = match auto(&st) {
        Ok(a) => a,
        Err(r) => return r,
    };
    match a.goto_page(&page, 0, now_ms()) {
        Ok(seq) => Json(json!({"ok": true, "seq": seq})).into_response(),
        Err(e) => fail(&e),
    }
}

async fn refresh(State(st): State<AppState>) -> Response {
    let a = match auto(&st) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let seq = a.emit("refresh", &Value::Null, now_ms());
    Json(json!({"ok": true, "seq": seq})).into_response()
}

// ---- loopback: webhook calls ----

/// Webhook calls on the loopback listener (mounted at `/api`, outside the editor's auth layer).
pub fn local_hook_routes(state: AppState) -> Router<AppState> {
    hook_routes().route_layer(middleware::from_fn_with_state(state, local_hook_auth))
}

async fn local_hook_auth(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let Ok(a) = auto(&st) else {
        return err(
            StatusCode::SERVICE_UNAVAILABLE,
            "automation is not available",
        );
    };
    let allowed = !a.require_key()
        || crate::server::is_authenticated(&st, req.headers())
        || bearer(req.headers()).is_some_and(|k| a.key_matches(k));
    if allowed {
        next.run(req).await
    } else {
        err(
            StatusCode::UNAUTHORIZED,
            "send the webhook key as `Authorization: Bearer <key>`",
        )
    }
}

// ---- Wi-Fi: webhook calls with the webhook key ----

/// The webhook router of the Wi-Fi listener, to be nested at `/hook`. Everything is behind the webhook key.
pub fn lan_hook_router(state: AppState) -> Router {
    hook_routes()
        .route_layer(middleware::from_fn_with_state(state.clone(), lan_hook_auth))
        .with_state(state)
}

async fn lan_hook_auth(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let Ok(a) = auto(&st) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // While switched off the paths do not exist.
    if !a.lan_enabled() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let now = Instant::now();
    if a.lan_admit(now).is_err() {
        return err(StatusCode::TOO_MANY_REQUESTS, "too many requests");
    }
    if bearer(req.headers()).is_some_and(|k| a.key_matches(k)) {
        next.run(req).await
    } else {
        a.lan_failed(now);
        err(
            StatusCode::UNAUTHORIZED,
            "send the webhook key as `Authorization: Bearer <key>`",
        )
    }
}

// ---- loopback: the editor's REST calls ----

/// Editor calls (`/api/webhooks`, `/api/inbox`, `/api/rules/*`). Mounted inside the local auth layer.
pub fn local_routes() -> Router<AppState> {
    Router::new()
        .route("/webhooks", get(webhooks_get).put(webhooks_put))
        .route("/webhooks/key", post(webhooks_key))
        .route("/inbox", get(inbox_get))
        .route("/inbox/dismiss", post(inbox_dismiss))
        .route("/inbox/clear", post(inbox_clear))
        .route("/rules/pause", post(rules_pause))
        .route("/rules/{id}/test", post(rules_test))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

async fn webhooks_get(State(st): State<AppState>) -> Response {
    match auto(&st) {
        Ok(a) => Json(a.webhook_json()).into_response(),
        Err(r) => r,
    }
}

async fn webhooks_put(State(st): State<AppState>, Json(b): Json<Value>) -> Response {
    let a = match auto(&st) {
        Ok(a) => a,
        Err(r) => return r,
    };
    a.set_webhook(
        b.get("lanEnabled").and_then(Value::as_bool),
        b.get("requireKey").and_then(Value::as_bool),
    );
    Json(a.webhook_json()).into_response()
}

/// Creates (or replaces) the webhook key and returns it once.
async fn webhooks_key(State(st): State<AppState>) -> Response {
    let a = match auto(&st) {
        Ok(a) => a,
        Err(r) => return r,
    };
    match a.rotate_key() {
        Ok(key) => Json(json!({ "key": key })).into_response(),
        Err(e) => fail(&e),
    }
}

async fn inbox_get(State(st): State<AppState>) -> Response {
    match auto(&st) {
        Ok(a) => Json(a.inbox_json()).into_response(),
        Err(r) => r,
    }
}

async fn inbox_dismiss(State(st): State<AppState>, Json(b): Json<Value>) -> Response {
    let a = match auto(&st) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let id = b.get("id").and_then(Value::as_str).unwrap_or_default();
    if a.inbox_dismiss(id) {
        ok()
    } else {
        err(StatusCode::NOT_FOUND, "unknown inbox id")
    }
}

async fn inbox_clear(State(st): State<AppState>) -> Response {
    match auto(&st) {
        Ok(a) => {
            a.inbox_clear();
            ok()
        }
        Err(r) => r,
    }
}

async fn rules_pause(State(st): State<AppState>, Json(b): Json<Value>) -> Response {
    let a = match auto(&st) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let minutes = b.get("minutes").and_then(Value::as_u64).unwrap_or(0);
    a.pause_rules(minutes, now_ms());
    ok()
}

/// The Test button: which conditions hold now. With `{"run": true}` the rule's actions also run once.
async fn rules_test(State(st): State<AppState>, Path(id): Path<String>, body: Bytes) -> Response {
    let a = match auto(&st) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let Some(report) = a.test_report(&id) else {
        return err(StatusCode::NOT_FOUND, "unknown rule");
    };
    let run = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v.get("run").and_then(Value::as_bool))
        .unwrap_or(false);
    let mut errors = Vec::new();
    if run {
        let effect = a.engine_test_effect(&id);
        if let Some(e) = effect {
            errors = runtime::run_effect(&a, &e, now_ms()).await;
        }
    }
    Json(json!({
        "wouldFire": report.would_fire,
        "conditions": report.conditions,
        "ran": run,
        "errors": errors,
    }))
    .into_response()
}

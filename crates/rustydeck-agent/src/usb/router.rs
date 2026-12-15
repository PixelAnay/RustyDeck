//! The USB listener's router: `/ws` and, when an artwork store is given, `/asset/<id>` (BLUEPRINT 8.1, 10.2). Every
//! other path is a 404, and both routes need the device key.
//!
//! The phone reaches this router through `adb reverse`, so the `Host` it sends names the phone-side port, not ours;
//! there is no Host check. Auth is the device key in the [`KEY_HEADER`] request header, set by the native shell.
//! A request with an `Origin` header comes from a web page and is refused.

use std::sync::Arc;

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Path, Request, State};
use axum::http::{header, HeaderName, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;

use super::keys::DeviceKeys;
use super::SessionHandler;
use crate::platform::AssetStore;

/// Request header that carries the device key on the WebSocket upgrade.
pub const KEY_HEADER: &str = "x-rustydeck-key";
const MAX_FRAME: usize = 256 * 1024;

#[derive(Clone)]
struct UsbState {
    keys: Arc<DeviceKeys>,
    handler: SessionHandler,
    assets: Option<Arc<AssetStore>>,
    fonts: Option<Arc<crate::fonts::Fonts>>,
}

/// Router for the USB listener: `/ws` only.
pub fn usb_router(keys: Arc<DeviceKeys>, handler: SessionHandler) -> Router {
    usb_router_with_assets(keys, handler, None)
}

/// Like [`usb_router`], and with `assets` also serves `GET /asset/<id>` (artwork for the panel on the phone).
pub fn usb_router_with_assets(
    keys: Arc<DeviceKeys>,
    handler: SessionHandler,
    assets: Option<Arc<AssetStore>>,
) -> Router {
    usb_router_full(keys, handler, assets, None)
}

/// Like [`usb_router_with_assets`], and with `fonts` also serves `GET /asset/font/<id>` (custom fonts for the panel).
pub fn usb_router_full(
    keys: Arc<DeviceKeys>,
    handler: SessionHandler,
    assets: Option<Arc<AssetStore>>,
    fonts: Option<Arc<crate::fonts::Fonts>>,
) -> Router {
    let state = UsbState {
        keys,
        handler,
        assets,
        fonts,
    };
    let mut app = Router::new().route("/ws", get(ws));
    if state.assets.is_some() {
        app = app.route("/asset/{id}", get(asset));
    }
    if state.fonts.is_some() {
        app = app.route("/asset/font/{id}", get(font));
    }
    app
        // `route_layer`: only the matched `/ws` route is guarded; unknown paths stay plain 404s.
        .route_layer(middleware::from_fn_with_state(state.clone(), require_key))
        .with_state(state)
}

async fn require_key(State(st): State<UsbState>, req: Request, next: Next) -> Response {
    let h = req.headers();
    if h.contains_key(header::ORIGIN) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let key = h
        .get(HeaderName::from_static(KEY_HEADER))
        .and_then(|v| v.to_str().ok());
    match key {
        Some(k) if st.keys.verify(k) => next.run(req).await,
        _ => StatusCode::UNAUTHORIZED.into_response(),
    }
}

async fn asset(State(st): State<UsbState>, Path(id): Path<String>) -> Response {
    match st.assets {
        Some(a) => a.response(&id),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn font(State(st): State<UsbState>, Path(id): Path<String>) -> Response {
    match st.fonts {
        Some(f) => f.response(&id),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn ws(State(st): State<UsbState>, ws: WebSocketUpgrade) -> Response {
    let handler = st.handler;
    ws.max_frame_size(MAX_FRAME)
        .on_upgrade(move |socket| handler(socket))
}

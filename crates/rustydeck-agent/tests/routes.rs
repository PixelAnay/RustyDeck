//! M5.8: the route exposure table. Every route on every listener (local, USB, Wi-Fi) is listed here with what an
//! unauthenticated request gets. Two checks keep the table honest:
//!
//! 1. `each_listener_exposes_exactly_its_routes` sends every row to the real routers and compares the status.
//! 2. `table_covers_every_route_declared_in_source` reads the router source files and fails when a route is added,
//!    removed or duplicated without updating `SOURCE_ROUTES` (and, by the rule on that list, this table).
//!
//! Adding a route to any router means: add its row(s) here, add it to `SOURCE_ROUTES`, document its auth in
//! `SECURITY.md`. Adding one to the Wi-Fi or USB router is a security decision (AGENTS.md section 7).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use rustydeck_agent::platform::AssetStore;
use rustydeck_agent::usb::{usb_router_full, DeviceKeys};
use tower::ServiceExt;

mod pairing_support;
mod usb_support;
use pairing_support::{call, rig, Rig, LAN_HOST, LOCAL_HOST};
use usb_support::echo_handler;

/// `Some(status)`: the route exists and answers an unauthenticated request with exactly that status.
/// `None`: the listener has no such route (its own 404 or 405).
type Expect = Option<u16>;

/// (method, path, local listener, USB listener, Wi-Fi listener with the browser panel on)
#[rustfmt::skip]
const TABLE: &[(&str, &str, Expect, Expect, Expect)] = &[
    // Everyone.
    ("GET",    "/healthz",                        Some(200), None,      Some(200)),
    ("GET",    "/ws",                             Some(400), Some(401), Some(401)),
    ("POST",   "/ws",                             None,      Some(401), Some(401)),
    // Pages.
    ("GET",    "/",                               Some(307), None,      Some(307)),
    ("GET",    "/panel/",                         Some(200), None,      Some(200)),
    ("GET",    "/panel/index.html",               Some(200), None,      Some(200)),
    ("GET",    "/editor/",                        None,      None,      None),
    // Artwork: local and USB (the store is empty here, so an unknown id is a 404 on local; USB checks the key first).
    // Fonts are also on Wi-Fi, behind the device token or the browser cookie.
    ("GET",    "/asset/art-00ff",                 Some(404), Some(401), Some(401)),
    ("GET",    "/asset/font/f-00ff",              Some(404), Some(401), Some(401)),
    // Pairing claim: the Wi-Fi listener only.
    ("POST",   "/pair/claim",                     None,      None,      Some(400)),
    ("GET",    "/pair/claim",                     None,      None,      None),
    // Local session.
    ("GET",    "/api/session",                    Some(200), None,      None),
    ("POST",   "/api/session",                    Some(422), None,      None),
    // Editor API: local only, every one behind the local session.
    ("GET",    "/api/diagnostics",                Some(401), None,      None),
    ("GET",    "/api/config/settings",            Some(401), None,      None),
    ("PUT",    "/api/config/settings",            Some(401), None,      None),
    ("GET",    "/api/config/layouts/default",     Some(401), None,      None),
    ("GET",    "/api/onboarding/status",          Some(401), None,      None),
    ("POST",   "/api/onboarding/install-app",     Some(401), None,      None),
    ("GET",    "/api/devices",                    Some(401), None,      None),
    ("POST",   "/api/devices/d_0123456789ab/rename", Some(401), None,   None),
    ("POST",   "/api/devices/d_0123456789ab/block",  Some(401), None,   None),
    ("POST",   "/api/devices/d_0123456789ab/revoke", Some(401), None,   None),
    ("POST",   "/api/devices/d_0123456789ab/layout", Some(401), None,   None),
    ("POST",   "/api/pairing/start",              Some(401), None,      None),
    ("GET",    "/api/pairing/status",             Some(401), None,      None),
    ("POST",   "/api/pairing/cancel",             Some(401), None,      None),
    ("GET",    "/api/wifi",                       Some(401), None,      None),
    ("POST",   "/api/wifi",                       Some(401), None,      None),
    // Wrong methods and unknown paths. On local, a wrong method under /api still meets the session check first.
    ("DELETE", "/api/devices",                    Some(401), None,      None),
    ("GET",    "/api/devices/d_0123456789ab/revoke", Some(401), None,  None),
    ("PUT",    "/api/pairing/start",              Some(401), None,      None),
    ("GET",    "/api",                            None,      None,      None),
    ("GET",    "/api/",                           None,      None,      None),
    ("GET",    "/api/anything",                   None,      None,      None),
    ("GET",    "/api/config",                     None,      None,      None),
    ("GET",    "/api/push/x",                     None,      None,      None),
    // Webhook calls (M7.1): open to local programs unless `requireKey`; on Wi-Fi they exist only after the user
    // turns them on (404 here) and then need the webhook key.
    ("POST",   "/api/push/x",                     Some(200), None,      None),
    ("POST",   "/api/notify",                     Some(400), None,      None),
    ("POST",   "/api/goto/home",                  Some(200), None,      None),
    ("POST",   "/api/refresh",                    Some(200), None,      None),
    ("POST",   "/hook/push/x",                    None,      None,      None),
    ("POST",   "/hook/notify",                    None,      None,      None),
    ("GET",    "/hook/push/x",                    None,      None,      None),
    // Editor calls for push values, inbox and rules: local session only.
    ("GET",    "/api/webhooks",                   Some(401), None,      None),
    ("PUT",    "/api/webhooks",                   Some(401), None,      None),
    ("POST",   "/api/webhooks/key",               Some(401), None,      None),
    ("GET",    "/api/inbox",                      Some(401), None,      None),
    ("POST",   "/api/inbox/dismiss",              Some(401), None,      None),
    ("POST",   "/api/inbox/clear",                Some(401), None,      None),
    ("POST",   "/api/rules/pause",                Some(401), None,      None),
    ("POST",   "/api/rules/r1/test",              Some(401), None,      None),
    ("GET",    "/app/apk",                        None,      None,      None),
    ("GET",    "/devices",                        None,      None,      None),
    ("POST",   "/pair",                           None,      None,      None),
];

/// Every `.route("..")`, `.nest("..")` and `.nest_service("..")` literal in the router source files, with how many
/// times it appears. `BTreeMap` keeps the failure output stable.
const SOURCE_ROUTES: &[(&str, &[(&str, usize)])] = &[
    (
        // Local router and Wi-Fi router. `/ws` and `/healthz` appear once for each; `/` once for each.
        "src/server.rs",
        &[
            ("/", 2),
            ("/ws", 2),
            ("/healthz", 2),
            ("/asset/{id}", 2),
            ("/asset/font/{id}", 2),
            ("/api", 1),
            ("/panel", 2),
            ("/editor", 1),
            ("/diagnostics", 1),
            ("/config/{*section}", 1),
            ("/onboarding/status", 1),
            ("/onboarding/install-app", 1),
            ("/session", 1),
            ("/pair/claim", 1),
            ("/hook", 1),
        ],
    ),
    (
        // Webhook calls (shared by local `/api` and Wi-Fi `/hook`) and the editor's calls (local `/api` only).
        "src/automation/webhook.rs",
        &[
            ("/push/{key}", 1),
            ("/notify", 1),
            ("/goto/{page}", 1),
            ("/refresh", 1),
            ("/webhooks", 1),
            ("/webhooks/key", 1),
            ("/inbox", 1),
            ("/inbox/dismiss", 1),
            ("/inbox/clear", 1),
            ("/rules/pause", 1),
            ("/rules/{id}/test", 1),
        ],
    ),
    (
        // Local `/api` only (merged into the nested router behind `require_auth`).
        "src/pairing/http.rs",
        &[
            ("/devices", 1),
            ("/devices/{id}/rename", 1),
            ("/devices/{id}/block", 1),
            ("/devices/{id}/revoke", 1),
            ("/devices/{id}/layout", 1),
            ("/pairing/start", 1),
            ("/pairing/status", 1),
            ("/pairing/cancel", 1),
            ("/wifi", 1),
        ],
    ),
    (
        "src/usb/router.rs",
        &[("/ws", 1), ("/asset/{id}", 1), ("/asset/font/{id}", 1)],
    ),
];

fn declared(source: &str) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for marker in [".route(", ".nest_service(", ".nest("] {
        let mut rest = source;
        while let Some(i) = rest.find(marker) {
            rest = &rest[i + marker.len()..];
            let lit = rest.trim_start();
            if let Some(body) = lit.strip_prefix('"') {
                if let Some(end) = body.find('"') {
                    *out.entry(body[..end].to_owned()).or_insert(0) += 1;
                }
            }
        }
    }
    out
}

#[test]
fn table_covers_every_route_declared_in_source() {
    for (file, expected) in SOURCE_ROUTES {
        let path = format!("{}/{file}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        // Test modules inside the file are not routers.
        let text = text.split("#[cfg(test)]").next().unwrap_or_default();
        let want: BTreeMap<String, usize> = expected
            .iter()
            .map(|(p, n)| ((*p).to_owned(), *n))
            .collect();
        assert_eq!(
            declared(text),
            want,
            "{file} declares routes that tests/routes.rs does not know. Update SOURCE_ROUTES and TABLE, and \
             document the route's auth in SECURITY.md."
        );
    }
}

fn usb() -> Router {
    let keys = Arc::new(DeviceKeys::new());
    assert!(keys.trust("serial", usb_support::KEY));
    let assets = Arc::new(AssetStore::default());
    let fonts = Arc::new(
        rustydeck_agent::fonts::Fonts::open(&tempfile::tempdir().unwrap().keep()).unwrap(),
    );
    usb_router_full(keys, echo_handler(), Some(assets), Some(fonts))
}

async fn status(app: &Router, method: &str, path: &str, host: &str, body: bool) -> u16 {
    let mut b = Request::builder()
        .method(Method::from_bytes(method.as_bytes()).expect("method"))
        .uri(path)
        .header("host", host);
    if body {
        b = b.header("content-type", "application/json");
    }
    let req = b
        .body(if body {
            Body::from("{}")
        } else {
            Body::empty()
        })
        .expect("req");
    app.clone()
        .oneshot(req)
        .await
        .expect("response")
        .status()
        .as_u16()
}

/// A router answering with its own 404 or 405 means the route is absent.
fn normalize(s: u16) -> Expect {
    (s != 404 && s != 405).then_some(s)
}

fn lan_with_panel(r: &Rig) {
    r.pairing
        .update_wifi(|w| w.browser_panel = true)
        .expect("browser panel on");
}

#[tokio::test]
async fn each_listener_exposes_exactly_its_routes() {
    let r = rig(false);
    lan_with_panel(&r);
    let usb = usb();
    for (method, path, local, usb_want, lan) in TABLE {
        let got = normalize(status(&r.local, method, path, LOCAL_HOST, true).await);
        // /asset/<id> on local answers 404 for an unknown id: indistinguishable from absent here, so compare it
        // through `tests/assets_http.rs` and treat 404 as "present" for this one row.
        let got = if path.starts_with("/asset/") && local.is_some() {
            Some(404)
        } else {
            got
        };
        assert_eq!(got, *local, "local {method} {path}");
        let got = normalize(status(&usb, method, path, "x", true).await);
        assert_eq!(got, *usb_want, "usb {method} {path}");
        let got = normalize(status(&r.lan, method, path, LAN_HOST, true).await);
        assert_eq!(got, *lan, "wifi {method} {path}");
    }
}

#[tokio::test]
async fn the_wifi_panel_exists_only_while_the_browser_panel_is_on() {
    let r = rig(false);
    for p in ["/", "/panel/", "/panel/index.html"] {
        assert_eq!(
            status(&r.lan, "GET", p, LAN_HOST, false).await,
            404,
            "off: {p}"
        );
    }
    lan_with_panel(&r);
    assert_eq!(status(&r.lan, "GET", "/panel/", LAN_HOST, false).await, 200);
    r.pairing.update_wifi(|w| w.browser_panel = false).unwrap();
    assert_eq!(status(&r.lan, "GET", "/panel/", LAN_HOST, false).await, 404);
}

#[tokio::test]
async fn the_wifi_listener_answers_nothing_to_a_foreign_host() {
    let r = rig(false);
    lan_with_panel(&r);
    for (method, path, ..) in TABLE {
        let s = status(&r.lan, method, path, "evil.example:47601", true).await;
        assert_eq!(s, 403, "{method} {path}");
    }
}

#[tokio::test]
async fn the_wifi_api_surface_is_independent_of_local_credentials() {
    // A valid local token on the Wi-Fi listener opens nothing.
    let r = rig(false);
    lan_with_panel(&r);
    for (method, path, local, _, lan) in TABLE {
        if local.is_some() && lan.is_none() && path.starts_with("/api") {
            let s = call(
                &r.lan,
                method,
                path,
                LAN_HOST,
                &[("authorization", "Bearer test-token")],
                None,
                "192.168.1.9",
            )
            .await
            .status;
            assert_eq!(s, StatusCode::NOT_FOUND, "wifi {method} {path}");
        }
    }
}

#[tokio::test]
async fn editor_is_local_only_when_built() {
    let r = rig(false);
    let editor = tempfile::tempdir().expect("editor");
    std::fs::write(editor.path().join("index.html"), "editor").expect("index");
    let local = rustydeck_agent::server::local_router_with_editor(
        r.state.clone(),
        r.panel.path().to_path_buf(),
        Some(editor.path().to_path_buf()),
        pairing_support::LOCAL_PORT,
    );
    assert_eq!(
        status(&local, "GET", "/editor/", LOCAL_HOST, false).await,
        200
    );
    assert_eq!(status(&local, "GET", "/", LOCAL_HOST, false).await, 307);
    lan_with_panel(&r);
    for p in ["/editor/", "/editor/index.html"] {
        assert_eq!(
            status(&r.lan, "GET", p, LAN_HOST, false).await,
            404,
            "wifi {p}"
        );
        assert_eq!(status(&usb(), "GET", p, "x", false).await, 404, "usb {p}");
    }
}

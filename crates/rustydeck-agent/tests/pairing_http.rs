//! M5.2 / M5.3 / M5.5 (agent side): pairing over the routers, without sockets.

use std::time::{Duration, Instant};

use axum::http::{header, StatusCode};
use rustydeck_agent::pairing::store::DeviceKind;
use serde_json::{json, Value};

mod pairing_support;
use pairing_support::{call, rig, LAN_HOST, LOCAL_HOST};

#[tokio::test]
async fn android_pairing_happy_path() {
    let r = rig(false);
    let (code, start) = r.start_code("android").await;
    assert_eq!(code.len(), 8);
    assert_eq!(start["code"].as_str().unwrap().len(), 9, "ABCD-EFGH");
    assert_eq!(start["expiresInSecs"], 300);
    assert_eq!(start["attempts"], 10);
    assert_eq!(start["fingerprint"], r.identity.fingerprint());
    assert_eq!(start["port"], 47601);
    assert_eq!(start["hosts"], json!(["192.168.1.5"]));
    assert_eq!(start["name"], "TEST PC");
    assert_eq!(start["url"], Value::Null);
    let cc = start["checkCode"].as_str().unwrap();
    assert_eq!(cc.len(), 9);
    assert!(r
        .identity
        .fingerprint()
        .to_uppercase()
        .starts_with(&cc.replace(' ', "")));
    let qr = start["qr"].as_str().unwrap();
    assert_eq!(qr, start["link"]);
    assert!(
        qr.starts_with("rustydeck://pair?v=1&name=TEST%20PC&fp="),
        "{qr}"
    );
    assert!(
        qr.ends_with(&format!("&port=47601&hosts=192.168.1.5&code={code}")),
        "{qr}"
    );

    let st = r.api("GET", "/api/pairing/status", None).await.body;
    assert_eq!(st["active"], true);
    assert_eq!(st["attemptsLeft"], 10);

    let c = r
        .lan_call(
            "POST",
            "/pair/claim",
            &[],
            Some(&json!({"code": code.to_lowercase(), "deviceName": "Pixel 7", "publicInfo": {"model": "Pixel 7", "junk": "x"}})),
            "192.168.1.20",
        )
        .await;
    assert_eq!(c.status, StatusCode::OK, "{}", c.text);
    let token = c.body["token"].as_str().unwrap().to_owned();
    assert_eq!(token.len(), 64);
    assert_eq!(c.body["pin"], r.identity.fingerprint());
    assert_eq!(c.body["port"], 47601);
    assert_eq!(c.body["name"], "TEST PC");
    assert_eq!(c.headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
    let id = c.body["deviceId"].as_str().unwrap().to_owned();

    // The device is listed, without any secret.
    let list = r.api("GET", "/api/devices", None).await;
    assert_eq!(list.body.as_array().unwrap().len(), 1);
    let d = &list.body[0];
    assert_eq!(
        (d["id"].as_str().unwrap(), d["name"].as_str().unwrap()),
        (id.as_str(), "Pixel 7")
    );
    assert_eq!(
        (&d["kind"], &d["blocked"], &d["online"]),
        (&json!("android"), &json!(false), &json!(false))
    );
    assert_eq!(d["info"], json!({"model": "Pixel 7"}));
    assert!(!list.text.contains(&token) && !list.text.contains("hash"));
    let on_disk = std::fs::read_to_string(r.dir.path().join("devices.toml")).unwrap();
    assert!(!on_disk.contains(&token), "only the hash is stored");

    // The hub topic carries the same list.
    let (_, topic) = r.hub.snapshot("devices.paired").expect("topic");
    assert_eq!(topic, list.body);

    // Single use, and the status says who paired.
    let again = r.claim(&code, "Other", "android", "192.168.1.22").await;
    assert_eq!(again.status, StatusCode::FORBIDDEN);
    assert_eq!(again.body["error"]["code"], "invalid_code");
    let st = r.api("GET", "/api/pairing/status", None).await.body;
    assert_eq!(st["active"], false);
    assert_eq!(
        st["result"],
        json!({"state": "claimed", "deviceId": id, "name": "Pixel 7"})
    );
}

#[tokio::test]
async fn wrong_expired_and_malformed_claims_are_refused() {
    let r = rig(false);
    let (code, _) = r.start_code("android").await;
    let wrong = r.claim("AAAAAAAA", "x", "android", "192.168.1.30").await;
    assert_eq!(
        (wrong.status, wrong.body["error"]["code"].clone()),
        (StatusCode::FORBIDDEN, json!("invalid_code"))
    );
    assert_eq!(
        r.api("GET", "/api/pairing/status", None).await.body["attemptsLeft"],
        9
    );
    for body in [
        json!({}),
        json!({"code": code}),
        json!({"code": 5, "deviceName": "x"}),
    ] {
        let b = r
            .lan_call("POST", "/pair/claim", &[], Some(&body), "192.168.1.31")
            .await;
        assert_eq!(b.status, StatusCode::BAD_REQUEST, "{body}");
    }
    let bad_name = r.claim(&code, "bad\nname", "android", "192.168.1.31").await;
    assert_eq!(bad_name.status, StatusCode::BAD_REQUEST);
    let bad_kind = r.claim(&code, "x", "toaster", "192.168.1.31").await;
    assert_eq!(bad_kind.status, StatusCode::BAD_REQUEST);
    // A bad request does not use the code up.
    assert_eq!(
        r.claim(&code, "ok", "android", "192.168.1.31").await.status,
        StatusCode::OK
    );

    // Expired: start a code 10 minutes in the past.
    let past = Instant::now()
        .checked_sub(Duration::from_secs(600))
        .expect("clock");
    r.pairing.start(DeviceKind::Android, past).expect("start");
    let code = r.pairing.status(Instant::now())["code"].clone();
    assert_eq!(code, Value::Null, "an expired code is not shown");
    let old = r.claim("AAAAAAAA", "x", "android", "192.168.1.32").await;
    assert_eq!(
        (old.status, old.body["error"]["code"].clone()),
        (StatusCode::GONE, json!("expired"))
    );
    let st = r.api("GET", "/api/pairing/status", None).await.body;
    assert_eq!(
        (&st["active"], &st["expired"]),
        (&json!(false), &json!(true))
    );
}

#[tokio::test]
async fn claim_without_any_code_is_refused() {
    let r = rig(false);
    let c = r.claim("ABCDEFGH", "x", "android", "192.168.1.40").await;
    assert_eq!(c.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_address_is_locked_out_after_repeated_wrong_codes() {
    let r = rig(false);
    let (code, _) = r.start_code("android").await;
    for _ in 0..5 {
        let w = r.claim("AAAAAAAA", "x", "android", "192.168.1.50").await;
        assert_eq!(w.status, StatusCode::FORBIDDEN);
    }
    let locked = r.claim(&code, "x", "android", "192.168.1.50").await;
    assert_eq!(
        locked.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        locked.text
    );
    assert_eq!(locked.body["error"]["code"], "locked");
    let wait: u64 = locked
        .headers
        .get(header::RETRY_AFTER)
        .unwrap()
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(wait > 0 && wait <= 600);
    // Another address still can pair.
    assert_eq!(
        r.claim(&code, "x", "android", "192.168.1.51").await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn a_code_dies_after_ten_wrong_guesses_across_addresses() {
    let r = rig(false);
    let (code, _) = r.start_code("android").await;
    for i in 0..10 {
        let ip = format!("192.168.2.{}", 10 + i / 2);
        assert_eq!(
            r.claim("AAAAAAAA", "x", "android", &ip).await.status,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        r.claim(&code, "x", "android", "192.168.2.99").await.status,
        StatusCode::FORBIDDEN
    );
    let st = r.api("GET", "/api/pairing/status", None).await.body;
    assert_eq!(st["result"], json!({"state": "tooManyAttempts"}));
}

#[tokio::test]
async fn cancel_ends_the_session() {
    let r = rig(false);
    let (code, _) = r.start_code("android").await;
    let st = r.api("POST", "/api/pairing/cancel", None).await;
    assert_eq!(st.body["active"], false);
    assert_eq!(st.body["result"], json!({"state": "cancelled"}));
    assert_eq!(
        r.claim(&code, "x", "android", "192.168.1.60").await.status,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn browser_pairing_sets_a_strict_cookie_and_keeps_the_token_out_of_the_body() {
    let r = rig(false);
    let (code, start) = r.start_code("browser").await;
    assert_eq!(start["url"], "https://192.168.1.5:47601/panel/");
    // An Android claim cannot use a browser code.
    assert_eq!(
        r.claim(&code, "x", "android", "192.168.1.70").await.status,
        StatusCode::FORBIDDEN
    );
    let c = r
        .claim(&code, "Laptop browser", "browser", "192.168.1.70")
        .await;
    assert_eq!(c.status, StatusCode::OK, "{}", c.text);
    let cookie = c.headers.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    for part in [
        "__Host-rd-browser=",
        "HttpOnly",
        "Secure",
        "SameSite=Strict",
        "Path=/",
    ] {
        assert!(cookie.contains(part), "{part} in {cookie}");
    }
    assert!(!cookie.contains("Domain"));
    let value = cookie
        .strip_prefix("__Host-rd-browser=")
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    assert_eq!(value.len(), 64);
    assert!(!c.text.contains(value), "the token is only in the cookie");
    assert!(c.body.get("token").is_none() && c.body.get("pin").is_none());
    assert_eq!(c.body["kind"], "browser");
}

#[tokio::test]
async fn the_lan_listener_has_no_api_and_checks_host_and_origin() {
    let r = rig(false);
    for p in [
        "/api/devices",
        "/api/pairing/start",
        "/api/wifi",
        "/api/session",
        "/api/diagnostics",
    ] {
        for m in ["GET", "POST"] {
            let s = r
                .lan_call(
                    m,
                    p,
                    &[("authorization", "Bearer test-token")],
                    None,
                    "192.168.1.5",
                )
                .await
                .status;
            assert_eq!(s, StatusCode::NOT_FOUND, "{m} {p}");
        }
    }
    let evil = call(
        &r.lan,
        "GET",
        "/healthz",
        "evil.example:47601",
        &[],
        None,
        "192.168.1.9",
    )
    .await;
    assert_eq!(evil.status, StatusCode::FORBIDDEN, "DNS rebinding");
    let wrong_port = call(
        &r.lan,
        "GET",
        "/healthz",
        "192.168.1.5:47600",
        &[],
        None,
        "192.168.1.9",
    )
    .await;
    assert_eq!(wrong_port.status, StatusCode::FORBIDDEN);
    let other_ip = call(
        &r.lan,
        "GET",
        "/healthz",
        "10.9.9.9:47601",
        &[],
        None,
        "192.168.1.9",
    )
    .await;
    assert_eq!(other_ip.status, StatusCode::FORBIDDEN);
    let ok = call(
        &r.lan,
        "GET",
        "/healthz",
        LAN_HOST,
        &[],
        None,
        "192.168.1.9",
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK);
    assert_eq!(ok.headers.get("x-content-type-options").unwrap(), "nosniff");
    // A cross-site page cannot post a claim.
    let (code, _) = r.start_code("android").await;
    let cross = r
        .lan_call(
            "POST",
            "/pair/claim",
            &[("origin", "https://evil.example")],
            Some(&json!({"code": code, "deviceName": "x"})),
            "192.168.1.9",
        )
        .await;
    assert_eq!(cross.status, StatusCode::FORBIDDEN);
    // Bodies are bounded.
    let big = json!({"code": code, "deviceName": "x".repeat(10_000)});
    let r2 = r
        .lan_call("POST", "/pair/claim", &[], Some(&big), "192.168.1.9")
        .await;
    assert_eq!(r2.status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn the_device_api_needs_the_local_session() {
    let r = rig(false);
    for (m, p) in [
        ("GET", "/api/devices"),
        ("POST", "/api/devices/d_000000000000/revoke"),
        ("POST", "/api/pairing/start"),
        ("GET", "/api/pairing/status"),
        ("GET", "/api/wifi"),
    ] {
        let s = call(&r.local, m, p, LOCAL_HOST, &[], None, "127.0.0.1")
            .await
            .status;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{m} {p}");
    }
    // Wrong Host is refused before anything else (rebinding).
    let s = call(
        &r.local,
        "GET",
        "/api/devices",
        "evil.example:47600",
        &[("authorization", "Bearer test-token")],
        None,
        "127.0.0.1",
    )
    .await;
    assert_eq!(s.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn rename_block_layout_and_revoke() {
    let r = rig(false);
    let (id, token) = r.pair_android("Phone").await;
    let path = |a: &str| format!("/api/devices/{id}/{a}");

    let d = r
        .api(
            "POST",
            &path("rename"),
            Some(&json!({"name": "  Kitchen tablet "})),
        )
        .await;
    assert_eq!(
        (d.status, d.body["name"].clone()),
        (StatusCode::OK, json!("Kitchen tablet"))
    );
    for bad in [
        json!({"name": ""}),
        json!({"name": "x".repeat(41)}),
        json!({"nope": 1}),
    ] {
        assert_eq!(
            r.api("POST", &path("rename"), Some(&bad)).await.status,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }

    let d = r
        .api(
            "POST",
            &path("layout"),
            Some(&json!({"profile": "kitchen-tablet"})),
        )
        .await;
    assert_eq!(d.body["layoutProfile"], "kitchen-tablet");
    assert_eq!(
        r.api("POST", &path("layout"), Some(&json!({"profile": "../etc"})))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        r.api("POST", &path("layout"), Some(&json!({"profile": null})))
            .await
            .body["layoutProfile"],
        Value::Null
    );

    let d = r.api("POST", &path("block"), None).await;
    assert_eq!(d.body["blocked"], true);
    assert!(
        r.pairing.authenticate(&token).is_none(),
        "a blocked token fails at once"
    );
    let d = r
        .api("POST", &path("block"), Some(&json!({"blocked": false})))
        .await;
    assert_eq!(d.body["blocked"], false);
    assert!(r.pairing.authenticate(&token).is_some());

    // The change shows up on the hub topic.
    let (_, topic) = r.hub.snapshot("devices.paired").expect("topic");
    assert_eq!(topic[0]["name"], "Kitchen tablet");

    assert_eq!(
        r.api("POST", &path("revoke"), None).await.status,
        StatusCode::NO_CONTENT
    );
    assert!(
        r.pairing.authenticate(&token).is_none(),
        "a revoked token fails at once"
    );
    assert_eq!(
        r.api("POST", &path("revoke"), None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(r.api("GET", "/api/devices", None).await.body, json!([]));
    for p in [
        "/api/devices/nope/revoke",
        "/api/devices/d_zz/revoke",
        "/api/devices/d_0123456789ab/rename",
    ] {
        let s = r.api("POST", p, Some(&json!({"name": "x"}))).await.status;
        assert_eq!(s, StatusCode::NOT_FOUND, "{p}");
    }
}

#[tokio::test]
async fn pairing_start_rejects_unknown_kinds_and_unavailable_state_answers_503() {
    let r = rig(false);
    let s = r
        .api(
            "POST",
            "/api/pairing/start",
            Some(&json!({"kind": "toaster"})),
        )
        .await;
    assert_eq!(s.status, StatusCode::BAD_REQUEST);
    let w = r.api("GET", "/api/wifi", None).await;
    assert_eq!(
        w.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "no wifi service in this rig"
    );
}

#[tokio::test]
async fn the_device_list_survives_a_restart() {
    let r = rig(false);
    let (_, token) = r.pair_android("Phone").await;
    let again = rustydeck_agent::pairing::store::DeviceStore::open(r.dir.path()).unwrap();
    assert!(again.authenticate(&token).is_some());
}

#[tokio::test]
async fn wifi_api_turns_the_listener_on_and_off_and_start_does_it_too() {
    let r = rig(true);
    let w = r.api("GET", "/api/wifi", None).await;
    assert_eq!(
        (&w.body["running"], &w.body["enabled"]),
        (&json!(false), &json!(false))
    );
    let on = r
        .api(
            "POST",
            "/api/wifi",
            Some(&json!({"enabled": true, "browserPanel": true, "allowedHosts": ["deck.example"]})),
        )
        .await;
    assert_eq!(on.status, StatusCode::OK, "{}", on.text);
    assert_eq!(on.body["running"], true);
    assert_eq!(on.body["browserPanel"], true);
    assert_eq!(on.body["allowedHosts"], json!(["deck.example"]));
    assert_ne!(on.body["port"], 0);
    assert_eq!(on.body["fingerprint"], r.identity.fingerprint());
    let bad = r
        .api(
            "POST",
            "/api/wifi",
            Some(&json!({"allowedHosts": ["bad host/"]})),
        )
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    let off = r
        .api("POST", "/api/wifi", Some(&json!({"enabled": false})))
        .await;
    assert_eq!(
        (&off.body["running"], &off.body["enabled"]),
        (&json!(false), &json!(false))
    );

    // Starting a pairing turns it on again, with no restart.
    let (_, start) = r.start_code("android").await;
    assert_eq!(r.api("GET", "/api/wifi", None).await.body["running"], true);
    assert_eq!(start["port"], r.wifi.port());
    let _ = r
        .api("POST", "/api/wifi", Some(&json!({"enabled": false})))
        .await;
}

#[test]
fn the_devices_file_is_not_a_config_section() {
    // `devices.toml` holds token hashes; the editor reaches devices only through `/api/devices`.
    assert!(rustydeck_agent::config_api::Section::parse("devices").is_err());
    assert!(rustydeck_agent::config_api::Section::parse("settings").is_ok());
}

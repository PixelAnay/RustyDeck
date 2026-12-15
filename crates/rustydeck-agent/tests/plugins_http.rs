//! `/api/plugins/*`, the approval hook and the approval actions, through the local router.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use rustydeck_agent::actions::{ActionError, Actions, Caller, StubExecutor};
use rustydeck_agent::auth::LocalAuth;
use rustydeck_agent::hub::Hub;
use rustydeck_agent::logging::LogRing;
use rustydeck_agent::plugins_api::{self, Cell, PluginExecutor};
use rustydeck_agent::server::{self, AppState};
use rustydeck_agent::supervisor::Supervisor;
use serde_json::{json, Value};
use tower::ServiceExt;

const PORT: u16 = 47690;

fn plugin_src(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("plugins")
        .join(name)
}

struct Rig {
    app: Router,
    hub: Arc<Hub>,
    actions: Arc<Actions>,
    _dir: tempfile::TempDir,
    _handle: plugins_api::PluginsHandle,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let hub = Arc::new(Hub::new());
    let sup = Supervisor::new();
    let cell = Cell::default();
    let actions = Arc::new(Actions::new(Arc::new(PluginExecutor::new(
        Arc::new(StubExecutor),
        cell.clone(),
    ))));
    let handle = plugins_api::start(
        &cell,
        dir.path(),
        hub.clone(),
        actions.clone(),
        &sup,
        PORT,
        None,
    )
    .unwrap();
    let state = AppState::new(
        hub.clone(),
        sup,
        Arc::new(LocalAuth::with_token("t".into())),
        LogRing::default(),
    )
    .with_actions(actions.clone())
    .with_plugins(handle.manager.clone());
    let app = server::local_router(state, dir.path().to_path_buf(), PORT);
    Rig {
        app,
        hub,
        actions,
        _dir: dir,
        _handle: handle,
    }
}

async fn call(app: &Router, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, format!("127.0.0.1:{PORT}"))
        .header(header::AUTHORIZATION, "Bearer t");
    let body = match body {
        Some(v) => {
            b = b.header(header::CONTENT_TYPE, "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let res = app.clone().oneshot(b.body(body).unwrap()).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn until(mut f: impl FnMut() -> bool) -> bool {
    for _ in 0..400 {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    false
}

fn pending(hub: &Hub) -> Vec<Value> {
    hub.snapshot("approvals")
        .and_then(|(_, v)| v["pending"].as_array().cloned())
        .unwrap_or_default()
}

#[tokio::test]
async fn install_review_enable_and_disable_over_http() {
    let r = rig();
    let (s, v) = call(&r.app, "GET", "/api/plugins", None).await;
    assert_eq!(
        (s, v["plugins"].as_array().unwrap().len()),
        (StatusCode::OK, 0)
    );

    let (s, v) = call(
        &r.app,
        "POST",
        "/api/plugins/install",
        Some(json!({"path": plugin_src("ai-codex")})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["review"]["runsCode"], true);
    assert_eq!(v["review"]["enabled"], false);
    let hash = v["review"]["hash"].as_str().unwrap().to_string();

    let (s, _) = call(
        &r.app,
        "POST",
        "/api/plugins/ai-codex/enable",
        Some(json!({"hash": "wrong"})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, v) = call(
        &r.app,
        "POST",
        "/api/plugins/ai-codex/enable",
        Some(json!({"hash": hash})),
    )
    .await;
    assert_eq!((s, v["enabled"].clone()), (StatusCode::OK, json!(true)));
    assert!(until(|| r.hub.snapshot("approvals").is_some()).await);

    let (_, v) = call(&r.app, "GET", "/api/plugins/ai-codex", None).await;
    assert!(until(|| true).await);
    assert_eq!(v["review"]["approved"], true);

    // secrets only for declared secret settings; values never come back
    let (s, _) = call(
        &r.app,
        "PUT",
        "/api/plugins/ai-codex/secrets/codexDir",
        Some(json!({"value": "x"})),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, v) = call(
        &r.app,
        "PUT",
        "/api/plugins/ai-codex/settings",
        Some(json!({"settings": {"codexDir": "C:/x"}})),
    )
    .await;
    assert_eq!(
        (s, v["settings"]["codexDir"].clone()),
        (StatusCode::OK, json!("C:/x"))
    );

    let (s, _) = call(&r.app, "POST", "/api/plugins/ai-codex/disable", None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, v) = call(&r.app, "GET", "/api/plugins/ai-codex", None).await;
    assert_eq!(v["review"]["enabled"], false);
    let (s, _) = call(&r.app, "DELETE", "/api/plugins/ai-codex", None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = call(&r.app, "GET", "/api/plugins/ai-codex", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn routes_need_auth() {
    let r = rig();
    let res = r
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/plugins")
                .header(header::HOST, format!("127.0.0.1:{PORT}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

async fn enable_claude(r: &Rig) {
    let (_, v) = call(
        &r.app,
        "POST",
        "/api/plugins/install",
        Some(json!({"path": plugin_src("ai-claude-code")})),
    )
    .await;
    let hash = v["review"]["hash"].as_str().unwrap().to_string();
    let (s, _) = call(
        &r.app,
        "POST",
        "/api/plugins/ai-claude-code/enable",
        Some(json!({"hash": hash})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    for _ in 0..200 {
        let (_, v) = call(&r.app, "GET", "/api/plugins", None).await;
        if v["running"].as_array().is_some_and(|a| !a.is_empty()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("plugin never started");
}

fn caller() -> Caller {
    Caller {
        session: 1,
        trusted: true,
        dangerous: true,
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn hook_waits_for_the_panel_and_high_risk_needs_a_hold() {
    let r = rig();
    enable_claude(&r).await;
    // a panel is connected
    let _panel = r.hub.open_session();

    // a normal request is allowed with the plain answer action
    let app = r.app.clone();
    let hook = tokio::spawn(async move {
        call(
            &app,
            "POST",
            "/api/hooks/ai-claude-code/permission",
            Some(json!({"tool": "Bash", "input": {"command": "ls"}})),
        )
        .await
    });
    assert!(until(|| pending(&r.hub).len() == 1).await);
    let card = pending(&r.hub)[0].clone();
    assert_eq!(card["risk"], "normal");
    assert!(
        card.get("detail").is_none(),
        "prompt text is off by default"
    );
    let id = card["id"].as_str().unwrap().to_string();
    r.actions
        .invoke(
            caller(),
            "approval.answer",
            &json!({"id": id, "decision": "allow"}),
            Instant::now(),
        )
        .await
        .unwrap();
    let (s, v) = hook.await.unwrap();
    assert_eq!((s, v["decision"].clone()), (StatusCode::OK, json!("allow")));
    assert!(until(|| pending(&r.hub).is_empty()).await);

    // a high-risk request: the plain action refuses to allow, a hold on the dangerous id allows
    let app = r.app.clone();
    let hook = tokio::spawn(async move {
        call(
            &app,
            "POST",
            "/api/hooks/ai-claude-code/permission",
            Some(json!({"tool": "Bash", "input": {"command": "rm -rf build"}})),
        )
        .await
    });
    assert!(until(|| pending(&r.hub).len() == 1).await);
    let card = pending(&r.hub)[0].clone();
    assert_eq!(
        (card["risk"].clone(), card["holdRequired"].clone()),
        (json!("high"), json!(true))
    );
    let id = card["id"].as_str().unwrap().to_string();
    let allow = json!({"id": id, "decision": "allow"});
    let e = r
        .actions
        .invoke(caller(), "approval.answer", &allow, Instant::now())
        .await
        .unwrap_err();
    assert_eq!(e, ActionError::HoldRequired);
    // answerHigh without a nonce is refused too
    let e = r
        .actions
        .invoke(caller(), "approval.answerHigh", &allow, Instant::now())
        .await
        .unwrap_err();
    assert_eq!(e, ActionError::HoldRequired);
    let begin = r
        .actions
        .invoke(
            caller(),
            "hold.begin",
            &json!({"action": "approval.answerHigh"}),
            Instant::now(),
        )
        .await
        .unwrap()
        .unwrap();
    let nonce = begin["nonce"].as_str().unwrap().to_string();
    let later = Instant::now() + Duration::from_millis(700);
    let args = json!({"id": id, "decision": "allow", "nonce": nonce});
    r.actions
        .invoke(caller(), "approval.answerHigh", &args, later)
        .await
        .unwrap();
    let (_, v) = hook.await.unwrap();
    assert_eq!(v["decision"], "allow");

    // a browser panel (not dangerous) cannot allow a high-risk request
    let app = r.app.clone();
    let hook = tokio::spawn(async move {
        call(
            &app,
            "POST",
            "/api/hooks/ai-claude-code/permission",
            Some(json!({"tool": "Bash", "input": {"command": "git push --force"}})),
        )
        .await
    });
    assert!(until(|| pending(&r.hub).len() == 1).await);
    let id = pending(&r.hub)[0]["id"].as_str().unwrap().to_string();
    let browser = Caller {
        session: 2,
        trusted: true,
        dangerous: false,
    };
    let e = r
        .actions
        .invoke(
            browser,
            "hold.begin",
            &json!({"action": "approval.answerHigh"}),
            Instant::now(),
        )
        .await
        .unwrap_err();
    assert!(matches!(e, ActionError::NotAllowed(_)));
    // but it can deny
    r.actions
        .invoke(
            browser,
            "approval.answer",
            &json!({"id": id, "decision": "deny"}),
            Instant::now(),
        )
        .await
        .unwrap();
    let (_, v) = hook.await.unwrap();
    assert_eq!(v["decision"], "deny");
}

#[tokio::test]
async fn no_panel_answers_ask_and_disabled_plugin_is_refused() {
    let r = rig();
    let (s, _) = call(
        &r.app,
        "POST",
        "/api/hooks/ai-claude-code/permission",
        Some(json!({"tool": "Bash"})),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a refusal is not a lost session (403)"
    );
    enable_claude(&r).await;
    let (s, v) = call(
        &r.app,
        "POST",
        "/api/hooks/ai-claude-code/permission",
        Some(json!({"tool": "Bash", "input": {}})),
    )
    .await;
    assert_eq!((s, v["decision"].clone()), (StatusCode::OK, json!("ask")));
}

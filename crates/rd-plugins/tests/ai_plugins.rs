//! End to end: the real `rd-ai-provider` helper behind the plugin manager, with fixture data.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rd_plugins::bus::{MemoryBus, MemorySecrets};
use rd_plugins::declarative::UreqClient;
use rd_plugins::manager::{HostInfo, PluginManager};
use rd_plugins::store::PluginStore;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

const SESSION: &str = include_str!("fixtures/claude-session.jsonl");

fn plugin_src(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("plugins")
        .join(name)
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

#[tokio::test]
async fn claude_plugin_publishes_sessions_runs_actions_and_stops_when_idle() {
    let t = tempfile::tempdir().unwrap();
    let claude = t.path().join("claude");
    let proj = claude.join("projects").join("-code-x");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join("s.jsonl"), SESSION).unwrap();

    let store = Arc::new(PluginStore::open(&t.path().join("plugins")).unwrap());
    let o = store.install_folder(&plugin_src("ai-claude-code")).unwrap();
    assert!(o.review.runs_code && !o.review.enabled);
    store.enable("ai-claude-code", &o.review.hash).unwrap();
    store
        .put_settings(
            "ai-claude-code",
            &[("claudeDir".to_string(), json!(claude.to_string_lossy()))]
                .into_iter()
                .collect(),
        )
        .unwrap();

    let bin = PathBuf::from(env!("CARGO_BIN_EXE_rd-ai-provider"));
    let bus = Arc::new(MemoryBus::default());
    let mgr = PluginManager::new(
        store,
        bus.clone(),
        Arc::new(MemorySecrets::default()),
        Arc::new(UreqClient),
        HostInfo {
            port: 47691,
            config_dir: t.path().to_path_buf(),
            token_file: t.path().join("local-token"),
            exe_dir: bin.parent().map(Path::to_path_buf),
        },
    )
    .with_grace(Duration::from_millis(200));
    let cancel = CancellationToken::new();
    let run = tokio::spawn(mgr.clone().run(cancel.clone()));
    assert!(until(|| !mgr.running_ids().is_empty()).await);

    // nobody watches yet: the helper is not started, so no value exists
    assert!(bus.value("plugin.ai-claude-code.sessions").is_none());

    bus.set_demand(
        "plugin.ai-claude-code.sessions",
        Some(Duration::from_secs(2)),
    );
    assert!(
        until(|| bus.value("plugin.ai-claude-code.sessions").is_some()).await,
        "sessions were never published"
    );
    let v = bus.value("plugin.ai-claude-code.sessions").unwrap();
    assert_eq!(v["provider"], "claude-code");
    assert_eq!(v["sessions"][0]["project"], "rustydeck");

    // actions go through the same process; settings reached it (claudeDir)
    let st: Value = mgr
        .act("ai-claude-code", "hookStatus", json!({}))
        .await
        .unwrap();
    assert_eq!(st["installed"], false);
    let st = mgr
        .act("ai-claude-code", "installHook", json!({}))
        .await
        .unwrap();
    assert_eq!(st["installed"], true);
    let text = std::fs::read_to_string(claude.join("settings.json")).unwrap();
    assert!(text.contains("--rustydeck-hook") && text.contains("--port 47691"));
    let st = mgr
        .act("ai-claude-code", "uninstallHook", json!({}))
        .await
        .unwrap();
    assert_eq!(st["installed"], false);
    assert!(mgr.act("ai-claude-code", "nope", json!({})).await.is_err());

    // demand ends and the grace period passes: the helper stops; a later action starts it again
    bus.set_demand("plugin.ai-claude-code.sessions", None);
    tokio::time::sleep(Duration::from_millis(900)).await;
    let st = mgr
        .act("ai-claude-code", "hookStatus", json!({}))
        .await
        .unwrap();
    assert_eq!(st["supported"], true);

    cancel.cancel();
    run.await.unwrap();
}

#[tokio::test]
async fn codex_plugin_installs_and_lists_its_topics() {
    let t = tempfile::tempdir().unwrap();
    let store = PluginStore::open(&t.path().join("plugins")).unwrap();
    let o = store.install_folder(&plugin_src("ai-codex")).unwrap();
    assert_eq!(
        o.review.topics,
        vec!["plugin.ai-codex.sessions", "plugin.ai-codex.quota"]
    );
    assert_eq!(o.review.actions.len(), 1);
}

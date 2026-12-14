//! The SDK stubs under `plugins/sdk` and `plugins/example-hello`, run for real.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rd_plugins::bus::{MemoryBus, MemorySecrets};
use rd_plugins::declarative::UreqClient;
use rd_plugins::manager::{HostInfo, PluginManager};
use rd_plugins::process::{ProcessHost, Spawn};
use rd_plugins::store::PluginStore;
use serde_json::json;
use tokio_util::sync::CancellationToken;

// The Rust SDK compiles as a module of any crate that has serde_json.
#[allow(dead_code, clippy::pedantic)]
#[path = "../../../plugins/sdk/rust/rustydeck_plugin.rs"]
mod rust_sdk;

fn plugins_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("plugins")
}

fn which(names: &[&str]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for n in names {
            let p = dir.join(n);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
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

async fn exercise(program: &Path, args: &[String]) {
    let bus = Arc::new(MemoryBus::default());
    let cwd = std::env::temp_dir();
    let host = ProcessHost::start(
        Spawn {
            plugin_id: "sdk-test",
            program,
            args,
            cwd: &cwd,
            topics: ["state".to_string()].into(),
            init: json!({"api": 1, "settings": {"k": "v"}, "secrets": {}, "locale": "en"}),
        },
        bus.clone(),
    )
    .await
    .unwrap();
    host.demand("state", Some(2000)).await;
    assert!(
        until(|| bus.value("plugin.sdk-test.state").is_some()).await,
        "nothing published"
    );
    assert_eq!(
        bus.value("plugin.sdk-test.state").unwrap()["settings"]["k"],
        "v"
    );
    let r = host.act("echo", json!({"a": 1})).await.unwrap();
    assert_eq!(r["echo"]["a"], 1);
    let e = host.act("boom", json!({})).await.unwrap_err().to_string();
    assert!(e.contains("bad"), "{e}");
    host.shutdown().await;
    assert!(!host.is_alive());
}

#[tokio::test]
async fn python_sdk_roundtrip() {
    let Some(py) = which(&["python.exe", "python", "python3"]) else {
        eprintln!("python not found; skipped");
        return;
    };
    let d = tempfile::tempdir().unwrap();
    let sdk = plugins_dir().join("sdk").join("python");
    let script = d.path().join("p.py");
    std::fs::write(
        &script,
        format!(
            r#"import sys
sys.path.insert(0, r"{}")
from rustydeck_plugin import Plugin
p = Plugin()

@p.on_demand
def d(topic, every):
    if every is not None:
        p.publish(topic, {{"settings": p.settings}})

@p.on_act
def a(action, args):
    if action == "boom":
        raise RuntimeError("bad")
    return {{"echo": args}}

p.run()
"#,
            sdk.display()
        ),
    )
    .unwrap();
    exercise(&py, &[script.to_string_lossy().into_owned()]).await;
}

#[tokio::test]
async fn node_sdk_roundtrip() {
    let Some(node) = which(&["node.exe", "node"]) else {
        eprintln!("node not found; skipped");
        return;
    };
    let d = tempfile::tempdir().unwrap();
    let sdk = plugins_dir()
        .join("sdk")
        .join("node")
        .join("rustydeck-plugin.js");
    let script = d.path().join("p.js");
    std::fs::write(
        &script,
        format!(
            r"const {{ Plugin }} = require({:?});
const p = new Plugin();
p.onDemand((topic, every) => {{ if (every !== null) p.publish(topic, {{ settings: p.settings }}); }});
p.onAct(async (action, args) => {{ if (action === 'boom') throw new Error('bad'); return {{ echo: args }}; }});
p.run();
",
            sdk.to_string_lossy()
        ),
    )
    .unwrap();
    exercise(&node, &[script.to_string_lossy().into_owned()]).await;
}

#[cfg(windows)]
#[tokio::test]
async fn example_hello_publishes_a_greeting() {
    let t = tempfile::tempdir().unwrap();
    let store = Arc::new(PluginStore::open(&t.path().join("plugins")).unwrap());
    let o = store
        .install_folder(&plugins_dir().join("example-hello"))
        .unwrap();
    store.enable("example-hello", &o.review.hash).unwrap();
    let bus = Arc::new(MemoryBus::default());
    let mgr = PluginManager::new(
        store,
        bus.clone(),
        Arc::new(MemorySecrets::default()),
        Arc::new(UreqClient),
        HostInfo::default(),
    )
    .with_grace(Duration::from_millis(100));
    let cancel = CancellationToken::new();
    let run = tokio::spawn(mgr.clone().run(cancel.clone()));
    assert!(until(|| !mgr.running_ids().is_empty()).await);
    bus.set_demand(
        "plugin.example-hello.greeting",
        Some(Duration::from_secs(10)),
    );
    assert!(
        until(|| bus.value("plugin.example-hello.greeting").is_some()).await,
        "no greeting"
    );
    assert_eq!(
        bus.value("plugin.example-hello.greeting").unwrap()["from"],
        "example-hello"
    );
    cancel.cancel();
    run.await.unwrap();
}

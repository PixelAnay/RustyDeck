//! Data sources and their wiring. Real system sources live in `system`, simulated ones in `demo`.

pub mod demo;
pub mod system;

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use crate::demand;
use crate::hub::Hub;
use crate::source::Source;
use crate::supervisor::{Supervisor, TaskHandle};

pub fn default_layout() -> serde_json::Value {
    json!({
        "version": 1,
        "pages": [{
            "id": "home",
            "title": "Home",
            "widgets": [
                {"id": "clock", "type": "clock", "x": 0, "y": 0, "w": 2, "h": 1},
                {"id": "cpu", "type": "metric", "topic": "sys.cpu", "label": "CPU", "x": 2, "y": 0, "w": 2, "h": 1},
                {"id": "mem", "type": "metric", "topic": "sys.mem", "label": "Memory", "x": 4, "y": 0, "w": 2, "h": 1},
                {"id": "net", "type": "net", "topic": "sys.net", "label": "Network", "x": 0, "y": 1, "w": 3, "h": 1},
                {"id": "act", "type": "action-grid", "x": 3, "y": 1, "w": 3, "h": 1,
                 "actions": [{"id": "media.playPause", "label": "Play/Pause"}, {"id": "media.next", "label": "Next"}]}
            ]
        }]
    })
}

/// Topics that exist in every mode and change only on user action.
pub fn publish_core(hub: &Arc<Hub>, demo: bool) {
    hub.publish("layout", default_layout());
    hub.publish(
        "settings.public",
        json!({"units": "metric", "clock24h": true, "language": "en"}),
    );
    let caps: &[&str] = if demo {
        &[
            "sys.cpu",
            "sys.mem",
            "sys.net",
            "sys.disk",
            "media.control",
            "audio.master",
        ]
    } else {
        &["sys.cpu", "sys.mem", "sys.net", "sys.disk"]
    };
    hub.publish("caps", json!({ "caps": caps }));
    hub.publish(
        "agent.status",
        json!({"version": env!("CARGO_PKG_VERSION"), "demo": demo, "health": "ok"}),
    );
}

/// Publish the core topics and register the sources for the chosen mode.
/// The returned handles keep the controllers alive; dropping one stops its source.
pub fn start(
    supervisor: &Supervisor,
    hub: &Arc<Hub>,
    demo: bool,
    grace: Duration,
) -> Vec<TaskHandle> {
    publish_core(hub, demo);
    let sources: Vec<Arc<dyn Source>> = if demo {
        demo::publish_static(hub);
        vec![Arc::new(demo::DemoSource)]
    } else {
        // Real media and mixer sources arrive with the platform adapters (M3).
        hub.set_unavailable("media.now", "not_supported");
        hub.set_unavailable("audio.master", "not_supported");
        vec![Arc::new(system::BaseSource), Arc::new(system::DiskSource)]
    };
    sources
        .into_iter()
        .map(|s| demand::register(supervisor, hub, s, grace))
        .collect()
}

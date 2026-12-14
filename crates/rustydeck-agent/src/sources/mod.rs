//! Data sources and their wiring. Real system sources live in `system`, simulated ones in `demo`.

pub mod demo;
pub mod platform;
pub mod system;

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use crate::demand;
use crate::hub::Hub;
use crate::platform::Platform;
use crate::source::Source;
use crate::supervisor::{Supervisor, TaskHandle};

/// First-run layout: the 12 x 6 landscape grid the panel reads (`web/apps/panel/src/store/layout.ts`), using only
/// widgets that work without setup (BLUEPRINT 11.4). `at` is `{x, y, w, h}`, the form the editor writes.
pub fn default_layout() -> serde_json::Value {
    json!({
        "schema": 1,
        "grid": {"cols": 12, "rows": 6},
        "idleReturnSec": 60,
        "pages": [{
            "id": "home",
            "title": "Home",
            "home": true,
            "widgets": [
                {"id": "clock", "type": "clock", "at": {"x": 0, "y": 0, "w": 4, "h": 2}},
                {"id": "cpu", "type": "metric", "at": {"x": 4, "y": 0, "w": 4, "h": 3},
                 "options": {"metric": "sys.cpu.usage", "style": "gauge", "warnAt": 70, "critAt": 90}},
                {"id": "mem", "type": "metric", "at": {"x": 8, "y": 0, "w": 4, "h": 2},
                 "options": {"metric": "sys.mem.usage", "style": "tile", "warnAt": 80}},
                {"id": "player", "type": "now-playing", "at": {"x": 0, "y": 2, "w": 4, "h": 3}},
                {"id": "net", "type": "metric", "at": {"x": 4, "y": 3, "w": 4, "h": 3},
                 "options": {"metric": "sys.net.rxBps", "style": "chart", "label": "Download"}},
                {"id": "vol", "type": "volume", "at": {"x": 8, "y": 2, "w": 4, "h": 2}},
                {"id": "acts", "type": "action-grid", "at": {"x": 8, "y": 4, "w": 4, "h": 2},
                 "options": {"label": "Media", "actions": [
                    {"id": "media.prev", "label": "Previous"},
                    {"id": "media.playPause", "label": "Play or pause"},
                    {"id": "media.next", "label": "Next"}]}}
            ]
        }]
    })
}
/// Topics that exist in every mode and change only on user action.
pub fn publish_core(hub: &Arc<Hub>, demo: bool, platform: &Platform) {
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
    let mut caps = caps.to_vec();
    if !demo {
        caps.extend(platform.capabilities().names());
    }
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
    let platform = Platform::for_mode(demo);
    start_with(supervisor, hub, demo, grace, &platform)
}

/// Like [start] with explicit platform adapters, so the caller can share them with the action executor.
pub fn start_with(
    supervisor: &Supervisor,
    hub: &Arc<Hub>,
    demo: bool,
    grace: Duration,
    platform: &Platform,
) -> Vec<TaskHandle> {
    publish_core(hub, demo, platform);
    let sources: Vec<Arc<dyn Source>> = if demo {
        demo::publish_static(hub);
        vec![Arc::new(demo::DemoSource)]
    } else {
        let mut list: Vec<Arc<dyn Source>> =
            vec![Arc::new(system::BaseSource), Arc::new(system::DiskSource)];
        let caps = platform.capabilities();
        match &platform.media {
            Some(m) if caps.media => list.push(Arc::new(platform::MediaSource::new(
                Arc::clone(m),
                Arc::clone(&platform.assets),
            ))),
            _ => hub.set_unavailable("media.now", "not_supported"),
        }
        match &platform.volume {
            Some(v) if caps.master_volume => {
                list.push(Arc::new(platform::VolumeSource::new(Arc::clone(v))));
            }
            _ => hub.set_unavailable("audio.master", "not_supported"),
        }
        list
    };
    sources
        .into_iter()
        .map(|s| demand::register(supervisor, hub, s, grace))
        .collect()
}

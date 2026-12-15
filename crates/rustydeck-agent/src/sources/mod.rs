//! Data sources and their wiring. Real system sources live in `system`, simulated ones in `demo`.

pub mod demo;
pub mod mixer;
pub mod pc;
pub mod platform;
pub mod state;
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
    let mut details = serde_json::Map::new();
    if !demo {
        caps.extend(platform.capabilities().names());
        let report = capability_report(platform);
        for (name, result) in &report {
            if result.is_ok() && !caps.contains(name) {
                caps.push(name);
            }
            details.insert(
                (*name).to_owned(),
                match result {
                    Ok(()) => json!({"available": true, "reason": null}),
                    Err(why) => json!({"available": false, "reason": why}),
                },
            );
        }
    }
    hub.publish("caps", json!({ "caps": caps, "details": details }));
    hub.publish(
        "agent.status",
        json!({"version": env!("CARGO_PKG_VERSION"), "demo": demo, "health": "ok"}),
    );
}

/// Why each optional capability is or is not available on this machine, for the editor badges (BLUEPRINT M6.8).
/// Every entry of the caps list that can be missing appears here with a plain-language reason when it is.
pub fn capability_report(platform: &Platform) -> Vec<(&'static str, Result<(), String>)> {
    let c = platform.capabilities();
    let sys = |ok: bool, why: &str| if ok { Ok(()) } else { Err(why.to_owned()) };
    let mut v = vec![
        (
            "media.control",
            sys(c.media, "Media control is not available on this system."),
        ),
        (
            "audio.master",
            sys(
                c.master_volume,
                "Volume control is not available on this system.",
            ),
        ),
        (
            "audio.perApp",
            sys(c.mixer, "Per-app volume and device selection need Windows."),
        ),
        (
            "input.keys",
            sys(
                c.input,
                "Sending keys needs Windows. On Linux it depends on X11 or Wayland.",
            ),
        ),
        (
            "launch.program",
            sys(
                c.launch,
                "Starting programs is not available on this system.",
            ),
        ),
    ];
    v.extend(pc::capability_report());
    v.extend(state::capability_report());
    v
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
        if let Some(m) = &platform.mixer {
            if caps.mixer {
                list.push(Arc::new(mixer::MixerSource::new(Arc::clone(m))));
            }
        }
        if !caps.mixer {
            hub.set_unavailable("audio.devices", "not_supported");
            hub.set_unavailable("audio.mic", "not_supported");
        }
        list.extend(pc::all());
        list.extend(state::all());
        // No weather provider is built yet: say so, so the widgets show "needs setup" and not an endless spinner.
        hub.set_unavailable("weather.now", "needs_setup");
        hub.set_unavailable("weather.forecast", "needs_setup");
        list
    };
    sources
        .into_iter()
        .map(|s| demand::register(supervisor, hub, s, grace))
        .collect()
}

#[cfg(test)]
mod caps_tests {
    use super::*;

    #[test]
    fn no_adapters_give_a_reason_for_each_missing_capability() {
        let report = capability_report(&Platform::none());
        let find = |n: &str| {
            report
                .iter()
                .find(|(name, _)| *name == n)
                .map(|(_, r)| r.clone())
        };
        let reason = find("audio.perApp").unwrap().unwrap_err();
        assert!(reason.contains("Windows"), "{reason}");
        assert!(find("input.keys").unwrap().is_err());
        assert!(find("sys.procs").unwrap().is_ok());
    }

    #[tokio::test]
    async fn weather_topics_say_needs_setup_until_a_provider_exists() {
        let hub = Arc::new(Hub::new());
        let sup = Supervisor::new();
        let _h = start_with(&sup, &hub, false, Duration::from_secs(1), &Platform::none());
        let stats = hub.stats();
        for topic in ["weather.now", "weather.forecast"] {
            let s = stats.iter().find(|s| s.topic == topic).expect(topic);
            assert_eq!(s.unavailable.as_deref(), Some("needs_setup"));
        }
        sup.shutdown().await;
    }

    #[test]
    fn the_caps_topic_carries_details_in_real_mode_only() {
        let hub = Arc::new(Hub::new());
        publish_core(&hub, true, &Platform::none());
        let (_, demo) = hub.snapshot("caps").unwrap();
        assert_eq!(demo["details"], json!({}));
        let hub = Arc::new(Hub::new());
        publish_core(&hub, false, &Platform::none());
        let (_, real) = hub.snapshot("caps").unwrap();
        assert_eq!(real["details"]["audio.perApp"]["available"], false);
        assert!(real["details"]["audio.perApp"]["reason"].is_string());
        assert!(real["caps"]
            .as_array()
            .unwrap()
            .contains(&json!("sys.procs")));
    }
}

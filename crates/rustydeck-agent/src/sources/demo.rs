//! Demo mode (`--demo`): simulated values for every P0 topic. Used for UI development, e2e tests and screenshots.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::json;

use super::system::{cpu_value, disk_value, mem_value, net_value, Ring, Volume, HISTORY_LEN};
use crate::source::{Source, SourceCtx, SourceError, TopicSpec};

const TOPICS: [TopicSpec; 5] = [
    TopicSpec {
        name: "sys.cpu",
        min_interval: Duration::from_millis(250),
    },
    TopicSpec {
        name: "sys.mem",
        min_interval: Duration::from_millis(250),
    },
    TopicSpec {
        name: "sys.net",
        min_interval: Duration::from_millis(250),
    },
    TopicSpec {
        name: "sys.disk",
        min_interval: Duration::from_millis(250),
    },
    TopicSpec {
        name: "media.now",
        min_interval: Duration::from_millis(250),
    },
];

const TRACK_SECS: u64 = 214;

/// One source for all simulated, time-varying topics. Sine waves keep the output deterministic per tick.
pub struct DemoSource;

impl Source for DemoSource {
    fn id(&self) -> &'static str {
        "demo"
    }

    fn topics(&self) -> &[TopicSpec] {
        &TOPICS
    }

    fn while_connected(&self) -> bool {
        true
    }

    fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
        Box::pin(async move {
            let mut rings = [
                Ring::new(HISTORY_LEN),
                Ring::new(HISTORY_LEN),
                Ring::new(HISTORY_LEN),
                Ring::new(HISTORY_LEN),
            ];
            let mut tick: u32 = 0;
            loop {
                publish_tick(&ctx, &mut rings, tick);
                tick = tick.wrapping_add(1);
                // Demo values move once per second whatever rate was asked for.
                if !ctx.sleep(ctx.interval().max(Duration::from_secs(1))).await {
                    return Ok(());
                }
            }
        })
    }
}

// The simulated memory percentage is always positive, so the cast to u64 cannot lose a sign.
#[allow(clippy::cast_sign_loss)]
fn publish_tick(ctx: &SourceCtx, rings: &mut [Ring; 4], tick: u32) {
    let t = f64::from(tick);
    let cpu = 40.0 + 30.0 * (t / 5.0).sin();
    let mem = 55.0 + 10.0 * (t / 11.0).cos();
    let rx = 1.0e6 * (1.5 + (t / 3.0).sin());
    let tx = 2.0e5 * (1.2 + (t / 7.0).cos());
    let [cpu_h, mem_h, rx_h, tx_h] = rings;
    cpu_h.push(Some(cpu));
    mem_h.push(Some(mem));
    rx_h.push(Some(rx));
    tx_h.push(Some(tx));

    let cores: Vec<f64> = (0..8)
        .map(|i| (cpu + 12.0 * (t / 3.0 + f64::from(i)).sin()).clamp(0.0, 100.0))
        .collect();
    ctx.publish(
        "sys.cpu",
        cpu_value(
            Some(cpu),
            &cores,
            Some(3600),
            Some(48.0 + cpu / 10.0),
            cpu_h,
        ),
    );
    let total = 16_u64 * 1024 * 1024 * 1024;
    ctx.publish(
        "sys.mem",
        mem_value(
            (total as f64 * mem / 100.0) as u64,
            total,
            1 << 30,
            4 << 30,
            mem_h,
        ),
    );
    let mut ifaces = BTreeMap::new();
    ifaces.insert("Ethernet".to_owned(), (Some(rx), Some(tx)));
    ctx.publish(
        "sys.net",
        net_value(Some(rx), Some(tx), &ifaces, rx_h, tx_h),
    );
    ctx.publish(
        "sys.disk",
        disk_value(&[
            Volume {
                name: "System".into(),
                mount: "C:\\".into(),
                fs: "NTFS".into(),
                total_bytes: Some(1_000_000_000_000),
                used_bytes: Some(612_000_000_000),
                read_bps: Some(2.0e6 * (1.0 + (t / 4.0).sin().abs())),
                write_bps: Some(8.0e5),
            },
            Volume {
                name: "Games".into(),
                mount: "D:\\".into(),
                fs: "NTFS".into(),
                total_bytes: Some(2_000_000_000_000),
                used_bytes: Some(1_340_000_000_000),
                read_bps: None,
                write_bps: None,
            },
        ]),
    );
    ctx.publish(
        "media.now",
        json!({
            "app": "Demo Player",
            "title": "Night Drive",
            "artist": "The Sine Waves",
            "album": "Loopback",
            "artId": null,
            "playing": true,
            "positionSecs": u64::from(tick) % TRACK_SECS,
            "durationSecs": TRACK_SECS,
            "canSeek": true,
        }),
    );
}

/// Static topics that only change when a user acts.
pub fn publish_static(hub: &Arc<crate::hub::Hub>) {
    hub.publish(
        "audio.master",
        json!({"volume": 42, "muted": false, "canControl": true}),
    );
    hub.publish("push.demo", json!({"value": "Build passed", "level": "ok"}));
    hub.publish("events", json!({"seq": 0}));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::Hub;
    use tokio_util::sync::CancellationToken;

    #[tokio::test]
    async fn demo_source_publishes_every_p0_topic() {
        let hub = Arc::new(Hub::new());
        let ctx = SourceCtx::new(hub.clone(), CancellationToken::new(), TOPICS.to_vec());
        let mut rings = [Ring::new(5), Ring::new(5), Ring::new(5), Ring::new(5)];
        publish_tick(&ctx, &mut rings, 3);
        for t in ["sys.cpu", "sys.mem", "sys.net", "sys.disk", "media.now"] {
            assert!(hub.snapshot(t).is_some(), "{t} missing");
        }
        publish_static(&hub);
        for t in ["audio.master", "push.demo", "events"] {
            assert!(hub.snapshot(t).is_some(), "{t} missing");
        }
    }
}

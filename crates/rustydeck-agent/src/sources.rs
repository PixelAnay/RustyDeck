//! Data sources. `System` reads real values with sysinfo; demo mode fakes them.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use sysinfo::{Networks, System};

use crate::hub::Hub;

const MAX_HISTORY: usize = 60;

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

fn push(history: &mut Vec<f64>, v: f64) {
    history.push((v * 10.0).round() / 10.0);
    if history.len() > MAX_HISTORY {
        history.remove(0);
    }
}

/// Poll sources once per second, but only while a session is connected.
pub async fn run(hub: Arc<Hub>, demo: bool) {
    hub.publish("layout", default_layout());
    let mut sys = System::new();
    let mut nets = Networks::new_with_refreshed_list();
    let (mut cpu_h, mut mem_h, mut rx_h, mut tx_h) = (vec![], vec![], vec![], vec![]);
    let mut tick: u32 = 0;
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    loop {
        interval.tick().await;
        if !hub.has_sessions() {
            continue;
        }
        tick = tick.wrapping_add(1);
        let (cpu, mem_pct, mem_used, mem_total, rx, tx) = if demo {
            let t = f64::from(tick);
            let c = 40.0 + 30.0 * (t / 5.0).sin();
            let m = 55.0 + 10.0 * (t / 11.0).cos();
            (c, m, 8.8e9, 16.0e9, 1.0e6 * (1.5 + (t / 3.0).sin()), 2.0e5)
        } else {
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            nets.refresh(true);
            let total = sys.total_memory() as f64;
            let used = sys.used_memory() as f64;
            let (r, t) = nets.values().fold((0u64, 0u64), |a, n| {
                (a.0 + n.received(), a.1 + n.transmitted())
            });
            let pct = if total > 0.0 {
                used / total * 100.0
            } else {
                0.0
            };
            (
                f64::from(sys.global_cpu_usage()),
                pct,
                used,
                total,
                r as f64,
                t as f64,
            )
        };
        push(&mut cpu_h, cpu);
        push(&mut mem_h, mem_pct);
        push(&mut rx_h, rx);
        push(&mut tx_h, tx);
        hub.publish(
            "sys.cpu",
            json!({"usage": (cpu * 10.0).round() / 10.0, "history": cpu_h}),
        );
        hub.publish(
            "sys.mem",
            json!({"usage": (mem_pct * 10.0).round() / 10.0, "usedBytes": mem_used, "totalBytes": mem_total, "history": mem_h}),
        );
        hub.publish(
            "sys.net",
            json!({"rxBps": rx, "txBps": tx, "rxHistory": rx_h, "txHistory": tx_h}),
        );
    }
}

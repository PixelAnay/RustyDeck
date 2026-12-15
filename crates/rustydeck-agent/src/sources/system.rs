//! Real system metrics with `sysinfo`: `sys.cpu`, `sys.mem`, `sys.net`, `sys.disk`.
//!
//! Unknown values are `null` (never 0): the first CPU and rate readings, a missing temperature, a disk without
//! throughput counters. History rings keep `null` for samples that were unknown.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use serde::Serialize;
use serde_json::{json, Value};
use sysinfo::{Components, DiskRefreshKind, Disks, Networks, System};

use crate::source::{Source, SourceCtx, SourceError, TopicSpec};

/// Samples kept per history ring (5 minutes at 1 Hz).
pub const HISTORY_LEN: usize = 300;

/// Readings taken closer together than this are not meaningful for rates and CPU usage.
const MIN_WINDOW: Duration = Duration::from_millis(200);

pub fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Fixed-size history of samples; `None` marks an unknown sample.
#[derive(Debug, Clone)]
pub struct Ring {
    cap: usize,
    items: VecDeque<Option<f64>>,
}

impl Ring {
    pub fn new(cap: usize) -> Self {
        Self {
            cap,
            items: VecDeque::with_capacity(cap),
        }
    }

    pub fn push(&mut self, v: Option<f64>) {
        if self.items.len() == self.cap {
            self.items.pop_front();
        }
        self.items.push_back(v.map(round1));
    }

    pub fn to_json(&self) -> Value {
        json!(self.items)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// One mounted volume.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    pub name: String,
    pub mount: String,
    pub fs: String,
    pub total_bytes: Option<u64>,
    pub used_bytes: Option<u64>,
    pub read_bps: Option<f64>,
    pub write_bps: Option<f64>,
}

#[must_use]
pub fn cpu_value(
    usage: Option<f64>,
    cores: &[f64],
    freq_mhz: Option<u64>,
    temp_c: Option<f64>,
    history: &Ring,
) -> Value {
    json!({
        "usage": usage.map(round1),
        "cores": cores.iter().map(|c| round1(*c)).collect::<Vec<_>>(),
        "freqMhz": freq_mhz,
        "tempC": temp_c.map(round1),
        "history": history.to_json(),
    })
}

#[must_use]
pub fn mem_value(used: u64, total: u64, swap_used: u64, swap_total: u64, history: &Ring) -> Value {
    let usage = (total > 0).then(|| round1(used as f64 / total as f64 * 100.0));
    json!({
        "usage": usage,
        "usedBytes": (total > 0).then_some(used),
        "totalBytes": (total > 0).then_some(total),
        "swapUsedBytes": (swap_total > 0).then_some(swap_used),
        "swapTotalBytes": (swap_total > 0).then_some(swap_total),
        "history": history.to_json(),
    })
}

#[must_use]
pub fn net_value(
    rx: Option<f64>,
    tx: Option<f64>,
    interfaces: &BTreeMap<String, (Option<f64>, Option<f64>)>,
    rx_hist: &Ring,
    tx_hist: &Ring,
) -> Value {
    let ifaces: serde_json::Map<String, Value> = interfaces
        .iter()
        .map(|(n, (r, t))| {
            (
                n.clone(),
                json!({"rxBps": r.map(round1), "txBps": t.map(round1)}),
            )
        })
        .collect();
    json!({
        "rxBps": rx.map(round1),
        "txBps": tx.map(round1),
        "interfaces": ifaces,
        "rxHistory": rx_hist.to_json(),
        "txHistory": tx_hist.to_json(),
    })
}

#[must_use]
pub fn disk_value(volumes: &[Volume]) -> Value {
    json!({ "volumes": volumes })
}

/// Samples CPU, memory and network. Create a new one for every run so the first reading is a clean window.
pub struct BaseSampler {
    sys: System,
    nets: Networks,
    components: Components,
    last: Instant,
    cpu_hist: Ring,
    mem_hist: Ring,
    rx_hist: Ring,
    tx_hist: Ring,
    /// Windows thermal zones (WMI, then PDH), read at most every few seconds. Used when `sysinfo` finds no sensor.
    #[cfg(windows)]
    zones: rd_platform_windows::cputemp::CpuTemp,
}

impl Default for BaseSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl BaseSampler {
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        Self {
            sys,
            nets: Networks::new_with_refreshed_list(),
            components: Components::new_with_refreshed_list(),
            last: Instant::now(),
            cpu_hist: Ring::new(HISTORY_LEN),
            mem_hist: Ring::new(HISTORY_LEN),
            rx_hist: Ring::new(HISTORY_LEN),
            tx_hist: Ring::new(HISTORY_LEN),
            #[cfg(windows)]
            zones: rd_platform_windows::cputemp::CpuTemp::new(),
        }
    }

    /// Take one reading. Returns the values of `sys.cpu`, `sys.mem` and `sys.net`.
    pub fn sample(&mut self) -> [(&'static str, Value); 3] {
        let window = self.last.elapsed();
        self.last = Instant::now();
        let valid = window >= MIN_WINDOW;
        let secs = window.as_secs_f64();

        self.sys.refresh_cpu_all();
        self.sys.refresh_memory();
        self.nets.refresh(true);
        self.components.refresh(false);

        let usage = valid.then(|| f64::from(self.sys.global_cpu_usage()));
        let cores: Vec<f64> = if valid {
            self.sys
                .cpus()
                .iter()
                .map(|c| f64::from(c.cpu_usage()))
                .collect()
        } else {
            Vec::new()
        };
        let freq = self
            .sys
            .cpus()
            .iter()
            .map(sysinfo::Cpu::frequency)
            .filter(|f| *f > 0)
            .max();
        let temp = cpu_temperature(&self.components).or_else(|| self.zone_temperature());
        self.cpu_hist.push(usage);

        let (used, total) = (self.sys.used_memory(), self.sys.total_memory());
        self.mem_hist
            .push((total > 0).then(|| used as f64 / total as f64 * 100.0));

        let mut interfaces = BTreeMap::new();
        let (mut rx_sum, mut tx_sum) = (0.0, 0.0);
        for (name, data) in &self.nets {
            let rx = data.received() as f64 / secs;
            let tx = data.transmitted() as f64 / secs;
            rx_sum += rx;
            tx_sum += tx;
            interfaces.insert(name.clone(), (valid.then_some(rx), valid.then_some(tx)));
        }
        let (rx, tx) = (valid.then_some(rx_sum), valid.then_some(tx_sum));
        self.rx_hist.push(rx);
        self.tx_hist.push(tx);

        [
            (
                "sys.cpu",
                cpu_value(usage, &cores, freq, temp, &self.cpu_hist),
            ),
            (
                "sys.mem",
                mem_value(
                    used,
                    total,
                    self.sys.used_swap(),
                    self.sys.total_swap(),
                    &self.mem_hist,
                ),
            ),
            (
                "sys.net",
                net_value(rx, tx, &interfaces, &self.rx_hist, &self.tx_hist),
            ),
        ]
    }
}

impl BaseSampler {
    #[cfg(windows)]
    fn zone_temperature(&mut self) -> Option<f64> {
        self.zones.read()
    }

    #[cfg(not(windows))]
    #[allow(clippy::unused_self)]
    fn zone_temperature(&mut self) -> Option<f64> {
        None
    }
}

/// Hottest sensor that looks like a CPU sensor. Most Windows machines expose none: `None`.
fn cpu_temperature(components: &Components) -> Option<f64> {
    components
        .iter()
        .filter(|c| {
            let l = c.label().to_ascii_lowercase();
            l.contains("cpu") || l.contains("package") || l.contains("tctl") || l.contains("core")
        })
        .filter_map(sysinfo::Component::temperature)
        .filter(|t| t.is_finite() && *t > 0.0)
        .map(f64::from)
        .reduce(f64::max)
}

/// Samples mounted volumes and their throughput.
pub struct DiskSampler {
    disks: Disks,
    last: Instant,
}

impl Default for DiskSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl DiskSampler {
    pub fn new() -> Self {
        Self {
            disks: Disks::new_with_refreshed_list_specifics(DiskRefreshKind::everything()),
            last: Instant::now(),
        }
    }

    pub fn sample(&mut self) -> Value {
        let window = self.last.elapsed();
        self.last = Instant::now();
        let valid = window >= MIN_WINDOW;
        self.disks
            .refresh_specifics(true, DiskRefreshKind::everything());
        let volumes: Vec<Volume> = self
            .disks
            .iter()
            .filter(|d| d.total_space() > 0)
            .map(|d| {
                let usage = d.usage();
                let secs = window.as_secs_f64();
                Volume {
                    name: d.name().to_string_lossy().into_owned(),
                    mount: d.mount_point().to_string_lossy().into_owned(),
                    fs: d.file_system().to_string_lossy().into_owned(),
                    total_bytes: Some(d.total_space()),
                    used_bytes: Some(d.total_space().saturating_sub(d.available_space())),
                    read_bps: valid.then(|| usage.read_bytes as f64 / secs),
                    write_bps: valid.then(|| usage.written_bytes as f64 / secs),
                }
            })
            .collect();
        disk_value(&volumes)
    }
}

fn join_err(e: &tokio::task::JoinError) -> SourceError {
    SourceError::Join(e.to_string())
}

/// Runs a blocking sampler on the blocking pool.
async fn blocking<S, T>(
    sampler: &Arc<Mutex<S>>,
    f: impl FnOnce(&mut S) -> T + Send + 'static,
) -> Result<T, SourceError>
where
    S: Send + 'static,
    T: Send + 'static,
{
    let sampler = Arc::clone(sampler);
    tokio::task::spawn_blocking(move || {
        let mut g = sampler.lock().unwrap_or_else(PoisonError::into_inner);
        f(&mut g)
    })
    .await
    .map_err(|e| join_err(&e))
}

/// `sys.cpu`, `sys.mem`, `sys.net` at 1 Hz while any client is connected.
pub struct BaseSource;

const BASE_TOPICS: [TopicSpec; 3] = [
    TopicSpec {
        name: "sys.cpu",
        min_interval: Duration::from_secs(1),
    },
    TopicSpec {
        name: "sys.mem",
        min_interval: Duration::from_secs(1),
    },
    TopicSpec {
        name: "sys.net",
        min_interval: Duration::from_secs(1),
    },
];

impl Source for BaseSource {
    fn id(&self) -> &'static str {
        "system.base"
    }

    fn topics(&self) -> &[TopicSpec] {
        &BASE_TOPICS
    }

    fn while_connected(&self) -> bool {
        true
    }

    fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
        Box::pin(async move {
            let sampler = Arc::new(Mutex::new(BaseSampler::new()));
            loop {
                if !ctx.sleep(ctx.interval()).await {
                    return Ok(());
                }
                for (topic, value) in blocking(&sampler, BaseSampler::sample).await? {
                    ctx.publish(topic, value);
                }
            }
        })
    }
}

/// `sys.disk`, every 30 s while watched.
pub struct DiskSource;

const DISK_TOPICS: [TopicSpec; 1] = [TopicSpec {
    name: "sys.disk",
    min_interval: Duration::from_secs(30),
}];

impl Source for DiskSource {
    fn id(&self) -> &'static str {
        "system.disk"
    }

    fn topics(&self) -> &[TopicSpec] {
        &DISK_TOPICS
    }

    fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
        Box::pin(async move {
            let sampler = Arc::new(Mutex::new(DiskSampler::new()));
            // First reading right away (sizes are valid, rates are null); then every 30 s.
            ctx.publish("sys.disk", blocking(&sampler, DiskSampler::sample).await?);
            loop {
                if !ctx.sleep(ctx.interval()).await {
                    return Ok(());
                }
                ctx.publish("sys.disk", blocking(&sampler, DiskSampler::sample).await?);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_is_bounded_and_keeps_unknown_samples() {
        let mut r = Ring::new(3);
        for v in [Some(1.0), None, Some(3.04), Some(4.0)] {
            r.push(v);
        }
        assert_eq!(r.len(), 3);
        assert_eq!(r.to_json(), json!([null, 3.0, 4.0]));
    }

    #[test]
    fn unknowns_are_null_not_zero() {
        let h = Ring::new(4);
        let cpu = cpu_value(None, &[], None, None, &h);
        assert!(cpu["usage"].is_null() && cpu["tempC"].is_null() && cpu["freqMhz"].is_null());
        let mem = mem_value(0, 0, 0, 0, &h);
        assert!(
            mem["usage"].is_null()
                && mem["totalBytes"].is_null()
                && mem["swapTotalBytes"].is_null()
        );
        let net = net_value(None, None, &BTreeMap::new(), &h, &h);
        assert!(net["rxBps"].is_null());
    }

    #[test]
    fn cpu_temperature_is_unknown_or_plausible() {
        let mut s = BaseSampler::new();
        let t = &s.sample()[0].1["tempC"];
        assert!(
            t.is_null() || t.as_f64().is_some_and(|c| (20.0..=120.0).contains(&c)),
            "{t}"
        );
    }

    #[test]
    fn first_sample_has_no_rates_and_second_has() {
        let mut s = BaseSampler::new();
        let first = s.sample();
        assert!(first[0].1["usage"].is_null(), "first window is too short");
        assert!(first[2].1["rxBps"].is_null());
        std::thread::sleep(MIN_WINDOW + Duration::from_millis(100));
        let second = s.sample();
        assert!(second[0].1["usage"].is_number());
        assert!(second[1].1["totalBytes"].as_u64().is_some_and(|t| t > 0));
        assert_eq!(second[0].1["history"].as_array().map(Vec::len), Some(2));
        assert!(second[0].1["history"][0].is_null());
    }

    #[test]
    fn disk_sample_lists_volumes() {
        let mut d = DiskSampler::new();
        let v = d.sample();
        let vols = v["volumes"].as_array().expect("array");
        for vol in vols {
            assert!(vol["totalBytes"].as_u64().is_some_and(|t| t > 0));
            assert!(vol["readBps"].is_null(), "first reading has no rate");
        }
    }
}

//! PC state sources (BLUEPRINT M6.7): `sys.procs`, `sys.gpu`, `sys.privacy`, `sys.apps` and `sys.power`.
//!
//! Each runs only while a client watches its topic (see `demand.rs`). A value the OS does not report is `null`,
//! never 0. Windows readings come from `rd-platform-windows`; GPU data comes from `nvidia-smi` through the shared
//! bounded runner, and the topic is unavailable when that tool is not installed.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{json, Value};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

use crate::source::{Source, SourceCtx, SourceError, TopicSpec};

/// Longest a single GPU query may run.
const GPU_TIMEOUT: Duration = Duration::from_secs(4);
/// Output cap for the GPU query.
const GPU_OUTPUT_CAP: usize = 16 * 1024;
/// Rows kept in the process lists.
const TOP_N: usize = 8;
/// Most windows listed in `sys.apps`.
const MAX_WINDOWS: usize = 24;
const RETRY: Duration = Duration::from_secs(30);

/// What one reading produced.
pub enum Reading {
    Value(Value),
    /// This system cannot provide the topic. The source stops trying for a while.
    NotSupported,
    /// A failed attempt that may work next time; the last good value stays.
    Failed(String),
}

pub type SamplerFn = Box<dyn FnMut() -> BoxFuture<'static, Reading> + Send>;

/// One topic, sampled by a factory-made closure. The factory runs on each start so state such as CPU baselines
/// starts fresh when demand returns.
pub struct PollSource {
    id: &'static str,
    specs: [TopicSpec; 1],
    factory: fn() -> SamplerFn,
}

impl PollSource {
    /// A source for one topic. `tenths` is the fastest rate in tenths of a second.
    pub const fn new(
        id: &'static str,
        topic: &'static str,
        tenths: u64,
        factory: fn() -> SamplerFn,
    ) -> Self {
        Self {
            id,
            specs: spec(topic, tenths),
            factory,
        }
    }
}

impl Source for PollSource {
    fn id(&self) -> &'static str {
        self.id
    }

    fn topics(&self) -> &[TopicSpec] {
        &self.specs
    }

    fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
        let topic = self.specs[0].name;
        let mut sample = (self.factory)();
        Box::pin(async move {
            loop {
                match sample().await {
                    Reading::Value(v) => ctx.publish(topic, v),
                    Reading::NotSupported => {
                        ctx.unavailable(topic, "not_supported");
                        if !ctx.sleep(RETRY).await {
                            return Ok(());
                        }
                        continue;
                    }
                    Reading::Failed(why) => {
                        tracing::warn!(topic, error = %why, "reading failed; keeping the last value");
                    }
                }
                if !ctx.sleep(ctx.interval()).await {
                    return Ok(());
                }
            }
        })
    }
}

const fn spec(name: &'static str, secs_tenths: u64) -> [TopicSpec; 1] {
    [TopicSpec {
        name,
        min_interval: Duration::from_millis(secs_tenths * 100),
    }]
}

/// Run a blocking OS read off the async threads.
pub(crate) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    tokio::task::spawn_blocking(f).await.ok()
}

// ---- sys.procs ----------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct ProcRow {
    pub name: String,
    /// Percent of the whole machine; `None` until a second reading exists.
    pub cpu: Option<f64>,
    pub mem_bytes: u64,
    pub count: u32,
}

/// Group `(name, cpu_percent_of_one_core, memory)` by lowercase name. `cores` turns per-core percent into percent of
/// the machine; `cpu_known` is false on the first reading.
pub fn group_processes(raw: &[(String, f32, u64)], cores: usize, cpu_known: bool) -> Vec<ProcRow> {
    let cores = cores.max(1) as f64;
    let mut map: BTreeMap<String, ProcRow> = BTreeMap::new();
    for (name, cpu, mem) in raw {
        let key = name.to_lowercase();
        let row = map.entry(key).or_insert_with(|| ProcRow {
            name: name.trim_end_matches(".exe").to_owned(),
            cpu: cpu_known.then_some(0.0),
            mem_bytes: 0,
            count: 0,
        });
        if let Some(c) = row.cpu.as_mut() {
            *c += f64::from(*cpu) / cores;
        }
        row.mem_bytes += mem;
        row.count += 1;
    }
    map.into_values().collect()
}

fn row_json(r: &ProcRow) -> Value {
    json!({
        "name": r.name,
        "cpu": r.cpu.map(|c| (c * 10.0).round() / 10.0),
        "memBytes": r.mem_bytes,
        "count": r.count,
    })
}

/// `sys.procs` payload: the busiest apps by CPU (when known) and by memory.
pub fn procs_payload(rows: &[ProcRow], total_processes: usize) -> Value {
    let mut by_cpu: Vec<&ProcRow> = rows.iter().filter(|r| r.cpu.is_some()).collect();
    by_cpu.sort_by(|a, b| {
        b.cpu
            .partial_cmp(&a.cpu)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.name.cmp(&b.name))
    });
    let mut by_mem: Vec<&ProcRow> = rows.iter().collect();
    by_mem.sort_by(|a, b| {
        b.mem_bytes
            .cmp(&a.mem_bytes)
            .then_with(|| a.name.cmp(&b.name))
    });
    json!({
        "count": total_processes,
        "byCpu": by_cpu.iter().take(TOP_N).map(|r| row_json(r)).collect::<Vec<_>>(),
        "byMem": by_mem.iter().take(TOP_N).map(|r| row_json(r)).collect::<Vec<_>>(),
    })
}

fn procs_sampler() -> SamplerFn {
    let sys = Arc::new(Mutex::new((System::new(), false)));
    Box::new(move || {
        let sys = Arc::clone(&sys);
        Box::pin(async move {
            let read = blocking(move || {
                let mut g = sys.lock().unwrap_or_else(PoisonError::into_inner);
                let (s, known) = &mut *g;
                s.refresh_processes_specifics(
                    ProcessesToUpdate::All,
                    true,
                    ProcessRefreshKind::nothing().with_cpu().with_memory(),
                );
                let raw: Vec<(String, f32, u64)> = s
                    .processes()
                    .values()
                    .map(|p| {
                        (
                            p.name().to_string_lossy().into_owned(),
                            p.cpu_usage(),
                            p.memory(),
                        )
                    })
                    .collect();
                let cores = std::thread::available_parallelism().map_or(1, usize::from);
                let payload = procs_payload(&group_processes(&raw, cores, *known), raw.len());
                *known = true;
                payload
            })
            .await;
            read.map_or_else(
                || Reading::Failed("sampling task failed".into()),
                Reading::Value,
            )
        })
    })
}

// ---- sys.gpu ------------------------------------------------------------------------------------------------

const GPU_QUERY: &str = "--query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,clocks.gr,fan.speed";

fn nvidia_candidates() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join("nvidia-smi.exe"))
                .collect()
        })
        .unwrap_or_default();
    for root in ["SystemRoot", "ProgramFiles"] {
        if let Some(r) = std::env::var_os(root) {
            let r = PathBuf::from(r);
            v.push(r.join("System32").join("nvidia-smi.exe"));
            v.push(
                r.join("NVIDIA Corporation")
                    .join("NVSMI")
                    .join("nvidia-smi.exe"),
            );
        }
    }
    v
}

/// Path of `nvidia-smi`, if it is installed.
pub fn find_nvidia_smi() -> Option<PathBuf> {
    nvidia_candidates().into_iter().find(|p| p.is_file())
}

fn field(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() || s.starts_with('[') || s.eq_ignore_ascii_case("n/a") {
        return None;
    }
    s.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// Parse `nvidia-smi --format=csv,noheader,nounits` rows. `[N/A]` and empty fields are `None`.
pub fn parse_nvidia(csv: &str) -> Vec<Value> {
    csv.lines()
        .filter_map(|line| {
            let cols: Vec<&str> = line.split(',').map(str::trim).collect();
            if cols.len() < 8 || cols[0].is_empty() {
                return None;
            }
            let mib = |s: &str| field(s).map(|m| (m * 1024.0 * 1024.0).round());
            Some(json!({
                "name": cols[0],
                "load": field(cols[1]),
                "vramUsedBytes": mib(cols[2]),
                "vramTotalBytes": mib(cols[3]),
                "tempC": field(cols[4]),
                "powerW": field(cols[5]),
                "clockMhz": field(cols[6]),
                "fanPct": field(cols[7]),
            }))
        })
        .collect()
}

fn gpu_sampler() -> SamplerFn {
    Box::new(|| {
        Box::pin(async {
            let Some(exe) = find_nvidia_smi() else {
                return Reading::NotSupported;
            };
            let args = [GPU_QUERY, "--format=csv,noheader,nounits"];
            match rd_adb::run_adb_exe(&exe, &args, GPU_TIMEOUT, GPU_OUTPUT_CAP).await {
                Ok(out) if out.code == Some(0) => {
                    let adapters = parse_nvidia(&out.stdout);
                    if adapters.is_empty() {
                        Reading::NotSupported
                    } else {
                        Reading::Value(json!({"vendor": "nvidia", "adapters": adapters}))
                    }
                }
                Ok(out) => Reading::Failed(format!("nvidia-smi exited with {:?}", out.code)),
                Err(e) => Reading::Failed(e.to_string()),
            }
        })
    })
}

// ---- Windows-only readings ----------------------------------------------------------------------------------

/// `sys.power` payload from plain fields.
pub fn power_payload(
    on_ac: Option<bool>,
    has_battery: Option<bool>,
    percent: Option<u8>,
    charging: Option<bool>,
    saver: Option<bool>,
    seconds_left: Option<u32>,
) -> Value {
    json!({
        "onAc": on_ac,
        "hasBattery": has_battery,
        "batteryPercent": percent,
        "charging": charging,
        "batterySaver": saver,
        "secondsLeft": seconds_left,
    })
}

/// `sys.privacy` payload. `None` apps means the OS gave no answer.
pub fn privacy_payload(mic: Option<&[String]>, camera: Option<&[String]>) -> Value {
    json!({
        "micInUse": mic.map(|a| !a.is_empty()),
        "cameraInUse": camera.map(|a| !a.is_empty()),
        "micApps": mic.unwrap_or_default(),
        "cameraApps": camera.unwrap_or_default(),
    })
}

/// One open window for `sys.apps`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppWindow {
    pub name: String,
    pub title: String,
    pub pid: u32,
    pub foreground: bool,
}

/// `sys.apps` payload.
pub fn apps_payload(windows: &[AppWindow]) -> Value {
    let fg = windows
        .iter()
        .find(|w| w.foreground)
        .map(|w| json!({"name": w.name, "title": w.title}));
    json!({
        "foreground": fg,
        "windows": windows
            .iter()
            .map(|w| json!({"name": w.name, "title": w.title, "pid": w.pid}))
            .collect::<Vec<_>>(),
    })
}

#[cfg(windows)]
mod win {
    use super::{apps_payload, power_payload, privacy_payload, AppWindow, Reading, MAX_WINDOWS};
    use rd_platform_windows::{mixer::process_name, pcstate};

    pub fn power() -> Reading {
        match pcstate::power_status() {
            Ok(p) => Reading::Value(power_payload(
                p.on_ac,
                p.has_battery,
                p.battery_percent,
                p.charging,
                p.saver,
                p.seconds_left,
            )),
            Err(e) => Reading::Failed(e.to_string()),
        }
    }

    pub fn privacy() -> Reading {
        let mic = pcstate::capability_users("microphone");
        let cam = pcstate::capability_users("webcam");
        Reading::Value(privacy_payload(mic.as_deref(), cam.as_deref()))
    }

    pub fn apps() -> Reading {
        match pcstate::open_windows(MAX_WINDOWS) {
            Ok(list) => {
                let windows: Vec<AppWindow> = list
                    .into_iter()
                    .map(|w| AppWindow {
                        name: process_name(w.pid).unwrap_or_else(|| "Unknown".into()),
                        title: w.title,
                        pid: w.pid,
                        foreground: w.foreground,
                    })
                    .collect();
                Reading::Value(apps_payload(&windows))
            }
            Err(e) => Reading::Failed(e.to_string()),
        }
    }
}

#[cfg(not(windows))]
mod win {
    use super::Reading;
    pub fn power() -> Reading {
        Reading::NotSupported
    }
    pub fn privacy() -> Reading {
        Reading::NotSupported
    }
    pub fn apps() -> Reading {
        Reading::NotSupported
    }
}

pub(crate) fn blocking_sampler(read: fn() -> Reading) -> SamplerFn {
    Box::new(move || {
        Box::pin(async move {
            blocking(read)
                .await
                .unwrap_or_else(|| Reading::Failed("sampling task failed".into()))
        })
    })
}

/// The five sources of this module, in registration order.
pub fn all() -> Vec<Arc<dyn Source>> {
    vec![
        Arc::new(PollSource {
            id: "pc.procs",
            specs: spec("sys.procs", 20),
            factory: procs_sampler,
        }),
        Arc::new(PollSource {
            id: "pc.gpu",
            specs: spec("sys.gpu", 20),
            factory: gpu_sampler,
        }),
        Arc::new(PollSource {
            id: "pc.privacy",
            specs: spec("sys.privacy", 20),
            factory: || blocking_sampler(win::privacy),
        }),
        Arc::new(PollSource {
            id: "pc.apps",
            specs: spec("sys.apps", 20),
            factory: || blocking_sampler(win::apps),
        }),
        Arc::new(PollSource {
            id: "pc.power",
            specs: spec("sys.power", 50),
            factory: || blocking_sampler(win::power),
        }),
    ]
}

/// Capability names and, for each unavailable one, the reason (for the editor badges).
pub fn capability_report() -> Vec<(&'static str, Result<(), String>)> {
    let gpu = if find_nvidia_smi().is_some() {
        Ok(())
    } else {
        Err(
            "Needs an NVIDIA graphics card with its driver installed (nvidia-smi was not found)."
                .into(),
        )
    };
    let win_only = |name: &'static str| -> (&'static str, Result<(), String>) {
        if cfg!(windows) {
            (name, Ok(()))
        } else {
            (name, Err("Only available on Windows for now.".into()))
        }
    };
    vec![
        ("sys.procs", Ok(())),
        ("sys.gpu.nvidia", gpu),
        win_only("sys.privacy"),
        win_only("sys.apps"),
        win_only("sys.power"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processes_group_by_name_and_scale_cpu() {
        let raw = vec![
            ("Chrome.exe".to_string(), 40.0_f32, 100),
            ("chrome.exe".to_string(), 40.0, 50),
            ("game.exe".to_string(), 100.0, 10),
        ];
        let rows = group_processes(&raw, 4, true);
        let chrome = rows
            .iter()
            .find(|r| r.name.eq_ignore_ascii_case("chrome"))
            .unwrap();
        assert_eq!(chrome.count, 2);
        assert_eq!(chrome.mem_bytes, 150);
        assert!((chrome.cpu.unwrap() - 20.0).abs() < 1e-6);
        let p = procs_payload(&rows, raw.len());
        assert_eq!(p["count"], 3);
        assert_eq!(p["byCpu"][0]["name"], "game");
        assert_eq!(p["byMem"][0]["name"], "Chrome");
    }

    #[test]
    fn first_reading_has_unknown_cpu_not_zero() {
        let raw = vec![("a.exe".to_string(), 0.0_f32, 5)];
        let p = procs_payload(&group_processes(&raw, 2, false), 1);
        assert_eq!(p["byCpu"].as_array().unwrap().len(), 0);
        assert_eq!(p["byMem"][0]["cpu"], Value::Null);
    }

    #[test]
    fn nvidia_rows_parse_with_unknowns() {
        let csv = "NVIDIA GeForce RTX 3070, 37, 1024, 8192, 52, [N/A], 1500, [N/A]\n\n";
        let rows = parse_nvidia(csv);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["name"], "NVIDIA GeForce RTX 3070");
        assert_eq!(rows[0]["load"], 37.0);
        assert_eq!(rows[0]["vramTotalBytes"], 8192.0 * 1024.0 * 1024.0);
        assert_eq!(rows[0]["powerW"], Value::Null);
        assert_eq!(rows[0]["fanPct"], Value::Null);
        assert_eq!(parse_nvidia("garbage").len(), 0);
        assert_eq!(parse_nvidia("No devices were found").len(), 0);
    }

    #[test]
    fn privacy_unknown_is_null() {
        let p = privacy_payload(None, Some(&["Zoom".to_string()]));
        assert_eq!(p["micInUse"], Value::Null);
        assert_eq!(p["cameraInUse"], true);
        assert_eq!(p["cameraApps"][0], "Zoom");
        let q = privacy_payload(Some(&[]), Some(&[]));
        assert_eq!(q["micInUse"], false);
    }

    #[test]
    fn apps_payload_marks_the_foreground_window() {
        let w = |n: &str, fg| AppWindow {
            name: n.into(),
            title: format!("{n} title"),
            pid: 1,
            foreground: fg,
        };
        let p = apps_payload(&[w("a", false), w("b", true)]);
        assert_eq!(p["foreground"]["name"], "b");
        assert_eq!(p["windows"].as_array().unwrap().len(), 2);
        assert_eq!(apps_payload(&[])["foreground"], Value::Null);
    }

    #[test]
    fn power_payload_keeps_unknowns_null() {
        let p = power_payload(Some(true), Some(false), None, None, Some(false), None);
        assert_eq!(p["onAc"], true);
        assert_eq!(p["batteryPercent"], Value::Null);
        assert_eq!(p["hasBattery"], false);
    }

    #[cfg(windows)]
    #[test]
    fn windows_readings_do_not_panic() {
        assert!(matches!(
            win::power(),
            Reading::Value(_) | Reading::Failed(_)
        ));
        assert!(matches!(win::privacy(), Reading::Value(_)));
        assert!(matches!(
            win::apps(),
            Reading::Value(_) | Reading::Failed(_)
        ));
    }

    #[test]
    fn all_sources_have_distinct_topics() {
        let all = all();
        let mut names: Vec<_> = all
            .iter()
            .flat_map(|s| s.topics().iter().map(|t| t.name))
            .collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names,
            [
                "sys.apps",
                "sys.gpu",
                "sys.power",
                "sys.privacy",
                "sys.procs"
            ]
        );
    }
}

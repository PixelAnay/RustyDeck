//! CPU temperature without a driver or an extra program (`sys.cpu.tempC`).
//!
//! Windows has no general CPU temperature API. Two documented sources exist and both depend on the firmware:
//!
//! 1. WMI `root\WMI`, class `MSAcpi_ThermalZoneTemperature`, property `CurrentTemperature` (tenths of Kelvin).
//!    Often needs an elevated process.
//! 2. The performance counter `\Thermal Zone Information(*)\Temperature` through PDH (whole Kelvin).
//!
//! [`read_celsius`] tries them in that order and returns the highest plausible value in degrees Celsius, or `None`
//! when neither exposes anything. Many desktops expose nothing: `None` is the honest answer, never 0.
//!
//! The conversion helpers are plain functions so they are testable on any OS.

/// Lowest and highest value (Celsius) accepted as a CPU reading. Thermal zones also report 0 K, 1 K or sentinel
/// values on machines that have no real sensor.
pub const PLAUSIBLE_MIN_C: f64 = 20.0;
pub const PLAUSIBLE_MAX_C: f64 = 120.0;

/// ACPI `CurrentTemperature`: tenths of a Kelvin.
#[must_use]
pub fn deci_kelvin_to_celsius(raw: u32) -> f64 {
    f64::from(raw) / 10.0 - 273.15
}

/// PDH `Temperature`: Kelvin.
#[must_use]
pub fn kelvin_to_celsius(kelvin: f64) -> f64 {
    kelvin - 273.15
}

/// True for a finite value in [`PLAUSIBLE_MIN_C`]..=[`PLAUSIBLE_MAX_C`].
#[must_use]
pub fn plausible(celsius: f64) -> bool {
    celsius.is_finite() && (PLAUSIBLE_MIN_C..=PLAUSIBLE_MAX_C).contains(&celsius)
}

/// The highest plausible value, rounded to one decimal.
#[must_use]
pub fn hottest(values: impl IntoIterator<Item = f64>) -> Option<f64> {
    values
        .into_iter()
        .filter(|v| plausible(*v))
        .reduce(f64::max)
        .map(|v| (v * 10.0).round() / 10.0)
}

/// What each source returned, for diagnostics and the ignored hardware test.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// Celsius readings from WMI, or why it gave none.
    pub wmi: Result<Vec<f64>, String>,
    /// Celsius readings from PDH, or why it gave none. `None` when WMI already had a plausible value.
    pub pdh: Option<Result<Vec<f64>, String>>,
    pub best: Option<f64>,
}

/// Read both sources in order and report what each said.
#[cfg(windows)]
#[must_use]
pub fn probe() -> Report {
    let wmi = imp::wmi_readings();
    let mut best = wmi.as_ref().ok().and_then(|v| hottest(v.iter().copied()));
    let pdh = if best.is_none() {
        let r = imp::pdh_readings();
        best = r.as_ref().ok().and_then(|v| hottest(v.iter().copied()));
        Some(r)
    } else {
        None
    };
    Report { wmi, pdh, best }
}

/// CPU temperature in Celsius, `None` when this PC exposes no thermal zone.
#[cfg(windows)]
#[must_use]
pub fn read_celsius() -> Option<f64> {
    let r = probe();
    if r.best.is_none() {
        tracing::debug!(wmi = ?r.wmi, pdh = ?r.pdh, "no CPU temperature from this PC");
    }
    r.best
}

#[cfg(windows)]
mod imp {
    #![allow(unsafe_code)]

    use windows::core::{BSTR, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, EOAC_NONE,
        RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
        PDH_MORE_DATA,
    };
    use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::System::Wmi::{
        IEnumWbemClassObject, IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator,
        WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
    };

    use super::{deci_kelvin_to_celsius, kelvin_to_celsius};

    const MAX_ROWS: usize = 32;

    pub(super) fn wmi_readings() -> Result<Vec<f64>, String> {
        crate::com::ensure_mta();
        let e = |what: &str, e: windows::core::Error| format!("{what}: {e}");
        // SAFETY: plain COM calls on objects created here; every out value is checked and every interface is
        // released when it drops.
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
                .map_err(|x| e("WMI locator", x))?;
            let services: IWbemServices = locator
                .ConnectServer(
                    &BSTR::from("ROOT\\WMI"),
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .map_err(|x| e("connect to root\\WMI", x))?;
            CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
            .map_err(|x| e("WMI security", x))?;
            let rows: IEnumWbemClassObject = services
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT CurrentTemperature FROM MSAcpi_ThermalZoneTemperature"),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .map_err(|x| e("query MSAcpi_ThermalZoneTemperature", x))?;
            let mut out = Vec::new();
            for _ in 0..MAX_ROWS {
                let mut obj: [Option<IWbemClassObject>; 1] = [None];
                let mut got = 0u32;
                let hr = rows.Next(WBEM_INFINITE, &mut obj, &mut got);
                if hr.is_err() || got == 0 {
                    break;
                }
                let Some(obj) = obj[0].take() else { break };
                let mut v = VARIANT::default();
                obj.Get(
                    PCWSTR(windows::core::w!("CurrentTemperature").as_ptr()),
                    0,
                    &mut v,
                    None,
                    None,
                )
                .map_err(|x| e("read CurrentTemperature", x))?;
                if let Ok(raw) = u32::try_from(&v) {
                    out.push(deci_kelvin_to_celsius(raw));
                }
            }
            Ok(out)
        }
    }

    pub(super) fn pdh_readings() -> Result<Vec<f64>, String> {
        let code = |what: &str, c: u32| format!("{what}: PDH error 0x{c:08X}");
        // SAFETY: the query handle is opened and closed here; the item buffer is 8-byte aligned and sized by the
        // first call, and only read after PDH reports success for `count` items.
        unsafe {
            let mut query = PDH_HQUERY::default();
            let r = PdhOpenQueryW(PCWSTR::null(), 0, &mut query);
            if r != 0 {
                return Err(code("open query", r));
            }
            let result = (|| {
                let mut counter = PDH_HCOUNTER::default();
                let r = PdhAddEnglishCounterW(
                    query,
                    windows::core::w!("\\Thermal Zone Information(*)\\Temperature"),
                    0,
                    &mut counter,
                );
                if r != 0 {
                    return Err(code("add counter", r));
                }
                let r = PdhCollectQueryData(query);
                if r != 0 {
                    return Err(code("collect", r));
                }
                let (mut size, mut count) = (0u32, 0u32);
                let r = PdhGetFormattedCounterArrayW(
                    counter,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    None,
                );
                if r != PDH_MORE_DATA {
                    // No thermal zone instance: the wildcard matches nothing.
                    return if r == 0 {
                        Ok(Vec::new())
                    } else {
                        Err(code("size the counter array", r))
                    };
                }
                let mut buf = vec![0u64; (size as usize).div_ceil(8) + 1];
                let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
                let r = PdhGetFormattedCounterArrayW(
                    counter,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    Some(items),
                );
                if r != 0 {
                    return Err(code("read the counter array", r));
                }
                let slice = std::slice::from_raw_parts(items, (count as usize).min(MAX_ROWS));
                Ok(slice
                    .iter()
                    .filter(|i| i.FmtValue.CStatus == 0 || i.FmtValue.CStatus == 1)
                    .map(|i| kelvin_to_celsius(i.FmtValue.Anonymous.doubleValue))
                    .collect())
            })();
            let _ = PdhCloseQuery(query);
            result
        }
    }
}

/// Reads at most every [`Self::EVERY`], and far less often once the PC has shown it has no sensor.
#[cfg(windows)]
pub struct CpuTemp {
    last: Option<std::time::Instant>,
    value: Option<f64>,
    misses: u32,
}

#[cfg(windows)]
impl Default for CpuTemp {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
impl CpuTemp {
    pub const EVERY: std::time::Duration = std::time::Duration::from_secs(5);
    const IDLE_EVERY: std::time::Duration = std::time::Duration::from_secs(300);
    const MISSES_BEFORE_IDLE: u32 = 3;

    #[must_use]
    pub fn new() -> Self {
        Self {
            last: None,
            value: None,
            misses: 0,
        }
    }

    /// The latest reading, taking a new one when it is due. Blocking: call from a blocking context.
    pub fn read(&mut self) -> Option<f64> {
        let every = if self.misses >= Self::MISSES_BEFORE_IDLE {
            Self::IDLE_EVERY
        } else {
            Self::EVERY
        };
        if self.last.is_some_and(|t| t.elapsed() < every) {
            return self.value;
        }
        self.last = Some(std::time::Instant::now());
        self.value = read_celsius();
        self.misses = if self.value.is_some() {
            0
        } else {
            self.misses + 1
        };
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acpi_tenths_of_kelvin_convert() {
        // 3032 = 303.2 K = 30.05 C; 3500 = 350.0 K = 76.85 C.
        assert!((deci_kelvin_to_celsius(3032) - 30.05).abs() < 1e-9);
        assert!((deci_kelvin_to_celsius(3500) - 76.85).abs() < 1e-9);
        assert!((deci_kelvin_to_celsius(2732) - 0.05).abs() < 1e-9);
    }

    #[test]
    fn pdh_kelvin_converts() {
        assert!((kelvin_to_celsius(305.0) - 31.85).abs() < 1e-9);
        assert!((kelvin_to_celsius(273.15)).abs() < 1e-9);
    }

    #[test]
    fn only_plausible_values_count() {
        assert!(plausible(20.0) && plausible(120.0) && plausible(45.5));
        for bad in [19.9, 120.1, -273.15, f64::NAN, f64::INFINITY, 0.0] {
            assert!(!plausible(bad), "{bad}");
        }
    }

    #[test]
    fn the_hottest_plausible_zone_wins() {
        // A placeholder zone at 0 K (-273.15 C) and one stuck at 1000 C are ignored.
        let zones = [
            deci_kelvin_to_celsius(0),
            deci_kelvin_to_celsius(3032),
            deci_kelvin_to_celsius(3331),
            deci_kelvin_to_celsius(13_732),
        ];
        assert_eq!(hottest(zones), Some(60.0));
        assert_eq!(
            hottest([kelvin_to_celsius(0.0), kelvin_to_celsius(1.0)]),
            None
        );
        assert_eq!(hottest(std::iter::empty()), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_pc_without_a_sensor_is_none_not_zero() {
        let mut t = CpuTemp::new();
        let v = t.read();
        assert!(v.is_none_or(plausible));
        // Within the interval the cached value comes back without a new read.
        assert_eq!(t.read(), v);
    }

    /// Hardware check: prints what this PC's thermal zones say. Run with `--ignored --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore = "reads this PC's sensors"]
    fn real_reader_on_this_pc() {
        let r = probe();
        eprintln!("cpu temperature probe: {r:#?}");
        assert!(r.best.is_none_or(plausible));
    }
}

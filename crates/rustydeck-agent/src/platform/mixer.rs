//! Audio mixer adapter (BLUEPRINT M6.4): devices, per-app sessions and the default devices.
//!
//! The phone refers to a device or session by the opaque id it read from the `audio.devices` topic. The adapter
//! matches that id against the live list, so an id that is not there is rejected. Levels are 0.0 to 1.0 here and
//! whole percents in the payloads.

use serde_json::{json, Value};

use super::payload::percent;
use super::PlatformError;

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceSnapshot {
    pub id: String,
    pub name: String,
    pub capture: bool,
    pub is_default: bool,
    pub level: Option<f32>,
    pub muted: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionSnapshot {
    pub id: String,
    pub name: String,
    pub pid: u32,
    pub level: f32,
    pub muted: bool,
    pub peak: Option<f32>,
    pub active: bool,
    pub system: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MixerSnapshot {
    pub devices: Vec<DeviceSnapshot>,
    pub sessions: Vec<SessionSnapshot>,
}

pub trait Mixer: Send + Sync {
    /// False for an adapter that only returns `NotSupported`.
    fn supported(&self) -> bool {
        true
    }
    fn snapshot(&self) -> Result<MixerSnapshot, PlatformError>;
    fn set_session_level(&self, id: &str, level: f32) -> Result<(), PlatformError>;
    fn set_session_muted(&self, id: &str, muted: bool) -> Result<(), PlatformError>;
    fn set_device_level(&self, id: &str, level: f32) -> Result<(), PlatformError>;
    fn set_device_muted(&self, id: &str, muted: bool) -> Result<(), PlatformError>;
    fn set_default_device(&self, id: &str) -> Result<(), PlatformError>;
}

/// Meter values move all the time; whole 5 percent steps keep the topic quiet when nothing audible changes.
fn meter(peak: f32) -> u8 {
    (percent(peak) / 5) * 5
}

fn device_json(d: &DeviceSnapshot) -> Value {
    json!({
        "id": d.id,
        "name": d.name,
        "default": d.is_default,
        "volume": d.level.map(percent),
        "muted": d.muted,
    })
}

impl MixerSnapshot {
    /// The default capture device, if there is one.
    pub fn default_mic(&self) -> Option<&DeviceSnapshot> {
        self.devices.iter().find(|d| d.capture && d.is_default)
    }

    /// `audio.devices` payload: `outputs`, `inputs`, `sessions`.
    pub fn devices_payload(&self) -> Value {
        let side = |capture: bool| -> Vec<Value> {
            self.devices
                .iter()
                .filter(|d| d.capture == capture)
                .map(device_json)
                .collect()
        };
        let sessions: Vec<Value> = self
            .sessions
            .iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "name": s.name,
                    "pid": (s.pid != 0).then_some(s.pid),
                    "volume": percent(s.level),
                    "muted": s.muted,
                    "peak": s.peak.map(meter),
                    "active": s.active,
                    "system": s.system,
                })
            })
            .collect();
        json!({"outputs": side(false), "inputs": side(true), "sessions": sessions})
    }

    /// `audio.mic` payload for the default input device.
    pub fn mic_payload(&self) -> Value {
        match self.default_mic() {
            Some(d) => json!({
                "available": true,
                "id": d.id,
                "name": d.name,
                "volume": d.level.map(percent),
                "muted": d.muted,
            }),
            None => json!({
                "available": false, "id": null, "name": null, "volume": null, "muted": null,
            }),
        }
    }
}

/// Windows adapter over `rd-platform-windows::mixer`.
#[cfg(windows)]
pub struct WindowsMixer;

#[cfg(windows)]
fn err(e: rd_platform_windows::Error) -> PlatformError {
    match e {
        rd_platform_windows::Error::NotAvailable(m) => PlatformError::NotAvailable(m),
        rd_platform_windows::Error::Os(m) => PlatformError::Os(m),
    }
}

#[cfg(windows)]
impl Mixer for WindowsMixer {
    fn snapshot(&self) -> Result<MixerSnapshot, PlatformError> {
        let m = rd_platform_windows::mixer::snapshot().map_err(err)?;
        Ok(MixerSnapshot {
            devices: m
                .devices
                .into_iter()
                .map(|d| DeviceSnapshot {
                    id: d.id,
                    name: d.name,
                    capture: d.capture,
                    is_default: d.is_default,
                    level: d.level,
                    muted: d.muted,
                })
                .collect(),
            sessions: m
                .sessions
                .into_iter()
                .map(|s| SessionSnapshot {
                    id: s.id,
                    name: s.name,
                    pid: s.pid,
                    level: s.level,
                    muted: s.muted,
                    peak: s.peak,
                    active: s.active,
                    system: s.system,
                })
                .collect(),
        })
    }

    fn set_session_level(&self, id: &str, level: f32) -> Result<(), PlatformError> {
        rd_platform_windows::mixer::set_session_volume(id, level).map_err(err)
    }

    fn set_session_muted(&self, id: &str, muted: bool) -> Result<(), PlatformError> {
        rd_platform_windows::mixer::set_session_muted(id, muted).map_err(err)
    }

    fn set_device_level(&self, id: &str, level: f32) -> Result<(), PlatformError> {
        rd_platform_windows::mixer::set_device_volume(id, level).map_err(err)
    }

    fn set_device_muted(&self, id: &str, muted: bool) -> Result<(), PlatformError> {
        rd_platform_windows::mixer::set_device_muted(id, muted).map_err(err)
    }

    fn set_default_device(&self, id: &str) -> Result<(), PlatformError> {
        rd_platform_windows::mixer::set_default_device(id).map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> MixerSnapshot {
        MixerSnapshot {
            devices: vec![
                DeviceSnapshot {
                    id: "o1".into(),
                    name: "Speakers".into(),
                    capture: false,
                    is_default: true,
                    level: Some(0.5),
                    muted: Some(false),
                },
                DeviceSnapshot {
                    id: "i1".into(),
                    name: "Mic".into(),
                    capture: true,
                    is_default: true,
                    level: Some(0.8),
                    muted: Some(true),
                },
                DeviceSnapshot {
                    id: "i2".into(),
                    name: "Webcam mic".into(),
                    capture: true,
                    is_default: false,
                    level: None,
                    muted: None,
                },
            ],
            sessions: vec![SessionSnapshot {
                id: "s1".into(),
                name: "chrome".into(),
                pid: 0,
                level: 1.0,
                muted: false,
                peak: Some(0.37),
                active: true,
                system: false,
            }],
        }
    }

    #[test]
    fn devices_payload_shape() {
        let p = sample().devices_payload();
        assert_eq!(p["outputs"][0]["volume"], 50);
        assert_eq!(p["outputs"][0]["default"], true);
        assert_eq!(p["inputs"].as_array().unwrap().len(), 2);
        assert_eq!(p["inputs"][1]["volume"], Value::Null);
        assert_eq!(p["inputs"][1]["muted"], Value::Null);
        assert_eq!(p["sessions"][0]["peak"], 35);
        assert_eq!(p["sessions"][0]["pid"], Value::Null);
        assert_eq!(p["sessions"][0]["volume"], 100);
    }

    #[test]
    fn mic_payload_follows_the_default_input() {
        let p = sample().mic_payload();
        assert_eq!(p["available"], true);
        assert_eq!(p["name"], "Mic");
        assert_eq!(p["volume"], 80);
        assert_eq!(p["muted"], true);
        let none = MixerSnapshot::default().mic_payload();
        assert_eq!(none["available"], false);
        assert_eq!(none["volume"], Value::Null);
    }
}

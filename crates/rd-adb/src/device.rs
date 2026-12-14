use std::collections::BTreeMap;

use tokio::net::TcpStream;

use crate::wire;
use crate::AdbError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceState {
    /// Authorized and ready.
    Device,
    Offline,
    /// The phone has not accepted this computer's USB debugging key.
    Unauthorized,
    Authorizing,
    Connecting,
    Recovery,
    Bootloader,
    Unknown(String),
}

impl DeviceState {
    pub fn parse(s: &str) -> Self {
        match s {
            "device" => Self::Device,
            "offline" => Self::Offline,
            "unauthorized" => Self::Unauthorized,
            "authorizing" => Self::Authorizing,
            "connecting" => Self::Connecting,
            "recovery" => Self::Recovery,
            "bootloader" => Self::Bootloader,
            other => Self::Unknown(other.to_string()),
        }
    }

    /// Only `device` accepts commands.
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Device)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub serial: String,
    pub state: DeviceState,
    pub model: Option<String>,
    pub product: Option<String>,
    pub transport_id: Option<String>,
}

/// Parse `host:devices-l` / `host:track-devices-l` text: one device per line,
/// `<serial> <state> key:value ...` separated by spaces or tabs.
pub fn parse_device_list(text: &str) -> Vec<Device> {
    text.lines()
        .filter_map(|line| {
            let mut it = line.split_whitespace();
            let serial = it.next()?.to_string();
            let state = DeviceState::parse(it.next()?);
            let mut d = Device {
                serial,
                state,
                model: None,
                product: None,
                transport_id: None,
            };
            for kv in it {
                if let Some((k, v)) = kv.split_once(':') {
                    match k {
                        "model" => d.model = Some(v.to_string()),
                        "product" => d.product = Some(v.to_string()),
                        "transport_id" => d.transport_id = Some(v.to_string()),
                        _ => {}
                    }
                }
            }
            Some(d)
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceEvent {
    Added(Device),
    Removed(Device),
    StateChanged {
        device: Device,
        previous: DeviceState,
    },
}

/// Events needed to go from `old` to `new`, ordered by serial. A change of model or
/// product alone is not an event.
pub fn diff_devices(old: &[Device], new: &[Device]) -> Vec<DeviceEvent> {
    let o: BTreeMap<_, _> = old.iter().map(|d| (&d.serial, d)).collect();
    let n: BTreeMap<_, _> = new.iter().map(|d| (&d.serial, d)).collect();
    let mut ev = Vec::new();
    for (serial, d) in &o {
        if !n.contains_key(serial) {
            ev.push(DeviceEvent::Removed((*d).clone()));
        }
    }
    for (serial, d) in &n {
        match o.get(serial) {
            None => ev.push(DeviceEvent::Added((*d).clone())),
            Some(prev) if prev.state != d.state => ev.push(DeviceEvent::StateChanged {
                device: (*d).clone(),
                previous: prev.state.clone(),
            }),
            Some(_) => {}
        }
    }
    ev
}

/// A live `host:track-devices-l` connection. Each frame is the full device list; the
/// tracker diffs it against the previous one. When it returns an error the connection is
/// gone; create a new tracker (the first frame then re-announces every device as `Added`).
#[derive(Debug)]
pub struct DeviceTracker {
    stream: TcpStream,
    known: Vec<Device>,
}

impl DeviceTracker {
    pub(crate) fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            known: Vec::new(),
        }
    }

    pub fn devices(&self) -> &[Device] {
        &self.known
    }

    /// Wait for the next frame. Frames that change nothing yield an empty vec.
    pub async fn next_events(&mut self) -> Result<Vec<DeviceEvent>, AdbError> {
        let payload = wire::read_payload(&mut self.stream).await?;
        let list = parse_device_list(&String::from_utf8_lossy(&payload));
        let ev = diff_devices(&self.known, &list);
        self.known = list;
        Ok(ev)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::assert_is_empty)]
    use super::*;

    #[test]
    fn parses_long_format() {
        let text = "R58M123  device usb:1-1 product:beyond1 model:SM_G973F device:beyond1 transport_id:3\n\
                    emulator-5554\toffline\n\
                    ABCDEF\tunauthorized usb:2-1 transport_id:4\n\n";
        let d = parse_device_list(text);
        assert_eq!(d.len(), 3);
        assert_eq!(d[0].state, DeviceState::Device);
        assert_eq!(d[0].model.as_deref(), Some("SM_G973F"));
        assert_eq!(d[0].transport_id.as_deref(), Some("3"));
        assert_eq!(d[1].state, DeviceState::Offline);
        assert_eq!(d[2].state, DeviceState::Unauthorized);
        assert!(!d[2].state.is_ready());
    }

    #[test]
    fn unknown_state_kept() {
        let d = parse_device_list("x weird-state\n");
        assert_eq!(d[0].state, DeviceState::Unknown("weird-state".into()));
    }

    #[test]
    fn diff_add_remove_change() {
        let a = parse_device_list("a device\nb offline\n");
        let b = parse_device_list("b device\nc device model:M\n");
        let ev = diff_devices(&a, &b);
        assert_eq!(ev.len(), 3);
        assert!(matches!(&ev[0], DeviceEvent::Removed(d) if d.serial == "a"));
        assert!(
            matches!(&ev[1], DeviceEvent::StateChanged { device, previous }
            if device.serial == "b" && *previous == DeviceState::Offline)
        );
        assert!(matches!(&ev[2], DeviceEvent::Added(d) if d.serial == "c"));
        assert!(diff_devices(&b, &b).is_empty());
    }
}

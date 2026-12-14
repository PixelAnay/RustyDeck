//! The adb host protocol over TCP, without parsing `adb.exe` output.
//!
//! * [`AdbClient`] talks to the adb server (default `127.0.0.1:5037`): device list,
//!   `host:track-devices-l` streaming, `reverse` management and device shell commands.
//! * [`DeviceTracker`] turns the track stream into add/remove/state-change events.
//! * [`run_adb_exe`] is the bounded subprocess fallback for commands such as `install`.
//! * [`QuirkTable`] holds per-device workarounds keyed by model and SDK level.

mod client;
mod device;
mod error;
mod install;
mod locate;
mod quirks;
mod runner;
mod wire;

pub use client::{AdbClient, ReconcileOutcome, ReverseRule, ShellOutput, DEFAULT_ADB_ADDR};
pub use device::{
    diff_devices, parse_device_list, Device, DeviceEvent, DeviceState, DeviceTracker,
};
pub use error::AdbError;
pub use install::{install_apk, parse_install_output, InstallError};
pub use locate::{
    locate_adb, locate_adb_in, LocateEnv, ServerGuard, ServerStatus, ADB_EXE, START_INTERVAL,
};
pub use quirks::{QuirkTable, Quirks};
pub use runner::{run_adb_exe, RunOutput};

#[cfg(test)]
mod fake;
#[cfg(test)]
mod tests;

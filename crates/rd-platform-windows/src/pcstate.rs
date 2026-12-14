//! Small read-only views of the PC: power status, which apps use the microphone or camera, and the open windows.
#![allow(unsafe_code, clippy::cast_sign_loss)]

use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, TRUE, WIN32_ERROR};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    REG_QWORD, REG_VALUE_TYPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
};

use crate::Error;

/// Battery and mains state. Every field is `None` when Windows reports it as unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PowerInfo {
    pub on_ac: Option<bool>,
    pub has_battery: Option<bool>,
    pub battery_percent: Option<u8>,
    pub charging: Option<bool>,
    pub saver: Option<bool>,
    pub seconds_left: Option<u32>,
}

/// Map the raw `SYSTEM_POWER_STATUS` bytes. 255 and `u32::MAX` mean unknown; battery flag bit 128 means no battery.
pub fn power_from_raw(ac: u8, flag: u8, percent: u8, status_flag: u8, seconds: u32) -> PowerInfo {
    let on_ac = match ac {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    let has_battery = match flag {
        255 => None,
        f => Some(f & 128 == 0),
    };
    let have = has_battery == Some(true);
    PowerInfo {
        on_ac,
        has_battery,
        battery_percent: (have && percent <= 100).then_some(percent),
        charging: if flag == 255 {
            None
        } else {
            Some(flag & 8 != 0)
        }
        .filter(|_| have),
        saver: (status_flag <= 1).then_some(status_flag == 1),
        seconds_left: (have && seconds != u32::MAX).then_some(seconds),
    }
}

pub fn power_status() -> Result<PowerInfo, Error> {
    let mut s = SYSTEM_POWER_STATUS::default();
    // SAFETY: `s` is a valid out pointer.
    unsafe { GetSystemPowerStatus(&mut s) }.map_err(|e| Error::Os(e.to_string()))?;
    Ok(power_from_raw(
        s.ACLineStatus,
        s.BatteryFlag,
        s.BatteryLifePercent,
        s.SystemStatusFlag,
        s.BatteryLifeTime,
    ))
}

struct Key(HKEY);

impl Key {
    fn open(parent: HKEY, path: &str) -> Option<Self> {
        let mut k = HKEY::default();
        // SAFETY: live HSTRING and a valid out pointer.
        let r = unsafe { RegOpenKeyExW(parent, &HSTRING::from(path), None, KEY_READ, &mut k) };
        (r == ERROR_SUCCESS).then_some(Self(k))
    }

    fn subkeys(&self) -> Vec<String> {
        let mut out = Vec::new();
        for i in 0..512_u32 {
            let mut buf = [0_u16; 512];
            let mut len = 512_u32;
            // SAFETY: `buf` holds `len` UTF-16 units; the optional arguments are null.
            let r: WIN32_ERROR = unsafe {
                RegEnumKeyExW(
                    self.0,
                    i,
                    Some(PWSTR(buf.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if r != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        out
    }

    fn qword(&self, name: &str) -> Option<u64> {
        let mut kind = REG_VALUE_TYPE(0);
        let mut v = 0_u64;
        let mut len = 8_u32;
        // SAFETY: `v` is 8 writable bytes and `len` says so.
        let r = unsafe {
            RegQueryValueExW(
                self.0,
                &HSTRING::from(name),
                None,
                Some(&mut kind),
                Some((&raw mut v).cast::<u8>()),
                Some(&mut len),
            )
        };
        (r == ERROR_SUCCESS && kind == REG_QWORD).then_some(v)
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: opened by `Key::open`, closed once.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

const CONSENT: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

/// An app is using the device now when it has a start time and no stop time after it.
fn in_use(key: &Key) -> bool {
    match (
        key.qword("LastUsedTimeStart"),
        key.qword("LastUsedTimeStop"),
    ) {
        (Some(start), Some(stop)) => start > 0 && stop == 0 || start > stop,
        _ => false,
    }
}

/// App names currently using `capability` (`"microphone"` or `"webcam"`). Windows records this in the registry for
/// the privacy indicator. `None` when the key does not exist (older Windows).
pub fn capability_users(capability: &str) -> Option<Vec<String>> {
    let base = format!(r"{CONSENT}\{capability}");
    let root = Key::open(HKEY_CURRENT_USER, &base)?;
    let mut out = Vec::new();
    for name in root.subkeys() {
        if name == "NonPackaged" {
            let Some(np) = Key::open(HKEY_CURRENT_USER, &format!(r"{base}\NonPackaged")) else {
                continue;
            };
            for app in np.subkeys() {
                if Key::open(HKEY_CURRENT_USER, &format!(r"{base}\NonPackaged\{app}"))
                    .is_some_and(|k| in_use(&k))
                {
                    out.push(display_app(&app));
                }
            }
        } else if Key::open(HKEY_CURRENT_USER, &format!(r"{base}\{name}"))
            .is_some_and(|k| in_use(&k))
        {
            out.push(display_app(&name));
        }
    }
    out.sort();
    out.dedup();
    Some(out)
}

/// `C:#Program Files#Zoom#bin#Zoom.exe` becomes `Zoom`; a package family name loses its publisher hash.
pub fn display_app(raw: &str) -> String {
    let file = raw.rsplit('#').next().unwrap_or(raw);
    let file = file.strip_suffix(".exe").unwrap_or(file);
    let file = file.split('_').next().unwrap_or(file);
    file.rsplit('.')
        .next()
        .filter(|s| !s.is_empty() && file.contains("Microsoft."))
        .unwrap_or(file)
        .to_owned()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub pid: u32,
    pub title: String,
    pub foreground: bool,
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
    // SAFETY: `lparam` is the `&mut Vec<HWND>` passed by `open_windows` for the duration of the enumeration.
    let list = unsafe { &mut *(lparam.0 as *mut Vec<HWND>) };
    list.push(hwnd);
    TRUE
}

/// Visible top-level windows with a title, at most `max`, foreground one flagged. Cloaked windows (other virtual
/// desktops, suspended store apps) and tool windows are left out.
pub fn open_windows(max: usize) -> Result<Vec<WindowInfo>, Error> {
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes into `handles`, which outlives the call.
    unsafe { EnumWindows(Some(collect), LPARAM((&raw mut handles) as isize)) }
        .map_err(|e| Error::Os(e.to_string()))?;
    // SAFETY: no arguments.
    let fg = unsafe { GetForegroundWindow() };
    let mut out = Vec::new();
    for h in handles {
        // SAFETY: plain queries on a window handle that may have closed meanwhile; failures are skipped.
        unsafe {
            if !IsWindowVisible(h).as_bool()
                || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid())
            {
                continue;
            }
            if GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
                continue;
            }
            let mut cloaked = 0_u32;
            if DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4).is_ok()
                && cloaked != 0
            {
                continue;
            }
            let mut buf = [0_u16; 256];
            let n = GetWindowTextW(h, &mut buf);
            if n <= 0 {
                continue;
            }
            let mut pid = 0_u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            out.push(WindowInfo {
                pid,
                title: String::from_utf16_lossy(&buf[..n as usize]),
                foreground: h == fg,
            });
        }
        if out.len() >= max {
            break;
        }
    }
    let _ = PCWSTR::null();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_without_battery() {
        let p = power_from_raw(1, 128, 255, 0, u32::MAX);
        assert_eq!(p.on_ac, Some(true));
        assert_eq!(p.has_battery, Some(false));
        assert_eq!(p.battery_percent, None);
        assert_eq!(p.charging, None);
        assert_eq!(p.seconds_left, None);
        assert_eq!(p.saver, Some(false));
    }

    #[test]
    fn laptop_charging_and_unknowns() {
        let p = power_from_raw(1, 9, 80, 1, 3600);
        assert_eq!(p.battery_percent, Some(80));
        assert_eq!(p.charging, Some(true));
        assert_eq!(p.saver, Some(true));
        let u = power_from_raw(255, 255, 255, 255, u32::MAX);
        assert_eq!(u, PowerInfo::default());
    }

    #[test]
    fn app_names() {
        assert_eq!(display_app("C:#Program Files#Zoom#bin#Zoom.exe"), "Zoom");
        assert_eq!(
            display_app("Microsoft.WindowsCamera_8wekyb3d8bbwe"),
            "WindowsCamera"
        );
        assert_eq!(display_app("Discord"), "Discord");
    }

    #[test]
    fn windows_can_be_listed() {
        assert!(open_windows(50).is_ok());
    }
}

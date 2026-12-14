//! Audio mixer: playback and capture devices, per-app sessions on the default playback device, and the default
//! device. Read with [`snapshot`]; change with the `set_*` functions, which take ids returned by `snapshot`.
//!
//! Nothing here takes a path or a command. Ids are matched against the live device or session list, so an id
//! that is not in the list is rejected.
#![allow(unsafe_code, clippy::redundant_closure_for_method_calls)]

use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateActive,
    AudioSessionStateExpired, EDataFlow, ERole, IAudioSessionControl, IAudioSessionControl2,
    IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::com::{ensure_mta, os_err};
use crate::{clamp_unit, Error};

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    /// True for a microphone or other input, false for an output.
    pub capture: bool,
    pub is_default: bool,
    pub level: Option<f32>,
    pub muted: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionInfo {
    pub id: String,
    pub name: String,
    pub pid: u32,
    pub level: f32,
    pub muted: bool,
    /// Current output peak, 0.0 to 1.0, when the session reports one.
    pub peak: Option<f32>,
    /// False for a session that is open but not producing sound.
    pub active: bool,
    pub system: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MixerInfo {
    pub devices: Vec<DeviceInfo>,
    pub sessions: Vec<SessionInfo>,
}

type WinResult<T> = windows::core::Result<T>;

fn enumerator() -> WinResult<IMMDeviceEnumerator> {
    ensure_mta();
    // SAFETY: plain COM activation with valid arguments.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn take_string(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: `p` came from a COM call that allocates with CoTaskMemAlloc and is freed exactly once here.
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0.cast_const().cast()));
        s
    }
}

fn device_id(dev: &IMMDevice) -> WinResult<String> {
    // SAFETY: valid interface pointer.
    unsafe { dev.GetId() }.map(take_string)
}

fn device_name(dev: &IMMDevice) -> WinResult<String> {
    // SAFETY: valid interface pointers; the PROPVARIANT clears itself on drop.
    unsafe {
        let store = dev.OpenPropertyStore(STGM_READ)?;
        let v = store.GetValue(&PKEY_Device_FriendlyName)?;
        PropVariantToStringAlloc(&v).map(take_string)
    }
}

fn endpoint_volume(dev: &IMMDevice) -> WinResult<IAudioEndpointVolume> {
    // SAFETY: valid interface pointer.
    unsafe { dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }
}

fn flow(capture: bool) -> EDataFlow {
    if capture {
        eCapture
    } else {
        eRender
    }
}

fn default_id(en: &IMMDeviceEnumerator, capture: bool) -> Option<String> {
    // SAFETY: valid interface pointer.
    let dev = unsafe { en.GetDefaultAudioEndpoint(flow(capture), eMultimedia) }.ok()?;
    device_id(&dev).ok()
}

fn read_device(dev: &IMMDevice, capture: bool, default: Option<&str>) -> Option<DeviceInfo> {
    let id = device_id(dev).ok()?;
    let name = device_name(dev).unwrap_or_else(|_| "Audio device".into());
    let (level, muted) = match endpoint_volume(dev) {
        // SAFETY: valid interface pointer.
        Ok(ep) => unsafe {
            (
                ep.GetMasterVolumeLevelScalar().ok().map(clamp_unit),
                ep.GetMute().ok().map(|b| b.as_bool()),
            )
        },
        Err(_) => (None, None),
    };
    Some(DeviceInfo {
        is_default: default == Some(id.as_str()),
        id,
        name,
        capture,
        level,
        muted,
    })
}

pub fn process_name(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    // SAFETY: the handle is closed below; the buffer length is passed in `len`.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0_u16; 520];
        let mut len = 520_u32;
        let r =
            QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let file = path.rsplit(['\\', '/']).next()?;
        Some(file.strip_suffix(".exe").unwrap_or(file).to_owned())
    }
}

struct RawSession {
    ctl: IAudioSessionControl,
    id: String,
    pid: u32,
    system: bool,
    state_active: bool,
}

fn sessions_of(dev: &IMMDevice) -> WinResult<Vec<RawSession>> {
    // SAFETY: valid interface pointers throughout; strings are freed by `take_string`.
    unsafe {
        let mgr = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?;
        let list = mgr.GetSessionEnumerator()?;
        let count = list.GetCount()?;
        let mut out = Vec::new();
        for i in 0..count {
            let Ok(ctl) = list.GetSession(i) else {
                continue;
            };
            let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let state = ctl.GetState().unwrap_or(AudioSessionStateExpired);
            if state == AudioSessionStateExpired {
                continue;
            }
            let Ok(id) = ctl2.GetSessionInstanceIdentifier().map(take_string) else {
                continue;
            };
            out.push(RawSession {
                id,
                pid: ctl2.GetProcessId().unwrap_or(0),
                system: ctl2.IsSystemSoundsSession().0 == 0,
                state_active: state == AudioSessionStateActive,
                ctl,
            });
        }
        Ok(out)
    }
}

/// Session identifiers contain the program's file path. The phone gets a short hash of it instead, which is stable
/// for the life of the session and cannot be turned back into the path.
pub fn opaque_session_id(raw: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in raw.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("s{h:016x}")
}

fn read_session(s: &RawSession) -> Option<SessionInfo> {
    // SAFETY: valid interface pointers.
    unsafe {
        let vol = s.ctl.cast::<ISimpleAudioVolume>().ok()?;
        let level = clamp_unit(vol.GetMasterVolume().ok()?);
        let muted = vol.GetMute().ok()?.as_bool();
        let peak = s
            .ctl
            .cast::<IAudioMeterInformation>()
            .ok()
            .and_then(|m| m.GetPeakValue().ok())
            .map(clamp_unit);
        let display = s.ctl.GetDisplayName().map(take_string).unwrap_or_default();
        let name = if s.system {
            "System sounds".to_owned()
        } else if !display.is_empty() && !display.starts_with('@') {
            display
        } else {
            process_name(s.pid).unwrap_or_else(|| "Unknown app".into())
        };
        Some(SessionInfo {
            id: opaque_session_id(&s.id),
            name,
            pid: s.pid,
            level,
            muted,
            peak,
            active: s.state_active,
            system: s.system,
        })
    }
}

/// All active devices plus the sessions of the default playback device.
pub fn snapshot() -> Result<MixerInfo, Error> {
    let en = enumerator().map_err(|e| os_err(&e))?;
    let mut info = MixerInfo::default();
    for capture in [false, true] {
        let default = default_id(&en, capture);
        // SAFETY: valid interface pointers.
        let list = unsafe { en.EnumAudioEndpoints(flow(capture), DEVICE_STATE_ACTIVE) }
            .map_err(|e| os_err(&e))?;
        // SAFETY: valid interface pointer.
        let count = unsafe { list.GetCount() }.unwrap_or(0);
        for i in 0..count {
            // SAFETY: valid interface pointer, index below the count.
            if let Ok(dev) = unsafe { list.Item(i) } {
                info.devices
                    .extend(read_device(&dev, capture, default.as_deref()));
            }
        }
    }
    // SAFETY: valid interface pointer.
    if let Ok(dev) = unsafe { en.GetDefaultAudioEndpoint(eRender, eMultimedia) } {
        match sessions_of(&dev) {
            Ok(raw) => info.sessions = raw.iter().filter_map(read_session).collect(),
            Err(e) => tracing::debug!(error = %e, "cannot read audio sessions"),
        }
    }
    Ok(info)
}

fn find_device(id: &str) -> Result<IMMDevice, Error> {
    let en = enumerator().map_err(|e| os_err(&e))?;
    for capture in [false, true] {
        // SAFETY: valid interface pointers.
        let Ok(list) = (unsafe { en.EnumAudioEndpoints(flow(capture), DEVICE_STATE_ACTIVE) })
        else {
            continue;
        };
        // SAFETY: valid interface pointer.
        let count = unsafe { list.GetCount() }.unwrap_or(0);
        for i in 0..count {
            // SAFETY: valid interface pointer, index below the count.
            if let Ok(dev) = unsafe { list.Item(i) } {
                if device_id(&dev).is_ok_and(|d| d == id) {
                    return Ok(dev);
                }
            }
        }
    }
    Err(Error::NotAvailable(
        "that audio device is not available".into(),
    ))
}

fn find_session(id: &str) -> Result<ISimpleAudioVolume, Error> {
    let en = enumerator().map_err(|e| os_err(&e))?;
    // SAFETY: valid interface pointer.
    let dev = unsafe { en.GetDefaultAudioEndpoint(eRender, eMultimedia) }
        .map_err(|_| Error::NotAvailable("no audio output device".into()))?;
    let raw = sessions_of(&dev).map_err(|e| os_err(&e))?;
    let s = raw
        .into_iter()
        .find(|s| opaque_session_id(&s.id) == id)
        .ok_or_else(|| Error::NotAvailable("that app is not playing audio any more".into()))?;
    s.ctl.cast::<ISimpleAudioVolume>().map_err(|e| os_err(&e))
}

pub fn set_session_volume(id: &str, level: f32) -> Result<(), Error> {
    let v = find_session(id)?;
    // SAFETY: valid interface pointer; a null event context is allowed.
    unsafe { v.SetMasterVolume(clamp_unit(level), std::ptr::null()) }.map_err(|e| os_err(&e))
}

pub fn set_session_muted(id: &str, muted: bool) -> Result<(), Error> {
    let v = find_session(id)?;
    // SAFETY: valid interface pointer; a null event context is allowed.
    unsafe { v.SetMute(muted, std::ptr::null()) }.map_err(|e| os_err(&e))
}

pub fn set_device_volume(id: &str, level: f32) -> Result<(), Error> {
    let ep = endpoint_volume(&find_device(id)?).map_err(|e| os_err(&e))?;
    // SAFETY: valid interface pointer; a null event context is allowed.
    unsafe { ep.SetMasterVolumeLevelScalar(clamp_unit(level), std::ptr::null()) }
        .map_err(|e| os_err(&e))
}

pub fn set_device_muted(id: &str, muted: bool) -> Result<(), Error> {
    let ep = endpoint_volume(&find_device(id)?).map_err(|e| os_err(&e))?;
    // SAFETY: valid interface pointer; a null event context is allowed.
    unsafe { ep.SetMute(muted, std::ptr::null()) }.map_err(|e| os_err(&e))
}

/// Id of the default capture device, for the microphone widget. `None` when there is no microphone.
pub fn default_capture_id() -> Option<String> {
    default_id(&enumerator().ok()?, true)
}

// The system default device is set through the undocumented `IPolicyConfig` interface, the same one the Sound
// control panel uses. It has been stable since Windows 7. Methods before `SetDefaultEndpoint` are placeholders and
// are never called.
#[allow(
    non_snake_case,
    clippy::transmute_ptr_to_ptr,
    clippy::too_many_arguments,
    clippy::missing_safety_doc,
    clippy::inline_always,
    clippy::ref_as_ptr,
    clippy::borrow_as_ptr
)]
mod policy {
    use windows::core::{IUnknown, IUnknown_Vtbl, PCWSTR};
    use windows::Win32::Media::Audio::ERole;

    #[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    pub unsafe trait IPolicyConfig: IUnknown {
        unsafe fn GetMixFormat(&self) -> windows_core::HRESULT;
        unsafe fn GetDeviceFormat(&self) -> windows_core::HRESULT;
        unsafe fn ResetDeviceFormat(&self) -> windows_core::HRESULT;
        unsafe fn SetDeviceFormat(&self) -> windows_core::HRESULT;
        unsafe fn GetProcessingPeriod(&self) -> windows_core::HRESULT;
        unsafe fn SetProcessingPeriod(&self) -> windows_core::HRESULT;
        unsafe fn GetShareMode(&self) -> windows_core::HRESULT;
        unsafe fn SetShareMode(&self) -> windows_core::HRESULT;
        unsafe fn GetPropertyValue(&self) -> windows_core::HRESULT;
        unsafe fn SetPropertyValue(&self) -> windows_core::HRESULT;
        pub unsafe fn SetDefaultEndpoint(
            &self,
            device_id: PCWSTR,
            role: ERole,
        ) -> windows_core::HRESULT;
        unsafe fn SetEndpointVisibility(&self) -> windows_core::HRESULT;
    }
}

/// Make `id` the default device for all three roles of its kind.
pub fn set_default_device(id: &str) -> Result<(), Error> {
    // Resolve against the live list first so an unknown id never reaches the undocumented interface.
    let _ = find_device(id)?;
    ensure_mta();
    let clsid = windows_core::GUID::from_u128(0x870a_f99c_171d_4f9e_af0d_e63d_f40c_2bc9);
    // SAFETY: COM activation of a known class; `wide` outlives the calls.
    unsafe {
        let cfg: policy::IPolicyConfig =
            CoCreateInstance(&clsid, None, CLSCTX_ALL).map_err(|e| os_err(&e))?;
        let wide = HSTRING::from(id);
        for role in [eConsole, eMultimedia, eCommunications] {
            let role: ERole = role;
            cfg.SetDefaultEndpoint(PCWSTR(wide.as_ptr()), role)
                .ok()
                .map_err(|e| os_err(&e))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read-only: lists the audio devices of the machine that runs the tests (none is fine, for example on CI).
    #[test]
    fn snapshot_reads_the_local_devices() {
        match snapshot() {
            Ok(m) => {
                for d in &m.devices {
                    assert_ne!(d.id, "");
                    assert!(d.level.is_none_or(|l| (0.0..=1.0).contains(&l)));
                }
                assert!(
                    m.devices
                        .iter()
                        .filter(|d| d.is_default && !d.capture)
                        .count()
                        <= 1
                );
                eprintln!("{} devices, {} sessions", m.devices.len(), m.sessions.len());
            }
            Err(e) => eprintln!("no audio here: {e}"),
        }
    }

    #[test]
    fn session_ids_are_opaque_and_stable() {
        let raw = r"{0}.{1}|\\Device\\HarddiskVolume3\\Users\\me\\app.exe%b{0}|1%b23908";
        let id = opaque_session_id(raw);
        assert_eq!(id, opaque_session_id(raw));
        assert_ne!(id, opaque_session_id("other"));
        assert_eq!(id.len(), 17);
        assert!(!id.contains("Users"));
    }

    #[test]
    fn unknown_ids_are_rejected_before_any_change() {
        assert!(set_session_volume("no-such-session", 0.5).is_err());
        assert!(set_device_muted("no-such-device", true).is_err());
        assert!(set_default_device("no-such-device").is_err());
    }
}

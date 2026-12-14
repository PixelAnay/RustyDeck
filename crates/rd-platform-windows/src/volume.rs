//! Master volume and mute of the default playback device through `IAudioEndpointVolume`.

use std::sync::Arc;

use windows::core::Result as WinResult;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback};
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

use crate::com::{ensure_mta, os_err};
use crate::{clamp_unit, Error, VolumeInfo};

fn endpoint() -> Result<IAudioEndpointVolume, Error> {
    ensure_mta();
    // SAFETY: plain COM activation calls with valid arguments; the returned interfaces are reference counted
    // wrappers released on drop.
    #[allow(unsafe_code)]
    let r = unsafe {
        (|| -> WinResult<IAudioEndpointVolume> {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
        })()
    };
    r.map_err(|e| {
        if e.code().0.cast_unsigned() == 0x8007_0490 {
            Error::NotAvailable("no audio output device".into())
        } else {
            os_err(&e)
        }
    })
}

/// Current master level and mute state.
pub fn get_volume() -> Result<VolumeInfo, Error> {
    let ep = endpoint()?;
    // SAFETY: calls on a valid interface pointer owned by `ep`.
    #[allow(unsafe_code)]
    let r = unsafe { (|| Ok((ep.GetMasterVolumeLevelScalar()?, ep.GetMute()?.as_bool())))() };
    let (level, muted) = r.map_err(|e: windows::core::Error| os_err(&e))?;
    Ok(VolumeInfo {
        level: clamp_unit(level),
        muted,
    })
}

/// Sets the master level (clamped to 0.0 to 1.0).
pub fn set_volume(level: f32) -> Result<(), Error> {
    let ep = endpoint()?;
    // SAFETY: call on a valid interface pointer; a null event context is allowed.
    #[allow(unsafe_code)]
    unsafe { ep.SetMasterVolumeLevelScalar(clamp_unit(level), std::ptr::null()) }
        .map_err(|e| os_err(&e))
}

pub fn set_muted(muted: bool) -> Result<(), Error> {
    let ep = endpoint()?;
    // SAFETY: call on a valid interface pointer; a null event context is allowed.
    #[allow(unsafe_code)]
    unsafe { ep.SetMute(muted, std::ptr::null()) }.map_err(|e| os_err(&e))
}

type Callback = Arc<dyn Fn(VolumeInfo) + Send + Sync>;

// The implement macro expands to unsafe COM glue, so the allowance covers this module only.
#[allow(
    unsafe_code,
    clippy::inline_always,
    clippy::borrow_as_ptr,
    clippy::ref_as_ptr
)]
mod notify {
    use super::{clamp_unit, Callback, VolumeInfo};
    use windows::core::{implement, Result as WinResult};
    use windows::Win32::Media::Audio::Endpoints::{
        IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
    };
    use windows::Win32::Media::Audio::AUDIO_VOLUME_NOTIFICATION_DATA;

    #[implement(IAudioEndpointVolumeCallback)]
    pub struct Notify(pub Callback);

    impl IAudioEndpointVolumeCallback_Impl for Notify_Impl {
        fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> WinResult<()> {
            // SAFETY: Windows passes a pointer that is valid for the duration of this call; null is checked.
            if let Some(n) = unsafe { pnotify.as_ref() } {
                (self.0)(VolumeInfo {
                    level: clamp_unit(n.fMasterVolume),
                    muted: n.bMuted.as_bool(),
                });
            }
            Ok(())
        }
    }
}

/// Keeps the change notification registered. Dropping it unregisters.
pub struct VolumeWatch {
    endpoint: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

// SAFETY: IAudioEndpointVolume and the callback object are free threaded COM objects (we joined the MTA), and
// the callback only holds a `Send + Sync` closure.
#[allow(unsafe_code)]
unsafe impl Send for VolumeWatch {}

impl Drop for VolumeWatch {
    fn drop(&mut self) {
        // SAFETY: `callback` was registered on `endpoint` in `watch_volume` and is still alive.
        #[allow(unsafe_code)]
        let r = unsafe { self.endpoint.UnregisterControlChangeNotify(&self.callback) };
        if let Err(e) = r {
            tracing::debug!(error = %e, "cannot unregister volume notification");
        }
    }
}

/// Calls `on_change` with the current value now and after every change of the default device's volume or mute.
/// A switch of the default device is not followed until the watch is restarted.
#[allow(clippy::needless_pass_by_value)]
pub fn watch_volume(on_change: Callback) -> Result<VolumeWatch, Error> {
    let ep = endpoint()?;
    let callback: IAudioEndpointVolumeCallback = notify::Notify(Arc::clone(&on_change)).into();
    // SAFETY: both interfaces are valid; the registration is removed in `Drop` before they are released.
    #[allow(unsafe_code)]
    unsafe { ep.RegisterControlChangeNotify(&callback) }.map_err(|e| os_err(&e))?;
    let watch = VolumeWatch {
        endpoint: ep,
        callback,
    };
    on_change(get_volume()?);
    Ok(watch)
}

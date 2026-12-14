//! OS adapters behind traits (BLUEPRINT 7): media sessions and master volume. Shared logic only sees
//! [`MediaControl`] and [`MasterVolume`]; the `cfg`-gated modules below provide the implementations.
//!
//! The traits are blocking and callback based, which is how the OS APIs work. Sources and the executor wrap them with
//! `spawn_blocking`. Unknown values are `None`, never 0.

pub mod assets;
mod executor;
pub mod macros;
pub mod mixer;
pub mod payload;
pub mod shortcuts;
#[cfg(not(windows))]
mod unsupported;
#[cfg(windows)]
mod windows;

use std::sync::Arc;

pub use assets::{Asset, AssetError, AssetStore};
pub use executor::{builtin_spec, parse_action, PlatformAction, PlatformExecutor};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PlatformError {
    /// This operating system has no adapter for the feature.
    #[error("not supported on this system")]
    NotSupported,
    /// Supported, but nothing to act on right now (no media session, no audio device).
    #[error("{0}")]
    NotAvailable(String),
    #[error("{0}")]
    Os(String),
}

/// Playback state as the panel sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaState {
    Playing,
    Paused,
    Stopped,
    /// Opening or switching track.
    Changing,
    Closed,
}

impl MediaState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Playing => "playing",
            Self::Paused => "paused",
            Self::Stopped => "stopped",
            Self::Changing => "changing",
            Self::Closed => "closed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtworkData {
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// One reading of the current media session.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaSnapshot {
    /// False when no media session exists.
    pub active: bool,
    pub app: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub state: Option<MediaState>,
    pub position_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    /// Unix milliseconds at which `position_ms` was valid.
    pub sampled_unix_ms: u64,
    /// Changes whenever `artwork` is a new image.
    pub artwork_serial: u64,
    pub artwork: Option<Arc<ArtworkData>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCmd {
    Play,
    Pause,
    PlayPause,
    Next,
    Previous,
    SeekMs(u64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VolumeSnapshot {
    /// 0.0 to 1.0.
    pub level: f32,
    pub muted: bool,
}

/// Dropping the guard stops a watch.
pub type WatchGuard = Box<dyn Send>;
pub type MediaCallback = Arc<dyn Fn(MediaSnapshot) + Send + Sync>;
pub type VolumeCallback = Arc<dyn Fn(VolumeSnapshot) + Send + Sync>;

pub trait MediaControl: Send + Sync {
    /// False for an adapter that only returns `NotSupported`.
    fn supported(&self) -> bool {
        true
    }
    fn command(&self, cmd: MediaCmd) -> Result<(), PlatformError>;
    /// Calls `on_change` with the current state at once and after each change. Artwork above `artwork_cap` bytes is
    /// left out.
    fn watch(
        &self,
        artwork_cap: usize,
        on_change: MediaCallback,
    ) -> Result<WatchGuard, PlatformError>;
}

pub trait MasterVolume: Send + Sync {
    /// False for an adapter that only returns `NotSupported`.
    fn supported(&self) -> bool {
        true
    }
    fn get(&self) -> Result<VolumeSnapshot, PlatformError>;
    /// `level` is clamped to 0.0 to 1.0 by the caller; adapters clamp again.
    fn set_level(&self, level: f32) -> Result<(), PlatformError>;
    fn set_muted(&self, muted: bool) -> Result<(), PlatformError>;
    fn watch(&self, on_change: VolumeCallback) -> Result<WatchGuard, PlatformError>;
}

/// Which features this build and OS provide. Published as the `caps` topic entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct Capabilities {
    pub media: bool,
    pub master_volume: bool,
    /// Per-app volume, device list and default devices.
    pub mixer: bool,
    /// Keys and text can be sent to the foreground window.
    pub input: bool,
    /// Programs can be started by launch actions.
    pub launch: bool,
}

impl Capabilities {
    /// Capability names as listed in the `caps` topic.
    pub fn names(self) -> Vec<&'static str> {
        let mut v = Vec::new();
        if self.media {
            v.push("media.control");
        }
        if self.master_volume {
            v.push("audio.master");
        }
        if self.mixer {
            v.extend(["audio.perApp", "audio.devices", "audio.mic"]);
        }
        if self.input {
            v.extend(["input.keys", "input.text"]);
        }
        if self.launch {
            v.push("launch.program");
        }
        v
    }
}

/// The adapters of the running OS plus the shared artwork store.
#[derive(Clone)]
pub struct Platform {
    pub media: Option<Arc<dyn MediaControl>>,
    pub volume: Option<Arc<dyn MasterVolume>>,
    pub assets: Arc<AssetStore>,
    /// Starts programs for `launch` actions. `None` in demo mode and where unsupported.
    pub launcher: Option<Arc<dyn shortcuts::Launcher>>,
    /// Sends keys and text for `keys` and `text` actions.
    pub input: Option<Arc<dyn shortcuts::KeyInput>>,
    /// Devices and per-app sessions. None in demo mode and where unsupported.
    pub mixer: Option<Arc<dyn mixer::Mixer>>,
}

impl Platform {
    pub fn new(
        media: Option<Arc<dyn MediaControl>>,
        volume: Option<Arc<dyn MasterVolume>>,
    ) -> Self {
        Self {
            media,
            volume,
            assets: Arc::new(AssetStore::default()),
            launcher: None,
            input: None,
            mixer: None,
        }
    }

    /// Add the audio mixer adapter.
    #[must_use]
    pub fn with_mixer(mut self, mixer: Option<Arc<dyn mixer::Mixer>>) -> Self {
        self.mixer = mixer;
        self
    }

    /// Add the shortcut adapters (`launch`, `keys`, `text`).
    #[must_use]
    pub fn with_shortcuts(
        mut self,
        launcher: Option<Arc<dyn shortcuts::Launcher>>,
        input: Option<Arc<dyn shortcuts::KeyInput>>,
    ) -> Self {
        self.launcher = launcher;
        self.input = input;
        self
    }

    /// No adapters at all. Used by demo mode so demo clients never touch the real machine.
    pub fn none() -> Self {
        Self::new(None, None)
    }

    /// Demo mode gets no adapters, so demo clients never touch the real machine.
    pub fn for_mode(demo: bool) -> Self {
        if demo {
            Self::none()
        } else {
            Self::detect()
        }
    }

    /// The adapters for the OS this binary runs on.
    pub fn detect() -> Self {
        #[cfg(windows)]
        {
            let w = Arc::new(windows::WindowsPlatform);
            Self::new(Some(w.clone()), Some(w))
                .with_shortcuts(
                    Some(Arc::new(shortcuts::StdLauncher)),
                    Some(Arc::new(shortcuts::WindowsInput)),
                )
                .with_mixer(Some(Arc::new(mixer::WindowsMixer)))
        }
        #[cfg(not(windows))]
        {
            let u = Arc::new(unsupported::Unsupported);
            Self::new(Some(u.clone()), Some(u))
        }
    }

    pub fn capabilities(&self) -> Capabilities {
        Capabilities {
            media: self.media.as_ref().is_some_and(|m| m.supported()),
            master_volume: self.volume.as_ref().is_some_and(|v| v.supported()),
            mixer: self.mixer.as_ref().is_some_and(|m| m.supported()),
            input: self.input.is_some(),
            launch: self.launcher.is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_adapters_means_no_capabilities() {
        let caps = Platform::none().capabilities();
        assert_eq!(caps, Capabilities::default());
        assert_eq!(caps.names().len(), 0);
    }

    #[test]
    fn capability_names_match_the_caps_topic() {
        let caps = Capabilities {
            media: true,
            master_volume: true,
            ..Capabilities::default()
        };
        assert_eq!(caps.names(), ["media.control", "audio.master"]);
        let all = Capabilities {
            mixer: true,
            input: true,
            launch: true,
            ..caps
        };
        assert_eq!(
            all.names(),
            [
                "media.control",
                "audio.master",
                "audio.perApp",
                "audio.devices",
                "audio.mic",
                "input.keys",
                "input.text",
                "launch.program"
            ]
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_reports_both_features() {
        let caps = Platform::detect().capabilities();
        assert!(caps.media && caps.master_volume);
        assert!(caps.mixer && caps.input && caps.launch);
    }

    #[cfg(not(windows))]
    #[test]
    fn other_systems_report_nothing_and_fail_typed() {
        let p = Platform::detect();
        assert_eq!(p.capabilities(), Capabilities::default());
        let m = p.media.expect("adapter");
        assert_eq!(m.command(MediaCmd::Next), Err(PlatformError::NotSupported));
    }
}

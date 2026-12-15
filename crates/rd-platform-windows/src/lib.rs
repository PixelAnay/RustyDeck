//! Windows adapters for media sessions and master volume. This is the only crate in the workspace that calls
//! Windows APIs, so it is the only one that may use `unsafe` (each use has a SAFETY comment).
//!
//! The crate is blocking and callback based; the agent wraps it in async sources. On other operating systems only
//! the plain data types and pure helpers exist.

#[cfg(windows)]
pub mod autostart;
#[cfg(windows)]
pub mod clipboard;
#[cfg(windows)]
mod com;
#[cfg(windows)]
pub mod console;
pub mod cputemp;
#[cfg(windows)]
pub mod input;
#[cfg(windows)]
mod media;
#[cfg(windows)]
pub mod mixer;
#[cfg(windows)]
pub mod msgloop;
#[cfg(windows)]
pub mod pcstate;
#[cfg(windows)]
pub mod shell;
#[cfg(windows)]
mod volume;

#[cfg(windows)]
pub use media::{send_command, watch_media, MediaWatch};
#[cfg(windows)]
pub use volume::{get_volume, set_muted, set_volume, watch_volume, VolumeWatch};

/// Largest artwork the watcher will read, in bytes. Bigger thumbnails are skipped.
pub const MAX_ARTWORK_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// There is nothing to act on, for example no media session is active.
    #[error("{0}")]
    NotAvailable(String),
    /// The OS call failed.
    #[error("{0}")]
    Os(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackStatus {
    Closed,
    Opened,
    Changing,
    Stopped,
    Playing,
    Paused,
}

impl PlaybackStatus {
    /// Maps `GlobalSystemMediaTransportControlsSessionPlaybackStatus` values (0 to 5).
    pub fn from_raw(raw: i32) -> Option<Self> {
        Some(match raw {
            0 => Self::Closed,
            1 => Self::Opened,
            2 => Self::Changing,
            3 => Self::Stopped,
            4 => Self::Playing,
            5 => Self::Paused,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artwork {
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct MediaInfo {
    /// False when no media session exists. All other fields are then empty.
    pub active: bool,
    pub app: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub status: Option<PlaybackStatus>,
    pub position_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    /// Unix time in milliseconds at which `position_ms` was valid.
    pub sampled_unix_ms: u64,
    pub can_seek: bool,
    pub can_play_pause: bool,
    pub can_next: bool,
    pub can_prev: bool,
    /// Changes whenever `artwork` holds a new image, so consumers can skip re-storing the same bytes.
    pub artwork_serial: u64,
    pub artwork: Option<std::sync::Arc<Artwork>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    SeekMs(u64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VolumeInfo {
    /// Master level from 0.0 to 1.0.
    pub level: f32,
    pub muted: bool,
}

/// Clamp a level to 0.0 to 1.0. NaN becomes 0.0.
pub fn clamp_unit(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

const TICKS_PER_MS: i64 = 10_000;
/// 100 ns ticks between 1601-01-01 and 1970-01-01.
const EPOCH_DELTA_TICKS: i64 = 116_444_736_000_000_000;

/// Converts a Windows `DateTime` (100 ns ticks since 1601) to Unix milliseconds. `None` before 1970.
pub fn ticks_to_unix_ms(ticks: i64) -> Option<u64> {
    let t = ticks.checked_sub(EPOCH_DELTA_TICKS)?;
    u64::try_from(t / TICKS_PER_MS).ok()
}

/// Position of a timeline now. Sessions report a position and when it was valid; while playing it keeps moving.
/// Returns `None` when the app reports no usable timeline (duration 0).
pub fn extrapolate_position(
    position_ms: u64,
    duration_ms: u64,
    updated_unix_ms: Option<u64>,
    now_unix_ms: u64,
    playing: bool,
) -> Option<u64> {
    if duration_ms == 0 {
        return None;
    }
    let mut pos = position_ms;
    if playing {
        if let Some(u) = updated_unix_ms {
            pos = pos.saturating_add(now_unix_ms.saturating_sub(u));
        }
    }
    Some(pos.min(duration_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mapping() {
        assert_eq!(PlaybackStatus::from_raw(4), Some(PlaybackStatus::Playing));
        assert_eq!(PlaybackStatus::from_raw(5), Some(PlaybackStatus::Paused));
        assert_eq!(PlaybackStatus::from_raw(0), Some(PlaybackStatus::Closed));
        assert_eq!(PlaybackStatus::from_raw(9), None);
    }

    #[test]
    fn clamp() {
        assert!((clamp_unit(1.5) - 1.0).abs() < f32::EPSILON);
        assert!(clamp_unit(-3.0).abs() < f32::EPSILON);
        assert!(clamp_unit(f32::NAN).abs() < f32::EPSILON);
        assert!((clamp_unit(0.25) - 0.25).abs() < f32::EPSILON);
    }

    #[test]
    fn ticks() {
        assert_eq!(ticks_to_unix_ms(EPOCH_DELTA_TICKS), Some(0));
        assert_eq!(
            ticks_to_unix_ms(EPOCH_DELTA_TICKS + 5 * TICKS_PER_MS),
            Some(5)
        );
        assert_eq!(ticks_to_unix_ms(0), None);
    }

    #[test]
    fn position_moves_only_while_playing() {
        assert_eq!(
            extrapolate_position(1000, 10_000, Some(100), 600, true),
            Some(1500)
        );
        assert_eq!(
            extrapolate_position(1000, 10_000, Some(100), 600, false),
            Some(1000)
        );
        assert_eq!(
            extrapolate_position(9900, 10_000, Some(0), 5000, true),
            Some(10_000)
        );
        assert_eq!(extrapolate_position(5, 0, Some(0), 5000, true), None);
    }
}

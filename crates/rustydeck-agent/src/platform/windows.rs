//! Adapter over `rd-platform-windows`.

use std::sync::Arc;

use rd_platform_windows as w;

use super::{
    ArtworkData, MasterVolume, MediaCallback, MediaCmd, MediaControl, MediaSnapshot, MediaState,
    PlatformError, VolumeCallback, VolumeSnapshot, WatchGuard,
};

pub struct WindowsPlatform;

fn err(e: w::Error) -> PlatformError {
    match e {
        w::Error::NotAvailable(m) => PlatformError::NotAvailable(m),
        w::Error::Os(m) => PlatformError::Os(m),
    }
}

fn state(s: w::PlaybackStatus) -> MediaState {
    match s {
        w::PlaybackStatus::Closed => MediaState::Closed,
        w::PlaybackStatus::Opened | w::PlaybackStatus::Changing => MediaState::Changing,
        w::PlaybackStatus::Stopped => MediaState::Stopped,
        w::PlaybackStatus::Playing => MediaState::Playing,
        w::PlaybackStatus::Paused => MediaState::Paused,
    }
}

fn snapshot(i: w::MediaInfo) -> MediaSnapshot {
    MediaSnapshot {
        active: i.active,
        app: i.app,
        title: i.title,
        artist: i.artist,
        album: i.album,
        state: i.status.map(state),
        position_ms: i.position_ms,
        duration_ms: i.duration_ms,
        sampled_unix_ms: i.sampled_unix_ms,
        artwork_serial: i.artwork_serial,
        artwork: i.artwork.map(|a| {
            Arc::new(ArtworkData {
                mime: a.mime.clone(),
                bytes: a.bytes.clone(),
            })
        }),
    }
}

impl MediaControl for WindowsPlatform {
    fn command(&self, cmd: MediaCmd) -> Result<(), PlatformError> {
        let c = match cmd {
            MediaCmd::Play => w::MediaCommand::Play,
            MediaCmd::Pause => w::MediaCommand::Pause,
            MediaCmd::PlayPause => w::MediaCommand::PlayPause,
            MediaCmd::Next => w::MediaCommand::Next,
            MediaCmd::Previous => w::MediaCommand::Previous,
            MediaCmd::SeekMs(ms) => w::MediaCommand::SeekMs(ms),
        };
        w::send_command(c).map_err(err)
    }

    fn watch(
        &self,
        artwork_cap: usize,
        on_change: MediaCallback,
    ) -> Result<WatchGuard, PlatformError> {
        let watch =
            w::watch_media(artwork_cap, Arc::new(move |i| on_change(snapshot(i)))).map_err(err)?;
        Ok(Box::new(watch))
    }
}

impl MasterVolume for WindowsPlatform {
    fn get(&self) -> Result<VolumeSnapshot, PlatformError> {
        let v = w::get_volume().map_err(err)?;
        Ok(VolumeSnapshot {
            level: v.level,
            muted: v.muted,
        })
    }

    fn set_level(&self, level: f32) -> Result<(), PlatformError> {
        w::set_volume(w::clamp_unit(level)).map_err(err)
    }

    fn set_muted(&self, muted: bool) -> Result<(), PlatformError> {
        w::set_muted(muted).map_err(err)
    }

    fn watch(&self, on_change: VolumeCallback) -> Result<WatchGuard, PlatformError> {
        let watch = w::watch_volume(Arc::new(move |v| {
            on_change(VolumeSnapshot {
                level: v.level,
                muted: v.muted,
            });
        }))
        .map_err(err)?;
        Ok(Box::new(watch))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mapping() {
        assert_eq!(state(w::PlaybackStatus::Opened), MediaState::Changing);
        assert_eq!(state(w::PlaybackStatus::Playing), MediaState::Playing);
        assert_eq!(state(w::PlaybackStatus::Closed), MediaState::Closed);
    }

    /// Talks to the real Windows media and audio services. Run with `--ignored --nocapture`.
    #[test]
    #[ignore = "uses the real Windows audio endpoint and media sessions"]
    fn real_os_volume_and_media() {
        let p = WindowsPlatform;
        let before = MasterVolume::get(&p).expect("read master volume");
        println!("master volume: {before:?}");
        assert!((0.0..=1.0).contains(&before.level));

        let (tx, rx) = std::sync::mpsc::channel();
        let guard = MasterVolume::watch(
            &p,
            Arc::new(move |v| {
                let _ = tx.send(v);
            }),
        )
        .expect("watch volume");
        MasterVolume::set_muted(&p, !before.muted).expect("toggle mute");
        // The OS may report the current state once at registration; wait for the toggled one.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let changed = loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let v = rx.recv_timeout(left).expect("change callback");
            println!("volume callback: {v:?}");
            if v.muted != before.muted {
                break v;
            }
        };
        assert_ne!(changed.muted, before.muted);
        MasterVolume::set_muted(&p, before.muted).expect("restore mute");
        drop(guard);
        let after = MasterVolume::get(&p).expect("read again");
        assert_eq!(after.muted, before.muted);

        let (mtx, mrx) = std::sync::mpsc::channel();
        let mguard = MediaControl::watch(
            &p,
            2 * 1024 * 1024,
            Arc::new(move |s| {
                let _ = mtx.send(s);
            }),
        )
        .expect("watch media");
        let first = mrx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("first media snapshot");
        println!(
            "media: active={} app={:?} title={:?} state={:?} pos={:?} dur={:?} artwork_bytes={:?}",
            first.active,
            first.app,
            first.title,
            first.state,
            first.position_ms,
            first.duration_ms,
            first.artwork.as_ref().map(|a| a.bytes.len())
        );
        drop(mguard);
    }
}

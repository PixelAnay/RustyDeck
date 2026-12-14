//! Media sessions through `GlobalSystemMediaTransportControlsSessionManager`. Event driven: the manager and the
//! current session raise events, the watcher thread reads a snapshot after a short debounce.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
};
use windows::Storage::Streams::DataReader;

use crate::com::{ensure_mta, os_err};
use crate::{
    extrapolate_position, ticks_to_unix_ms, Artwork, Error, MediaCommand, MediaInfo, PlaybackStatus,
};

type MediaProps = windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties;

const DEBOUNCE: Duration = Duration::from_millis(80);
const ART_RETRIES: u8 = 3;

fn manager() -> Result<Manager, Error> {
    ensure_mta();
    Manager::RequestAsync()
        .and_then(|op| op.join())
        .map_err(|e| os_err(&e))
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Runs one transport command against the current session.
pub fn send_command(cmd: MediaCommand) -> Result<(), Error> {
    let session = manager()?
        .GetCurrentSession()
        .map_err(|_| Error::NotAvailable("no active media session".into()))?;
    let op = match cmd {
        MediaCommand::Play => session.TryPlayAsync(),
        MediaCommand::Pause => session.TryPauseAsync(),
        MediaCommand::PlayPause => session.TryTogglePlayPauseAsync(),
        MediaCommand::Stop => session.TryStopAsync(),
        MediaCommand::Next => session.TrySkipNextAsync(),
        MediaCommand::Previous => session.TrySkipPreviousAsync(),
        MediaCommand::SeekMs(ms) => {
            let ticks = i64::try_from(ms.saturating_mul(10_000)).unwrap_or(i64::MAX);
            session.TryChangePlaybackPositionAsync(ticks)
        }
    }
    .map_err(|e| os_err(&e))?;
    if op.join().map_err(|e| os_err(&e))? {
        Ok(())
    } else {
        Err(Error::NotAvailable(
            "the media app rejected the command".into(),
        ))
    }
}

fn text(s: &windows::core::HSTRING) -> Option<String> {
    let s = s.to_string();
    (!s.is_empty()).then_some(s)
}

fn read_artwork(props: &MediaProps, cap: usize) -> Result<Option<Artwork>, Error> {
    let Ok(thumb) = props.Thumbnail() else {
        return Ok(None);
    };
    let stream = thumb
        .OpenReadAsync()
        .and_then(|o| o.join())
        .map_err(|e| os_err(&e))?;
    let size = stream.Size().map_err(|e| os_err(&e))?;
    let Ok(len) = u32::try_from(size) else {
        return Ok(None);
    };
    if len == 0 || len as usize > cap {
        return Ok(None);
    }
    let input = stream.GetInputStreamAt(0).map_err(|e| os_err(&e))?;
    let reader = DataReader::CreateDataReader(&input).map_err(|e| os_err(&e))?;
    let loaded = reader
        .LoadAsync(len)
        .and_then(|o| o.join())
        .map_err(|e| os_err(&e))?;
    let mut bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut bytes).map_err(|e| os_err(&e))?;
    let mime = stream
        .ContentType()
        .ok()
        .and_then(|m| text(&m))
        .unwrap_or_else(|| "image/jpeg".into());
    Ok(Some(Artwork { mime, bytes }))
}

/// Per track artwork cache owned by the watcher thread.
#[derive(Default)]
struct ArtCache {
    key: Option<(String, String, String, String)>,
    art: Option<Arc<Artwork>>,
    attempts: u8,
    serial: u64,
}

fn snapshot(session: &Session, cap: usize, cache: &mut ArtCache) -> Result<MediaInfo, Error> {
    let props: MediaProps = session
        .TryGetMediaPropertiesAsync()
        .and_then(|o| o.join())
        .map_err(|e| os_err(&e))?;
    let title = props.Title().ok().and_then(|s| text(&s));
    let artist = props.Artist().ok().and_then(|s| text(&s));
    let album = props.AlbumTitle().ok().and_then(|s| text(&s));
    let app = session.SourceAppUserModelId().ok().and_then(|s| text(&s));

    let (status, controls) = match session.GetPlaybackInfo() {
        Ok(pb) => (
            pb.PlaybackStatus()
                .ok()
                .and_then(|s| PlaybackStatus::from_raw(s.0)),
            pb.Controls().ok(),
        ),
        Err(_) => (None, None),
    };
    let playing = status == Some(PlaybackStatus::Playing);

    let (mut position_ms, mut duration_ms, mut updated) = (None, None, None);
    if let Ok(tl) = session.GetTimelineProperties() {
        let ms = |t: windows::Foundation::TimeSpan| u64::try_from(t.Duration / 10_000).ok();
        let start = tl.StartTime().ok().and_then(ms).unwrap_or(0);
        let end = tl.EndTime().ok().and_then(ms).unwrap_or(0);
        let pos = tl
            .Position()
            .ok()
            .and_then(ms)
            .unwrap_or(0)
            .saturating_sub(start);
        let dur = end.saturating_sub(start);
        updated = tl
            .LastUpdatedTime()
            .ok()
            .and_then(|d| ticks_to_unix_ms(d.UniversalTime));
        let now = now_unix_ms();
        position_ms = extrapolate_position(pos, dur, updated, now, playing);
        duration_ms = (dur > 0).then_some(dur);
    }
    let _ = updated;

    let key = (
        title.clone().unwrap_or_default(),
        artist.clone().unwrap_or_default(),
        album.clone().unwrap_or_default(),
        app.clone().unwrap_or_default(),
    );
    if cache.key.as_ref() != Some(&key) {
        *cache = ArtCache {
            key: Some(key),
            serial: cache.serial,
            ..ArtCache::default()
        };
    }
    if cache.art.is_none() && cache.attempts < ART_RETRIES {
        cache.attempts += 1;
        match read_artwork(&props, cap) {
            Ok(Some(a)) => {
                cache.art = Some(Arc::new(a));
                cache.serial += 1;
            }
            Ok(None) => {}
            Err(e) => tracing::debug!(error = %e, "cannot read artwork"),
        }
    }

    let flag = |f: Option<bool>| f.unwrap_or(false);
    Ok(MediaInfo {
        active: true,
        app,
        title,
        artist,
        album,
        status,
        position_ms,
        duration_ms,
        sampled_unix_ms: now_unix_ms(),
        can_seek: flag(
            controls
                .as_ref()
                .and_then(|c| c.IsPlaybackPositionEnabled().ok()),
        ),
        can_play_pause: flag(
            controls
                .as_ref()
                .and_then(|c| c.IsPlayPauseToggleEnabled().ok()),
        ),
        can_next: flag(controls.as_ref().and_then(|c| c.IsNextEnabled().ok())),
        can_prev: flag(controls.as_ref().and_then(|c| c.IsPreviousEnabled().ok())),
        artwork_serial: cache.serial,
        artwork: cache.art.clone(),
    })
}

enum Msg {
    /// The current session object changed.
    Session,
    /// Something about the current session changed.
    Dirty,
    Stop,
}

/// Event registrations on one session. Removed on drop.
struct Hooks {
    session: Session,
    tokens: [i64; 3],
}

impl Hooks {
    fn new(session: Session, tx: &Sender<Msg>) -> Result<Self, Error> {
        let dirty = |tx: &Sender<Msg>| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(Msg::Dirty);
            }
        };
        let f1 = dirty(tx);
        let f2 = dirty(tx);
        let f3 = dirty(tx);
        let t1 = session
            .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                f1();
                Ok(())
            }))
            .map_err(|e| os_err(&e))?;
        let t2 = session
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                f2();
                Ok(())
            }))
            .map_err(|e| os_err(&e))?;
        let t3 = session
            .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                f3();
                Ok(())
            }))
            .map_err(|e| os_err(&e))?;
        Ok(Self {
            session,
            tokens: [t1, t2, t3],
        })
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

/// Keeps the watcher thread alive. Dropping it unsubscribes and joins the thread.
pub struct MediaWatch {
    tx: Sender<Msg>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for MediaWatch {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

type Callback = Arc<dyn Fn(MediaInfo) + Send + Sync>;

/// Starts watching media sessions. `on_change` runs on the watcher thread with the first snapshot at once and then
/// after every change. Artwork bigger than `artwork_cap` bytes is skipped.
pub fn watch_media(artwork_cap: usize, on_change: Callback) -> Result<MediaWatch, Error> {
    let (tx, rx) = mpsc::channel::<Msg>();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), Error>>();
    let thread_tx = tx.clone();
    let thread = std::thread::Builder::new()
        .name("rd-media-watch".into())
        .spawn(move || {
            let mgr = match manager() {
                Ok(m) => m,
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            let sess_tx = thread_tx.clone();
            let mgr_token = mgr.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                let _ = sess_tx.send(Msg::Session);
                Ok(())
            }));
            let mgr_token = match mgr_token {
                Ok(t) => t,
                Err(e) => {
                    let _ = ready_tx.send(Err(os_err(&e)));
                    return;
                }
            };
            let _ = ready_tx.send(Ok(()));
            run_loop(&mgr, &thread_tx, &rx, artwork_cap, &on_change);
            let _ = mgr.RemoveCurrentSessionChanged(mgr_token);
        })
        .map_err(|e| Error::Os(e.to_string()))?;
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(MediaWatch {
            tx,
            thread: Some(thread),
        }),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(e)
        }
        Err(_) => Err(Error::Os("media watcher thread died".into())),
    }
}

fn emit(hooks: Option<&Hooks>, cap: usize, cache: &mut ArtCache, on_change: &Callback) {
    let info = match hooks {
        None => MediaInfo {
            sampled_unix_ms: now_unix_ms(),
            ..MediaInfo::default()
        },
        Some(h) => match snapshot(&h.session, cap, cache) {
            Ok(i) => i,
            Err(e) => {
                tracing::debug!(error = %e, "cannot read media session");
                return;
            }
        },
    };
    on_change(info);
}

fn run_loop(
    mgr: &Manager,
    tx: &Sender<Msg>,
    rx: &mpsc::Receiver<Msg>,
    cap: usize,
    on_change: &Callback,
) {
    let mut cache = ArtCache::default();
    let mut hooks = rehook(mgr, tx);
    emit(hooks.as_ref(), cap, &mut cache, on_change);
    'outer: loop {
        let mut session_changed = false;
        match rx.recv() {
            Ok(Msg::Stop) | Err(_) => break,
            Ok(Msg::Session) => session_changed = true,
            Ok(Msg::Dirty) => {}
        }
        // Collapse a burst of events into one snapshot.
        loop {
            match rx.recv_timeout(DEBOUNCE) {
                Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => break 'outer,
                Ok(Msg::Session) => session_changed = true,
                Ok(Msg::Dirty) => {}
                Err(RecvTimeoutError::Timeout) => break,
            }
        }
        if session_changed {
            drop(hooks.take());
            hooks = rehook(mgr, tx);
        }
        emit(hooks.as_ref(), cap, &mut cache, on_change);
    }
}

fn rehook(mgr: &Manager, tx: &Sender<Msg>) -> Option<Hooks> {
    let session = mgr.GetCurrentSession().ok()?;
    match Hooks::new(session, tx) {
        Ok(h) => Some(h),
        Err(e) => {
            tracing::warn!(error = %e, "cannot subscribe to media session events");
            None
        }
    }
}

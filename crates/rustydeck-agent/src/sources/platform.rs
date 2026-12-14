//! Event-driven sources over the platform adapters: `media.now` and `audio.master`.
//!
//! Each source starts its OS watch when the first client subscribes and drops it when demand ends (see
//! `demand.rs`). Nothing polls; the media source only re-publishes the moving position once per second while a
//! track with a known duration is playing.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::future::BoxFuture;
use tokio::sync::watch;

use crate::platform::payload::{media_payload, volume_payload};
use crate::platform::{
    AssetStore, MasterVolume, MediaControl, MediaSnapshot, MediaState, PlatformError,
    VolumeSnapshot, WatchGuard,
};
use crate::source::{Source, SourceCtx, SourceError, TopicSpec};

const RETRY: Duration = Duration::from_secs(5);
const POSITION_TICK: Duration = Duration::from_secs(1);
const MEDIA_TOPIC: &str = "media.now";
const VOLUME_TOPIC: &str = "audio.master";

const MEDIA_SPECS: &[TopicSpec] = &[TopicSpec {
    name: MEDIA_TOPIC,
    min_interval: Duration::from_millis(100),
}];
const VOLUME_SPECS: &[TopicSpec] = &[TopicSpec {
    name: VOLUME_TOPIC,
    min_interval: Duration::from_millis(50),
}];

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Stop a watch off the async threads: dropping one joins an OS thread or unregisters a COM callback.
async fn release(guard: WatchGuard) {
    let _ = tokio::task::spawn_blocking(move || drop(guard)).await;
}

/// Report why a watch could not start. Returns `false` when retrying is pointless.
fn report_start_failure(ctx: &SourceCtx, topic: &str, e: &PlatformError) -> bool {
    match e {
        PlatformError::NotSupported => {
            ctx.unavailable(topic, "not_supported");
            false
        }
        other => {
            tracing::warn!(topic, error = %other, "platform watch failed to start");
            ctx.unavailable(topic, "not_available");
            true
        }
    }
}

pub struct MediaSource {
    media: Arc<dyn MediaControl>,
    assets: Arc<AssetStore>,
}

impl MediaSource {
    pub fn new(media: Arc<dyn MediaControl>, assets: Arc<AssetStore>) -> Self {
        Self { media, assets }
    }
}

/// Remembers which artwork serial is already in the store.
#[derive(Default)]
struct ArtCache {
    serial: Option<u64>,
    id: Option<String>,
}

impl ArtCache {
    fn id_for(&mut self, s: &MediaSnapshot, store: &AssetStore) -> Option<String> {
        if self.serial != Some(s.artwork_serial) {
            self.serial = Some(s.artwork_serial);
            self.id = s.artwork.as_ref().and_then(|a| {
                store
                    .put(&a.mime, a.bytes.clone())
                    .map_err(|e| tracing::debug!(error = %e, "artwork not stored"))
                    .ok()
            });
        }
        self.id.clone()
    }
}

impl Source for MediaSource {
    fn id(&self) -> &'static str {
        "media"
    }

    fn topics(&self) -> &[TopicSpec] {
        MEDIA_SPECS
    }

    fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
        let media = Arc::clone(&self.media);
        let assets = Arc::clone(&self.assets);
        Box::pin(async move {
            let cancel = ctx.cancelled();
            loop {
                let (tx, mut rx) = watch::channel::<Option<MediaSnapshot>>(None);
                let m = Arc::clone(&media);
                let started = tokio::task::spawn_blocking(move || {
                    m.watch(
                        assets_cap(),
                        Arc::new(move |s| {
                            tx.send_replace(Some(s));
                        }),
                    )
                })
                .await
                .map_err(|e| SourceError::Join(e.to_string()))?;
                let guard = match started {
                    Ok(g) => g,
                    Err(e) => {
                        if report_start_failure(&ctx, MEDIA_TOPIC, &e) && ctx.sleep(RETRY).await {
                            continue;
                        }
                        cancel.cancelled().await;
                        return Ok(());
                    }
                };
                let mut art = ArtCache::default();
                let mut last: Option<MediaSnapshot> = None;
                loop {
                    if let Some(s) = &last {
                        let id = art.id_for(s, &assets);
                        ctx.publish(MEDIA_TOPIC, media_payload(s, now_unix_ms(), id.as_deref()));
                    }
                    let ticking = last.as_ref().is_some_and(|s| {
                        s.state == Some(MediaState::Playing) && s.duration_ms.is_some_and(|d| d > 0)
                    });
                    tokio::select! {
                        () = cancel.cancelled() => {
                            release(guard).await;
                            return Ok(());
                        }
                        r = rx.changed() => {
                            if r.is_err() {
                                break;
                            }
                            last.clone_from(&rx.borrow_and_update());
                        }
                        () = tokio::time::sleep(POSITION_TICK), if ticking => {}
                    }
                }
                release(guard).await;
                if !ctx.sleep(RETRY).await {
                    return Ok(());
                }
            }
        })
    }
}

fn assets_cap() -> usize {
    crate::platform::assets::MAX_ASSET_BYTES
}

pub struct VolumeSource {
    volume: Arc<dyn MasterVolume>,
}

impl VolumeSource {
    pub fn new(volume: Arc<dyn MasterVolume>) -> Self {
        Self { volume }
    }
}

impl Source for VolumeSource {
    fn id(&self) -> &'static str {
        "audio"
    }

    fn topics(&self) -> &[TopicSpec] {
        VOLUME_SPECS
    }

    fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
        let volume = Arc::clone(&self.volume);
        Box::pin(async move {
            let cancel = ctx.cancelled();
            loop {
                let (tx, mut rx) = watch::channel::<Option<VolumeSnapshot>>(None);
                let v = Arc::clone(&volume);
                let started = tokio::task::spawn_blocking(move || {
                    let guard = v.watch(Arc::new(move |s| {
                        tx.send_replace(Some(s));
                    }))?;
                    // The first reading, in case the OS does not call back at registration.
                    Ok::<_, PlatformError>((guard, v.get()?))
                })
                .await
                .map_err(|e| SourceError::Join(e.to_string()))?;
                let (guard, first) = match started {
                    Ok(x) => x,
                    Err(e) => {
                        if report_start_failure(&ctx, VOLUME_TOPIC, &e) && ctx.sleep(RETRY).await {
                            continue;
                        }
                        cancel.cancelled().await;
                        return Ok(());
                    }
                };
                ctx.publish(VOLUME_TOPIC, volume_payload(first));
                loop {
                    tokio::select! {
                        () = cancel.cancelled() => {
                            release(guard).await;
                            return Ok(());
                        }
                        r = rx.changed() => {
                            if r.is_err() {
                                break;
                            }
                            let snap = *rx.borrow_and_update();
                            if let Some(s) = snap {
                                ctx.publish(VOLUME_TOPIC, volume_payload(s));
                            }
                        }
                    }
                }
                release(guard).await;
                if !ctx.sleep(RETRY).await {
                    return Ok(());
                }
            }
        })
    }
}

//! `audio.devices` and `audio.mic` (BLUEPRINT M6.4): the mixer is read on a timer while a client watches either
//! topic. Core Audio also offers change callbacks, but session meters need polling anyway, and one read of a few
//! devices is cheap.

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;

use crate::platform::mixer::Mixer;
use crate::platform::PlatformError;
use crate::source::{Source, SourceCtx, SourceError, TopicSpec};

const DEVICES: &str = "audio.devices";
const MIC: &str = "audio.mic";
const RETRY: Duration = Duration::from_secs(5);

const SPECS: &[TopicSpec] = &[
    TopicSpec {
        name: DEVICES,
        min_interval: Duration::from_millis(500),
    },
    TopicSpec {
        name: MIC,
        min_interval: Duration::from_millis(500),
    },
];

pub struct MixerSource {
    mixer: Arc<dyn Mixer>,
}

impl MixerSource {
    pub fn new(mixer: Arc<dyn Mixer>) -> Self {
        Self { mixer }
    }
}

impl Source for MixerSource {
    fn id(&self) -> &'static str {
        "audio.mixer"
    }

    fn topics(&self) -> &[TopicSpec] {
        SPECS
    }

    fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
        let mixer = Arc::clone(&self.mixer);
        Box::pin(async move {
            loop {
                let m = Arc::clone(&mixer);
                let read = tokio::task::spawn_blocking(move || m.snapshot())
                    .await
                    .map_err(|e| SourceError::Join(e.to_string()))?;
                let wait = match read {
                    Ok(snap) => {
                        ctx.publish(DEVICES, snap.devices_payload());
                        ctx.publish(MIC, snap.mic_payload());
                        ctx.interval()
                    }
                    Err(PlatformError::NotSupported) => {
                        ctx.unavailable(DEVICES, "not_supported");
                        ctx.unavailable(MIC, "not_supported");
                        RETRY * 6
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "cannot read the audio mixer");
                        ctx.unavailable(DEVICES, "not_available");
                        ctx.unavailable(MIC, "not_available");
                        RETRY
                    }
                };
                if !ctx.sleep(wait).await {
                    return Ok(());
                }
            }
        })
    }
}

//! The `Source` trait and the context a source uses to talk to the hub (BLUEPRINT 7.3).

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde::Serialize;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::hub::{Demand, Hub};

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error("sampling task failed: {0}")]
    Join(String),
    #[error("{0}")]
    Other(String),
}

#[derive(Debug, Clone, Copy)]
pub struct TopicSpec {
    pub name: &'static str,
    /// The source never samples faster than this, whatever a client asks for.
    pub min_interval: Duration,
}

pub trait Source: Send + Sync + 'static {
    /// Stable id for logs and diagnostics.
    fn id(&self) -> &'static str;
    /// Topics this source publishes.
    fn topics(&self) -> &[TopicSpec];
    /// Base system metrics run while any client is connected, not only while their topic is watched.
    fn while_connected(&self) -> bool {
        false
    }
    /// Runs while demanded. Returns when `ctx.cancelled()` fires.
    fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>>;
}

/// Handle a running source holds to the hub.
#[derive(Clone)]
pub struct SourceCtx {
    hub: Arc<Hub>,
    cancel: CancellationToken,
    specs: Vec<TopicSpec>,
}

impl SourceCtx {
    pub fn new(hub: Arc<Hub>, cancel: CancellationToken, specs: Vec<TopicSpec>) -> Self {
        Self { hub, cancel, specs }
    }

    /// Publish a full value; the hub diffs it against the last one.
    pub fn publish(&self, topic: &str, value: impl Serialize) {
        match serde_json::to_value(value) {
            Ok(v) => self.hub.publish(topic, v),
            Err(e) => tracing::error!(topic, error = %e, "cannot serialize topic value"),
        }
    }

    /// Mark a topic as unavailable with a reason the panel can show.
    pub fn unavailable(&self, topic: &str, reason: &str) {
        self.hub.set_unavailable(topic, reason);
    }

    pub fn cancelled(&self) -> CancellationToken {
        self.cancel.clone()
    }

    pub fn demand(&self, topic: &str) -> watch::Receiver<Demand> {
        self.hub.demand(topic)
    }

    /// Sampling interval: the fastest demanded rate over this source's topics, never below a topic's minimum.
    /// With no demand (a `while_connected` source) the smallest minimum.
    pub fn interval(&self) -> Duration {
        let demanded = self
            .specs
            .iter()
            .filter_map(|s| self.hub.rate(s.name).map(|r| r.max(s.min_interval)))
            .min();
        demanded
            .or_else(|| self.specs.iter().map(|s| s.min_interval).min())
            .unwrap_or(Duration::from_secs(1))
    }

    /// Sleep for `d`. Returns `false` when the source was cancelled meanwhile.
    pub async fn sleep(&self, d: Duration) -> bool {
        tokio::select! {
            () = tokio::time::sleep(d) => true,
            () = self.cancel.cancelled() => false,
        }
    }
}

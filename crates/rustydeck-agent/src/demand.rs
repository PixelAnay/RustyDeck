//! Demand tracking: a source runs only while someone watches one of its topics (BLUEPRINT 7.3).
//!
//! One supervised controller per source watches the hub. The first subscription starts the source (also supervised);
//! when the last one goes away the source keeps running for a grace period, then it is cancelled.

use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::hub::Hub;
use crate::source::{Source, SourceCtx, SourceError};
use crate::supervisor::{RestartPolicy, Supervisor, TaskHandle};

/// How long a source keeps running after its last subscriber left.
pub const DEFAULT_GRACE: Duration = Duration::from_secs(10);

/// Register `source`; returns the handle of its controller task.
pub fn register(
    supervisor: &Supervisor,
    hub: &Arc<Hub>,
    source: Arc<dyn Source>,
    grace: Duration,
) -> TaskHandle {
    let name = format!("control:{}", source.id());
    let sup = supervisor.clone();
    let hub = Arc::clone(hub);
    supervisor.spawn(&name, RestartPolicy::default(), move |cancel| {
        control(
            sup.clone(),
            Arc::clone(&hub),
            Arc::clone(&source),
            grace,
            cancel,
        )
    })
}

fn wanted(hub: &Hub, source: &dyn Source) -> bool {
    source.topics().iter().any(|t| hub.is_demanded(t.name))
        || (source.while_connected() && hub.has_sessions())
}

async fn control(
    supervisor: Supervisor,
    hub: Arc<Hub>,
    source: Arc<dyn Source>,
    grace: Duration,
    cancel: CancellationToken,
) -> Result<(), SourceError> {
    let mut changes = hub.changes();
    let mut running: Option<TaskHandle> = None;
    let mut idle_since: Option<Instant> = None;
    loop {
        if wanted(&hub, source.as_ref()) {
            idle_since = None;
            if running.is_none() {
                tracing::debug!(source = source.id(), "demand started");
                running = Some(start(&supervisor, &hub, &source));
            }
        } else if running.is_some() {
            let since = *idle_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= grace {
                tracing::debug!(source = source.id(), "grace period over, stopping");
                running = None;
                idle_since = None;
                continue;
            }
        }
        let wait = idle_since.map(|s| grace.saturating_sub(s.elapsed()));
        tokio::select! {
            () = cancel.cancelled() => return Ok(()),
            r = changes.changed() => if r.is_err() { return Ok(()) },
            () = async {
                match wait {
                    Some(w) => tokio::time::sleep(w).await,
                    None => std::future::pending().await,
                }
            } => {}
        }
    }
}

fn start(supervisor: &Supervisor, hub: &Arc<Hub>, source: &Arc<dyn Source>) -> TaskHandle {
    let (hub, source) = (Arc::clone(hub), Arc::clone(source));
    let specs = source.topics().to_vec();
    supervisor.spawn(
        &format!("source:{}", source.id()),
        RestartPolicy::default(),
        move |token| {
            let run = source.run(SourceCtx::new(
                Arc::clone(&hub),
                token.clone(),
                specs.clone(),
            ));
            async move {
                let result = run.await;
                // A source with nothing to do returns early. Park until it is stopped instead of letting the
                // supervisor count the return as a crash and restart it in a loop.
                if result.is_ok() {
                    token.cancelled().await;
                }
                result
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::TopicSpec;
    use futures_util::future::BoxFuture;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    struct Probe {
        running: Arc<AtomicBool>,
        starts: Arc<AtomicU32>,
        specs: [TopicSpec; 1],
    }

    impl Source for Probe {
        fn id(&self) -> &'static str {
            "probe"
        }
        fn topics(&self) -> &[TopicSpec] {
            &self.specs
        }
        fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
            let (running, starts) = (self.running.clone(), self.starts.clone());
            Box::pin(async move {
                starts.fetch_add(1, Ordering::SeqCst);
                running.store(true, Ordering::SeqCst);
                ctx.publish("probe.t", serde_json::json!({"ok": true}));
                ctx.cancelled().cancelled().await;
                running.store(false, Ordering::SeqCst);
                Ok(())
            })
        }
    }

    struct Quitter {
        starts: Arc<AtomicU32>,
        specs: [TopicSpec; 1],
    }

    impl Source for Quitter {
        fn id(&self) -> &'static str {
            "quitter"
        }
        fn topics(&self) -> &[TopicSpec] {
            &self.specs
        }
        fn run(&self, _ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
            let starts = self.starts.clone();
            Box::pin(async move {
                starts.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
        }
    }

    #[tokio::test]
    async fn a_source_that_returns_early_parks_instead_of_restarting() {
        let hub = Arc::new(Hub::new());
        let sup = Supervisor::new();
        let starts = Arc::new(AtomicU32::new(0));
        let source = Arc::new(Quitter {
            starts: starts.clone(),
            specs: [TopicSpec {
                name: "quit.t",
                min_interval: Duration::from_millis(10),
            }],
        });
        let _ctl = register(&sup, &hub, source, Duration::from_millis(100));
        let a = hub.open_session();
        a.subscribe("quit.t", None);
        assert!(until(|| starts.load(Ordering::SeqCst) == 1).await);
        // The supervisor would restart after about 1 s; wait past that.
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(starts.load(Ordering::SeqCst), 1);
        let health = sup.health();
        let task = health.iter().find(|h| h.name == "source:quitter").unwrap();
        assert_eq!(task.restarts, 0);
        drop(a);
        sup.shutdown().await;
    }

    #[tokio::test]
    async fn stopping_a_source_is_not_recorded_as_a_restart() {
        let hub = Arc::new(Hub::new());
        let sup = Supervisor::new();
        let running = Arc::new(AtomicBool::new(false));
        let source = Arc::new(Probe {
            running: running.clone(),
            starts: Arc::new(AtomicU32::new(0)),
            specs: [TopicSpec {
                name: "probe.t",
                min_interval: Duration::from_millis(10),
            }],
        });
        let _ctl = register(&sup, &hub, source, Duration::from_millis(20));
        for _ in 0..20 {
            let s = hub.open_session();
            s.subscribe("probe.t", None);
            assert!(until(|| running.load(Ordering::SeqCst)).await);
            drop(s);
            assert!(until(|| !running.load(Ordering::SeqCst)).await);
        }
        let health = sup.health();
        let task = health.iter().find(|h| h.name == "source:probe").unwrap();
        assert_eq!(task.restarts, 0, "{:?}", task.last_error);
        sup.shutdown().await;
    }

    async fn until(f: impl Fn() -> bool) -> bool {
        for _ in 0..300 {
            if f() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }

    #[tokio::test]
    async fn source_starts_on_first_sub_and_stops_after_grace() {
        let hub = Arc::new(Hub::new());
        let sup = Supervisor::new();
        let running = Arc::new(AtomicBool::new(false));
        let starts = Arc::new(AtomicU32::new(0));
        let source = Arc::new(Probe {
            running: running.clone(),
            starts: starts.clone(),
            specs: [TopicSpec {
                name: "probe.t",
                min_interval: Duration::from_millis(10),
            }],
        });
        let _ctl = register(&sup, &hub, source, Duration::from_millis(300));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(
            !running.load(Ordering::SeqCst),
            "idle until someone subscribes"
        );

        let a = hub.open_session();
        a.subscribe("probe.t", Some(500));
        assert!(
            until(|| running.load(Ordering::SeqCst)).await,
            "starts on first sub"
        );
        let b = hub.open_session();
        b.subscribe("probe.t", None);

        drop(a);
        b.unsubscribe("probe.t");
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(
            running.load(Ordering::SeqCst),
            "still running inside the grace period"
        );

        // Coming back inside the grace period does not restart the source.
        b.subscribe("probe.t", None);
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(running.load(Ordering::SeqCst));
        assert_eq!(starts.load(Ordering::SeqCst), 1);

        b.unsubscribe("probe.t");
        assert!(
            until(|| !running.load(Ordering::SeqCst)).await,
            "stops after grace"
        );

        b.subscribe("probe.t", None);
        assert!(
            until(|| running.load(Ordering::SeqCst)).await,
            "restarts on demand"
        );
        assert_eq!(starts.load(Ordering::SeqCst), 2);
        drop(b);
        sup.shutdown().await;
    }
}

//! Logging (BLUEPRINT 7.9): `tracing` to stderr, a rolling file and a 500-line in-memory ring for the editor.

use std::collections::VecDeque;
use std::fmt::Write;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, EnvFilter, Layer};

pub const RING_LINES: usize = 500;
/// Daily files, this many kept (the blueprint asks for size rotation; tracing-appender rotates by time).
pub const LOG_FILES: usize = 5;

#[derive(Debug, thiserror::Error)]
pub enum LogError {
    #[error("cannot create the log file in {dir}: {reason}")]
    File { dir: String, reason: String },
    #[error("a logger is already installed")]
    AlreadySet,
}

/// The last log lines, for diagnostics.
#[derive(Clone, Default)]
pub struct LogRing(Arc<Mutex<VecDeque<String>>>);

impl LogRing {
    pub fn lines(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .cloned()
            .collect()
    }

    fn push(&self, line: String) {
        let mut q = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if q.len() == RING_LINES {
            q.pop_front();
        }
        q.push_back(line);
    }
}

struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = if field.name() == "message" {
            write!(self.0, " {value:?}")
        } else {
            write!(self.0, " {}={value:?}", field.name())
        };
    }
}

/// Layer that copies every event into a [`LogRing`].
pub struct RingLayer(pub LogRing);

impl<S: Subscriber> Layer<S> for RingLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let meta = event.metadata();
        let mut line = Line(format!("{secs} {} {}:", meta.level(), meta.target()));
        event.record(&mut line);
        self.0.push(line.0);
    }
}

/// Keeps the file writer alive. Drop it at exit to flush.
pub struct LogHandle {
    pub ring: LogRing,
    _guard: Option<WorkerGuard>,
}

/// Install the global subscriber. `dir` enables the rolling file `agent.<date>.log`.
/// `RUST_LOG` overrides the default level (`info`).
pub fn init(dir: Option<&Path>) -> Result<LogHandle, LogError> {
    let ring = LogRing::default();
    let (file_layer, guard) = match dir {
        Some(dir) => {
            std::fs::create_dir_all(dir).map_err(|e| LogError::File {
                dir: dir.display().to_string(),
                reason: e.to_string(),
            })?;
            let appender = tracing_appender::rolling::Builder::new()
                .rotation(tracing_appender::rolling::Rotation::DAILY)
                .filename_prefix("agent")
                .filename_suffix("log")
                .max_log_files(LOG_FILES)
                .build(dir)
                .map_err(|e| LogError::File {
                    dir: dir.display().to_string(),
                    reason: e.to_string(),
                })?;
            let (writer, guard) = tracing_appender::non_blocking(appender);
            (
                Some(fmt::layer().with_ansi(false).with_writer(writer)),
                Some(guard),
            )
        }
        None => (None, None),
    };
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_writer(std::io::stderr))
        .with(file_layer)
        .with(RingLayer(ring.clone()))
        .try_init()
        .map_err(|_| LogError::AlreadySet)?;
    Ok(LogHandle {
        ring,
        _guard: guard,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::Secret;

    #[test]
    fn ring_keeps_recent_lines_and_secrets_stay_hidden() {
        let ring = LogRing::default();
        let sub = tracing_subscriber::registry().with(RingLayer(ring.clone()));
        tracing::subscriber::with_default(sub, || {
            let token = Secret::new("hunter2".to_owned());
            tracing::info!(token = ?token, "hello {}", 1);
            for i in 0..RING_LINES + 5 {
                tracing::debug!(i, "filler");
            }
        });
        let lines = ring.lines();
        assert_eq!(lines.len(), RING_LINES);
        let all = lines.join("\n");
        assert!(!all.contains("hunter2"));
        assert!(all.contains("filler"));
        assert!(!all.contains("hello"), "oldest lines are dropped");
    }

    #[test]
    fn event_line_has_level_message_and_fields() {
        let ring = LogRing::default();
        let sub = tracing_subscriber::registry().with(RingLayer(ring.clone()));
        tracing::subscriber::with_default(sub, || {
            let token = Secret::new("hunter2".to_owned());
            tracing::warn!(token = ?token, port = 7878, "listening");
        });
        let line = &ring.lines()[0];
        assert!(line.contains("WARN"));
        assert!(line.contains("listening"), "{line}");
        assert!(
            line.contains("port=7878") && line.contains("token=***"),
            "{line}"
        );
    }
}

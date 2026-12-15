//! Supervisor: owns every long-running task, restarts it with exponential backoff and keeps a health record
//! (BLUEPRINT 7.3). A panic in a task restarts that task only.

use std::any::Any;
use std::collections::HashMap;
use std::fmt::Display;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

/// How long a cancelled task may take to return before it is aborted.
const STOP_GRACE: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy)]
pub struct RestartPolicy {
    /// First delay before a restart.
    pub initial: Duration,
    /// Upper bound of the delay.
    pub max: Duration,
    /// Randomize the delay by up to +-20 percent.
    pub jitter: bool,
    /// A run that lasted this long resets the backoff to `initial`.
    pub stable_after: Duration,
}

impl Default for RestartPolicy {
    /// 1 s to 5 min with jitter.
    fn default() -> Self {
        Self {
            initial: Duration::from_secs(1),
            max: Duration::from_secs(300),
            jitter: true,
            stable_after: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskState {
    Running,
    Backoff,
    Stopped,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskHealth {
    pub name: String,
    pub state: TaskState,
    pub restarts: u32,
    pub last_error: Option<String>,
    /// Unix milliseconds of the last (re)start.
    pub started_at_ms: u64,
}

/// Value: (generation of the task that owns the record, record). A task started again under the same name takes
/// over the record; the older task must not write to it anymore.
type HealthMap = Arc<Mutex<HashMap<String, (u64, TaskHealth)>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

struct Shared {
    root: CancellationToken,
    health: HealthMap,
    generation: AtomicU64,
    tasks: Mutex<JoinSet<()>>,
}

/// Cheap to clone; all clones share the same task set.
#[derive(Clone)]
pub struct Supervisor {
    shared: Arc<Shared>,
}

impl Default for Supervisor {
    fn default() -> Self {
        Self::new()
    }
}

/// Handle of one supervised task. Dropping it stops the task.
pub struct TaskHandle {
    cancel: CancellationToken,
}

impl TaskHandle {
    pub fn stop(&self) {
        self.cancel.cancel();
    }
}

impl Drop for TaskHandle {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

enum Outcome {
    Finished,
    Failed(String),
    Panicked(String),
    Cancelled,
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panic".to_owned())
}

fn jittered(d: Duration, jitter: bool) -> Duration {
    if !jitter {
        return d;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.subsec_nanos());
    // 0.8 ..= 1.2
    let factor = 0.8 + f64::from(nanos % 1000) / 2500.0;
    d.mul_f64(factor)
}

impl Supervisor {
    #[must_use]
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Shared {
                root: CancellationToken::new(),
                health: Arc::new(Mutex::new(HashMap::new())),
                generation: AtomicU64::new(0),
                tasks: Mutex::new(JoinSet::new()),
            }),
        }
    }

    /// Run `factory(token)` until `token` is cancelled, restarting it when it fails, panics or returns.
    /// A task spawned again under the same name replaces the earlier health record.
    pub fn spawn<F, Fut, E>(&self, name: &str, policy: RestartPolicy, factory: F) -> TaskHandle
    where
        F: FnMut(CancellationToken) -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), E>> + Send + 'static,
        E: Display + Send + 'static,
    {
        let cancel = self.shared.root.child_token();
        let generation = self.shared.generation.fetch_add(1, Ordering::Relaxed);
        lock(&self.shared.health).insert(
            name.to_owned(),
            (
                generation,
                TaskHealth {
                    name: name.to_owned(),
                    state: TaskState::Running,
                    restarts: 0,
                    last_error: None,
                    started_at_ms: now_ms(),
                },
            ),
        );
        let fut = supervise(
            name.to_owned(),
            policy,
            Arc::clone(&self.shared.health),
            generation,
            cancel.clone(),
            factory,
        );
        let mut tasks = lock(&self.shared.tasks);
        while tasks.try_join_next().is_some() {}
        tasks.spawn(fut);
        TaskHandle { cancel }
    }

    /// Health of every task, sorted by name.
    pub fn health(&self) -> Vec<TaskHealth> {
        let mut v: Vec<TaskHealth> = lock(&self.shared.health)
            .values()
            .map(|(_, h)| h.clone())
            .collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    /// Cancel everything and wait for the tasks to end.
    pub async fn shutdown(&self) {
        self.shared.root.cancel();
        let mut set = std::mem::take(&mut *lock(&self.shared.tasks));
        let _ = tokio::time::timeout(STOP_GRACE * 2, async {
            while set.join_next().await.is_some() {}
        })
        .await;
        set.abort_all();
    }
}

async fn run_once(
    handle: &mut tokio::task::JoinHandle<Result<(), String>>,
    cancel: &CancellationToken,
) -> Outcome {
    tokio::select! {
        res = &mut *handle => match res {
            Ok(Ok(())) => Outcome::Finished,
            Ok(Err(e)) => Outcome::Failed(e),
            Err(e) if e.is_panic() => Outcome::Panicked(panic_message(&*e.into_panic())),
            Err(_) => Outcome::Cancelled,
        },
        () = cancel.cancelled() => {
            if tokio::time::timeout(STOP_GRACE, &mut *handle).await.is_err() {
                handle.abort();
            }
            Outcome::Cancelled
        }
    }
}

async fn supervise<F, Fut, E>(
    name: String,
    policy: RestartPolicy,
    health: HealthMap,
    generation: u64,
    cancel: CancellationToken,
    mut factory: F,
) where
    F: FnMut(CancellationToken) -> Fut + Send + 'static,
    Fut: Future<Output = Result<(), E>> + Send + 'static,
    E: Display + Send + 'static,
{
    let update = |f: &dyn Fn(&mut TaskHealth)| {
        if let Some((g, h)) = lock(&health).get_mut(&name) {
            if *g == generation {
                f(h);
            }
        }
    };
    let mut delay = policy.initial;
    while !cancel.is_cancelled() {
        let started = Instant::now();
        update(&|h| {
            h.state = TaskState::Running;
            h.started_at_ms = now_ms();
        });
        let fut = factory(cancel.clone());
        let mut handle = tokio::spawn(async move { fut.await.map_err(|e| e.to_string()) });
        let reason = match run_once(&mut handle, &cancel).await {
            Outcome::Cancelled => break,
            // A task that returns because it was just cancelled has not crashed; the select above can see its
            // completion before the cancellation.
            Outcome::Finished | Outcome::Failed(_) | Outcome::Panicked(_)
                if cancel.is_cancelled() =>
            {
                break
            }
            Outcome::Finished => "returned without being asked to stop".to_owned(),
            Outcome::Failed(e) => e,
            Outcome::Panicked(p) => format!("panic: {p}"),
        };
        if started.elapsed() >= policy.stable_after {
            delay = policy.initial;
        }
        tracing::warn!(task = %name, error = %reason, restart_in = ?delay, "task ended, restarting");
        update(&|h| {
            h.state = TaskState::Backoff;
            h.restarts += 1;
            h.last_error = Some(reason.clone());
        });
        tokio::select! {
            () = tokio::time::sleep(jittered(delay, policy.jitter)) => {}
            () = cancel.cancelled() => break,
        }
        delay = (delay * 2).min(policy.max);
    }
    update(&|h| h.state = TaskState::Stopped);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn fast() -> RestartPolicy {
        RestartPolicy {
            initial: Duration::from_millis(40),
            max: Duration::from_secs(1),
            jitter: false,
            stable_after: Duration::from_secs(60),
        }
    }

    async fn wait_for(mut f: impl FnMut() -> bool) {
        for _ in 0..200 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("condition not reached");
    }

    #[tokio::test]
    async fn panicking_task_restarts_with_backoff() {
        let sup = Supervisor::new();
        let runs = Arc::new(AtomicU32::new(0));
        let stamps = Arc::new(Mutex::new(Vec::<Instant>::new()));
        let (r, s) = (runs.clone(), stamps.clone());
        let handle = sup.spawn("flaky", fast(), move |cancel| {
            let (r, s) = (r.clone(), s.clone());
            async move {
                let n = r.fetch_add(1, Ordering::SeqCst);
                lock(&s).push(Instant::now());
                assert!(n >= 3, "boom {n}");
                cancel.cancelled().await;
                Ok::<(), String>(())
            }
        });
        wait_for(|| runs.load(Ordering::SeqCst) == 4).await;
        let stamps = lock(&stamps).clone();
        // Delays double: 40 ms, 80 ms, 160 ms between the four starts.
        assert!(stamps[1] - stamps[0] >= Duration::from_millis(40));
        assert!(stamps[2] - stamps[1] >= Duration::from_millis(80));
        assert!(stamps[3] - stamps[2] >= Duration::from_millis(160));
        let h = &sup.health()[0];
        assert_eq!((h.restarts, h.state), (3, TaskState::Running));
        assert!(h.last_error.as_deref().is_some_and(|e| e.contains("boom")));
        drop(handle);
        sup.shutdown().await;
        assert_eq!(sup.health()[0].state, TaskState::Stopped);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_task_that_returns_because_it_was_stopped_is_not_a_crash() {
        let sup = Supervisor::new();
        let mut handles = Vec::new();
        for i in 0..200 {
            handles.push(
                sup.spawn(&format!("quiet{i}"), fast(), |cancel| async move {
                    cancel.cancelled().await;
                    Ok::<(), String>(())
                }),
            );
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(handles);
        tokio::time::sleep(Duration::from_millis(300)).await;
        let health = sup.health();
        assert!(health.iter().all(|h| h.state == TaskState::Stopped));
        let restarted: Vec<_> = health.iter().filter(|h| h.restarts > 0).collect();
        assert!(
            restarted.is_empty(),
            "{} stopped tasks counted as crashes",
            restarted.len()
        );
        sup.shutdown().await;
    }

    #[tokio::test]
    async fn failing_task_records_error_and_dropping_handle_stops_it() {
        let sup = Supervisor::new();
        let handle = sup.spawn("bad", fast(), |_| async { Err::<(), _>("nope") });
        wait_for(|| sup.health()[0].restarts >= 1).await;
        assert_eq!(sup.health()[0].last_error.as_deref(), Some("nope"));
        drop(handle);
        wait_for(|| sup.health()[0].state == TaskState::Stopped).await;
    }
}

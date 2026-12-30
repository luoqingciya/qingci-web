//! One independent timer per recurring service. No task runs before the
//! listener binds, and shutdown stops new polls without cancelling a write.
use crate::{
    modules,
    operations::{self, Job},
    routes, AppState,
};
use futures_util::FutureExt;
use std::{
    future::Future,
    panic::AssertUnwindSafe,
    sync::{Arc, LazyLock},
    time::Duration,
};
use tokio::{
    sync::watch,
    task::JoinSet,
    time::{self, Instant, MissedTickBehavior},
};
use tokio_util::task::TaskTracker;

// These writes outlive the HTTP request when the browser disconnects.
// Drain the process-wide tracker after the last HTTP and timer producers exit.
static WRITES: LazyLock<TaskTracker> = LazyLock::new(TaskTracker::new);

pub(crate) fn spawn_write<F>(write: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    WRITES.spawn(write)
}

pub async fn drain_writes() {
    WRITES.close();
    WRITES.wait().await;
}

enum Worker {
    Probes,
    HttpJobs,
    Publish,
    Cleanup,
    Logs,
    Samples(operations::Sampler),
    Managed(Job),
}

impl Worker {
    fn plan(&self) -> (&'static str, u64, u64) {
        match self {
            Self::Probes => ("probes", 10, 60),
            Self::HttpJobs => ("http", 15, 15),
            Self::Publish => ("publish", 0, 5),
            Self::Cleanup => ("cleanup", 30, 900),
            Self::Logs => ("logs", 0, 60),
            Self::Samples(_) => ("samples", 0, 60),
            Self::Managed(job) => {
                let (first, period) = job.polling();
                (job.name(), first, period)
            }
        }
    }

    async fn tick(&mut self, state: &Arc<AppState>, stop: &watch::Receiver<()>) -> Duration {
        match self {
            Self::Probes => {
                modules::gateway_rules::run_health_probes(state).await;
            }
            Self::HttpJobs => {
                modules::cron::run_due_jobs_until(state, stop.clone().changed()).await
            }
            Self::Publish => {
                if let Err(error) = routes::release_scheduled(state).await {
                    tracing::warn!(?error, "预约文章同步失败");
                }
            }
            Self::Cleanup => {
                routes::analytics::cleanup(state).await;
                modules::pastes::cleanup_expired(state).await;
                modules::fileshare::cleanup_expired(state).await;
            }
            Self::Samples(sampler) => sampler.sample(state).await,
            Self::Logs => operations::rotate_logs().await,
            Self::Managed(job) => return job.scheduled(state).await,
        }
        Duration::ZERO
    }
}

async fn repeat(mut stop: watch::Receiver<()>, mut worker: Worker, state: Arc<AppState>) {
    let (name, first, period) = worker.plan();
    let fixed_rate = matches!(worker, Worker::Samples(_));
    let period = Duration::from_secs(period);
    let mut timer = time::interval_at(Instant::now() + Duration::from_secs(first), period);
    timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            _ = stop.changed() => return,
            _ = timer.tick() => {}
        }
        let extra = AssertUnwindSafe(worker.tick(&state, &stop))
            .catch_unwind()
            .await
            .unwrap_or_else(|_| {
                tracing::error!(name, "后台任务异常退出，将在下一周期重试");
                Duration::ZERO
            });
        // Keep metric samples on the minute grid. Other jobs wait for a
        // complete interval after finishing, even when a run was slow.
        if !fixed_rate {
            timer.reset_after(period + extra);
        }
    }
}

pub async fn run(state: Arc<AppState>, stop: watch::Receiver<()>) {
    let mut workers = JoinSet::new();
    let bootstrap = state.clone();
    workers.spawn(async move {
        routes::startup::warm(&bootstrap).await;
    });
    let services = [
        Worker::Probes,
        Worker::HttpJobs,
        Worker::Publish,
        Worker::Cleanup,
        Worker::Logs,
        Worker::Samples(Default::default()),
    ];
    for worker in services.into_iter().chain(Job::ALL.map(Worker::Managed)) {
        workers.spawn(repeat(stop.clone(), worker, state.clone()));
    }
    while let Some(result) = workers.join_next().await {
        if let Err(error) = result {
            tracing::error!(?error, "后台任务调度中断");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::oneshot;

    #[tokio::test]
    async fn drain_waits_for_writes_after_request_is_dropped() {
        let (release, wait) = oneshot::channel::<()>();
        let (done, mut receipt) = oneshot::channel();
        let request = spawn_write(async move {
            wait.await.unwrap();
            done.send(()).unwrap();
        });
        drop(request);
        let drain = drain_writes();
        tokio::pin!(drain);
        assert!(futures_util::poll!(&mut drain).is_pending());
        release.send(()).unwrap();
        drain.await;
        receipt.try_recv().unwrap();
    }
}

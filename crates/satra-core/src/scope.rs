use std::{future::Future, sync::Arc};

use parking_lot::Mutex;
use tokio::{runtime::Handle, sync::broadcast, task::JoinHandle};
use tokio_util::{
    sync::CancellationToken,
    task::{TaskTracker, task_tracker::TaskTrackerToken},
};

use crate::{DomainEvent, EventBus};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("scope has closed")]
pub struct ScopeClosed;

pub(crate) struct ScopeTasks {
    token: CancellationToken,
    tracker: TaskTracker,
    parents: Vec<TaskTracker>,
    gate: Arc<Mutex<()>>,
    runtime: Handle,
}

impl ScopeTasks {
    pub(crate) fn new(runtime: Handle) -> Self {
        Self {
            token: CancellationToken::new(),
            tracker: TaskTracker::new(),
            parents: Vec::new(),
            gate: Arc::new(Mutex::new(())),
            runtime,
        }
    }

    pub(crate) fn child(&self) -> Self {
        let mut parents = self.parents.clone();

        parents.push(self.tracker.clone());

        Self {
            token: self.token.child_token(),
            tracker: TaskTracker::new(),
            parents,
            gate: Arc::clone(&self.gate),
            runtime: self.runtime.clone(),
        }
    }

    pub(crate) fn cancellation(&self) -> CancellationToken {
        self.token.clone()
    }

    pub(crate) fn runtime(&self) -> Handle {
        self.runtime.clone()
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.token.is_cancelled()
    }

    fn task_permits(&self) -> Result<Vec<TaskTrackerToken>, ScopeClosed> {
        let _gate = self.gate.lock();

        if self.is_closed() {
            return Err(ScopeClosed);
        }

        Ok(self
            .parents
            .iter()
            .chain([&self.tracker])
            .map(TaskTracker::token)
            .collect())
    }

    pub(crate) fn spawn<F>(&self, future: F) -> Result<JoinHandle<Option<F::Output>>, ScopeClosed>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        let permits = self.task_permits()?;
        let token = self.token.clone();

        Ok(self.runtime.spawn(async move {
            let _permits = permits;

            token.run_until_cancelled(future).await
        }))
    }

    pub(crate) fn spawn_blocking<F, T>(&self, job: F) -> Result<JoinHandle<T>, ScopeClosed>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        let permits = self.task_permits()?;

        Ok(self.runtime.spawn_blocking(move || {
            let _permits = permits;

            job()
        }))
    }

    pub(crate) fn close(&self) {
        let _gate = self.gate.lock();

        self.token.cancel();
        self.tracker.close();
    }

    pub(crate) async fn shutdown(&self) {
        self.close();
        self.tracker.wait().await;
    }
}

impl Drop for ScopeTasks {
    fn drop(&mut self) {
        self.close();
    }
}

pub struct ViewScope {
    tasks: ScopeTasks,
    events: EventBus,
}

impl ViewScope {
    pub(crate) fn new(parent: &ScopeTasks) -> Self {
        Self {
            tasks: parent.child(),
            events: EventBus::default(),
        }
    }

    pub fn child(&self) -> Self {
        Self::new(&self.tasks)
    }

    pub fn cancellation(&self) -> CancellationToken {
        self.tasks.cancellation()
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<DomainEvent> {
        self.events.subscribe()
    }

    pub fn emit(&self, event: DomainEvent) {
        self.events.emit(event);
    }

    pub fn spawn<F>(&self, future: F) -> Result<JoinHandle<Option<F::Output>>, ScopeClosed>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.tasks.spawn(future)
    }

    pub fn spawn_blocking<F, T>(&self, job: F) -> Result<JoinHandle<T>, ScopeClosed>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        self.tasks.spawn_blocking(job)
    }

    pub async fn shutdown(&self) {
        self.tasks.shutdown().await;
    }
}

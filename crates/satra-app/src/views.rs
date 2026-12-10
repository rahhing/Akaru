use std::{
    future::Future,
    sync::{Arc, Weak},
    time::Duration,
};

use eyeball_im::ObservableVector;
pub use eyeball_im::{Vector, VectorDiff};
use futures_util::{FutureExt, StreamExt};
use parking_lot::Mutex;
use satra_core::{ScopeClosed, ViewScope};
use tokio::{
    sync::mpsc,
    time::{Instant, sleep_until},
};

const FRAME: Duration = Duration::from_millis(16);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewUpdate<T> {
    Snapshot(Vector<T>),
    Diffs(Vec<VectorDiff<T>>),
}

pub struct View<T> {
    inner: Arc<ViewState<T>>,
}

pub(crate) struct ViewState<T> {
    pub(crate) values: Mutex<ObservableVector<T>>,
    pub(crate) scope: ViewScope,
}

impl<T> Clone for View<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<T: Clone + Send + Sync + 'static> View<T> {
    pub(crate) fn new(scope: ViewScope, values: impl IntoIterator<Item = T>) -> Self {
        let values = ObservableVector::from(values.into_iter().collect::<Vector<T>>());

        Self {
            inner: Arc::new(ViewState {
                values: Mutex::new(values),
                scope,
            }),
        }
    }

    pub(crate) fn state(&self) -> &ViewState<T> {
        &self.inner
    }

    pub(crate) fn weak(&self) -> Weak<ViewState<T>> {
        Arc::downgrade(&self.inner)
    }

    pub fn snapshot(&self) -> Vector<T> {
        (*self.inner.values.lock()).clone()
    }

    pub fn subscribe(&self) -> Result<ViewSubscription<T>, ScopeClosed> {
        let (sender, receiver) = mpsc::channel(1);
        let subscription = self.relay(move |update| {
            let sender = sender.clone();

            async move { sender.send(update).await.is_ok() }
        })?;

        Ok(ViewSubscription {
            _subscription: subscription,
            receiver,
        })
    }

    pub fn subscribe_with(
        &self,
        mut callback: impl FnMut(ViewUpdate<T>) + Send + 'static,
    ) -> Result<Subscription<T>, ScopeClosed> {
        self.relay(move |update| {
            callback(update);

            std::future::ready(true)
        })
    }

    fn relay<F>(
        &self,
        mut deliver: impl FnMut(ViewUpdate<T>) -> F + Send + 'static,
    ) -> Result<Subscription<T>, ScopeClosed>
    where
        F: Future<Output = bool> + Send + 'static,
    {
        let scope = self.inner.scope.child();
        let (snapshot, mut updates) = self
            .inner
            .values
            .lock()
            .subscribe()
            .into_values_and_batched_stream();

        scope.spawn(async move {
            if !deliver(ViewUpdate::Snapshot(snapshot)).await {
                return;
            }

            let mut next_batch = Instant::now() + FRAME;

            while let Some(mut diffs) = updates.next().await {
                sleep_until(next_batch).await;

                if let Some(Some(more)) = updates.next().now_or_never() {
                    diffs.extend(more);
                }

                if let Some(reset) = diffs
                    .iter()
                    .rposition(|diff| matches!(diff, VectorDiff::Reset { .. }))
                {
                    diffs.drain(..reset);
                }

                if !deliver(ViewUpdate::Diffs(diffs)).await {
                    break;
                }

                next_batch = Instant::now() + FRAME;
            }
        })?;

        Ok(Subscription {
            scope,
            _view: self.clone(),
        })
    }
}

pub struct Subscription<T> {
    scope: ViewScope,
    _view: View<T>,
}

impl<T> Subscription<T> {
    pub fn cancel(&self) {
        self.scope.cancellation().cancel();
    }
}

pub struct ViewSubscription<T> {
    _subscription: Subscription<T>,
    receiver: mpsc::Receiver<ViewUpdate<T>>,
}

impl<T> ViewSubscription<T> {
    pub async fn recv(&mut self) -> Option<ViewUpdate<T>> {
        self.receiver.recv().await
    }

    pub fn try_recv(&mut self) -> Result<ViewUpdate<T>, mpsc::error::TryRecvError> {
        self.receiver.try_recv()
    }
}

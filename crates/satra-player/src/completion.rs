use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};

use crate::error::PlayerError;

struct Slot<T> {
    result: Option<Result<T, PlayerError>>,
    waker: Option<Waker>,
}

struct Shared<T> {
    slot: Mutex<Slot<T>>,
    ready: Condvar,
}

pub struct Completion<T> {
    shared: Arc<Shared<T>>,
}

pub(crate) struct Completer<T> {
    shared: Option<Arc<Shared<T>>>,
}

pub(crate) fn completion_pair<T>() -> (Completer<T>, Completion<T>) {
    let shared = Arc::new(Shared {
        slot: Mutex::new(Slot {
            result: None,
            waker: None,
        }),
        ready: Condvar::new(),
    });
    (
        Completer {
            shared: Some(Arc::clone(&shared)),
        },
        Completion { shared },
    )
}

impl<T> Completer<T> {
    pub(crate) fn complete(mut self, result: Result<T, PlayerError>) {
        if let Some(shared) = self.shared.take() {
            deliver(&shared, result);
        }
    }
}

impl<T> Drop for Completer<T> {
    fn drop(&mut self) {
        if let Some(shared) = self.shared.take() {
            deliver(&shared, Err(PlayerError::SessionClosed));
        }
    }
}

fn deliver<T>(shared: &Shared<T>, result: Result<T, PlayerError>) {
    let waker = {
        let mut slot = shared.slot.lock();

        if slot.result.is_some() {
            return;
        }
        slot.result = Some(result);
        slot.waker.take()
    };

    shared.ready.notify_all();
    if let Some(waker) = waker {
        waker.wake();
    }
}

impl<T> Completion<T> {
    pub fn ready(result: Result<T, PlayerError>) -> Self {
        let (completer, completion) = completion_pair();

        completer.complete(result);
        completion
    }

    pub fn wait(self, timeout: Duration) -> Result<T, PlayerError> {
        let deadline = Instant::now() + timeout;
        let mut slot = self.shared.slot.lock();

        while slot.result.is_none() {
            if self
                .shared
                .ready
                .wait_until(&mut slot, deadline)
                .timed_out()
            {
                return slot.result.take().unwrap_or(Err(PlayerError::Timeout));
            }
        }
        slot.result.take().unwrap_or(Err(PlayerError::Timeout))
    }

    pub fn is_ready(&self) -> bool {
        self.shared.slot.lock().result.is_some()
    }
}

impl<T> Future for Completion<T> {
    type Output = Result<T, PlayerError>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = self.shared.slot.lock();
        match slot.result.take() {
            Some(result) => Poll::Ready(result),
            None => {
                slot.waker = Some(context.waker().clone());
                Poll::Pending
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    #[test]
    fn wait_receives_a_result_from_another_thread() {
        let (completer, completion) = completion_pair::<u32>();

        let worker = thread::spawn(move || completer.complete(Ok(7)));
        let result = completion.wait(Duration::from_secs(5));

        worker.join().unwrap();

        assert_eq!(result.unwrap(), 7);
    }

    #[test]
    fn wait_times_out() {
        let (_completer, completion) = completion_pair::<()>();

        let result = completion.wait(Duration::from_millis(10));

        assert!(matches!(result, Err(PlayerError::Timeout)));
    }

    #[test]
    fn a_dropped_completer_reports_a_closed_session() {
        let (completer, completion) = completion_pair::<()>();

        drop(completer);

        assert!(matches!(
            completion.wait(Duration::from_secs(1)),
            Err(PlayerError::SessionClosed)
        ));
    }
}

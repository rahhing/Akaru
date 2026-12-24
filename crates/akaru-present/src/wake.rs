use std::{
    future::poll_fn,
    mem,
    task::{Poll, Waker},
};

use parking_lot::Mutex;

#[derive(Default)]
struct Bell {
    rung: bool,
    sleeper: Option<Waker>,
}

#[derive(Default)]
pub(crate) struct Wake(Mutex<Bell>);

impl Wake {
    pub(crate) fn ring(&self) {
        let sleeper = {
            let mut bell = self.0.lock();

            bell.rung = true;
            bell.sleeper.take()
        };

        if let Some(sleeper) = sleeper {
            sleeper.wake();
        }
    }

    pub(crate) async fn rung(&self) {
        poll_fn(|context| {
            let mut bell = self.0.lock();

            if mem::take(&mut bell.rung) {
                return Poll::Ready(());
            }

            bell.sleeper = Some(context.waker().clone());
            Poll::Pending
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use std::{
        pin::pin,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        task::{Context, Poll, Wake as Wakes, Waker},
    };

    use super::Wake;

    #[derive(Default)]
    struct Counter(AtomicUsize);

    impl Wakes for Counter {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn a_ring_before_or_after_the_wait_is_heard_once() {
        let wake = Wake::default();
        let counter = Arc::new(Counter::default());
        let waker = Waker::from(counter.clone());
        let mut context = Context::from_waker(&waker);

        wake.ring();
        wake.ring();

        assert_eq!(pin!(wake.rung()).poll(&mut context), Poll::Ready(()));

        let mut second = pin!(wake.rung());

        assert_eq!(second.as_mut().poll(&mut context), Poll::Pending);
        assert_eq!(counter.0.load(Ordering::Relaxed), 0);

        wake.ring();

        assert_eq!(counter.0.load(Ordering::Relaxed), 1);
        assert_eq!(second.as_mut().poll(&mut context), Poll::Ready(()));
    }
}

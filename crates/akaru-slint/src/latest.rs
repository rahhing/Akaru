use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use tokio::task::AbortHandle;

use crate::pages::Context;

type Delivery<T> = Box<dyn FnOnce(T)>;

#[derive(Default)]
pub struct Latest {
    task: Rc<RefCell<Option<AbortHandle>>>,
    current: Rc<Cell<u64>>,
}

impl Latest {
    pub fn run<T: Send + 'static>(
        &self,
        ctx: &Context,
        work: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(T) + 'static,
    ) {
        self.start(then, |deliver| ctx.spawn(work, deliver));
    }

    pub fn cancel(&self) -> bool {
        self.current.set(self.current.get().wrapping_add(1));

        let task = self.task.take();

        if let Some(task) = &task {
            task.abort();
        }

        task.is_some()
    }

    fn start<T: 'static>(
        &self,
        then: impl FnOnce(T) + 'static,
        spawn: impl FnOnce(Delivery<T>) -> AbortHandle,
    ) {
        self.cancel();

        let started = self.current.get();
        let current = self.current.clone();
        let running = self.task.clone();

        let task = spawn(Box::new(move |value| {
            if current.get() == started {
                running.take();
                then(value);
            }
        }));

        self.task.replace(Some(task));
    }
}

#[cfg(test)]
mod tests {
    use std::future::pending;

    use tokio::{
        runtime::{Builder, Runtime},
        task::JoinHandle,
    };

    use super::*;

    struct Bench {
        runtime: Runtime,
        latest: Rc<Latest>,
        delivered: Rc<RefCell<Vec<&'static str>>>,
    }

    struct Request {
        task: JoinHandle<()>,
        deliver: Delivery<&'static str>,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                runtime: Builder::new_current_thread().build().unwrap(),
                latest: Rc::default(),
                delivered: Rc::default(),
            }
        }

        fn request(&self) -> Request {
            let delivered = self.delivered.clone();

            self.request_then(move |value| delivered.borrow_mut().push(value))
        }

        fn request_then(&self, then: impl FnOnce(&'static str) + 'static) -> Request {
            let task = self.runtime.spawn(pending());
            let handle = task.abort_handle();
            let mut request = None;

            self.latest.start(then, |deliver| {
                request = Some(deliver);
                handle
            });

            Request {
                task,
                deliver: request.unwrap(),
            }
        }

        fn was_aborted(&self, task: JoinHandle<()>) -> bool {
            self.runtime.block_on(task).unwrap_err().is_cancelled()
        }
    }

    #[test]
    fn a_replaced_request_is_aborted_and_its_finished_result_is_not_delivered() {
        let bench = Bench::new();

        let first = bench.request();
        let second = bench.request();

        (second.deliver)("second");
        (first.deliver)("first");

        assert_eq!(*bench.delivered.borrow(), ["second"]);
        assert!(bench.was_aborted(first.task));
        assert!(!second.task.is_finished());
    }

    #[test]
    fn a_late_replaced_result_leaves_the_newest_request_running() {
        let bench = Bench::new();

        let first = bench.request();
        let second = bench.request();

        (first.deliver)("first");

        assert!(bench.delivered.borrow().is_empty());
        assert!(bench.latest.cancel());
        assert!(bench.was_aborted(second.task));
    }

    #[test]
    fn a_cancelled_request_is_aborted_and_its_finished_result_is_not_delivered() {
        let bench = Bench::new();

        let request = bench.request();

        assert!(bench.latest.cancel());

        (request.deliver)("cancelled");

        assert!(bench.delivered.borrow().is_empty());
        assert!(bench.was_aborted(request.task));
    }

    #[test]
    fn cancel_reports_whether_a_request_was_still_open() {
        let bench = Bench::new();

        assert!(!bench.latest.cancel());

        let request = bench.request();

        (request.deliver)("done");

        assert!(!bench.latest.cancel());
    }

    #[test]
    fn a_result_may_start_the_next_request() {
        let bench = Bench::new();

        let latest = bench.latest.clone();
        let delivered = bench.delivered.clone();
        let next = bench.runtime.spawn(pending::<()>()).abort_handle();

        let request = bench.request_then(move |value| {
            delivered.borrow_mut().push(value);
            latest.start(|(): ()| {}, |_| next);
        });

        (request.deliver)("first");

        assert_eq!(*bench.delivered.borrow(), ["first"]);
        assert!(bench.latest.cancel());
    }
}

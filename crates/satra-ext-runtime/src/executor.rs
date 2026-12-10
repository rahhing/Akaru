use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, VecDeque},
    rc::Rc,
    time::Duration,
};

use boa_engine::{
    Context, JsResult,
    context::time::JsInstant,
    job::{GenericJob, IntervalJob, Job, JobExecutor, NativeAsyncJob, PromiseJob, TimeoutJob},
};

enum TimerJob {
    Timeout(TimeoutJob),
    Interval(IntervalJob),
}

impl TimerJob {
    fn cancelled(&self) -> bool {
        match self {
            Self::Timeout(job) => job.cancelled(),
            Self::Interval(job) => job.cancelled(),
        }
    }
}

#[derive(Default)]
pub(crate) struct HostExecutor {
    promise_jobs: RefCell<VecDeque<PromiseJob>>,
    generic_jobs: RefCell<VecDeque<GenericJob>>,
    async_jobs: RefCell<VecDeque<NativeAsyncJob>>,
    timers: RefCell<BTreeMap<(JsInstant, u64), TimerJob>>,
    timer_sequence: Cell<u64>,
}

impl HostExecutor {
    pub(crate) fn clear(&self) {
        self.promise_jobs.borrow_mut().clear();
        self.generic_jobs.borrow_mut().clear();
        self.async_jobs.borrow_mut().clear();
        self.timers.borrow_mut().clear();
    }

    pub(crate) fn next_timer_in(&self, context: &Context) -> Option<Duration> {
        let timers = self.timers.borrow();
        let (due, _) = timers
            .iter()
            .find(|(_, timer)| !timer.cancelled())
            .map(|(key, _)| *key)?;
        let now = context.clock().now();

        if due <= now {
            return Some(Duration::ZERO);
        }

        Some(Duration::from_millis((due - now).as_millis()))
    }

    fn schedule(&self, due: JsInstant, timer: TimerJob) {
        let sequence = self.timer_sequence.get();

        self.timer_sequence.set(sequence + 1);
        self.timers.borrow_mut().insert((due, sequence), timer);
    }

    fn take_due_timers(&self, now: JsInstant) -> Vec<TimerJob> {
        let mut timers = self.timers.borrow_mut();

        let due_keys: Vec<(JsInstant, u64)> = timers
            .range(..=(now, u64::MAX))
            .map(|(key, _)| *key)
            .collect();

        due_keys
            .into_iter()
            .filter_map(|key| timers.remove(&key))
            .filter(|timer| !timer.cancelled())
            .collect()
    }

    fn run_microtasks(&self, context: &mut Context) -> JsResult<bool> {
        let mut ran_any = false;

        loop {
            let next_promise_job = self.promise_jobs.borrow_mut().pop_front();

            if let Some(job) = next_promise_job {
                ran_any = true;
                job.call(context)?;
                continue;
            }

            let next_generic_job = self.generic_jobs.borrow_mut().pop_front();

            if let Some(job) = next_generic_job {
                ran_any = true;
                job.call(context)?;
                continue;
            }

            let next_async_job = self.async_jobs.borrow_mut().pop_front();

            if let Some(job) = next_async_job {
                ran_any = true;

                let context_cell = RefCell::new(&mut *context);

                futures_lite::future::block_on(job.call(&context_cell))?;
                continue;
            }

            return Ok(ran_any);
        }
    }
}

impl JobExecutor for HostExecutor {
    fn enqueue_job(self: Rc<Self>, job: Job, context: &mut Context) {
        match job {
            Job::PromiseJob(job) => self.promise_jobs.borrow_mut().push_back(job),
            Job::GenericJob(job) => self.generic_jobs.borrow_mut().push_back(job),
            Job::AsyncJob(job) | Job::FinalizationRegistryCleanupJob(job) => {
                self.async_jobs.borrow_mut().push_back(job);
            }
            Job::TimeoutJob(job) => {
                let due = context.clock().now() + job.timeout();

                self.schedule(due, TimerJob::Timeout(job));
            }
            Job::IntervalJob(job) => {
                let due = context.clock().now() + job.interval();

                self.schedule(due, TimerJob::Interval(job));
            }
            _ => {}
        }
    }

    fn run_jobs(self: Rc<Self>, context: &mut Context) -> JsResult<()> {
        loop {
            let ran_microtasks = self.run_microtasks(context)?;

            let now = context.clock().now();
            let due_timers = self.take_due_timers(now);
            let ran_timers = !due_timers.is_empty();

            for timer in due_timers {
                match timer {
                    TimerJob::Timeout(job) => {
                        job.call(context)?;
                    }
                    TimerJob::Interval(job) => {
                        job.call(context)?;
                        if !job.cancelled() {
                            let next_due = context.clock().now() + job.interval();

                            self.schedule(next_due, TimerJob::Interval(job));
                        }
                    }
                }
                self.run_microtasks(context)?;
            }

            if !ran_microtasks && !ran_timers {
                return Ok(());
            }
        }
    }
}

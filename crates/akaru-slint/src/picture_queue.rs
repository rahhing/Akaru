use std::sync::Arc;

use parking_lot::Mutex;

use crate::artwork::Job;

struct Waiting {
    batch: u64,
    order: u64,
    job: Job,
}

#[derive(Default)]
struct State {
    waiting: Vec<Waiting>,
    batch: u64,
    order: u64,
    workers: usize,
}

#[derive(Clone)]
pub struct PictureQueue {
    state: Arc<Mutex<State>>,
    limit: usize,
}

impl PictureQueue {
    pub fn new(limit: usize) -> Self {
        Self {
            state: Arc::default(),
            limit,
        }
    }

    pub fn prefer_new(&self) {
        self.state.lock().batch += 1;
    }

    pub fn push(&self, job: Job) -> bool {
        let mut state = self.state.lock();

        let batch = state.batch;
        let order = state.order;

        state.order += 1;
        state.waiting.push(Waiting { batch, order, job });

        let start = state.workers < self.limit;

        if start {
            state.workers += 1;
        }
        start
    }

    pub fn raise(&self, key: &str) {
        let mut state = self.state.lock();

        let batch = state.batch;
        let order = state.order;

        if let Some(waiting) = state
            .waiting
            .iter_mut()
            .find(|waiting| waiting.job.key() == key && waiting.batch < batch)
        {
            waiting.batch = batch;
            waiting.order = order;
            state.order += 1;
        }
    }

    pub fn next(&self) -> Option<Job> {
        let mut state = self.state.lock();

        let next = state
            .waiting
            .iter()
            .enumerate()
            .max_by_key(|(_, waiting)| (waiting.batch, std::cmp::Reverse(waiting.order)))
            .map(|(index, _)| index);

        match next {
            Some(index) => Some(state.waiting.swap_remove(index).job),
            None => {
                state.workers -= 1;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artwork::Kind;

    fn job(url: &str) -> Job {
        Job {
            id: 0,
            kind: Kind::Cover,
            url: url.to_owned(),
        }
    }

    fn drain(queue: &PictureQueue) -> Vec<String> {
        std::iter::from_fn(|| queue.next())
            .map(|job| job.url)
            .collect()
    }

    #[test]
    fn the_newest_page_is_served_first_and_in_its_own_order() {
        let queue = PictureQueue::new(1);

        for url in ["old-1", "old-2", "shared"] {
            queue.push(job(url));
        }
        queue.prefer_new();
        queue.push(job("new-1"));
        queue.raise("shared");
        queue.push(job("new-2"));

        assert_eq!(
            drain(&queue),
            ["new-1", "shared", "new-2", "old-1", "old-2"]
        );
    }

    #[test]
    fn workers_stay_within_the_limit_and_restart_after_a_pause() {
        let queue = PictureQueue::new(2);

        assert!(queue.push(job("a")));
        assert!(queue.push(job("b")));
        assert!(!queue.push(job("c")));

        assert_eq!(drain(&queue), ["a", "b", "c"]);
        assert!(queue.next().is_none());

        assert!(queue.push(job("d")));
    }
}

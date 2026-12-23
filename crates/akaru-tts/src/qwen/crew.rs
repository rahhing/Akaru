use std::{
    cell::{Cell, UnsafeCell},
    hint::spin_loop,
    ops::Range,
    sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    thread,
};

const PATIENCE: usize = 4000;
const PHASE: u64 = 1 << 32;

struct Meeting {
    claimed: AtomicU64,
    finished: AtomicUsize,
    broken: AtomicBool,
}

pub(super) struct Member<'a> {
    meeting: &'a Meeting,
    phase: Cell<u64>,
}

impl Member<'_> {
    pub fn each(&self, count: usize, mut work: impl FnMut(usize)) {
        let meeting = self.meeting;
        let phase = self.phase.replace(self.phase.get() + PHASE);
        let count = count.max(1);
        let mut waited = 0;

        loop {
            let now = meeting.claimed.load(Ordering::Acquire);
            let index = (now % PHASE) as usize;

            if now - index as u64 != phase {
                return;
            }
            if index < count {
                let claim = meeting.claimed.compare_exchange_weak(
                    now,
                    now + 1,
                    Ordering::AcqRel,
                    Ordering::Relaxed,
                );

                if claim.is_ok() {
                    work(index);
                    if meeting.finished.fetch_add(1, Ordering::AcqRel) + 1 == count {
                        meeting.finished.store(0, Ordering::Relaxed);
                        meeting.claimed.store(phase + PHASE, Ordering::Release);
                        return;
                    }
                }
                continue;
            }

            assert!(!meeting.broken.load(Ordering::Relaxed));

            waited += 1;
            if waited < PATIENCE {
                spin_loop();
            } else {
                thread::yield_now();
            }
        }
    }

    pub fn once(&self, work: impl FnOnce()) {
        let mut work = Some(work);

        self.each(1, |_| {
            if let Some(work) = work.take() {
                work();
            }
        });
    }
}

impl Drop for Member<'_> {
    fn drop(&mut self) {
        if thread::panicking() {
            self.meeting.broken.store(true, Ordering::Relaxed);
        }
    }
}

pub(super) fn together(size: usize, work: impl Fn(&Member<'_>) + Sync) {
    let meeting = Meeting {
        claimed: AtomicU64::new(0),
        finished: AtomicUsize::new(0),
        broken: AtomicBool::new(false),
    };
    let join = || {
        work(&Member {
            meeting: &meeting,
            phase: Cell::new(0),
        });
    };

    thread::scope(|scope| {
        for _ in 1..size {
            scope.spawn(join);
        }
        join();
    });
}

pub(super) struct Board<T> {
    cells: Vec<UnsafeCell<T>>,
}

unsafe impl<T: Send + Sync> Sync for Board<T> {}

impl<T: Clone> Board<T> {
    pub fn new(value: T, count: usize) -> Self {
        Self {
            cells: std::iter::repeat_with(|| UnsafeCell::new(value.clone()))
                .take(count)
                .collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub unsafe fn read(&self, range: Range<usize>) -> &[T] {
        let cells = &self.cells[range];

        unsafe { std::slice::from_raw_parts(cells.as_ptr().cast(), cells.len()) }
    }

    #[expect(clippy::mut_from_ref, reason = "each member writes its own share")]
    pub unsafe fn write(&self, range: Range<usize>) -> &mut [T] {
        let cells = &self.cells[range];

        unsafe {
            std::slice::from_raw_parts_mut(cells.as_ptr().cast::<T>().cast_mut(), cells.len())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Board, together};

    #[test]
    fn a_step_begins_only_after_the_step_before_it_is_complete() {
        for size in [1, 2, 5] {
            let board = Board::new(0usize, 40);
            let sums = Board::new(0usize, 5);

            together(size, |member| {
                for round in 1..=50 {
                    member.each(40, |i| {
                        let own = unsafe { board.write(i..i + 1) };

                        own[0] = i * round;
                    });
                    member.each(5, |i| {
                        let own = unsafe { sums.write(i..i + 1) };

                        own[0] = unsafe { board.read(0..40) }.iter().sum();
                    });
                }
            });

            assert!(
                unsafe { sums.read(0..5) }
                    .iter()
                    .all(|sum| *sum == 780 * 50)
            );
        }
    }

    #[test]
    fn single_steps_run_once_however_many_threads_help() {
        let board = Board::new(0usize, 1);

        together(4, |member| {
            for _ in 0..200 {
                member.once(|| unsafe { board.write(0..1) }[0] += 1);
            }
        });

        assert_eq!(unsafe { board.read(0..1) }, [200]);
    }

    #[test]
    fn a_member_that_fails_does_not_leave_the_others_waiting() {
        let result = std::panic::catch_unwind(|| {
            together(3, |member| {
                member.each(3, |index| assert_ne!(index, 1));
            });
        });

        assert!(result.is_err());
    }
}

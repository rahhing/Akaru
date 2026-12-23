use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_app::{SearchConditions, SearchSlot, SlotAnswer, StageHit};
use tokio::{sync::Semaphore, task::AbortHandle};

use crate::pages::Context;

const FRESH: Duration = Duration::from_secs(300);
const KEPT: usize = 48;

struct Kept {
    conditions: SearchConditions,
    slot: SearchSlot,
    page: u16,
    at: Instant,
    hits: Vec<StageHit>,
    has_more: bool,
}

pub struct Finder {
    anilist: Arc<Semaphore>,
    kept: Rc<RefCell<VecDeque<Kept>>>,
    current: Rc<Cell<u64>>,
    tasks: RefCell<Vec<AbortHandle>>,
}

impl Default for Finder {
    fn default() -> Self {
        Self {
            anilist: Arc::new(Semaphore::new(1)),
            kept: Rc::default(),
            current: Rc::default(),
            tasks: RefCell::default(),
        }
    }
}

impl Finder {
    pub fn cancel(&self) {
        self.current.set(self.current.get().wrapping_add(1));

        for task in self.tasks.borrow_mut().drain(..) {
            task.abort();
        }
    }

    pub fn ask(
        &self,
        ctx: &Context,
        slot: SearchSlot,
        conditions: &SearchConditions,
        page: u16,
        then: impl FnOnce(SlotAnswer) + 'static,
    ) {
        if let Some(answer) = self.recall(slot, conditions, page) {
            then(answer);
            return;
        }

        let app = ctx.app.clone();
        let anilist = self.anilist.clone();
        let kept = self.kept.clone();
        let current = self.current.clone();
        let started = current.get();
        let wanted = conditions.clone();
        let conditions = conditions.clone();

        let task = ctx.spawn(
            async move {
                let _turn = match slot {
                    SearchSlot::Anime | SearchSlot::Manga => anilist.acquire_owned().await.ok(),
                    _ => None,
                };

                app.search_slot(slot, &wanted, page).await
            },
            move |answer| {
                if current.get() != started {
                    return;
                }
                if answer.failures.is_empty() {
                    let mut kept = kept.borrow_mut();

                    if kept.len() >= KEPT {
                        kept.pop_front();
                    }
                    kept.push_back(Kept {
                        conditions,
                        slot,
                        page,
                        at: Instant::now(),
                        hits: answer.hits.clone(),
                        has_more: answer.has_more,
                    });
                }
                then(answer);
            },
        );

        self.tasks.borrow_mut().push(task);
    }

    fn recall(
        &self,
        slot: SearchSlot,
        conditions: &SearchConditions,
        page: u16,
    ) -> Option<SlotAnswer> {
        self.kept
            .borrow()
            .iter()
            .rev()
            .find(|kept| {
                kept.slot == slot
                    && kept.page == page
                    && kept.at.elapsed() < FRESH
                    && kept.conditions == *conditions
            })
            .map(|kept| SlotAnswer {
                hits: kept.hits.clone(),
                has_more: kept.has_more,
                failures: Vec::new(),
            })
    }
}

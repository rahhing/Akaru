use std::{
    any::Any,
    cell::{Cell, Ref, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};

use akaru_app::{ScopeClosed, Subscription, Vector, VectorDiff, View, ViewUpdate};
use slint::{Model, ModelNotify, ModelTracker, VecModel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowChange {
    Changed { row: usize },
    Added { index: usize, count: usize },
    Removed { index: usize, count: usize },
    Reset,
}

type Observer = Box<dyn Fn(&[RowChange])>;

pub struct DiffModel<T> {
    rows: RefCell<Vec<T>>,
    notify: ModelNotify,
    observer: RefCell<Option<Rc<Observer>>>,
}

impl<T> Default for DiffModel<T> {
    fn default() -> Self {
        Self {
            rows: RefCell::new(Vec::new()),
            notify: ModelNotify::default(),
            observer: RefCell::new(None),
        }
    }
}

impl<T: Clone + 'static> Model for DiffModel<T> {
    type Data = T;

    fn row_count(&self) -> usize {
        self.rows.borrow().len()
    }

    fn row_data(&self, row: usize) -> Option<T> {
        self.rows.borrow().get(row).cloned()
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl<T: Clone + 'static> DiffModel<T> {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    pub fn rows(&self) -> Ref<'_, Vec<T>> {
        self.rows.borrow()
    }

    pub fn len(&self) -> usize {
        self.rows.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.borrow().is_empty()
    }

    pub fn observe(&self, observer: impl Fn(&[RowChange]) + 'static) {
        *self.observer.borrow_mut() = Some(Rc::new(Box::new(observer)));
    }

    pub fn apply(&self, update: ViewUpdate<T>) -> Vec<RowChange> {
        let changes: Vec<RowChange> = match update {
            ViewUpdate::Snapshot(values) => {
                *self.rows.borrow_mut() = values.into_iter().collect();
                vec![RowChange::Reset]
            }
            ViewUpdate::Diffs(diffs) => diffs
                .into_iter()
                .filter_map(|diff| self.splice(diff))
                .collect(),
        };

        for change in &changes {
            self.emit(*change);
        }

        let observer = self.observer.borrow().clone();

        if let Some(observer) = observer
            && !changes.is_empty()
        {
            observer(&changes);
        }

        changes
    }

    pub fn patch(&self, mut edit: impl FnMut(&mut T) -> bool) -> usize {
        let mut changed = Vec::new();

        for (row, value) in self.rows.borrow_mut().iter_mut().enumerate() {
            if edit(value) {
                changed.push(row);
            }
        }

        for row in &changed {
            self.notify.row_changed(*row);
        }

        changed.len()
    }

    pub fn patch_rows(
        &self,
        rows: impl IntoIterator<Item = usize>,
        mut edit: impl FnMut(&mut T) -> bool,
    ) -> usize {
        let mut changed = Vec::new();

        {
            let mut values = self.rows.borrow_mut();

            for row in rows {
                if let Some(value) = values.get_mut(row)
                    && edit(value)
                {
                    changed.push(row);
                }
            }
        }

        for row in &changed {
            self.notify.row_changed(*row);
        }

        changed.len()
    }

    fn splice(&self, diff: VectorDiff<T>) -> Option<RowChange> {
        let mut rows = self.rows.borrow_mut();

        let length = rows.len();

        match diff {
            VectorDiff::Append { values } => {
                let count = values.len();

                rows.extend(values);
                (count > 0).then_some(RowChange::Added {
                    index: length,
                    count,
                })
            }
            VectorDiff::Clear => {
                rows.clear();
                Some(RowChange::Reset)
            }
            VectorDiff::PushFront { value } => {
                rows.insert(0, value);
                Some(RowChange::Added { index: 0, count: 1 })
            }
            VectorDiff::PushBack { value } => {
                rows.push(value);
                Some(RowChange::Added {
                    index: length,
                    count: 1,
                })
            }
            VectorDiff::PopFront => (length > 0).then(|| {
                rows.remove(0);
                RowChange::Removed { index: 0, count: 1 }
            }),
            VectorDiff::PopBack => rows.pop().map(|_| RowChange::Removed {
                index: length - 1,
                count: 1,
            }),
            VectorDiff::Insert { index, value } => (index <= length).then(|| {
                rows.insert(index, value);
                RowChange::Added { index, count: 1 }
            }),
            VectorDiff::Set { index, value } => rows.get_mut(index).map(|row| {
                *row = value;
                RowChange::Changed { row: index }
            }),
            VectorDiff::Remove { index } => (index < length).then(|| {
                rows.remove(index);
                RowChange::Removed { index, count: 1 }
            }),
            VectorDiff::Truncate { length: kept } => (kept < length).then(|| {
                rows.truncate(kept);
                RowChange::Removed {
                    index: kept,
                    count: length - kept,
                }
            }),
            VectorDiff::Reset { values } => {
                *rows = values.into_iter().collect();
                Some(RowChange::Reset)
            }
        }
    }

    fn emit(&self, change: RowChange) {
        match change {
            RowChange::Changed { row } => self.notify.row_changed(row),
            RowChange::Added { index, count } => self.notify.row_added(index, count),
            RowChange::Removed { index, count } => self.notify.row_removed(index, count),
            RowChange::Reset => self.notify.reset(),
        }
    }
}

pub fn sync_rows<T: Clone + PartialEq + 'static>(model: &VecModel<T>, target: &[T]) {
    while model.row_count() > target.len() {
        model.remove(model.row_count() - 1);
    }

    for (index, item) in target.iter().enumerate() {
        if let Some(existing) = model.row_data(index) {
            if &existing != item {
                model.set_row_data(index, item.clone());
            }
        } else {
            model.push(item.clone());
        }
    }
}

pub fn map_update<S: Clone, T: Clone>(
    update: ViewUpdate<S>,
    mut map: impl FnMut(S) -> T,
) -> ViewUpdate<T> {
    match update {
        ViewUpdate::Snapshot(values) => {
            ViewUpdate::Snapshot(values.into_iter().map(&mut map).collect::<Vector<T>>())
        }
        ViewUpdate::Diffs(diffs) => {
            ViewUpdate::Diffs(diffs.into_iter().map(|diff| diff.map(&mut map)).collect())
        }
    }
}

type Handler<S> = Rc<dyn Fn(ViewUpdate<S>)>;

thread_local! {
    static RELAYS: RefCell<HashMap<u64, Box<dyn Any>>> = RefCell::new(HashMap::new());
    static NEXT_RELAY: Cell<u64> = const { Cell::new(1) };
}

pub struct Binding<S> {
    subscription: Subscription<S>,
    slot: u64,
}

impl<S> Drop for Binding<S> {
    fn drop(&mut self) {
        self.subscription.cancel();
        RELAYS.with(|relays| relays.borrow_mut().remove(&self.slot));
    }
}

pub fn bind<S, T>(
    model: &Rc<DiffModel<T>>,
    view: &View<S>,
    map: impl Fn(S) -> T + 'static,
) -> Result<Binding<S>, ScopeClosed>
where
    S: Clone + Send + Sync + 'static,
    T: Clone + 'static,
{
    let slot = NEXT_RELAY.with(|next| next.replace(next.get() + 1));
    let target: Weak<DiffModel<T>> = Rc::downgrade(model);
    let handler: Handler<S> = Rc::new(move |update| {
        if let Some(model) = target.upgrade() {
            model.apply(map_update(update, &map));
        }
    });

    RELAYS.with(|relays| relays.borrow_mut().insert(slot, Box::new(handler)));

    let subscription = view.subscribe_with(move |update| {
        let _queued = slint::invoke_from_event_loop(move || deliver(slot, update));
    });

    match subscription {
        Ok(subscription) => Ok(Binding { subscription, slot }),
        Err(closed) => {
            RELAYS.with(|relays| relays.borrow_mut().remove(&slot));
            Err(closed)
        }
    }
}

fn deliver<S: 'static>(slot: u64, update: ViewUpdate<S>) {
    let handler = RELAYS.with(|relays| {
        relays
            .borrow()
            .get(&slot)
            .and_then(|handler| handler.downcast_ref::<Handler<S>>())
            .cloned()
    });

    if let Some(handler) = handler {
        handler(update);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vector(values: &[u32]) -> Vector<u32> {
        values.iter().copied().collect()
    }

    fn model_with(values: &[u32]) -> Rc<DiffModel<u32>> {
        let model = DiffModel::new();

        model.apply(ViewUpdate::Snapshot(vector(values)));
        model
    }

    fn replay(model: &DiffModel<u32>, diffs: Vec<VectorDiff<u32>>) -> Vec<RowChange> {
        model.apply(ViewUpdate::Diffs(diffs))
    }

    #[test]
    fn a_snapshot_replaces_every_row_with_one_reset() {
        let model = model_with(&[1, 2]);

        let changes = model.apply(ViewUpdate::Snapshot(vector(&[7, 8, 9])));

        assert_eq!(*model.rows(), [7, 8, 9]);
        assert_eq!(changes, [RowChange::Reset]);
        assert_eq!(model.row_count(), 3);
        assert_eq!(model.row_data(2), Some(9));
    }

    #[test]
    fn appends_and_pushes_report_the_rows_they_add() {
        let model = model_with(&[1]);

        let changes = replay(
            &model,
            vec![
                VectorDiff::Append {
                    values: vector(&[2, 3]),
                },
                VectorDiff::PushBack { value: 4 },
                VectorDiff::PushFront { value: 0 },
                VectorDiff::Insert { index: 2, value: 9 },
            ],
        );

        assert_eq!(*model.rows(), [0, 1, 9, 2, 3, 4]);
        assert_eq!(
            changes,
            [
                RowChange::Added { index: 1, count: 2 },
                RowChange::Added { index: 3, count: 1 },
                RowChange::Added { index: 0, count: 1 },
                RowChange::Added { index: 2, count: 1 },
            ]
        );
    }

    #[test]
    fn removals_report_their_position_before_the_removal() {
        let model = model_with(&[1, 2, 3, 4, 5, 6]);

        let changes = replay(
            &model,
            vec![
                VectorDiff::PopFront,
                VectorDiff::PopBack,
                VectorDiff::Remove { index: 1 },
                VectorDiff::Truncate { length: 1 },
            ],
        );

        assert_eq!(*model.rows(), [2]);
        assert_eq!(
            changes,
            [
                RowChange::Removed { index: 0, count: 1 },
                RowChange::Removed { index: 4, count: 1 },
                RowChange::Removed { index: 1, count: 1 },
                RowChange::Removed { index: 1, count: 2 },
            ]
        );
    }

    #[test]
    fn a_set_changes_only_its_row() {
        let model = model_with(&[1, 2, 3]);

        let changes = replay(
            &model,
            vec![VectorDiff::Set {
                index: 1,
                value: 20,
            }],
        );

        assert_eq!(*model.rows(), [1, 20, 3]);
        assert_eq!(changes, [RowChange::Changed { row: 1 }]);
    }

    #[test]
    fn clear_and_reset_inside_a_batch_reset_the_model() {
        let model = model_with(&[1, 2, 3]);

        let changes = replay(
            &model,
            vec![
                VectorDiff::Clear,
                VectorDiff::PushBack { value: 5 },
                VectorDiff::Reset {
                    values: vector(&[6, 7]),
                },
                VectorDiff::PushBack { value: 8 },
            ],
        );

        assert_eq!(*model.rows(), [6, 7, 8]);
        assert_eq!(
            changes,
            [
                RowChange::Reset,
                RowChange::Added { index: 0, count: 1 },
                RowChange::Reset,
                RowChange::Added { index: 2, count: 1 },
            ]
        );
    }

    #[test]
    fn diffs_that_do_not_fit_the_rows_change_nothing() {
        let model = model_with(&[1]);

        let changes = replay(
            &model,
            vec![
                VectorDiff::Append {
                    values: Vector::new(),
                },
                VectorDiff::Set { index: 4, value: 0 },
                VectorDiff::Remove { index: 1 },
                VectorDiff::Insert { index: 3, value: 0 },
                VectorDiff::Truncate { length: 5 },
                VectorDiff::PopBack,
                VectorDiff::PopBack,
                VectorDiff::PopFront,
            ],
        );

        assert!(model.is_empty());
        assert_eq!(changes, [RowChange::Removed { index: 0, count: 1 }]);
    }

    #[test]
    fn a_replayed_sequence_matches_eyeball_ims_own_result() {
        let mut observable = akaru_app::Vector::new();
        let model = DiffModel::new();
        let mut source = eyeball_reference::Observable::new();

        model.apply(ViewUpdate::Snapshot(observable.clone()));

        for step in 0..200u32 {
            let diff = source.next_diff(step, &observable);

            eyeball_reference::apply(&mut observable, diff.clone());
            model.apply(ViewUpdate::Diffs(vec![diff]));

            assert_eq!(
                model.rows().as_slice(),
                observable.iter().copied().collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn the_observer_sees_each_applied_batch() {
        let model = DiffModel::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();

        model.observe(move |changes| log.borrow_mut().extend_from_slice(changes));
        model.apply(ViewUpdate::Snapshot(vector(&[1])));
        model.apply(ViewUpdate::Diffs(vec![VectorDiff::PushBack { value: 2 }]));
        model.apply(ViewUpdate::Diffs(vec![VectorDiff::Set {
            index: 7,
            value: 0,
        }]));

        assert_eq!(
            *seen.borrow(),
            [RowChange::Reset, RowChange::Added { index: 1, count: 1 }]
        );
    }

    #[test]
    fn patches_touch_only_edited_rows() {
        let model = model_with(&[1, 2, 3, 4]);

        let edited = model.patch(|value| {
            let even = *value % 2 == 0;

            if even {
                *value *= 10;
            }

            even
        });
        let windowed = model.patch_rows([0, 9], |value| {
            *value += 1;
            true
        });

        assert_eq!(edited, 2);
        assert_eq!(windowed, 1);
        assert_eq!(*model.rows(), [2, 20, 3, 40]);
    }

    #[test]
    fn mapping_an_update_maps_every_value() {
        let update = ViewUpdate::Diffs(vec![
            VectorDiff::PushBack { value: 2u32 },
            VectorDiff::Reset {
                values: vector(&[3]),
            },
        ]);

        let mapped = map_update(update, |value| value.to_string());

        assert_eq!(
            mapped,
            ViewUpdate::Diffs(vec![
                VectorDiff::PushBack {
                    value: "2".to_owned()
                },
                VectorDiff::Reset {
                    values: std::iter::once("3".to_owned()).collect()
                },
            ])
        );
    }

    mod eyeball_reference {
        use akaru_app::{Vector, VectorDiff};

        pub struct Observable {
            state: u64,
        }

        impl Observable {
            pub fn new() -> Self {
                Self {
                    state: 0x9e37_79b9_7f4a_7c15,
                }
            }

            fn random(&mut self, bound: usize) -> usize {
                self.state ^= self.state << 13;
                self.state ^= self.state >> 7;
                self.state ^= self.state << 17;

                (self.state % bound.max(1) as u64) as usize
            }

            pub fn next_diff(&mut self, step: u32, current: &Vector<u32>) -> VectorDiff<u32> {
                let length = current.len();

                match (self.random(9), length) {
                    (_, 0) | (0, _) => VectorDiff::Append {
                        values: (0..self.random(4) as u32 + 1)
                            .map(|n| step * 10 + n)
                            .collect(),
                    },
                    (1, _) => VectorDiff::PushFront { value: step },
                    (2, _) => VectorDiff::PushBack { value: step },
                    (3, _) => VectorDiff::PopFront,
                    (4, _) => VectorDiff::PopBack,
                    (5, _) => VectorDiff::Insert {
                        index: self.random(length + 1),
                        value: step,
                    },
                    (6, _) => VectorDiff::Set {
                        index: self.random(length),
                        value: step,
                    },
                    (7, _) => VectorDiff::Remove {
                        index: self.random(length),
                    },
                    _ => VectorDiff::Truncate {
                        length: self.random(length),
                    },
                }
            }
        }

        pub fn apply(vector: &mut Vector<u32>, diff: VectorDiff<u32>) {
            diff.apply(vector);
        }
    }
}

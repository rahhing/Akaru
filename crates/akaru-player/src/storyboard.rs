mod index;
mod journal;
mod plan;
#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use image::{ExtendedColorType, ImageFormat, codecs::jpeg::JpegEncoder};
use parking_lot::Mutex;

use self::journal::{EXTENSION, INDEX_MARK, Journal, Record};
pub use self::{
    index::{IndexError, ServerIndex, TileLayout, bif_index, tile_index},
    plan::{MAX_INTERVAL, MIN_INTERVAL, Plan, TARGET_FRAMES},
};
use crate::{render::RgbaFrame, thumbnail::ContentKey};

pub const PREVIEW_BOX: (u32, u32) = (320, 240);
pub const DEFAULT_BUDGET: u64 = 1024 * 1024 * 1024;
pub(crate) const JPEG_QUALITY: u8 = 78;
const DECODED_FRAMES: usize = 48;
const FOCUS_SPAN: Duration = Duration::from_secs(4);
const FOCUS_RADIUS: u32 = 8;
const RETRY_AFTER: Duration = Duration::from_secs(20);
const HOVERED_RETRY_AFTER: Duration = Duration::from_secs(3);
const KEYFRAME_REACH: Duration = Duration::from_secs(5);
const LONGEST_RETRY: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StoryboardStatus {
    #[default]
    Filling,
    Complete,
    NoVideo,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sweep {
    #[default]
    Exact,
    Keyframes,
    HoveredOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shot {
    pub slot: u32,
    pub target: Duration,
    pub exact: bool,
    pub hovered: bool,
}

#[derive(Clone, Debug)]
pub struct PreviewFrame {
    pub at: Duration,
    pub image: Arc<RgbaFrame>,
}

fn millis(at: Duration) -> u32 {
    u32::try_from(at.as_millis()).unwrap_or(u32::MAX)
}

fn from_millis(ms: u32) -> Duration {
    Duration::from_millis(u64::from(ms))
}

struct Deferral {
    failed_at: Instant,
    retry_at: Instant,
    attempts: u32,
}

#[derive(Clone, Copy)]
struct Rest {
    since: Instant,
    until: Instant,
}

impl Rest {
    fn is_over(self, now: Instant, hovered: bool) -> bool {
        self.until <= now || (hovered && self.since + HOVERED_RETRY_AFTER <= now)
    }
}

#[derive(Clone, Copy)]
struct Capture {
    target_ms: u32,
    at_ms: u32,
}

#[derive(Default)]
struct State {
    frames: BTreeMap<u32, Arc<[u8]>>,
    captures: Vec<Capture>,
    duration: Option<Duration>,
    floor: Duration,
    plan: Option<Plan>,
    covered: Vec<bool>,
    sweep: Sweep,
    exact: BTreeSet<u32>,
    returned: Vec<u32>,
    deferred: BTreeMap<u32, Deferral>,
    cursor: u32,
    focus: Option<(u32, Instant)>,
    rest: Option<Rest>,
    status: StoryboardStatus,
    indexed: bool,
}

impl State {
    fn replan(&mut self) {
        let Some(duration) = self.duration else {
            return;
        };
        let plan = Plan::new(duration, self.floor);

        self.plan = Some(plan);
        self.covered = vec![false; plan.slots() as usize];
        for capture in std::mem::take(&mut self.captures) {
            self.note(capture);
        }

        self.cursor = 0;
        self.exact.clear();
        self.returned.clear();
        self.deferred.clear();
        if self.status == StoryboardStatus::Complete {
            self.status = StoryboardStatus::Filling;
        }
    }

    fn note(&mut self, capture: Capture) {
        self.captures.push(capture);

        let Some(plan) = self.plan else {
            return;
        };
        let target = from_millis(capture.target_ms);

        let slot = plan.slot_of(target);
        let (first, last) = if capture.at_ms == capture.target_ms {
            (slot, slot)
        } else {
            let earliest = target
                .saturating_sub(KEYFRAME_REACH)
                .min(from_millis(capture.at_ms));

            (
                plan.slot_of(earliest),
                plan.slot_of(target + KEYFRAME_REACH),
            )
        };

        self.covered[first as usize..=last as usize].fill(true);
        self.covered[slot as usize] = true;
        self.deferred
            .retain(|deferred, _| !(first..=last).contains(deferred));
    }

    fn open(&self, slot: u32, now: Instant) -> bool {
        !self.covered[slot as usize]
            && self
                .deferred
                .get(&slot)
                .is_none_or(|deferral| deferral.retry_at <= now)
    }

    fn hovered(&self, plan: Plan, now: Instant) -> Option<u32> {
        self.focus
            .filter(|(_, since)| now.duration_since(*since) <= FOCUS_SPAN)
            .map(|(at_ms, _)| plan.slot_of(from_millis(at_ms)))
    }

    fn is_pictured(&self, plan: Plan, slot: u32) -> bool {
        let target = millis(plan.target(slot));

        self.nearest(target)
            .is_some_and(|(at_ms, _)| at_ms.abs_diff(target) <= millis(plan.interval() / 2))
    }

    fn hovered_shot(&self, plan: Plan, now: Instant) -> Option<Shot> {
        let slot = self.hovered(plan, now)?;
        let is_waiting = self.rest.is_some_and(|rest| !rest.is_over(now, true))
            || self
                .deferred
                .get(&slot)
                .is_some_and(|deferral| deferral.failed_at + HOVERED_RETRY_AFTER > now);

        (!is_waiting && !self.exact.contains(&slot) && !self.is_pictured(plan, slot)).then(|| {
            Shot {
                slot,
                target: plan.target(slot),
                exact: true,
                hovered: true,
            }
        })
    }

    fn sweep_slot(&mut self, plan: Plan, now: Instant) -> Option<u32> {
        if let Some(center) = self.hovered(plan, now) {
            let neighbour = (0..=FOCUS_RADIUS).find_map(|distance| {
                [center.checked_sub(distance), center.checked_add(distance)]
                    .into_iter()
                    .flatten()
                    .find(|slot| *slot < plan.slots() && self.open(*slot, now))
            });

            if neighbour.is_some() {
                return neighbour;
            }
        }

        while let Some(slot) = self.returned.pop() {
            if self.open(slot, now) {
                return Some(slot);
            }
        }

        while self.cursor < plan.sweep_len() {
            let position = self.cursor;

            self.cursor += 1;
            if let Some(slot) = plan.sweep_slot(position)
                && self.open(slot, now)
            {
                return Some(slot);
            }
        }

        self.deferred
            .iter()
            .find(|(_, deferral)| deferral.retry_at <= now)
            .map(|(slot, _)| *slot)
    }

    fn next(&mut self, now: Instant) -> Option<Shot> {
        if matches!(
            self.status,
            StoryboardStatus::NoVideo | StoryboardStatus::Unavailable
        ) {
            return None;
        }

        let plan = self.plan?;

        if let Some(shot) = self.hovered_shot(plan, now) {
            return Some(shot);
        }

        if self.status == StoryboardStatus::Complete
            || self.sweep == Sweep::HoveredOnly
            || self.rest.is_some_and(|rest| !rest.is_over(now, false))
        {
            return None;
        }

        if let Some(slot) = self.sweep_slot(plan, now) {
            return Some(Shot {
                slot,
                target: plan.target(slot),
                exact: self.sweep == Sweep::Exact,
                hovered: false,
            });
        }

        if self.covered.iter().all(|covered| *covered) {
            self.status = StoryboardStatus::Complete;
        }

        None
    }

    fn is_superseded(&self, shot: Shot, now: Instant) -> bool {
        self.plan
            .and_then(|plan| self.hovered_shot(plan, now))
            .is_some_and(|wanted| {
                wanted.slot != shot.slot
                    && (!shot.hovered || wanted.slot.abs_diff(shot.slot) > FOCUS_RADIUS)
            })
    }

    fn nearest(&self, at_ms: u32) -> Option<(u32, Arc<[u8]>)> {
        let before = self.frames.range(..=at_ms).next_back();
        let after = self.frames.range(at_ms..).next();

        match (before, after) {
            (Some(before), Some(after)) if after.0 - at_ms < at_ms - before.0 => Some(after),
            (Some(before), _) => Some(before),
            (None, after) => after,
        }
        .map(|(ms, jpeg)| (*ms, Arc::clone(jpeg)))
    }
}

pub struct Storyboard {
    content: ContentKey,
    state: Mutex<State>,
    decoded: Mutex<VecDeque<(u32, Arc<RgbaFrame>)>>,
    journal: Mutex<Option<Journal>>,
    version: AtomicU64,
    held: AtomicBool,
    restored: AtomicBool,
}

impl Storyboard {
    fn new(content: ContentKey) -> Self {
        Self {
            content,
            state: Mutex::new(State::default()),
            decoded: Mutex::new(VecDeque::new()),
            journal: Mutex::new(None),
            version: AtomicU64::new(0),
            held: AtomicBool::new(false),
            restored: AtomicBool::new(false),
        }
    }

    pub fn in_memory(content: ContentKey) -> Arc<Self> {
        let storyboard = Self::new(content);

        storyboard.restored.store(true, Ordering::Release);
        Arc::new(storyboard)
    }

    pub fn content(&self) -> ContentKey {
        self.content
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    pub fn status(&self) -> StoryboardStatus {
        self.state.lock().status
    }

    pub fn is_filling(&self) -> bool {
        !matches!(
            self.status(),
            StoryboardStatus::NoVideo | StoryboardStatus::Unavailable
        )
    }

    pub fn plan(&self) -> Option<Plan> {
        self.state.lock().plan
    }

    pub fn len(&self) -> usize {
        self.state.lock().frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.state.lock().frames.is_empty()
    }

    pub fn is_restored(&self) -> bool {
        self.restored.load(Ordering::Acquire)
    }

    pub fn set_duration(&self, duration: Duration) {
        if duration.is_zero() {
            return;
        }

        let mut state = self.state.lock();

        if state.duration != Some(duration) {
            state.duration = Some(duration);
            state.replan();
        }
    }

    pub fn set_floor(&self, interval: Duration) {
        let mut state = self.state.lock();

        if interval > state.floor {
            state.floor = interval;
            state.replan();
        }
    }

    pub fn set_sweep(&self, sweep: Sweep) {
        self.state.lock().sweep = sweep;
    }

    pub fn add_index(&self, index: ServerIndex) {
        if index.frames.is_empty() {
            return;
        }

        self.set_floor(index.spacing);
        for (at, jpeg) in index.frames {
            if !self.has_frame_at(at) {
                self.record(at, at, Some(jpeg));
            }
        }

        self.state.lock().indexed = true;
        self.append(&Record {
            target_ms: INDEX_MARK,
            at_ms: millis(index.spacing),
            jpeg: None,
        });
    }

    pub fn is_indexed(&self) -> bool {
        self.state.lock().indexed
    }

    pub fn focus(&self, at: Duration) {
        self.state.lock().focus = Some((millis(at), Instant::now()));
    }

    pub fn set_held(&self, held: bool) {
        self.held.store(held, Ordering::Release);
    }

    pub fn is_held(&self) -> bool {
        self.held.load(Ordering::Acquire)
    }

    pub fn frame_near(&self, at: Duration) -> Option<PreviewFrame> {
        self.find_frame(at, None)
    }

    pub fn hover_frame(&self, at: Duration) -> Option<PreviewFrame> {
        let span = self.plan().map_or(MAX_INTERVAL, |plan| plan.interval());

        self.find_frame(at, Some(span))
    }

    fn find_frame(&self, at: Duration, tolerance: Option<Duration>) -> Option<PreviewFrame> {
        let (at_ms, jpeg) = self.state.lock().nearest(millis(at))?;

        if tolerance.is_some_and(|span| at_ms.abs_diff(millis(at)) > millis(span)) {
            return None;
        }

        let mut decoded = self.decoded.lock();

        if let Some(index) = decoded.iter().position(|(ms, _)| *ms == at_ms) {
            let entry = decoded.remove(index)?;
            let image = Arc::clone(&entry.1);

            decoded.push_back(entry);
            return Some(PreviewFrame {
                at: from_millis(at_ms),
                image,
            });
        }

        let image = Arc::new(decode_jpeg(&jpeg)?);

        decoded.push_back((at_ms, Arc::clone(&image)));
        if decoded.len() > DECODED_FRAMES {
            decoded.pop_front();
        }

        Some(PreviewFrame {
            at: from_millis(at_ms),
            image,
        })
    }

    pub(crate) fn has_frame_at(&self, at: Duration) -> bool {
        self.state.lock().frames.contains_key(&millis(at))
    }

    pub(crate) fn record(&self, target: Duration, at: Duration, jpeg: Option<Vec<u8>>) {
        let record = Record {
            target_ms: millis(target),
            at_ms: millis(at),
            jpeg: jpeg.map(Arc::from),
        };

        {
            let mut state = self.state.lock();

            if let Some(jpeg) = &record.jpeg {
                state.frames.insert(record.at_ms, Arc::clone(jpeg));
            }
            state.note(Capture {
                target_ms: record.target_ms,
                at_ms: record.at_ms,
            });
        }
        self.version.fetch_add(1, Ordering::AcqRel);
        self.append(&record);
    }

    fn append(&self, record: &Record) {
        let mut journal = self.journal.lock();

        if journal
            .as_mut()
            .is_some_and(|journal| journal.append(record).is_err())
        {
            *journal = None;
        }
    }

    pub(crate) fn next_shot(&self) -> Option<Shot> {
        if !self.is_restored() || self.is_held() {
            return None;
        }

        self.state.lock().next(Instant::now())
    }

    pub(crate) fn needs_probe(&self) -> bool {
        if !self.is_restored() || self.is_held() {
            return false;
        }

        let state = self.state.lock();
        let now = Instant::now();

        let is_hovered = state
            .focus
            .is_some_and(|(_, since)| now.duration_since(since) <= FOCUS_SPAN);

        state.plan.is_none()
            && state.status == StoryboardStatus::Filling
            && (is_hovered || state.sweep != Sweep::HoveredOnly)
            && state.rest.is_none_or(|rest| rest.is_over(now, is_hovered))
    }

    pub(crate) fn is_superseded(&self, shot: Shot) -> bool {
        self.state.lock().is_superseded(shot, Instant::now())
    }

    pub(crate) fn put_back(&self, shot: Shot) {
        if !shot.hovered {
            self.state.lock().returned.push(shot.slot);
        }
    }

    pub(crate) fn mark_exact(&self, shot: Shot) {
        if shot.exact {
            self.state.lock().exact.insert(shot.slot);
        }
    }

    pub(crate) fn defer(&self, slot: u32) {
        let now = Instant::now();
        let mut state = self.state.lock();

        let attempts = state
            .deferred
            .get(&slot)
            .map_or(0, |deferral| deferral.attempts);
        let wait = RETRY_AFTER
            .saturating_mul(1 << attempts.min(8))
            .min(LONGEST_RETRY);

        state.deferred.insert(
            slot,
            Deferral {
                failed_at: now,
                retry_at: now + wait,
                attempts: attempts + 1,
            },
        );
    }

    pub(crate) fn back_off(&self, wait: Duration) {
        let now = Instant::now();

        self.state.lock().rest = Some(Rest {
            since: now,
            until: now + wait,
        });
    }

    pub(crate) fn recover(&self) {
        self.state.lock().rest = None;
    }

    pub(crate) fn finish(&self, status: StoryboardStatus) {
        self.state.lock().status = status;
        self.version.fetch_add(1, Ordering::AcqRel);
    }

    fn restore(&self, journal: Option<Journal>, records: Vec<Record>) {
        let mut guard = self.journal.lock();

        {
            let mut state = self.state.lock();

            for record in records {
                if record.target_ms == INDEX_MARK {
                    state.indexed = true;
                    state.floor = state.floor.max(from_millis(record.at_ms));
                    continue;
                }
                if let Some(jpeg) = record.jpeg {
                    state.frames.insert(record.at_ms, jpeg);
                }
                state.captures.push(Capture {
                    target_ms: record.target_ms,
                    at_ms: record.at_ms,
                });
            }
            state.replan();
        }

        *guard = journal;
        self.restored.store(true, Ordering::Release);
        self.version.fetch_add(1, Ordering::AcqRel);
    }
}

pub struct StoryboardStore {
    directory: PathBuf,
    budget: u64,
    live: Mutex<HashMap<ContentKey, Weak<Storyboard>>>,
}

impl StoryboardStore {
    pub fn new(directory: PathBuf, budget: u64) -> Arc<Self> {
        Arc::new(Self {
            directory,
            budget,
            live: Mutex::new(HashMap::new()),
        })
    }

    pub fn open(self: &Arc<Self>, content: ContentKey) -> Arc<Storyboard> {
        let mut live = self.live.lock();

        live.retain(|_, storyboard| storyboard.strong_count() > 0);
        if let Some(storyboard) = live.get(&content).and_then(Weak::upgrade) {
            return storyboard;
        }

        let storyboard = Arc::new(Storyboard::new(content));

        live.insert(content, Arc::downgrade(&storyboard));
        drop(live);

        let path = self
            .directory
            .join(format!("{:016x}.{EXTENSION}", content.0));
        let restoring = Arc::clone(&storyboard);
        let store = Arc::clone(self);

        let spawned = thread::Builder::new()
            .name("akaru-storyboard".into())
            .spawn(move || {
                match Journal::open(&path) {
                    Ok((journal, records)) => restoring.restore(Some(journal), records),
                    Err(error) => {
                        tracing::warn!(%error, path = %path.display(), "storyboard cache unavailable");
                        restoring.restore(None, Vec::new());
                    }
                }
                if let Err(error) = journal::evict(&store.directory, store.budget, &path) {
                    tracing::debug!(%error, "storyboard eviction skipped");
                }
            });

        if spawned.is_err() {
            storyboard.restore(None, Vec::new());
        }

        storyboard
    }
}

pub(crate) fn encode_jpeg(frame: &RgbaFrame) -> Option<Vec<u8>> {
    let rgb: Vec<u8> = frame
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    let mut jpeg = Vec::with_capacity(rgb.len() / 8);

    JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
        .encode(&rgb, frame.width, frame.height, ExtendedColorType::Rgb8)
        .ok()?;
    Some(jpeg)
}

fn decode_jpeg(jpeg: &[u8]) -> Option<RgbaFrame> {
    let image = image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg)
        .ok()?
        .into_rgba8();

    Some(RgbaFrame {
        width: image.width(),
        height: image.height(),
        pixels: image.into_raw(),
    })
}

pub fn preview_size(display_width: u32, display_height: u32) -> (u32, u32) {
    if display_width == 0 || display_height == 0 {
        return (PREVIEW_BOX.0, PREVIEW_BOX.0 * 9 / 16);
    }

    let scale = f64::min(
        f64::from(PREVIEW_BOX.0) / f64::from(display_width),
        f64::from(PREVIEW_BOX.1) / f64::from(display_height),
    );
    let even = |value: f64| ((value / 2.0).round() as u32 * 2).max(2);

    (
        even(f64::from(display_width) * scale),
        even(f64::from(display_height) * scale),
    )
}

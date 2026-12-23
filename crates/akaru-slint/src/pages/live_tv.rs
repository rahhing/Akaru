mod focus_map;

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    rc::{Rc, Weak},
    time::Duration,
};

use akaru_app::{
    ImageFit, ImageSize, LiveLink, LiveStartPosition, LiveTvTab, PlayLink, PlayTarget,
    ServerItemId,
    live_tv::{
        ChannelEntry, ChannelKey, DvrEntry, DvrSnapshot, Guide, GuideRange, GuideViewport,
        LiveTvError, RecordingEdits, RecordingMode, RecordingOption, RecordingOptionValue,
        RecordingRule, RecordingState, RecordingTemplate, TvProgramme, TvRecording, live_timestamp,
    },
};
use akaru_focus::{Focus, Target};
use jiff::{Timestamp, ToSpan, tz::TimeZone};
use slint::{
    ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, Timer, TimerMode,
    VecModel,
};
use tokio::task::AbortHandle;

use crate::{
    AppWindow, Ids, LiveTvData, Notice, NoticeAct, NoticeKind, TvChannelRow, TvDvrRow, TvGuideTile,
    TvOptionRow, TvTimeLabel,
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::{Page, PlayRequest},
    pages::{Context, Controller, Saved, notice},
};

const SLOT_WIDTH: f64 = 240.0;
const SLOT_SECONDS: i64 = 1_800;
const SHELF_START: i32 = 1_000_000;
const SHELF_COUNT: usize = 12;
const GUIDE_DAYS: i64 = 7;

pub struct LiveTvController {
    ctx: Rc<Context>,
    weak: Weak<Self>,
    focus: RefCell<PageFocus>,
    dialog_focus: RefCell<PageFocus>,
    shelf_shown: Cell<bool>,
    guide_anchor: Cell<f32>,
    tab: Cell<LiveTvTab>,
    guide: RefCell<Option<Guide>>,
    dvr: RefCell<Option<DvrSnapshot>>,
    viewport: Cell<GuideViewport>,
    viewport_paint_pending: Cell<bool>,
    guide_cells: RefCell<Vec<DvrEntry<TvProgramme>>>,
    now_cards: RefCell<Vec<DvrEntry<TvProgramme>>>,
    logos: RefCell<BTreeMap<ChannelKey, Option<Image>>>,
    requested_logos: RefCell<BTreeSet<ChannelKey>>,
    dialog: RefCell<Option<Dialog>>,
    dialog_generation: Cell<u64>,
    load_guide: RefCell<Option<AbortHandle>>,
    load_dvr: RefCell<Option<AbortHandle>>,
    guide_failure: RefCell<Option<Notice>>,
    dvr_failure: RefCell<Option<Notice>>,
    timer: Timer,
}

enum Dialog {
    Programme {
        entry: DvrEntry<TvProgramme>,
        templates: Vec<RecordingTemplate>,
        mode: RecordingMode,
        edits: RecordingEdits,
    },
    Rule {
        entry: DvrEntry<RecordingRule>,
        edits: RecordingEdits,
    },
    RemoveRecording(DvrEntry<TvRecording>),
    RemoveRule(DvrEntry<RecordingRule>),
}

impl Dialog {
    fn options(&self) -> &[RecordingOption] {
        match self {
            Self::Programme {
                templates, mode, ..
            } => templates
                .iter()
                .find(|template| template.mode == *mode)
                .map_or(&[], |template| &template.options),
            Self::Rule { entry, .. } => &entry.value.options,
            _ => &[],
        }
    }

    fn edits(&mut self) -> Option<&mut RecordingEdits> {
        match self {
            Self::Programme { edits, .. } | Self::Rule { edits, .. } => Some(edits),
            _ => None,
        }
    }
}

fn load_failure(error: &LiveTvError) -> Notice {
    if matches!(error, LiveTvError::Offline) {
        notice::offline()
    } else {
        notice::failure("Live TV", error)
    }
}

fn guide_notice(guide: &Guide) -> Notice {
    for failure in &guide.failures {
        notice::report("Live TV channels", &failure.error);
    }

    match (guide.failures.is_empty(), guide.channels.is_empty()) {
        (true, false) => Notice::default(),
        (false, false) => Notice {
            title: "Some channels couldn’t be loaded".into(),
            ..notice::failed("Live TV")
        },
        (false, true) => Notice {
            help: "Check that your media server is on and that Live TV is set up there.".into(),
            ..notice::failed("Live TV")
        },
        (true, true) => notice::note(
            NoticeKind::Setup,
            "No channels yet",
            "Set up Live TV on Plex, Jellyfin or Emby and your channels appear here.",
            "Open media servers",
            NoticeAct::Servers,
        ),
    }
}

fn dvr_notice(dvr: &DvrSnapshot, tab: LiveTvTab) -> Notice {
    let rules = tab == LiveTvTab::Rules;
    let bare = if rules {
        dvr.rules.is_empty()
    } else {
        dvr.recordings.is_empty()
    };
    let subject = if rules {
        "Your recording rules"
    } else {
        "Your recordings"
    };

    for failure in &dvr.failures {
        notice::report(subject, &failure.error);
    }

    match (dvr.failures.is_empty(), bare) {
        (true, false) => Notice::default(),
        (false, false) => Notice {
            title: "Some recordings couldn’t be loaded".into(),
            ..notice::failed(subject)
        },
        (false, true) => notice::failed(subject),
        (true, true) if rules => notice::empty(
            "No recording rules yet",
            "Record a show from the guide and its rule appears here.",
            "",
            NoticeAct::None,
        ),
        (true, true) => notice::empty(
            "No recordings yet",
            "Pick a programme in the guide to record it.",
            "",
            NoticeAct::None,
        ),
    }
}

impl LiveTvController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow, tab: LiveTvTab) -> Rc<Self> {
        let ids = ui.global::<Ids>();
        let controller = Rc::new_cyclic(|weak| Self {
            ctx: ctx.clone(),
            weak: weak.clone(),
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ids.get_live_tv()),
                Exit::ToRail,
            )),
            dialog_focus: RefCell::new(PageFocus::bare(focus::section(ids.get_live_tv()))),
            shelf_shown: Cell::new(false),
            guide_anchor: Cell::default(),
            tab: Cell::new(tab),
            guide: RefCell::default(),
            dvr: RefCell::default(),
            viewport: Cell::new(viewport(
                ui.global::<LiveTvData>().get_guide_row(),
                0.0,
                0.0,
                0.0,
                0.0,
            )),
            viewport_paint_pending: Cell::default(),
            guide_cells: RefCell::default(),
            now_cards: RefCell::default(),
            logos: RefCell::default(),
            requested_logos: RefCell::default(),
            dialog: RefCell::default(),
            dialog_generation: Cell::default(),
            load_guide: RefCell::default(),
            load_dvr: RefCell::default(),
            guide_failure: RefCell::default(),
            dvr_failure: RefCell::default(),
            timer: Timer::default(),
        });
        let data = ui.global::<LiveTvData>();

        data.set_lineup(ModelRc::default());
        data.set_visible_programmes(ModelRc::default());
        data.set_visible_channels(ModelRc::default());
        data.set_visible_times(ModelRc::default());
        data.set_shelf(ModelRc::default());
        data.set_recordings(ModelRc::default());
        data.set_rules(ModelRc::default());
        data.set_banner_title("".into());
        data.set_banner_detail("".into());
        data.set_banner_channel(-1);
        data.set_time_offset(0.0);
        data.set_channel_offset(0.0);
        data.set_dialog(0);
        controller.prefer_tab(tab);
        controller.connect(ui);
        controller.select_tab(tab_index(tab));
        controller.start_guide();

        controller
    }

    fn connect(&self, ui: &AppWindow) {
        let data = ui.global::<LiveTvData>();

        macro_rules! callback {
            ($name:ident, |$this:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = self.weak.clone();

                data.$name(move |$($arg),*| {
                    if let Some($this) = weak.upgrade() {
                        $body;
                    }
                });
            }};
        }

        callback!(on_shelf_visibility, |this, shown| {
            if this.shelf_shown.replace(shown) != shown {
                this.update_focus();
            }
        });
        callback!(on_select_tab, |this, index| this.select_tab(index));
        callback!(on_refresh, |this| this.refresh());
        callback!(on_jump_day, |this, day| this.jump_day(day));
        callback!(on_jump_now, |this| this.jump_now());
        callback!(on_viewport, |this, x, y, width, height| {
            let Some(ui) = this.ui() else {
                return;
            };
            let next = viewport(
                ui.global::<LiveTvData>().get_guide_row(),
                x,
                y,
                width,
                height,
            );

            if this.viewport.replace(next) != next && !this.viewport_paint_pending.replace(true) {
                let weak = this.weak.clone();
                Timer::single_shot(Duration::ZERO, move || {
                    if let Some(this) = weak.upgrade() {
                        this.viewport_paint_pending.set(false);
                        this.paint_window();
                    }
                });
            }
        });
        callback!(on_tune, |this, index| this.tune(index));
        callback!(on_favourite, |this, index| this.favourite(index));
        callback!(on_programme, |this, index| this.programme(index));
        callback!(on_play_recording, |this, index| this.play_recording(index));
        callback!(on_remove_recording, |this, index| this
            .remove_recording(index));
        callback!(on_edit_rule, |this, index| this.rule(index, true));
        callback!(on_delete_rule, |this, index| this.rule(index, false));
        callback!(on_select_mode, |this, series| this.select_mode(series));
        callback!(on_option_changed, |this, index, input| this
            .edit_option(index, input.as_str()));
        callback!(on_option_picked, |this, index, choice| this
            .pick_option(index, choice));
        callback!(on_watch_selected, |this| this.watch_selected());
        callback!(on_save, |this| this.save_dialog());
        callback!(on_close_dialog, |this| this.close_dialog());
    }

    fn ui(&self) -> Option<AppWindow> {
        self.ctx.ui.upgrade()
    }

    fn select_tab(&self, index: i32) {
        let tab = match index {
            1 => LiveTvTab::Channels,
            2 => LiveTvTab::Recordings,
            3 => LiveTvTab::Rules,
            _ => LiveTvTab::Guide,
        };

        self.tab.set(tab);

        if let Some(ui) = self.ui() {
            ui.global::<LiveTvData>().set_tab(tab_index(tab));
        }

        if matches!(tab, LiveTvTab::Recordings | LiveTvTab::Rules) && self.dvr.borrow().is_none() {
            self.start_dvr();
        }

        self.paint_status();
        self.update_focus();
        self.schedule_clock();
    }

    fn schedule_clock(&self) {
        self.timer.stop();
        if !matches!(self.tab.get(), LiveTvTab::Guide | LiveTvTab::Channels) {
            return;
        }

        let now = live_timestamp();
        let guide = self.guide.borrow();
        let Some(guide) = guide.as_ref() else { return };

        let boundary = (0..guide.channels.len())
            .filter_map(|index| {
                let shows = guide.now_next(index, now);
                shows
                    .current
                    .map(|p| p.value.airtime.end)
                    .or_else(|| shows.next.map(|p| p.value.airtime.start))
            })
            .min();
        let delay = match (self.tab.get(), boundary) {
            (LiveTvTab::Guide, _)
                if !self.now_cards.borrow().is_empty()
                    || guide.range.contains(now) && !guide.channels.is_empty() =>
            {
                30
            }
            (_, Some(end)) => (end - now).max(1) as u64,
            _ => return,
        };
        let weak = self.weak.clone();

        self.timer.start(
            TimerMode::SingleShot,
            Duration::from_secs(delay),
            move || {
                if let Some(this) = weak.upgrade() {
                    this.paint_channels();
                    if this.tab.get() == LiveTvTab::Guide {
                        this.paint_window();
                    }
                    this.schedule_clock();
                }
            },
        );
    }

    fn refresh(&self) {
        if matches!(self.tab.get(), LiveTvTab::Guide | LiveTvTab::Channels) {
            self.start_guide();
        } else {
            self.start_dvr();
        }
    }

    fn start_guide(&self) {
        if let Some(previous) = self.load_guide.borrow_mut().take() {
            previous.abort();
        }

        let range = week_range();
        let app = self.ctx.app.clone();
        let weak = self.weak.clone();

        let task = self
            .ctx
            .spawn(async move { app.live_guide(range).await }, move |result| {
                let Some(this) = weak.upgrade() else { return };

                this.load_guide.borrow_mut().take();

                match result {
                    Ok(guide) => {
                        let reset = this
                            .guide
                            .borrow()
                            .as_ref()
                            .is_none_or(|current| current.range != guide.range);

                        if let Some(ui) = this.ui() {
                            let data = ui.global::<LiveTvData>();

                            setup_guide(&data, &guide);
                            if reset {
                                data.set_time_offset(
                                    -pixel_at(guide.range, live_timestamp()).max(0.0),
                                );
                            }
                        }

                        this.guide.replace(Some(guide));
                        this.paint_channels();
                        this.paint_window();
                        this.schedule_clock();
                        this.paint_status();
                    }
                    Err(error) => {
                        this.guide_failure.replace(Some(load_failure(&error)));
                        this.paint_status();
                    }
                }
            });

        self.load_guide.replace(Some(task));
        self.guide_failure.take();
        self.paint_status();
    }

    #[cfg(test)]
    pub(crate) fn show_guide(&self, guide: Guide) {
        if let Some(previous) = self.load_guide.borrow_mut().take() {
            previous.abort();
        }

        let ui = self.ui().unwrap();
        let data = ui.global::<LiveTvData>();

        setup_guide(&data, &guide);
        self.guide.replace(Some(guide));
        self.paint_channels();
        self.paint_window();
        self.paint_status();
    }

    #[cfg(test)]
    pub(crate) fn guide_viewport(&self) -> GuideViewport {
        self.viewport.get()
    }

    fn start_dvr(&self) {
        if let Some(previous) = self.load_dvr.borrow_mut().take() {
            previous.abort();
        }

        let app = self.ctx.app.clone();
        let weak = self.weak.clone();

        let task = self
            .ctx
            .spawn(async move { app.live_dvr().await }, move |result| {
                let Some(this) = weak.upgrade() else { return };

                this.load_dvr.borrow_mut().take();

                match result {
                    Ok(mut snapshot) => {
                        sort_dvr(&mut snapshot);

                        if let Some(ui) = this.ui() {
                            paint_dvr(&ui.global::<LiveTvData>(), &snapshot);
                        }

                        this.dvr.replace(Some(snapshot));
                        this.update_focus();
                        this.paint_status();
                    }
                    Err(error) => {
                        this.dvr_failure.replace(Some(load_failure(&error)));
                        this.paint_status();
                    }
                }
            });

        self.load_dvr.replace(Some(task));
        self.dvr_failure.take();
        self.paint_status();
    }

    fn paint_status(&self) {
        let Some(ui) = self.ui() else { return };
        let data = ui.global::<LiveTvData>();
        let guide = self.guide.borrow();
        let dvr = self.dvr.borrow();
        let tab = self.tab.get();
        let (loading, message) = if matches!(tab, LiveTvTab::Guide | LiveTvTab::Channels) {
            let loading = self.load_guide.borrow().is_some();
            let message = match (self.guide_failure.borrow().clone(), guide.as_ref()) {
                (Some(failure), _) => failure,
                (None, None) => notice::loading(),
                (None, Some(guide)) => guide_notice(guide),
            };

            (loading, message)
        } else {
            let loading = self.load_dvr.borrow().is_some();
            let message = match (self.dvr_failure.borrow().clone(), dvr.as_ref()) {
                (Some(failure), _) => failure,
                (None, None) => notice::loading(),
                (None, Some(dvr)) => dvr_notice(dvr, tab),
            };

            (loading, message)
        };

        data.set_loading(loading);
        data.set_notice(message);
        self.update_focus();
    }

    fn paint_channels(&self) {
        let Some(ui) = self.ui() else { return };
        let guide = self.guide.borrow();
        let Some(guide) = guide.as_ref() else { return };
        let data = ui.global::<LiveTvData>();

        self.now_cards.replace(paint_channels(
            &data,
            guide,
            live_timestamp(),
            &self.logos.borrow(),
        ));
        self.update_focus();
    }

    fn paint_window(&self) {
        let Some(ui) = self.ui() else { return };
        let guide = self.guide.borrow();
        let Some(guide) = guide.as_ref() else { return };
        let data = ui.global::<LiveTvData>();
        let viewport = self.viewport.get();

        if guide.channels.is_empty() || viewport.width <= 0.0 || viewport.height <= 0.0 {
            self.guide_cells.replace(Vec::new());
            data.set_visible_programmes(ModelRc::default());
            data.set_visible_channels(ModelRc::default());
            data.set_visible_times(ModelRc::default());
            data.set_now_left(-10.0);
            self.update_focus();
            return;
        }

        let (cells, rows) = paint_window(
            &data,
            guide,
            viewport,
            live_timestamp(),
            &self.logos.borrow(),
        );

        self.guide_cells.replace(cells);
        self.update_focus();

        for index in rows {
            self.request_logo(&guide.channels[index]);
        }
    }

    fn request_logo(&self, channel: &ChannelEntry) {
        let Some(path) = channel.channel.logo.clone() else {
            return;
        };
        let key = channel.key.clone();

        if !self.requested_logos.borrow_mut().insert(key.clone()) {
            return;
        }

        let app = self.ctx.app.clone();
        let server = key.server.clone();
        let weak = self.weak.clone();

        self.ctx.spawn(
            async move {
                let size = ImageSize {
                    width: 80,
                    height: 72,
                    fit: ImageFit::Contain,
                    blurred: false,
                };

                app.artwork(server, path, size).await.ok().map(|image| {
                    SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                        image.rgba(),
                        image.width(),
                        image.height(),
                    )
                })
            },
            move |pixels| {
                if let Some(this) = weak.upgrade() {
                    this.logos
                        .borrow_mut()
                        .insert(key, pixels.map(Image::from_rgba8));
                    this.paint_window();

                    if this.tab.get() == LiveTvTab::Channels {
                        this.paint_channels();
                    }
                }
            },
        );
    }

    fn jump_day(&self, day: i32) {
        let guide = self.guide.borrow();
        let Some(guide) = guide.as_ref() else { return };
        let Some(start) = day_start(guide.range.start, i64::from(day)) else {
            return;
        };

        self.jump(guide, start);
    }

    fn jump_now(&self) {
        let guide = self.guide.borrow();

        if let Some(guide) = guide.as_ref() {
            self.jump(guide, live_timestamp());
        }
    }

    fn jump(&self, guide: &Guide, instant: i64) {
        if let Some(ui) = self.ui() {
            let data = ui.global::<LiveTvData>();
            let top = -data.get_channel_offset();

            self.glide(&ui, pixel_at(guide.range, instant), top);
        }
    }

    fn channel(&self, index: i32) -> Option<ChannelEntry> {
        self.guide
            .borrow()
            .as_ref()?
            .channels
            .get(usize::try_from(index).ok()?)
            .cloned()
    }

    fn tune(&self, index: i32) {
        if let Some(entry) = self.channel(index) {
            self.tune_key(entry.key);
        }
    }

    fn tune_key(&self, key: ChannelKey) {
        self.ctx.open(Page::Player(PlayRequest::Live(LiveLink {
            channel: key.channel.as_str().to_owned(),
            server: Some(key.server),
            start: LiveStartPosition::Live,
            profile: None,
        })));
    }

    fn favourite(&self, index: i32) {
        let Some(entry) = self.channel(index) else {
            return;
        };
        let app = self.ctx.app.clone();
        let weak = self.weak.clone();
        let key = entry.key.clone();
        let favourite = !entry.favourite;

        self.ctx.spawn(
            async move { app.set_live_favourite(key, favourite).await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };

                match result {
                    Ok(()) => {
                        if let Some(guide) = this.guide.borrow_mut().as_mut()
                            && let Some(entry) =
                                guide.channels.iter_mut().find(|row| row.key == entry.key)
                        {
                            entry.favourite = favourite;
                        }

                        this.paint_channels();
                        this.paint_window();
                    }
                    Err(error) => this.ctx.toast(&crate::text::explain(&error)),
                }
            },
        );
    }

    fn programme(&self, index: i32) {
        let entry = if index >= SHELF_START {
            self.now_cards
                .borrow()
                .get((index - SHELF_START) as usize)
                .cloned()
        } else {
            usize::try_from(index)
                .ok()
                .and_then(|index| self.guide_cells.borrow().get(index).cloned())
        };

        if let Some(entry) = entry {
            self.open_programme(entry);
        }
    }

    fn open_programme(&self, entry: DvrEntry<TvProgramme>) {
        let Some(ui) = self.ui() else { return };
        let data = ui.global::<LiveTvData>();
        let programme = &entry.value;
        let time = format!(
            "{} to {}",
            clock(programme.airtime.start),
            clock(programme.airtime.end)
        );

        let detail = programme
            .summary
            .as_deref()
            .map_or_else(|| time.clone(), |summary| format!("{time}\n\n{summary}"));
        let watch = programme.airtime.contains(live_timestamp());

        self.open_dialog(&data, 1, &programme.title, &detail);
        data.set_dialog_watch(watch);
        self.update_dialog_focus(&ui);
        self.dialog.replace(Some(Dialog::Programme {
            entry: entry.clone(),
            templates: Vec::new(),
            mode: RecordingMode::Airing,
            edits: Vec::new(),
        }));

        if programme.airtime.end <= live_timestamp() {
            return;
        }

        let app = self.ctx.app.clone();
        let generation = self.dialog_generation.get();
        let weak = self.weak.clone();

        data.set_dialog_busy(true);
        self.ctx.spawn(
            async move { app.live_recording_options(entry).await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };
                let Some(ui) = this.ui() else { return };

                if this.dialog_generation.get() != generation {
                    return;
                }

                let data = ui.global::<LiveTvData>();

                data.set_dialog_busy(false);

                match result {
                    Ok(options) => {
                        let airing = options
                            .iter()
                            .any(|option| option.mode == RecordingMode::Airing);
                        let series = options
                            .iter()
                            .any(|option| option.mode == RecordingMode::Series);

                        data.set_dialog_airing(if airing {
                            "This programme".into()
                        } else {
                            "".into()
                        });
                        data.set_dialog_series(if series {
                            "Every episode".into()
                        } else {
                            "".into()
                        });

                        if let Some(Dialog::Programme { templates, .. }) =
                            this.dialog.borrow_mut().as_mut()
                        {
                            *templates = options;
                        }

                        if airing || series {
                            this.select_mode(!airing);
                        } else {
                            data.set_dialog_error(
                                "This server can’t record this programme.".into(),
                            );
                        }
                    }
                    Err(error) => data.set_dialog_error(crate::text::explain(&error).into()),
                }
            },
        );
    }

    fn select_mode(&self, series: bool) {
        let mut dialog = self.dialog.borrow_mut();

        if let Some(Dialog::Programme { mode, edits, .. }) = dialog.as_mut() {
            *mode = if series {
                RecordingMode::Series
            } else {
                RecordingMode::Airing
            };
            edits.clear();
        }

        drop(dialog);

        if let Some(ui) = self.ui() {
            let data = ui.global::<LiveTvData>();

            data.set_editing_series(series);
            data.set_confirm_action("Record".into());
            data.set_dialog_error("".into());
            self.paint_options(&data);
            self.update_dialog_focus(&ui);
        }
    }

    fn watch_selected(&self) {
        if let Some(Dialog::Programme { entry, .. }) = self.dialog.borrow().as_ref() {
            self.tune_key(ChannelKey {
                server: entry.server.clone(),
                channel: entry.value.channel.clone(),
            });
        }
    }

    fn play_recording(&self, index: i32) {
        let Some(recording) = self.recording(index) else {
            return;
        };

        if let Some(item) = recording.value.playable {
            self.ctx.open(Page::Player(PlayRequest::Link(PlayLink {
                target: PlayTarget::Item {
                    server: recording.server,
                    item,
                },
                mode: Default::default(),
                profile: None,
            })));
        }
    }

    fn recording(&self, index: i32) -> Option<DvrEntry<TvRecording>> {
        self.dvr
            .borrow()
            .as_ref()?
            .recordings
            .get(usize::try_from(index).ok()?)
            .cloned()
    }

    fn remove_recording(&self, index: i32) {
        let (Some(recording), Some(ui)) = (self.recording(index), self.ui()) else {
            return;
        };
        let data = ui.global::<LiveTvData>();
        let action = recording_action(recording.value.state);

        self.open_dialog(
            &data,
            3,
            &format!("{action} recording?"),
            &recording.value.title,
        );
        data.set_confirm_action(action.into());
        self.update_dialog_focus(&ui);
        self.dialog
            .replace(Some(Dialog::RemoveRecording(recording)));
    }

    fn rule(&self, index: i32, edit: bool) {
        let rule = usize::try_from(index)
            .ok()
            .and_then(|index| self.dvr.borrow().as_ref()?.rules.get(index).cloned());
        let (Some(rule), Some(ui)) = (rule, self.ui()) else {
            return;
        };
        let data = ui.global::<LiveTvData>();

        if edit {
            self.open_dialog(&data, 2, "Edit recording rule", &rule.value.title);
            self.dialog.replace(Some(Dialog::Rule {
                entry: rule,
                edits: Vec::new(),
            }));
            self.paint_options(&data);
            data.set_confirm_action("Save changes".into());
            self.update_dialog_focus(&ui);
        } else {
            self.open_dialog(&data, 3, "Delete recording rule?", &rule.value.title);
            self.dialog.replace(Some(Dialog::RemoveRule(rule)));
            data.set_confirm_action("Delete".into());
            self.update_dialog_focus(&ui);
        }
    }

    fn open_dialog(&self, data: &LiveTvData<'_>, kind: i32, title: &str, detail: &str) {
        self.dialog_generation
            .set(self.dialog_generation.get().wrapping_add(1));
        data.set_dialog_title(title.into());
        data.set_dialog_detail(detail.into());
        data.set_dialog_error("".into());
        data.set_dialog_airing("".into());
        data.set_dialog_series("".into());
        data.set_confirm_action("".into());
        data.set_dialog_watch(false);
        data.set_dialog_busy(false);
        data.set_editing_series(false);
        data.set_options(ModelRc::default());
        data.set_edit_index(-1);
        data.set_dialog(kind);

        if let Some(ui) = self.ui() {
            self.begin_dialog_focus(&ui);
        }
    }

    fn close_dialog(&self) {
        if let Some(ui) = self.ui() {
            let data = ui.global::<LiveTvData>();

            if !data.get_dialog_busy() {
                self.dialog_generation
                    .set(self.dialog_generation.get().wrapping_add(1));
                self.dialog.replace(None);
                data.set_dialog(0);
                data.set_edit_index(-1);
                self.show_focus(&ui);
                ui.invoke_reclaim_keys();
            }
        }
    }

    fn paint_options(&self, data: &LiveTvData<'_>) {
        let mut dialog = self.dialog.borrow_mut();

        let Some(dialog) = dialog.as_mut() else {
            return;
        };
        let mut options = dialog.options().to_vec();

        if let Some(edits) = dialog.edits() {
            for option in &mut options {
                if let Some((_, value)) = edits.iter().find(|(id, _)| id == &option.id) {
                    let _ = option.set(value);
                }
            }
        }

        data.set_options(option_rows(&options));
    }

    fn edit_option(&self, index: i32, input: &str) {
        let refresh = self.record_edit(index, input);

        if refresh && let Some(ui) = self.ui() {
            self.paint_options(&ui.global::<LiveTvData>());
        }
    }

    fn record_edit(&self, index: i32, input: &str) -> bool {
        let mut dialog = self.dialog.borrow_mut();

        let Some(dialog) = dialog.as_mut() else {
            return false;
        };
        let Some(option) = usize::try_from(index)
            .ok()
            .and_then(|index| dialog.options().get(index))
        else {
            return false;
        };
        let refresh = matches!(
            option.value,
            RecordingOptionValue::Toggle(_) | RecordingOptionValue::Choice { .. }
        );
        let id = option.id.clone();
        let Some(edits) = dialog.edits() else {
            return false;
        };

        if let Some((_, value)) = edits.iter_mut().find(|(field, _)| *field == id) {
            input.clone_into(value);
        } else {
            edits.push((id, input.to_owned()));
        }

        refresh
    }

    fn pick_option(&self, index: i32, choice: i32) {
        let value = self.dialog.borrow().as_ref().and_then(|dialog| {
            let option = dialog.options().get(usize::try_from(index).ok()?)?;

            match &option.value {
                RecordingOptionValue::Choice { choices, .. } => choices
                    .get(usize::try_from(choice).ok()?)
                    .map(|choice| choice.value.clone()),
                _ => None,
            }
        });

        if let Some(value) = value {
            self.edit_option(index, &value);
        }
    }

    fn save_dialog(&self) {
        let Some(ui) = self.ui() else { return };
        let data = ui.global::<LiveTvData>();

        if data.get_dialog_busy() {
            return;
        }

        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let app = self.ctx.app.clone();
        let weak = self.weak.clone();

        data.set_dialog_busy(true);
        data.set_dialog_error("".into());

        self.ctx.spawn(
            async move {
                let result = match &dialog {
                    Dialog::Programme {
                        entry, mode, edits, ..
                    } => {
                        app.record_live_programme(entry.clone(), *mode, edits.clone())
                            .await
                    }
                    Dialog::Rule { entry, edits } => {
                        app.edit_live_rule(rule_id(entry), edits.clone()).await
                    }
                    Dialog::RemoveRecording(recording) => {
                        app.remove_live_recording(recording.clone()).await
                    }
                    Dialog::RemoveRule(rule) => app.delete_live_rule(rule_id(rule)).await,
                };

                (dialog, result)
            },
            move |(dialog, result)| {
                let Some(this) = weak.upgrade() else { return };
                let Some(ui) = this.ui() else { return };
                let data = ui.global::<LiveTvData>();

                data.set_dialog_busy(false);

                match result {
                    Ok(()) => {
                        this.close_dialog();
                        this.ctx.toast(match dialog {
                            Dialog::Programme { .. } => "Recording scheduled",
                            Dialog::Rule { .. } => "Recording rule saved",
                            Dialog::RemoveRecording(_) => "Recording removed",
                            Dialog::RemoveRule(_) => "Recording rule deleted",
                        });
                        this.start_dvr();
                    }
                    Err(error) => {
                        this.dialog.replace(Some(dialog));
                        data.set_dialog_error(crate::text::explain(&error).into());
                    }
                }
            },
        );
    }
}

impl Controller for LiveTvController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        if focus.section != self.focus.borrow().content() {
            return false;
        }

        self.activate_focus(ui, focus);
        true
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        self.page_key(ui, pressed)
    }

    fn current_page(&self, _ui: &AppWindow) -> Option<Page> {
        Some(Page::LiveTv(self.tab.get()))
    }

    fn scroll(&self) -> f32 {
        self.ui()
            .map_or(0.0, |ui| ui.global::<LiveTvData>().get_time_offset())
    }

    fn restore(&self, saved: Saved) {
        if let Some(focus) = saved.focus {
            self.focus
                .borrow_mut()
                .prefer(Target::item(focus.section, focus.row, focus.item));
        }

        if let Some(ui) = self.ui()
            && saved.scroll < 0.0
        {
            ui.global::<LiveTvData>().set_time_offset(saved.scroll);
        }
    }

    fn back(&self) -> bool {
        if self.dialog.borrow().is_some()
            || self
                .ui()
                .is_some_and(|ui| ui.global::<LiveTvData>().get_dialog() > 0)
        {
            self.close_dialog();

            true
        } else {
            false
        }
    }

    fn leave(&self) {
        for load in [&self.load_guide, &self.load_dvr] {
            if let Some(task) = load.borrow_mut().take() {
                task.abort();
            }
        }

        self.timer.stop();
    }
}

fn rule_id(entry: &DvrEntry<RecordingRule>) -> DvrEntry<ServerItemId> {
    DvrEntry {
        server: entry.server.clone(),
        value: entry.value.id.clone(),
    }
}

pub(super) fn tab_index(tab: LiveTvTab) -> i32 {
    match tab {
        LiveTvTab::Guide => 0,
        LiveTvTab::Channels => 1,
        LiveTvTab::Recordings => 2,
        LiveTvTab::Rules => 3,
    }
}

fn zoned(timestamp: i64) -> jiff::ZonedDateTime {
    Timestamp::from_second(timestamp)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .to_zoned_datetime(TimeZone::system())
}

fn clock(timestamp: i64) -> String {
    zoned(timestamp).strftime("%H:%M").to_string()
}

fn day_start(start: i64, day: i64) -> Option<i64> {
    let date = zoned(start).date().checked_add(day.days()).ok()?;

    date.to_zoned_datetime(TimeZone::system())
        .ok()
        .map(|time| time.timestamp().as_second())
}

fn week_range() -> GuideRange {
    let now = live_timestamp();
    let start = day_start(now, 0).unwrap_or(now - now.rem_euclid(86_400));
    let end = day_start(start, GUIDE_DAYS).unwrap_or(start + GUIDE_DAYS * 86_400);

    GuideRange { start, end }
}

pub(crate) fn viewport(row_height: f32, x: f32, y: f32, width: f32, height: f32) -> GuideViewport {
    let finite_nonnegative = |value: f32| {
        if value.is_finite() {
            f64::from(value.max(0.0))
        } else {
            0.0
        }
    };
    GuideViewport {
        x: finite_nonnegative(x),
        y: finite_nonnegative(y),
        width: finite_nonnegative(width),
        height: finite_nonnegative(height),
        row_height: f64::from(row_height.max(1.0)),
        half_hour_width: SLOT_WIDTH,
    }
}

fn pixel_at(range: GuideRange, time: i64) -> f32 {
    ((time - range.start) as f64 * SLOT_WIDTH / SLOT_SECONDS as f64) as f32
}

pub(crate) fn setup_guide(data: &LiveTvData<'_>, guide: &Guide) {
    let days = (0..GUIDE_DAYS)
        .filter_map(|day| day_start(guide.range.start, day))
        .map(|start| zoned(start).strftime("%a %-d").to_string().into())
        .collect();

    data.set_days(model(days));
    data.set_guide_width(pixel_at(guide.range, guide.range.end));
}

pub(crate) fn paint_channels(
    data: &LiveTvData<'_>,
    guide: &Guide,
    now: i64,
    logos: &BTreeMap<ChannelKey, Option<Image>>,
) -> Vec<DvrEntry<TvProgramme>> {
    let mut order: Vec<_> = (0..guide.channels.len()).collect();

    order.sort_by_key(|index| !guide.channels[*index].favourite);

    let mut lineup = Vec::new();
    let mut shelf = Vec::new();
    let mut programmes = Vec::new();

    for index in order {
        let channel = &guide.channels[index];
        let now_next = guide.now_next(index, now);
        let mut row = channel_row(channel, index, logos);

        row.current = now_next.current.map_or_else(
            || "No programme details".into(),
            |entry| entry.value.title.as_str().into(),
        );
        row.next = now_next
            .next
            .map_or_else(SharedString::new, |entry| entry.value.title.as_str().into());

        if let Some(current) = now_next.current
            && shelf.len() < SHELF_COUNT
        {
            let time = current.value.airtime;

            row.elapsed = ((now - time.start) as f64 / (time.end - time.start) as f64) as f32;
            row.programme = SHELF_START + programmes.len() as i32;
            programmes.push(current.clone());
            shelf.push(row.clone());
        }

        lineup.push(row);
    }

    let banner = shelf.first().or_else(|| lineup.first());

    data.set_banner_title(banner.map_or_else(SharedString::new, |row| {
        if row.programme >= 0 {
            row.current.clone()
        } else {
            row.name.clone()
        }
    }));
    data.set_banner_detail(banner.map_or_else(SharedString::new, |row| {
        if row.programme >= 0 {
            row.name.clone()
        } else if row.number.is_empty() {
            "".into()
        } else {
            format!("Channel {}", row.number).into()
        }
    }));
    data.set_banner_channel(banner.map_or(-1, |row| row.index));
    data.set_lineup(model(lineup));
    data.set_shelf(model(shelf));

    programmes
}

fn channel_row(
    channel: &ChannelEntry,
    index: usize,
    logos: &BTreeMap<ChannelKey, Option<Image>>,
) -> TvChannelRow {
    let logo = logos.get(&channel.key).and_then(Option::as_ref);

    TvChannelRow {
        index: index as i32,
        name: channel.channel.name.as_str().into(),
        number: channel.channel.number.as_deref().unwrap_or_default().into(),
        logo: logo.cloned().unwrap_or_default(),
        has_logo: logo.is_some(),
        favourite: channel.favourite,
        programme: -1,
        ..Default::default()
    }
}

pub(crate) fn paint_window(
    data: &LiveTvData<'_>,
    guide: &Guide,
    viewport: GuideViewport,
    now: i64,
    logos: &BTreeMap<ChannelKey, Option<Image>>,
) -> (Vec<DvrEntry<TvProgramme>>, std::ops::Range<usize>) {
    let window = guide.window(viewport, now);
    let channels = window
        .channels
        .clone()
        .map(|index| {
            let mut row = channel_row(&guide.channels[index], index, logos);

            row.offset = (index as f64 * viewport.row_height - viewport.y) as f32;
            row
        })
        .collect();
    let mut programmes = Vec::with_capacity(window.cells.len());
    let mut tiles = Vec::with_capacity(window.cells.len());

    for cell in window.cells {
        let value = &cell.programme.value;
        let series = value
            .series
            .as_deref()
            .filter(|series| *series != value.title);

        let title = series.unwrap_or(&value.title);
        let subtitle = series.map_or_else(|| clock(value.airtime.start), |_| value.title.clone());

        tiles.push(TvGuideTile {
            index: programmes.len() as i32,
            title: title.into(),
            subtitle: subtitle.into(),
            left: cell.x as f32,
            top: (cell.row as f64 * viewport.row_height - viewport.y) as f32,
            channel: cell.row as i32,
            span: cell.width as f32,
            active: value.airtime.contains(now),
        });
        programmes.push(cell.programme.clone());
    }

    let first_slot = (window.time.start - guide.range.start).div_euclid(SLOT_SECONDS);
    let last_slot = (window.time.end - guide.range.start).div_euclid(SLOT_SECONDS);

    let times = (first_slot..=last_slot)
        .map(|slot| {
            let time = guide.range.start + slot * SLOT_SECONDS;

            TvTimeLabel {
                title: clock(time).into(),
                left: (slot as f64 * SLOT_WIDTH - viewport.x) as f32,
            }
        })
        .collect();
    let current = zoned(window.time.start).date();
    let start = zoned(guide.range.start).date();

    let day = (0..GUIDE_DAYS).find(|day| {
        start
            .checked_add(day.days())
            .is_ok_and(|date| date == current)
    });

    data.set_day(day.unwrap_or_default() as i32);
    data.set_visible_channels(model(channels));
    data.set_visible_programmes(model(tiles));
    data.set_visible_times(model(times));
    data.set_now_left(window.now_line.unwrap_or(-10.0) as f32);

    (programmes, window.channels)
}

fn recording_action(state: RecordingState) -> &'static str {
    match state {
        RecordingState::Recorded => "Delete",
        RecordingState::Failed => "Remove",
        RecordingState::Scheduled | RecordingState::Recording => "Cancel",
    }
}

fn recording_group(state: RecordingState) -> (u8, &'static str) {
    match state {
        RecordingState::Scheduled | RecordingState::Recording => (0, "Upcoming"),
        RecordingState::Recorded => (1, "Recorded"),
        RecordingState::Failed => (2, "Failed"),
    }
}

fn sort_dvr(snapshot: &mut DvrSnapshot) {
    snapshot.recordings.sort_by(|left, right| {
        let group = |row: &TvRecording| recording_group(row.state).0;

        group(&left.value)
            .cmp(&group(&right.value))
            .then_with(|| {
                left.value
                    .series
                    .as_ref()
                    .unwrap_or(&left.value.title)
                    .cmp(right.value.series.as_ref().unwrap_or(&right.value.title))
            })
            .then_with(|| left.value.start.cmp(&right.value.start))
    });
    snapshot
        .rules
        .sort_by(|left, right| left.value.title.cmp(&right.value.title));
}

pub(crate) fn paint_dvr(data: &LiveTvData<'_>, snapshot: &DvrSnapshot) {
    let mut previous = String::new();
    let mut headings = 0;

    let recordings = snapshot
        .recordings
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let row = &entry.value;
            let (_, kind) = recording_group(row.state);

            let group = row
                .series
                .as_ref()
                .map_or_else(|| kind.to_owned(), |series| format!("{kind} · {series}"));
            let group_heading: SharedString = if previous == group {
                "".into()
            } else {
                group.as_str().into()
            };

            previous = group;

            let above = headings;

            headings += i32::from(!group_heading.is_empty());

            TvDvrRow {
                headings: above,
                index: index as i32,
                title: row.title.as_str().into(),
                subtitle: row.start.map_or_else(SharedString::new, |start| {
                    zoned(start)
                        .strftime("%a, %b %-d · %H:%M")
                        .to_string()
                        .into()
                }),
                group: group_heading,
                state: match row.state {
                    RecordingState::Scheduled => "Scheduled",
                    RecordingState::Recording => "Recording",
                    RecordingState::Recorded => "Recorded",
                    RecordingState::Failed => "Failed",
                }
                .into(),
                action: recording_action(row.state).into(),
                playable: row.playable.is_some(),
                editable: false,
            }
        })
        .collect();
    let rules = snapshot
        .rules
        .iter()
        .enumerate()
        .map(|(index, entry)| TvDvrRow {
            index: index as i32,
            title: entry.value.title.as_str().into(),
            state: (if entry.value.mode == RecordingMode::Series {
                "Every episode"
            } else {
                "One programme"
            })
            .into(),
            action: "Delete".into(),
            editable: !entry.value.options.is_empty(),
            ..Default::default()
        })
        .collect();

    data.set_recordings(model(recordings));
    data.set_rules(model(rules));
}

pub(crate) fn option_rows(options: &[RecordingOption]) -> ModelRc<TvOptionRow> {
    model(
        options
            .iter()
            .enumerate()
            .map(|(index, option)| {
                let mut row = TvOptionRow {
                    index: index as i32,
                    label: option.label.as_str().into(),
                    ..Default::default()
                };

                match &option.value {
                    RecordingOptionValue::Toggle(value) => row.checked = *value,
                    RecordingOptionValue::Choice { choices, value } => {
                        row.kind = 1;
                        row.selected = choices
                            .iter()
                            .position(|choice| &choice.value == value)
                            .map_or(-1, |index| index as i32);
                        row.choices = model(
                            choices
                                .iter()
                                .map(|choice| SharedString::from(choice.label.as_str()))
                                .collect(),
                        );
                    }
                    RecordingOptionValue::Number { .. } | RecordingOptionValue::Text(_) => {
                        row.kind = 2;
                        row.text = option.wire_value().into();
                    }
                }

                row
            })
            .collect(),
    )
}

fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

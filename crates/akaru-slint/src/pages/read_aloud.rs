#[cfg(mobile)]
mod lock_screen;
mod playback;
mod sample;
mod supply;
pub(crate) mod view;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    iter,
    ops::ControlFlow,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use akaru_app::{
    App, Book, BookItem, BookPosition, BookSource, MobileData, ProfileId, Traffic, TtsDevice,
    TtsModelView, TtsPronunciations, TtsServiceError, TtsSettings,
};
use akaru_tts::{
    Correction, DeviceError, HardwareProfile, InstallState, ModelId, TriedVoices, TtsError, Voice,
};
use slint::{
    ComponentHandle, Model, ModelRc, TimerMode, VecModel,
    private_unstable_api::re_exports::{LogicalPoint, LogicalRect, TextInput, WindowInner},
};
use tokio::{
    sync::{mpsc, watch},
    task::AbortHandle,
    time::sleep,
};

use self::{
    playback::{Cursor, Mark, Source},
    view::Shown,
};
use crate::{
    AppWindow, BookReaderData, TtsCorrection, TtsData, TtsPanel,
    form::{BUILT_FOR_TOUCH, MACHINE},
    pages::Context,
    presence::ReadingContext,
    text::{explain, sentence},
};

const REST_AFTER: Duration = Duration::from_secs(30);
const SLOW: Duration = Duration::from_millis(900);

struct Playback {
    abort: AbortHandle,
    pause: watch::Sender<bool>,
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

struct Rest(AbortHandle);

impl Drop for Rest {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Default)]
struct Download {
    done: u64,
    total: u64,
    cancelling: bool,
}

#[derive(Default)]
pub(super) struct State {
    owner: RefCell<Option<ProfileId>>,
    settings: RefCell<TtsSettings>,
    pronunciations: RefCell<TtsPronunciations>,
    novel: RefCell<Option<String>>,
    language: RefCell<Option<String>>,
    picked_for: RefCell<Option<String>>,
    every_voice: Cell<bool>,
    tried: RefCell<Arc<TriedVoices>>,
    listened: Cell<bool>,
    warming: Cell<u64>,
    writing: RefCell<Option<watch::Receiver<Option<bool>>>>,
    models: RefCell<Vec<TtsModelView>>,
    hardware: RefCell<HardwareProfile>,
    downloads: RefCell<BTreeMap<ModelId, Download>>,
    failed: Cell<Option<ModelId>>,
    told_who_reads: Cell<bool>,
    cursor: Cell<Option<Cursor>>,
    playback: RefCell<Option<Playback>>,
    rest: RefCell<Option<Rest>>,
    slow: slint::Timer,
    generation: Cell<u64>,
    opening: Cell<u64>,
    chapters: RefCell<Option<ChapterOrder>>,
    pending_chapter: RefCell<Option<String>>,
    #[cfg(mobile)]
    spoken: RefCell<Option<Arc<Book>>>,
    #[cfg(mobile)]
    lock_screen: RefCell<Option<crate::media_controls::Service>>,
}

impl State {
    fn active(&self) -> Option<usize> {
        let settings = self.settings.borrow();

        self.models.borrow().iter().position(|model| {
            Some(model.spec.id) == settings.model
                && model.host.as_ref().map(|host| host.id) == settings.host
                && model.state == InstallState::Installed
        })
    }

    fn renew_models(&self, models: Vec<TtsModelView>) {
        let (mut models, chosen) = models
            .into_iter()
            .partition::<Vec<_>, _>(|model| model.host.is_none());
        let computers = self
            .models
            .take()
            .into_iter()
            .filter(|model| model.host.is_some())
            .collect::<Vec<_>>();

        models.extend(if computers.is_empty() {
            chosen
        } else {
            computers
        });
        self.models.replace(models);
    }

    fn put_the_computers(&self, computers: Vec<TtsModelView>) {
        let mut models = self.models.borrow_mut();

        models.retain(|model| model.host.is_none());
        models.extend(computers);
    }

    fn voice_of(&self, model: &TtsModelView, language: Option<&str>) -> Option<usize> {
        let settings = self.settings.borrow();

        if !model.is_of_device() {
            return model
                .voices
                .iter()
                .position(|voice| voice.id == settings.voice);
        }

        let was_picked = language.is_some() && self.picked_for.borrow().as_deref() == language;

        akaru_tts::choose(
            &model.voices,
            &settings.voice,
            language.filter(|_| !was_picked),
            &self.tried.borrow(),
        )
    }

    fn stand_ins(&self, model: i32, chosen: &Voice) -> Vec<String> {
        self.models
            .borrow()
            .get(model as usize)
            .map(|model| akaru_tts::stand_ins(&model.voices, &chosen.id, &self.tried.borrow()))
            .unwrap_or_default()
    }

    fn voices_of_the_device(&self) -> Vec<String> {
        let models = self.models.borrow();
        let language = self.language.borrow();
        let tried = self.tried.borrow();
        let Some(device) = models.iter().find(|model| model.is_of_device()) else {
            return Vec::new();
        };

        akaru_tts::choose(&device.voices, "", language.as_deref(), &tried)
            .map(|index| &device.voices[index].id)
            .into_iter()
            .flat_map(|voice| {
                iter::once(voice.clone()).chain(akaru_tts::stand_ins(&device.voices, voice, &tried))
            })
            .collect()
    }

    fn language_of_the_reader(&self, data: &TtsData<'_>) -> Option<String> {
        self.language.borrow().clone().filter(|_| data.get_reader())
    }

    fn speaks_through_the_device(&self) -> bool {
        self.settings.borrow().model == Some(ModelId::Device)
    }

    fn speaks_through_a_computer(&self) -> bool {
        self.settings.borrow().host.is_some()
    }

    fn take_the_voices_of_the_device(&self) -> bool {
        let are_ready = self
            .models
            .borrow()
            .iter()
            .any(|model| model.is_of_device() && model.state == InstallState::Installed);

        if self.active().is_some() || !are_ready {
            return false;
        }

        let mut settings = self.settings.borrow_mut();

        settings.model = Some(ModelId::Device);
        settings.voice.clear();
        settings.host = None;
        true
    }
}

struct ChapterOrder {
    profile: ProfileId,
    items: Vec<BookItem>,
    contexts: Vec<ReadingContext>,
}

pub(crate) fn set_chapters(ctx: &Context, chapters: Vec<(BookItem, ReadingContext)>) {
    let (items, contexts) = chapters.into_iter().unzip();

    ctx.read_aloud
        .chapters
        .replace(ctx.app.active_profile().map(|profile| ChapterOrder {
            profile: profile.id,
            items,
            contexts,
        }));
}

fn beside<'a>(chapters: &'a [BookItem], key: &str, step: isize) -> Option<&'a BookItem> {
    let index = chapters.iter().position(|item| item.key == key)?;
    let next = chapters.get(index.checked_add_signed(step)?)?;
    match (&chapters[index].source, &next.source) {
        (
            BookSource::Chapter { provider, .. },
            BookSource::Chapter {
                provider: other, ..
            },
        ) if provider == other && next.key != key => Some(next),
        _ => None,
    }
}

pub(super) fn neighbour(
    ctx: &Context,
    key: &str,
    step: isize,
) -> Option<(BookItem, ReadingContext)> {
    let chapters = ctx.read_aloud.chapters.borrow();
    let ChapterOrder {
        profile,
        items,
        contexts,
    } = chapters.as_ref()?;

    if ctx
        .app
        .active_profile()
        .is_none_or(|active| active.id != *profile)
    {
        return None;
    }

    let next = beside(items, key, step)?;
    let reading = items
        .iter()
        .position(|item| item.key == next.key)
        .and_then(|index| contexts.get(index))
        .cloned()
        .unwrap_or_default();

    Some((next.clone(), reading))
}

pub(super) fn continue_chapter(ctx: &Context, key: &str) {
    if let Some((next, reading)) = neighbour(ctx, key, 1) {
        ctx.read_aloud
            .pending_chapter
            .replace(Some(next.key.clone()));
        ctx.replace(super::books::reading_page(next, reading));
    }
}

pub(super) fn autoplay(ctx: &Context, key: &str) -> bool {
    ctx.read_aloud.pending_chapter.take().as_deref() == Some(key)
        && ctx
            .app
            .active_profile()
            .is_some_and(|active| Some(&active.id) == ctx.read_aloud.owner.borrow().as_ref())
}

pub(super) fn bind(ctx: &Rc<Context>, ui: &AppWindow) {
    let weak = Rc::downgrade(ctx);
    let data = ui.global::<TtsData>();

    data.on_command(move |command, index| {
        if let Some(ctx) = weak.upgrade()
            && let Some(ui) = ctx.ui.upgrade()
        {
            command_for(&ctx, &ui, command.as_str(), index);
        }
    });

    let weak = Rc::downgrade(ctx);

    data.on_correct(move |written, spoken, here| {
        if let Some(ctx) = weak.upgrade()
            && let Some(ui) = ctx.ui.upgrade()
        {
            correct(&ctx, &ui, &written, &spoken, here);
        }
    });

    let weak = Rc::downgrade(ctx);

    data.on_color_picked(move |hex| {
        if let Some(ctx) = weak.upgrade()
            && let Some(ui) = ctx.ui.upgrade()
        {
            let color = u32::from_str_radix(hex.trim_start_matches('#'), 16).ok();

            ctx.read_aloud.settings.borrow_mut().highlight_color = color;
            save(&ctx, &ui);
        }
    });
}

fn show_corrections(state: &State, data: &TtsData<'_>) {
    let pronunciations = state.pronunciations.borrow();
    let novel = state.novel.borrow();
    let row = |entry: &Correction, novel| TtsCorrection {
        written: entry.written.as_str().into(),
        spoken: entry.spoken.as_str().into(),
        novel,
    };
    let own = novel
        .as_deref()
        .map_or(&[][..], |novel| pronunciations.entries(Some(novel)));

    let rows = own
        .iter()
        .map(|entry| row(entry, true))
        .chain(
            pronunciations
                .entries(None)
                .iter()
                .map(|entry| row(entry, false)),
        )
        .collect::<Vec<_>>();

    data.set_has_novel(novel.is_some());
    data.set_corrections(ModelRc::new(VecModel::from(rows)));
}

fn correct(ctx: &Rc<Context>, ui: &AppWindow, written: &str, spoken: &str, here: bool) {
    let state = &ctx.read_aloud;
    let data = ui.global::<TtsData>();
    let novel = state.novel.borrow().clone().filter(|_| here);

    stop(state, &data);
    state
        .pronunciations
        .borrow_mut()
        .set(novel.as_deref(), written, spoken);
    show_corrections(state, &data);

    let pronunciations = state.pronunciations.borrow().clone();

    write(ctx, |app, profile| async move {
        app.set_tts_pronunciations(profile, pronunciations).await
    });
}

pub(super) fn open_novel(ctx: &Rc<Context>, ui: &AppWindow, novel: &str) {
    let state = &ctx.read_aloud;
    let profile = ctx.app.active_profile().map(|profile| profile.id);

    let is_light_work = !BUILT_FOR_TOUCH || state.speaks_through_the_device();

    state.novel.replace(Some(novel.to_owned()));
    show_corrections(state, &ui.global::<TtsData>());

    if state.listened.get() && *state.owner.borrow() == profile && is_light_work {
        warm(ctx, ui);
    }
}

fn warm(ctx: &Rc<Context>, ui: &AppWindow) {
    let state = &ctx.read_aloud;
    let turn = state.warming.get().wrapping_add(1);
    let writing = state.writing.borrow().clone();
    let app = ctx.app.clone();
    let weak = Rc::downgrade(ctx);

    state.rest.take();
    state.warming.set(turn);
    ui.global::<TtsData>().set_loading(true);
    ctx.spawn(
        async move {
            saved(writing).await;
            app.prepare_tts().await
        },
        move |runtime| {
            let Some(ctx) = weak.upgrade() else { return };
            let Some(ui) = ctx.ui.upgrade() else { return };

            if ctx.read_aloud.warming.get() != turn {
                return;
            }

            let data = ui.global::<TtsData>();

            data.set_loading(false);
            data.set_runtime(
                runtime
                    .ok()
                    .filter(|_| {
                        !ctx.read_aloud.speaks_through_the_device()
                            && !ctx.read_aloud.speaks_through_a_computer()
                    })
                    .map_or("", |runtime| view::runtime(&runtime))
                    .into(),
            );
        },
    );
}

fn render(state: &State, data: &TtsData<'_>) {
    let models = state.models.borrow();
    let downloads = state.downloads.borrow();
    let recommended = view::recommended(&models);
    let on_a_phone = models.iter().any(TtsModelView::is_of_device);
    let language = state.language_of_the_reader(data);

    let rows = models
        .iter()
        .enumerate()
        .map(|(index, model)| {
            let shown = if state.every_voice.get()
                || state
                    .voice_of(model, language.as_deref())
                    .is_some_and(|voice| voice >= model.familiar)
            {
                Shown::Every
            } else {
                Shown::Familiar
            };
            let mut row = view::model_row(model, &state.hardware.borrow(), shown);

            if model.host.is_some() {
                return row;
            }

            if on_a_phone && !model.is_of_device() {
                view::warn_of_the_battery(&mut row, model);
            }

            if index == recommended {
                row.fit = slint::format!("Recommended for this {MACHINE}");
            }

            if let Some(download) = downloads.get(&model.spec.id) {
                view::progress(&mut row, download.done, download.total, true);

                if download.cancelling {
                    row.status = "Cancelling…".into();
                }
            } else if state.failed.get() == Some(model.spec.id) {
                row.retry = true;
                row.status = "Download failed. Try again.".into();
            }
            row
        })
        .collect::<Vec<_>>();

    data.set_models(ModelRc::new(VecModel::from(rows)));
    sync_preferences(state, data);
}

fn sync_preferences(state: &State, data: &TtsData<'_>) {
    let models = state.models.borrow();
    let settings = state.settings.borrow();
    let active = state.active();
    let language = state.language_of_the_reader(data);

    let voice = active.and_then(|index| {
        let model = &models[index];
        let voice = state.voice_of(model, language.as_deref())?;

        Some((voice, &model.voices[voice]))
    });

    view::preferences(
        data,
        &settings,
        models.iter().any(TtsModelView::is_of_device),
    );
    data.set_active(active.map_or(-1, |index| index as i32));
    data.set_voice(voice.map_or(-1, |(index, _)| index as i32));
    data.set_voice_name(
        voice
            .map_or("Choose voice", |(_, voice)| &voice.name)
            .into(),
    );
}

async fn saved(pending: Option<watch::Receiver<Option<bool>>>) -> bool {
    let Some(mut pending) = pending else {
        return true;
    };
    pending
        .wait_for(Option::is_some)
        .await
        .is_ok_and(|value| *value == Some(true))
}

fn save(ctx: &Rc<Context>, ui: &AppWindow) {
    let state = &ctx.read_aloud;

    sync_preferences(state, &ui.global::<TtsData>());

    let settings = state.settings.borrow().clone();

    write(ctx, |app, profile| async move {
        app.set_tts_settings(profile, settings).await
    });
}

fn write<F>(ctx: &Context, work: impl FnOnce(Arc<App>, ProfileId) -> F + Send + 'static)
where
    F: Future<Output = Result<(), TtsServiceError>> + Send + 'static,
{
    let state = &ctx.read_aloud;
    let Some(profile) = state.owner.borrow().clone() else {
        return;
    };
    let app = ctx.app.clone();
    let weak = ctx.ui.clone();
    let (result, pending) = watch::channel(None);

    let previous = state.writing.replace(Some(pending));

    ctx.track_reporter(ctx.runtime.spawn(async move {
        saved(previous).await;

        let success = work(app, profile).await.is_ok();

        result.send_replace(Some(success));

        if !success {
            let _notice = weak.upgrade_in_event_loop(|ui| {
                ui.global::<TtsData>()
                    .set_message("Couldn’t save the listening settings. Try again.".into());
            });
        }
    }));
}

fn say_when_it_takes_long(ctx: &Rc<Context>) {
    let weak = Rc::downgrade(ctx);

    ctx.read_aloud
        .slow
        .start(TimerMode::SingleShot, SLOW, move || {
            if let Some(ctx) = weak.upgrade() {
                ctx.toast("Getting the voice ready…");
            }
        });
}

fn open(ctx: &Rc<Context>, ui: &AppWindow, command: &str) {
    let reader = command != "manage";
    let autoplay = command == "continue";
    let state = &ctx.read_aloud;
    let data = ui.global::<TtsData>();
    let profile = ctx.app.active_profile().map(|p| p.id);

    if profile.is_none() {
        ctx.toast("Choose a profile first, then start Read aloud.");
        return;
    }

    if *state.owner.borrow() != profile
        || state
            .writing
            .borrow()
            .as_ref()
            .is_none_or(|last| last.borrow().is_some())
    {
        let Ok(settings) = ctx.app.tts_settings() else {
            ctx.toast("Couldn’t load the listening settings. Try again.");
            return;
        };
        let Ok(pronunciations) = ctx.app.tts_pronunciations() else {
            ctx.toast("Couldn’t load the listening settings. Try again.");
            return;
        };

        if *state.owner.borrow() != profile {
            state.models.take();
        }

        state.settings.replace(settings);
        state.pronunciations.replace(pronunciations);
        state.owner.replace(profile);
        state.writing.take();
    }

    state.told_who_reads.set(false);
    ctx.app.ask_tts_host_again();
    data.set_reader(reader);
    data.set_message("".into());
    data.set_advanced(false);
    data.set_deleting(-1);
    data.set_picker(false);
    data.set_pronouncing(false);
    state.every_voice.set(false);
    state.tried.replace(ctx.app.tried_device_voices());
    show_corrections(state, &data);

    let generation = state.opening.get().wrapping_add(1);
    let language = state.language_of_the_reader(&data);

    state.opening.set(generation);

    if BUILT_FOR_TOUCH {
        say_when_it_takes_long(ctx);
    }

    let app = ctx.app.clone();
    let weak = Rc::downgrade(ctx);

    ctx.spawn(
        async move {
            let hardware = app.tts_hardware().await;
            let models = app.tts_models(&hardware, language).await;
            (hardware, models)
        },
        move |(hardware, models)| {
            let Some(ctx) = weak.upgrade() else { return };
            let Some(ui) = ctx.ui.upgrade() else { return };
            let state = &ctx.read_aloud;

            if generation != state.opening.get() {
                return;
            }

            state.slow.stop();

            let data = ui.global::<TtsData>();

            state.hardware.replace(hardware);
            state.renew_models(models);

            let is_the_first_time = state.take_the_voices_of_the_device();

            render(state, &data);

            if is_the_first_time {
                save(&ctx, &ui);
            }

            data.set_selected(match data.get_active() {
                active if active >= 0 => active,
                _ => view::recommended(&state.models.borrow()) as i32,
            });

            if !reader {
                data.set_panel(TtsPanel::Settings);
            } else if data.get_active() < 0 || !data.get_model().issue.is_empty() {
                data.set_panel(TtsPanel::Models);
            } else if data.get_voice() < 0 {
                choose_voice(&ctx, &ui, data.get_active(), 0);
            } else if autoplay {
                state.listened.set(true);
                ui.global::<BookReaderData>()
                    .invoke_action("narrate".into());
            } else {
                let is_worth_the_power = state.speaks_through_the_device()
                    || state.speaks_through_a_computer()
                    || !ctx.app.device().condition().spares_power();

                state.listened.set(true);
                data.set_controls(true);

                if is_worth_the_power {
                    warm(&ctx, &ui);
                }
            }

            show_the_computers(&ctx, generation);
        },
    );
}

fn show_the_computers(ctx: &Rc<Context>, generation: u64) {
    let app = ctx.app.clone();
    let weak = Rc::downgrade(ctx);

    ctx.spawn(async move { app.tts_hosts().await }, move |computers| {
        let Some(ctx) = weak.upgrade() else { return };
        let Some(ui) = ctx.ui.upgrade() else { return };
        let state = &ctx.read_aloud;

        if generation != state.opening.get() {
            return;
        }

        state.put_the_computers(computers);

        let lost_its_computer = state.take_the_voices_of_the_device();

        render(state, &ui.global::<TtsData>());

        if lost_its_computer {
            save(&ctx, &ui);
        }
    });
}

fn choose_voice(ctx: &Rc<Context>, ui: &AppWindow, model: i32, index: i32) {
    let state = &ctx.read_aloud;
    let data = ui.global::<TtsData>();

    data.set_selected(model);

    if !data.get_model().issue.is_empty() {
        data.set_panel(TtsPanel::Models);
        return;
    }

    let models = state.models.borrow();
    let Some(view) = models.get(model as usize) else {
        return;
    };
    let Some(voice) = view.voices.get(index as usize) else {
        return;
    };

    if view.state != InstallState::Installed {
        return;
    }

    let mut settings = state.settings.borrow_mut();

    settings.model = Some(view.spec.id);
    settings.voice = voice.id.clone();
    settings.host = view.host.as_ref().map(|host| host.id);
    drop(settings);
    state.told_who_reads.set(false);
    ctx.app.ask_tts_host_again();
    save(ctx, ui);
    state.listened.set(true);
    warm(ctx, ui);
    data.set_panel(TtsPanel::Voices);
}

fn change(settings: &mut TtsSettings, command: &str, step: i32, threads: u32) {
    let advanced = &mut settings.advanced;
    let adjust = |value: u16| (i32::from(value) + step * 10).clamp(0, 5000) as u16;
    match command {
        "speed" => {
            settings.speed = ((settings.speed * 10.).round() + step as f32).clamp(5., 20.) / 10.
        }

        "follow" => settings.follow_text = !settings.follow_text,
        "highlight" => settings.highlight = !settings.highlight,

        "device" => {
            let devices = [
                TtsDevice::Automatic,
                TtsDevice::Processor,
                TtsDevice::GraphicsCard,
            ];
            let index = devices
                .iter()
                .position(|device| *device == advanced.device)
                .unwrap_or_default();

            advanced.device = devices[(index as i32 + step).rem_euclid(3) as usize];
        }

        "threads" => {
            let count = advanced
                .threads
                .unwrap_or_default()
                .saturating_add_signed(step)
                .min(threads.max(1));

            advanced.threads = (count > 0).then_some(count);
        }

        "sentence" => advanced.sentence_pause_ms = adjust(advanced.sentence_pause_ms),
        "paragraph" => advanced.paragraph_pause_ms = adjust(advanced.paragraph_pause_ms),

        "ahead" => {
            advanced.lookahead_sentences =
                (i32::from(advanced.lookahead_sentences) + step).clamp(1, 8) as u8
        }

        _ => {}
    }
}

fn command_for(ctx: &Rc<Context>, ui: &AppWindow, command: &str, index: i32) {
    let data = ui.global::<TtsData>();
    let state = &ctx.read_aloud;

    data.set_message("".into());
    match command {
        "open" | "manage" | "continue" => open(ctx, ui, command),
        "stop" => leave(ctx),

        "close" | "start" => {
            if data.get_preview() >= 0 {
                stop(state, &data);
            }

            data.set_panel(TtsPanel::Closed);

            if data.get_reader() && data.get_ready() {
                data.set_controls(true);
            }

            if command == "start" {
                ui.global::<BookReaderData>()
                    .invoke_action("narrate".into());
            }
        }

        "settings" | "models" | "voices" => {
            stop(state, &data);
            data.set_deleting(-1);
            match command {
                "settings" => data.set_panel(TtsPanel::Settings),

                "models" => {
                    data.set_selected(index.max(0));
                    data.set_panel(TtsPanel::Models);
                }

                _ if index == data.get_active()
                    && data.get_voice() >= 0
                    && state.speaks_through_the_device() =>
                {
                    data.set_selected(index);
                    data.set_panel(TtsPanel::Voices);
                }

                _ => choose_voice(
                    ctx,
                    ui,
                    index,
                    if data.get_active() == index {
                        data.get_voice().max(0)
                    } else {
                        0
                    },
                ),
            }
        }

        "preview" | "voice" => {
            let stop_preview = data.get_preview() == index;

            stop(state, &data);
            if command == "voice" {
                state
                    .picked_for
                    .replace(state.language_of_the_reader(&data));
                choose_voice(ctx, ui, data.get_selected(), index);
            } else if !stop_preview {
                data.set_preview(index);
                run(ctx, ui, None);
            }
        }

        "every-voice" => {
            state.every_voice.set(true);
            render(state, &data);
        }

        "download" | "cancel" | "delete" => manage_model(ctx, ui, command, index),

        "play" => {
            if let Some(player) = state.playback.borrow().as_ref() {
                let paused = data.get_playing();

                player.pause.send_replace(paused);
                data.set_playing(!paused);
                #[cfg(mobile)]
                lock_screen::show(ctx, ui);
                return;
            }

            ui.global::<BookReaderData>()
                .invoke_action("narrate".into());
        }

        "skip" => {
            ui.global::<BookReaderData>().invoke_action(
                if index < 0 {
                    "rewind-speech"
                } else {
                    "advance-speech"
                }
                .into(),
            );
        }

        _ => {
            let restart = data.get_playing() && data.get_panel() == TtsPanel::Closed;

            stop(state, &data);
            change(
                &mut state.settings.borrow_mut(),
                command,
                index,
                view::threads_to_give(&state.hardware.borrow()),
            );
            save(ctx, ui);

            if matches!(command, "device" | "threads") && data.get_active() >= 0 {
                warm(ctx, ui);
            }

            if restart {
                ui.global::<BookReaderData>()
                    .invoke_action("narrate".into());
            }
        }
    }
}

fn waits_for_wifi(ctx: &Context) -> bool {
    let engine = ctx.app.downloads_engine();

    engine.traffic() == Traffic::Metered && engine.mobile_data() != MobileData::Allowed
}

fn manage_model(ctx: &Rc<Context>, ui: &AppWindow, command: &str, index: i32) {
    let state = &ctx.read_aloud;
    let data = ui.global::<TtsData>();
    let Some(view) = state
        .models
        .borrow()
        .get(index as usize)
        .filter(|model| model.host.is_none())
        .cloned()
    else {
        return;
    };
    let id = view.spec.id;
    let app = ctx.app.clone();
    let weak = Rc::downgrade(ctx);
    let opening = state.opening.get();

    let language = state.language_of_the_reader(&data);

    if command == "cancel" {
        if let Some(download) = state.downloads.borrow_mut().get_mut(&id) {
            download.cancelling = true;
        }

        app.cancel_tts_download(id);
        render(state, &data);
        return;
    }

    if state.downloads.borrow().contains_key(&id) {
        return;
    }

    if command == "delete" {
        if data.get_deleting() != index {
            return;
        }

        data.set_deleting(-1);
        ctx.spawn(
            async move {
                let result = app.delete_tts_model(id);
                let hardware = app.tts_hardware().await;
                let models = app.tts_models(&hardware, language).await;
                (result, models, hardware)
            },
            move |(result, models, hardware)| {
                let Some(ctx) = weak.upgrade() else { return };
                let Some(ui) = ctx.ui.upgrade() else { return };
                let data = ui.global::<TtsData>();
                let state = &ctx.read_aloud;

                state.hardware.replace(hardware);
                state.renew_models(models);

                if state.failed.get() == Some(id) {
                    state.failed.set(None);
                }

                if result.is_err() {
                    data.set_message("Couldn’t delete the model. Try again.".into());
                } else if state.settings.borrow().model == Some(id)
                    && !state.speaks_through_a_computer()
                {
                    state.settings.borrow_mut().model = None;
                    state.settings.borrow_mut().voice.clear();
                    state.take_the_voices_of_the_device();
                    state.cursor.set(None);
                    data.set_queued(false);
                    stop(state, &data);
                    data.set_controls(false);
                    save(&ctx, &ui);
                }

                render(state, &data);
            },
        );
        return;
    }

    if waits_for_wifi(ctx) {
        data.set_message(
            "You’re not on Wi‑Fi. Try later, or allow downloads over mobile data in Settings, under Streaming and downloads."
                .into(),
        );
        return;
    }

    state.failed.set(None);

    let done = match view.state {
        InstallState::Partial { downloaded, .. } => downloaded,
        _ => 0,
    };

    state.downloads.borrow_mut().insert(
        id,
        Download {
            done,
            total: view.spec.download_bytes(),
            ..Default::default()
        },
    );
    ctx.power.voices(true);
    render(state, &data);

    let (tx, mut rx) = watch::channel((0, 0));
    let progress = weak.clone();

    let _local = slint::spawn_local(async move {
        while rx.changed().await.is_ok() {
            let Some(ctx) = progress.upgrade() else {
                return;
            };
            let Some(ui) = ctx.ui.upgrade() else { return };
            let mut downloads = ctx.read_aloud.downloads.borrow_mut();

            let Some(download) = downloads.get_mut(&id) else {
                return;
            };

            (download.done, download.total) = *rx.borrow_and_update();

            let rows = ui.global::<TtsData>().get_models();

            if let Some(mut row) = rows.row_data(index as usize) {
                view::progress(&mut row, download.done, download.total, true);
                rows.set_row_data(index as usize, row);
            }
        }
    });

    ctx.spawn(
        async move {
            let result = app
                .download_tts_model(id, move |done, total| {
                    tx.send_replace((done, total));
                })
                .await;
            let hardware = app.tts_hardware().await;
            let models = app.tts_models(&hardware, language).await;
            (result, models, hardware)
        },
        move |(result, models, hardware)| {
            let Some(ctx) = weak.upgrade() else { return };
            let Some(ui) = ctx.ui.upgrade() else { return };
            let data = ui.global::<TtsData>();
            let state = &ctx.read_aloud;
            let cancelled = state
                .downloads
                .borrow_mut()
                .remove(&id)
                .is_some_and(|d| d.cancelling);

            ctx.power.voices(!state.downloads.borrow().is_empty());
            state.hardware.replace(hardware);
            state.renew_models(models);

            if result.is_err() && !cancelled {
                state.failed.set(Some(id));

                if data.get_selected() == index {
                    let message = match result {
                        Err(TtsServiceError::Unavailable) => {
                            "This model doesn’t work in this version of Akaru."
                        }

                        Err(
                            TtsServiceError::InsufficientSpace { .. }
                            | TtsServiceError::DiskFull(_),
                        ) => "There isn’t enough free space. Free some up, then try again.",

                        Err(TtsServiceError::Speech(TtsError::Checksum { .. })) => {
                            "The download was damaged. Try again."
                        }

                        _ => "Download failed. Check your connection and try again.",
                    };

                    data.set_message(message.into());
                }
            }

            render(state, &data);

            if result.is_ok()
                && opening == state.opening.get()
                && data.get_selected() == index
                && data.get_panel() == TtsPanel::Models
            {
                choose_voice(&ctx, &ui, index, 0);
            }
        },
    );
}

fn stop(state: &State, data: &TtsData<'_>) {
    state.generation.set(state.generation.get().wrapping_add(1));
    state.playback.take();
    #[cfg(mobile)]
    state.lock_screen.take();
    data.set_playing(false);
    data.set_preparing(false);
    data.set_preview(-1);

    if !data.get_queued() {
        data.set_paragraph(-1);
        data.set_end(0);
    }
}

pub(super) fn leave(ctx: &Context) {
    let state = &ctx.read_aloud;

    state.opening.set(state.opening.get().wrapping_add(1));
    state.slow.stop();
    state.cursor.set(None);

    if let Some(ui) = ctx.ui.upgrade() {
        let data = ui.global::<TtsData>();

        data.set_queued(false);
        stop(state, &data);
        data.set_panel(TtsPanel::Closed);
        data.set_controls(false);
        data.set_reader(false);
        state.novel.take();
        #[cfg(mobile)]
        state.spoken.take();

        if BUILT_FOR_TOUCH {
            rest_soon(ctx);
        }
    }
}

fn rest_soon(ctx: &Context) {
    let app = ctx.app.clone();
    let task = ctx.runtime.spawn(async move {
        sleep(REST_AFTER).await;

        let _engine_is_free = app.rest_tts().await;
    });

    ctx.read_aloud.rest.replace(Some(Rest(task.abort_handle())));
}

fn byte_at(ui: &AppWindow, x: f32, y: f32) -> Option<usize> {
    let window = WindowInner::from_pub(ui.window());
    let root = window.window_item_rc()?;

    root.visit_descendants(|item| {
        if let Some(input) = item.downcast::<TextInput>() {
            let origin = item.map_to_window(item.geometry().origin);
            let local = LogicalPoint::new(x - origin.x, y - origin.y);

            if LogicalRect::new(LogicalPoint::default(), item.geometry().size).contains(local) {
                let (offset, _) = input.as_pin_ref().byte_offset_for_position(
                    local,
                    &window.window_adapter(),
                    item,
                );

                return ControlFlow::Break(offset);
            }
        }
        ControlFlow::Continue(())
    })
}

pub(crate) fn bind_book(ctx: &Rc<Context>, ui: &AppWindow, book: &Arc<Book>) {
    let weak = Rc::downgrade(ctx);

    ctx.read_aloud.language.replace(Some(book.language()));

    let book = Arc::downgrade(book);

    ui.global::<TtsData>().on_read_from(move |block, x, y| {
        let Some(ctx) = weak.upgrade() else { return };
        let Some(ui) = ctx.ui.upgrade() else { return };
        let Some(book) = book.upgrade() else { return };
        let reader = ui.global::<BookReaderData>();
        let data = ui.global::<TtsData>();

        if !reader.get_can_narrate()
            || !data.get_controls()
            || !data.get_ready()
            || data.get_panel() != TtsPanel::Closed
        {
            return;
        }

        let position = BookPosition {
            spine: reader.get_section() as u32,
            block: block as u32,
        };
        let offset = byte_at(&ui, x, y).unwrap_or_default();

        let Some(range) = playback::sentence_at(&book, position, offset) else {
            return;
        };
        let cursor = Cursor {
            position,
            byte: range.start,
        };

        if data.get_playing() {
            play_from(&ctx, &ui, book, cursor);
        } else {
            let state = &ctx.read_aloud;

            stop(state, &data);
            state.cursor.set(Some(cursor));
            data.set_queued(true);
            data.set_section(position.spine as i32);
            data.set_paragraph(block);
            data.set_start(range.start as i32);
            data.set_end(range.end as i32);
        }
    });
}

#[cfg(test)]
pub(crate) fn speech_position(ctx: &Context) -> Option<(BookPosition, usize)> {
    ctx.read_aloud
        .cursor
        .get()
        .map(|cursor| (cursor.position, cursor.byte))
}

pub(crate) fn start(
    ctx: &Rc<Context>,
    ui: &AppWindow,
    book: Arc<Book>,
    position: BookPosition,
    step: i32,
) {
    let state = &ctx.read_aloud;
    let cursor = state.cursor.get().unwrap_or(Cursor { position, byte: 0 });
    let Some(cursor) = playback::adjacent(book.clone(), cursor, step) else {
        ctx.toast(if step < 0 {
            "This is the first sentence."
        } else {
            "There is no more text to read."
        });
        return;
    };

    play_from(ctx, ui, book, cursor);
}

fn play_from(ctx: &Rc<Context>, ui: &AppWindow, book: Arc<Book>, cursor: Cursor) {
    let state = &ctx.read_aloud;
    let data = ui.global::<TtsData>();

    data.set_queued(false);

    #[cfg(mobile)]
    let shown = state.lock_screen.take();

    stop(state, &data);
    #[cfg(mobile)]
    state.lock_screen.replace(shown);
    state.cursor.set(Some(cursor));
    #[cfg(mobile)]
    state.spoken.replace(Some(book.clone()));
    data.set_controls(true);
    data.set_playing(true);
    data.set_preparing(true);
    run(ctx, ui, Some((book, cursor)));
    #[cfg(mobile)]
    lock_screen::show(ctx, ui);
}

fn run(ctx: &Rc<Context>, ui: &AppWindow, source: Option<(Arc<Book>, Cursor)>) {
    let state = &ctx.read_aloud;
    let data = ui.global::<TtsData>();
    let app = ctx.app.clone();
    let mut settings = state.settings.borrow().clone();
    let preview = source.is_none();

    let (model, voice) = if preview {
        (data.get_selected(), data.get_preview())
    } else {
        (data.get_active(), data.get_voice())
    };
    let voice = state
        .models
        .borrow()
        .get(model as usize)
        .and_then(|model| model.voices.get(voice as usize))
        .cloned();
    let source = match (source, &voice) {
        (Some((book, cursor)), _) => Source::Book(book, cursor),

        (None, Some(voice)) if state.speaks_through_the_device() => {
            Source::Sample(sample::line_for(&voice.tag))
        }

        (None, Some(_)) => Source::Sample(sample::ENGLISH),
        (None, None) => return,
    };

    let was_chosen_by_akaru = !preview
        && state.speaks_through_the_device()
        && voice
            .as_ref()
            .is_some_and(|voice| voice.id != settings.voice);
    let stand_ins = if state.speaks_through_a_computer() && !preview {
        state.voices_of_the_device()
    } else {
        voice
            .as_ref()
            .filter(|_| was_chosen_by_akaru)
            .map(|voice| state.stand_ins(model, voice))
            .unwrap_or_default()
    };

    if preview {
        ctx.app.ask_tts_host_again();
    }

    if let Some(voice) = voice {
        settings.voice = voice.id;
    }

    let mut chosen = was_chosen_by_akaru.then(|| settings.voice.clone());

    state.rest.take();

    let generation = state.generation.get();
    let weak = Rc::downgrade(ctx);
    let (events, mut updates) = mpsc::unbounded_channel::<Mark>();
    let (pause, paused) = watch::channel(false);
    let writing = state.writing.borrow().clone();
    let corrections = state
        .pronunciations
        .borrow()
        .for_novel(state.novel.borrow().as_deref());

    let task = ctx.runtime.spawn(async move {
        if !saved(writing).await {
            return Err(playback::Error::Save);
        }
        playback::narrate(
            app,
            settings,
            stand_ins.into(),
            corrections,
            source,
            paused,
            events,
        )
        .await
    });

    state.playback.replace(Some(Playback {
        abort: task.abort_handle(),
        pause,
    }));

    let _local = slint::spawn_local(async move {
        while let Some(mark) = updates.recv().await {
            let Some(ctx) = weak.upgrade() else { return };

            if ctx.read_aloud.generation.get() != generation {
                return;
            }

            if !preview && let Some(ui) = ctx.ui.upgrade() {
                #[cfg(mobile)]
                lock_screen::follow(&ctx, &ui, mark.cursor);
                ctx.read_aloud.cursor.set(Some(mark.cursor));
                mark_word(&ui, mark);
                say_who_reads(&ctx);

                if let Some(chosen) = chosen.take()
                    && ctx.read_aloud.tried.borrow().refused(&chosen)
                {
                    render(&ctx.read_aloud, &ui.global::<TtsData>());
                }
            }
        }

        let result = task.await;
        let Some(ctx) = weak.upgrade() else { return };
        let Some(ui) = ctx.ui.upgrade() else { return };
        let state = &ctx.read_aloud;

        if state.generation.get() != generation {
            return;
        }

        let data = ui.global::<TtsData>();

        stop(state, &data);
        match result {
            Ok(Ok(())) => {
                if !preview {
                    state.cursor.set(None);
                    data.set_controls(false);
                    ui.global::<BookReaderData>()
                        .invoke_action("speech-complete".into());
                }
            }

            error => {
                let away;
                let message = match error {
                    Ok(Err(playback::Error::Service(TtsServiceError::Host(error)))) => {
                        away = explain(&error);
                        away.as_str()
                    }

                    Ok(Err(playback::Error::Save)) => {
                        "Couldn’t save the listening settings. Try again."
                    }

                    Ok(Err(playback::Error::Service(
                        TtsServiceError::Unavailable
                        | TtsServiceError::Speech(TtsError::Unavailable(_)),
                    ))) => "Read aloud doesn’t work in this version of Akaru.",
                    Ok(Err(
                        playback::Error::Playback
                        | playback::Error::Service(TtsServiceError::Player(_)),
                    )) => "The sound stopped. Check your sound output and try again.",
                    Ok(Err(playback::Error::Service(TtsServiceError::Speech(
                        TtsError::NotInstalled(_),
                    )))) => "Download this model first.",
                    Ok(Err(playback::Error::Service(TtsServiceError::Speech(
                        TtsError::UnknownVoice { .. },
                    )))) => "This voice is no longer on this device. Choose another voice.",
                    Ok(Err(playback::Error::Service(TtsServiceError::Speech(
                        TtsError::Device(DeviceError::NoEngine),
                    )))) => view::NO_ENGINE,
                    Ok(Err(playback::Error::Service(TtsServiceError::Speech(
                        TtsError::Device(_),
                    )))) if was_chosen_by_akaru => view::NO_ANSWER,
                    Ok(Err(playback::Error::Service(TtsServiceError::Speech(
                        TtsError::Device(_),
                    )))) => "The voice of this device didn’t answer. Try again, or choose another.",
                    _ => "Couldn’t read this text. Try another voice or a smaller model.",
                };

                if was_chosen_by_akaru {
                    render(state, &data);
                }

                data.set_message(message.into());

                if !preview {
                    data.set_panel(TtsPanel::Settings);
                }
            }
        }
    });
}

fn say_who_reads(ctx: &Context) {
    let state = &ctx.read_aloud;
    let trouble = ctx
        .app
        .tts_host_trouble()
        .filter(|_| state.speaks_through_a_computer());

    let was_told = state.told_who_reads.replace(trouble.is_some());

    if let Some(trouble) = trouble.filter(|_| !was_told) {
        ctx.toast(&format!(
            "{} This {MACHINE} reads on with its own voice.",
            sentence(&trouble)
        ));
    }
}

pub(super) fn listens_to_a_computer(ctx: &Context) -> bool {
    ctx.read_aloud.playback.borrow().is_some() && ctx.read_aloud.speaks_through_a_computer()
}

fn mark_word(ui: &AppWindow, mark: Mark) {
    let data = ui.global::<TtsData>();

    data.set_preparing(false);

    let position = mark.cursor.position;
    let changed = data.get_section() != position.spine as i32
        || data.get_paragraph() != position.block as i32;

    data.set_section(position.spine as i32);
    data.set_paragraph(position.block as i32);

    let word = mark.word.unwrap_or_default();

    data.set_start(word.start as i32);
    data.set_end(word.end as i32);

    if changed && data.get_follow() {
        ui.global::<BookReaderData>()
            .invoke_action("follow-speech".into());
    }
}

#[cfg(test)]
mod tests {
    use akaru_app::{
        App, BookFormat, BookItem, BookSource, TtsDevice, TtsHost, TtsModelView, TtsSettings,
    };
    use akaru_tts::{HardwareProfile, InstallState, ModelId, Voice, model};

    use super::{State, beside, change, view};

    #[test]
    fn a_computers_voice_is_told_apart_from_the_same_model_on_this_machine() {
        let state = State::default();
        let spec = model(ModelId::Kokoro82m);
        let own = |state| TtsModelView::downloadable(spec, state, &HardwareProfile::default());
        let host = TtsHost {
            id: "ae58ff8833241ac82d6ff7611046ed67b5072d142c588d0063e942d9a75502b6"
                .parse()
                .unwrap(),
            name: "Study".to_owned(),
        };
        let voices = spec.voices.iter().map(Voice::from).collect();

        let computer = TtsModelView::of_host(host.clone(), spec, voices);
        let row = view::model_row(
            &computer,
            &HardwareProfile::default(),
            view::Shown::Familiar,
        );

        assert_eq!(row.name, "Study");
        assert!(row.installed && row.built_in);
        assert_eq!(slint::Model::row_count(&row.voices), spec.voices.len());

        state.settings.borrow_mut().model = Some(spec.id);
        state.renew_models(vec![own(InstallState::Installed), computer.clone()]);

        assert_eq!(state.active(), Some(0));

        state.settings.borrow_mut().host = Some(host.id);

        assert_eq!(state.active(), Some(1));

        state.renew_models(vec![own(InstallState::Missing)]);

        assert_eq!(state.active(), Some(1));
        assert_eq!(view::recommended(&state.models.borrow()), 0);

        state.put_the_computers(Vec::new());

        assert_eq!(state.active(), None);
    }

    #[test]
    fn provider_chapters_follow_reading_order_without_crossing_sources() {
        let chapter = |id: &str, provider: &str| BookItem {
            key: id.into(),
            title: id.into(),
            detail: String::new(),
            format: BookFormat::Epub,
            source: BookSource::Chapter {
                provider: provider.into(),
                chapter: id.into(),
            },
            target: None,
        };
        let items = [chapter("9", "a"), chapter("10", "a"), chapter("11", "b")];

        assert_eq!(beside(&items, "9", 1), Some(&items[1]));
        assert_eq!(beside(&items, "10", -1), Some(&items[0]));
        assert!(beside(&items, "9", -1).is_none());
        assert!(beside(&items, "10", 1).is_none());
        assert!(beside(&items, "11", -1).is_none());
        assert!(beside(&items, "missing", 1).is_none());
    }

    #[tokio::test]
    async fn reader_preferences_round_trip_in_an_isolated_profile() {
        let app = App::synthetic().unwrap();
        let profile = app.active_profile().unwrap();
        let mut settings = TtsSettings {
            model: Some(ModelId::Kokoro82m),
            voice: "test".into(),
            highlight_color: Some(0x66cc99),
            ..Default::default()
        };

        for key in [
            "device",
            "speed",
            "threads",
            "sentence",
            "paragraph",
            "ahead",
            "follow",
            "highlight",
        ] {
            change(&mut settings, key, 1, 8);
        }

        app.set_tts_settings(profile.id, settings.clone())
            .await
            .unwrap();

        assert_eq!(settings.advanced.device, TtsDevice::Processor);
        assert_eq!(settings.advanced.threads, Some(1));
        assert_eq!(app.tts_settings().unwrap(), settings);

        app.shutdown().await;
    }
}

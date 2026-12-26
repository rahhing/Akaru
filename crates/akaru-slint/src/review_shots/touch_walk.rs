use std::{
    cell::Cell, collections::BTreeSet, ops::RangeInclusive, path::PathBuf, rc::Rc, time::Duration,
};

use akaru_app::{
    AniListId, AutoDownloaderTab, ProfileSettings, SearchScope, SettingsTab,
    settings::{ThemePreset, ThemeScheme},
};
use i_slint_core::{
    InternalToken,
    accessibility::AccessibleStringProperty,
    input::{FocusReason, TouchHistory, TouchPhase},
    items::{ComplexText, Flickable, ImageItem, ItemRc, SimpleText, TextInput},
    layout::Orientation,
    lengths::{LogicalPoint, LogicalRect, LogicalSize},
    platform::{InternalEvent, WindowEvent, WindowEventDispatchResult},
    window::WindowInner,
};
use slint::{ComponentHandle, Model, ModelRc, PhysicalSize, Rgb8Pixel, VecModel, platform::Key};

use super::{
    super::{
        overlay_order::{FRONT_TO_BACK, Overlay},
        save, still,
    },
    access::{buried_controls, clickables, every_item, field_label, label, placed, shown},
    session::{in_its_own_process, load, offline_session_of, seed_pictures},
    step,
};
use crate::{
    AppWindow, BackdropSpotlightData, DownloadsData, ExtensionsData, FocusState, Form, HomeData,
    HomeRail, LibraryData, LinkData, LinkFileRow, ListRow, ListSection, MangaImage,
    MangaReaderData, MenuRow, MetadataData, MusicCardData, MusicData, MusicMode, MyListsData,
    NavState, Navigation, NavigationEdge, NoticeData, NoticeRow, NovelsData, PageKind, PagePlace,
    PlaybackFailure, PlayerStyle, PlayerTouch, Poster, ProfilesData, RewatchData, SafeEdges,
    ScheduleData, SearchChip, SearchData, SearchMode, SelectMenu, SettingsData, ShellLayout,
    SignInData, SignInStep, SpotlightCover, SpotlightData, Styles, TitleData, TitleMenu, VideoData,
    appearance, form,
    navigation::Page,
    pages::search::query_page,
    screenshot::Pump,
    styles::{self, Style},
    synthetic_key,
};

#[path = "touch_drag.rs"]
mod drag;
#[path = "touch_live.rs"]
mod live;

const MODULE: &str = "screenshot::review_shots::idle::touch_walk";
const FRAME: Duration = Duration::from_millis(16);
const FINGER: f32 = 44.0;
const PHONE: PhysicalSize = PhysicalSize {
    width: 390,
    height: 844,
};
const SMALL_PHONE: PhysicalSize = PhysicalSize {
    width: 360,
    height: 640,
};
const TURNED: PhysicalSize = PhysicalSize {
    width: 844,
    height: 390,
};
const TABLET: PhysicalSize = PhysicalSize {
    width: 834,
    height: 1194,
};
const LAID_TABLET: PhysicalSize = PhysicalSize {
    width: 1194,
    height: 834,
};
const SMALLEST_WINDOW: PhysicalSize = PhysicalSize {
    width: 375,
    height: 486,
};
const HALF_A_PHONE: PhysicalSize = PhysicalSize {
    width: 411,
    height: 430,
};
const THIRD_OF_A_PHONE: PhysicalSize = PhysicalSize {
    width: 411,
    height: 290,
};
const LOW: u32 = 500;
const SMALLEST_CARD: f32 = FINGER + 2.0;
const BAR: f32 = 110.0;
const TOP_BAR: f32 = 90.0;
const STATUS_BAR: f32 = 50.0;
const KEYBOARD: f32 = 336.0;
const WIDE_KEYBOARD: f32 = 400.0;
const TALLEST_BUTTON: f32 = 60.0;
const TALLEST_PLACE: f32 = 90.0;
const LINE: f32 = 15.0;
const SLIDE_STEPS: u8 = 10;
const FLICK_STEPS: u8 = 5;
const FLICK: f32 = 260.0;
const PULL_DOWN: f32 = 240.0;
const PULLS_TO_A_SHELF: usize = 12;
const FIRST_STEPS: u8 = 3;
const STEP: f32 = 20.0;
const PULL: f32 = 40.0;
const PULLS_IN_A_LOW_SHEET: [f32; 4] = [0.35, -0.35, -0.35, -0.35];
const TURN: Duration = Duration::from_millis(800);
const FAINT: u8 = 12;
const LONG_LIST: usize = 120;
const LIST_NAMES: [&str; 3] = ["Watching", "Planning", "Completed"];
const NUMBERED: &str = "Title ";
const AT_THE_TOP: f32 = 0.6;
const MOST_PULLS: usize = 20;
const UNEVEN_PULL: f32 = -0.4713;
const PARTS_OF_A_TARGET: [(f32, f32); 5] = [
    (0.5, 0.5),
    (0.07, 0.5),
    (0.93, 0.5),
    (0.5, 0.07),
    (0.5, 0.93),
];
const IN_EVERY_LIST: [&str; 6] = [
    "Stats",
    "Extensions",
    "Match inbox",
    "Downloads",
    "Settings",
    "Local",
];
const LINE_OF_A_CARD: &str = "Continue · ";
const SIGN: RangeInclusive<f32> = 24.0..=42.0;
const LARGE_WORDS: [&str; 8] = [
    "Home",
    "Libraries",
    "Discover",
    "Schedule",
    "Manga",
    "Novels",
    "Music",
    "My lists",
];
const WORDS_OF_A_BAR: [&str; 5] = ["Home", "Schedule", "Discover", "Search", "More"];
const BESIDE_A_WORD: f32 = 10.0;
const BETWEEN_BUTTONS: f32 = 6.0;
const SCREENS: usize = 3;
const FEWEST_CHOICES: usize = 20;
const LARGE_WORDS_LOOK: &str = "big-type";
const FULL_PICTURE_LOOK: &str = "floating";
const ON_THE_BAR: [&str; 5] = ["Home", "Discover", "Schedule", "Libraries", "Search"];
const BEHIND_THE_PICTURE: [&str; 11] = [
    "Local",
    "Manga",
    "Novels",
    "Music",
    "My lists",
    "Akaru Link",
    "Downloads",
    "Stats",
    "Match inbox",
    "Extensions",
    "Settings",
];
const PULLS_THROUGH_A_SHEET: usize = 5;
const A_MANGA: AniListId = AniListId::new(700007);

fn runs_alone(test: &str) -> bool {
    in_its_own_process(&format!("{MODULE}::{test}"))
}

fn lose_the_window(ui: &AppWindow) {
    WindowInner::from_pub(ui.window())
        .window_adapter()
        .renderer()
        .text_layout_cache()
        .unwrap()
        .clear_all();
}

fn edges(size: PhysicalSize) -> SafeEdges {
    let shares_the_screen = size.width.max(size.height) < LOW;

    if shares_the_screen {
        SafeEdges {
            top: 44.0,
            bottom: 10.0,
            ..Default::default()
        }
    } else if size.height > size.width {
        SafeEdges {
            top: 47.0,
            bottom: 34.0,
            ..Default::default()
        }
    } else if size.height > LOW {
        SafeEdges {
            top: 24.0,
            bottom: 20.0,
            ..Default::default()
        }
    } else {
        SafeEdges {
            left: 47.0,
            right: 47.0,
            bottom: 21.0,
            top: 0.0,
        }
    }
}

struct Walk {
    pump: Pump,
    ui: AppWindow,
    session: crate::Session,
    size: PhysicalSize,
    fields: Cell<usize>,
}

impl Walk {
    fn new(size: PhysicalSize) -> Self {
        let (pump, ui, session) = offline_session_of(size, true);

        Self::of(pump, ui, session, size)
    }

    fn of(pump: Pump, ui: AppWindow, session: crate::Session, size: PhysicalSize) -> Self {
        ui.global::<Form>().set_safe(edges(size));

        Self {
            pump,
            ui,
            session,
            size,
            fields: Cell::new(0),
        }
    }

    fn turn(&mut self, size: PhysicalSize) {
        self.size = size;
        self.pump.width = size.width as usize;
        self.pump.pixels.replace(vec![
            Rgb8Pixel::default();
            (size.width * size.height) as usize
        ]);
        self.pump.window.set_size(size);
        self.ui.global::<Form>().set_safe(edges(size));
    }

    fn wait(&self, length: Duration) {
        for _ in 0..length.as_millis().div_ceil(FRAME.as_millis()) {
            step(&self.pump, FRAME);
        }
    }

    fn settle(&self) {
        load(&self.pump, || {
            !self.session.router.loading() && self.session.artwork.pending() == 0
        });
        self.wait(Duration::from_millis(1200));
    }

    fn looks(&self) -> impl Iterator<Item = &'static Style> {
        styles::offered(self.ui.global::<Form>().get_phone())
    }

    fn lies(&self) -> bool {
        self.size.width > self.size.height
    }

    fn keyboard(&self) -> f32 {
        if self.lies() { WIDE_KEYBOARD } else { KEYBOARD }
    }

    fn wear(&self, style: &Style) {
        let mut settings = ProfileSettings::default();

        settings.appearance.style = style.key.into();
        appearance::apply(&self.ui, &settings, &[]);
        self.wait(Duration::from_millis(600));
    }

    fn wear_named(&self, key: &str) {
        self.wear(self.looks().find(|style| style.key == key).unwrap());
    }

    fn choose(&self, style: &Style) {
        self.ui.global::<Styles>().invoke_choose(style.key.into());
        self.wait(Duration::from_millis(600));
    }

    fn open(&self, page: Page, kind: PageKind) {
        self.session.router.open(page);
        self.settle();

        assert_eq!(self.ui.get_page(), kind);
    }

    fn go_home(&self) {
        self.session.router.reset(Page::Home);
        self.settle();

        assert_eq!(self.ui.get_page(), PageKind::Home);
    }

    fn touch(&self, at: LogicalPoint, phase: TouchPhase) {
        self.finger(0, at, phase);
    }

    fn finger(&self, id: i32, at: LogicalPoint, phase: TouchPhase) {
        self.ui
            .window()
            .dispatch_event(WindowEvent::internal(InternalEvent::Touch {
                id,
                position: at,
                phase,
                event_time: None,
                history: TouchHistory::default(),
            }));
        step(&self.pump, FRAME);
    }

    fn hold(&self, at: LogicalPoint, length: Duration) {
        self.touch(at, TouchPhase::Started);
        self.wait(length);
        self.touch(at, TouchPhase::Ended);
    }

    fn tap(&self, at: LogicalPoint) {
        self.hold(at, Duration::from_millis(60));
        self.settle();
    }

    fn pull_and_hold(&self, from: LogicalPoint, across: f32, down: f32) -> LogicalPoint {
        let at = |step: u8| {
            let share = f32::from(step) / f32::from(SLIDE_STEPS);

            LogicalPoint::new(from.x + across * share, from.y + down * share)
        };

        self.touch(from, TouchPhase::Started);
        for step in 1..=SLIDE_STEPS {
            self.touch(at(step), TouchPhase::Moved);
        }

        self.wait(Duration::from_millis(120));

        at(SLIDE_STEPS)
    }

    fn let_go(&self, at: LogicalPoint) {
        self.touch(at, TouchPhase::Ended);
        self.wait(Duration::from_millis(400));
    }

    fn drag(&self, from: LogicalPoint, across: f32, down: f32) {
        let finger = self.pull_and_hold(from, across, down);

        self.let_go(finger);
    }

    fn flick(&self, from: LogicalPoint, down: f32) {
        self.touch(from, TouchPhase::Started);
        for step in 1..=FLICK_STEPS {
            let share = f32::from(step) / f32::from(FLICK_STEPS);
            let at = LogicalPoint::new(from.x, from.y + down * share);

            self.touch(at, TouchPhase::Moved);
        }
        self.touch(LogicalPoint::new(from.x, from.y + down), TouchPhase::Ended);
    }

    fn pinch(&self, centre: LogicalPoint, from: f32, to: f32) {
        let fingers = |reach: f32| {
            [
                LogicalPoint::new(centre.x - reach, centre.y),
                LogicalPoint::new(centre.x + reach, centre.y),
            ]
        };

        for (id, at) in (0..).zip(fingers(from)) {
            self.finger(id, at, TouchPhase::Started);
        }
        for step in 1..=SLIDE_STEPS {
            let share = f32::from(step) / f32::from(SLIDE_STEPS);

            for (id, at) in (0..).zip(fingers(from + (to - from) * share)) {
                self.finger(id, at, TouchPhase::Moved);
            }
        }
        for (id, at) in (0..).zip(fingers(to)) {
            self.finger(id, at, TouchPhase::Ended);
        }
        self.wait(Duration::from_millis(400));
    }

    fn show_keyboard(&self, height: f32) {
        self.place_keyboard(height);
        self.wait(Duration::from_millis(700));
    }

    fn place_keyboard(&self, height: f32) {
        let width = self.size.width as f32;
        let top = self.size.height as f32 - height;
        let origin = slint::LogicalPosition::new(0.0, top);

        self.ui.window().set_virtual_keyboard(
            origin,
            slint::LogicalSize::new(width, self.keyboard()),
            InternalToken,
        );
    }

    fn hidden_fields(&self, place: &str) -> Vec<String> {
        let fields = every_item(&self.ui).into_iter().filter(|item| {
            item.downcast::<TextInput>().is_some_and(|input| {
                let input = input.as_pin_ref();

                input.enabled() && !input.read_only()
            }) && placed(item).size.width > 20.0
                && item.is_visible()
        });
        let mut hidden = Vec::new();

        for (index, field) in fields.enumerate() {
            self.fields.set(self.fields.get() + 1);
            WindowInner::from_pub(self.ui.window()).set_focus_item(
                &field,
                true,
                FocusReason::PointerClick,
            );
            self.show_keyboard(self.keyboard());

            let rect = placed(&field);
            let seen = shown(&field);
            let top = self.size.height as f32 - self.keyboard();
            let enough = rect.size.height.min(LINE);

            if seen.is_empty() || seen.max_y() > top || seen.size.height < enough {
                self.take("keyboard", &format!("{place}-{index}"));
                hidden.push(format!("{place} {index}: {rect:?} shows {seen:?}"));
            }
            self.show_keyboard(0.0);
        }

        hidden
    }

    fn page_flick(&self) -> ItemRc {
        self.flickables()
            .max_by(|a, b| shown(a).area().total_cmp(&shown(b).area()))
            .unwrap()
    }

    fn picture_width(&self) -> f32 {
        let flick = self.page_flick();
        let flick = flick.downcast::<Flickable>().unwrap();

        flick.as_pin_ref().content_width().get()
    }

    fn moved_aside(&self) -> bool {
        scroll_of(&self.page_flick()).0 < -40.0
    }

    fn back(&self) {
        self.ui.global::<Form>().invoke_back();
        self.settle();
    }

    fn press(&self, key: impl Into<slint::SharedString>) -> bool {
        let text: slint::SharedString = key.into();
        let window = self.ui.window();

        let taken = [
            WindowEvent::KeyPressed { text: text.clone() },
            WindowEvent::KeyReleased { text },
        ]
        .map(|event| {
            matches!(
                window.dispatch_event_with_result(event),
                Ok(WindowEventDispatchResult::Accepted)
            )
        });

        self.wait(Duration::from_millis(400));

        taken.contains(&true)
    }

    fn go_to_the_beginning(&self) -> bool {
        if !cfg!(target_os = "macos") {
            return self.press(Key::Home);
        }

        let window = self.ui.window();
        let text = slint::SharedString::from(Key::Control);

        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });

        let taken = self.press(Key::LeftArrow);

        window.dispatch_event(WindowEvent::KeyReleased { text });

        taken
    }

    fn press_back(&self) -> bool {
        let taken = self.press(Key::Back);

        assert!(!self.shows_the_ring(), "Back counted as a keyboard");

        taken
    }

    fn shows_the_ring(&self) -> bool {
        self.ui.global::<FocusState>().get_visible()
    }

    fn write_in(&self, field: &str) {
        self.tap(self.words(field).unwrap().center());

        assert!(self.writes(), "{field}");
    }

    fn writes(&self) -> bool {
        every_item(&self.ui).iter().any(|item| {
            item.downcast::<TextInput>()
                .is_some_and(|input| input.as_pin_ref().has_focus())
        })
    }

    fn labelled_field(&self, name: &str) -> Option<ItemRc> {
        every_item(&self.ui).into_iter().find(|item| {
            item.downcast::<TextInput>().is_some() && item.is_visible() && field_label(item) == name
        })
    }

    fn written_field(&self) -> Option<ItemRc> {
        every_item(&self.ui).into_iter().find(|item| {
            item.downcast::<TextInput>()
                .is_some_and(|input| input.as_pin_ref().has_focus())
        })
    }

    fn return_leads_to(&self, field: &str) {
        assert!(self.press(Key::Return));

        let written = self.written_field().unwrap();
        let whole = placed(&written);
        let seen = shown(&written);

        assert_eq!(field_label(&written), field);
        assert!(
            seen.size.height > whole.size.height - 1.0,
            "{field}: {whole:?} shows {seen:?}"
        );
        assert!(seen.max_y() <= self.size.height as f32 - self.keyboard());
    }

    fn follows_a_long_search(&self, place: &str) {
        let room = shown(&self.written_field().unwrap());

        assert!(self.press("The Lanterns That Keep the Whole Harbour Awake All Night"));

        let written = self.written_field().unwrap();
        let end = placed(&written);

        assert!(
            end.size.width > room.size.width,
            "{place}: {end:?} in {room:?}"
        );
        assert!(
            (end.max_x() - room.max_x()).abs() < 1.0,
            "{place}: {end:?} in {room:?}"
        );
        assert!((shown(&written).size.width - room.size.width).abs() < 1.0);

        self.take("long-search", place);

        assert!(self.go_to_the_beginning());

        let beginning = placed(&self.written_field().unwrap());

        assert!(
            (beginning.min_x() - room.min_x()).abs() < 1.0,
            "{place}: {beginning:?} in {room:?}"
        );
    }

    fn words(&self, words: &str) -> Option<LogicalRect> {
        every_item(&self.ui)
            .iter()
            .find(|item| label(item) == words)
            .map(placed)
    }

    fn named(&self, name: &str) -> Option<LogicalRect> {
        clickables(&every_item(&self.ui))
            .into_iter()
            .find(|clickable| label(&clickable.control) == name)
            .map(|clickable| clickable.rect)
    }

    fn grip(&self) -> LogicalPoint {
        let close = self.named("Close").unwrap().center();

        LogicalPoint::new(self.size.width as f32 / 2.0, close.y)
    }

    fn offered(&self) -> Vec<String> {
        clickables(&every_item(&self.ui))
            .iter()
            .map(|clickable| label(&clickable.control))
            .collect()
    }

    fn tap_named(&self, name: &str) -> bool {
        let Some(rect) = self.named(name) else {
            return false;
        };

        self.tap(rect.center());
        true
    }

    fn show_places(&self, shown: bool) {
        self.ui.global::<NavState>().set_more_open(shown);
        self.wait(Duration::from_millis(600));
    }

    fn reach(&self, place: &str) -> bool {
        let other_name = match place {
            "Home" => "Now",
            "Music" => "Listen",
            _ => place,
        };

        if self.tap_named(place) || self.tap_named(other_name) {
            return true;
        }

        self.drag(LogicalPoint::new(300.0, 70.0), -220.0, 0.0);
        if self.tap_named(place) {
            return true;
        }

        self.show_places(true);
        if self.tap_named(place) || self.pull_to_a_place(place) {
            return true;
        }

        self.show_places(false);
        self.tap_named("Read") && self.tap_named(place)
    }

    fn pull_to_a_place(&self, place: &str) -> bool {
        let (width, height) = (self.size.width as f32, self.size.height as f32);

        PULLS_IN_A_LOW_SHEET.into_iter().any(|share| {
            let from = LogicalPoint::new(width * 0.5, height * (0.4 - share * 0.5));

            self.drag(from, 0.0, height * share);
            self.show_places(true);
            self.tap_named(place)
        })
    }

    fn whole_places(&self) -> Vec<(String, LogicalRect)> {
        clickables(&every_item(&self.ui))
            .into_iter()
            .filter(|place| place.rect.height() > placed(&place.item).height() - 1.0)
            .map(|place| (label(&place.control), place.rect))
            .collect()
    }

    fn hidden_places(&self) -> Vec<&'static str> {
        let places = self.whole_places();

        IN_EVERY_LIST
            .into_iter()
            .filter(|name| !places.iter().any(|(place, _)| place == name))
            .collect()
    }

    fn pull_the_sheet(&self, share: f32) {
        let (width, height) = (self.size.width as f32, self.size.height as f32);

        let from = LogicalPoint::new(width * 0.5, height * (0.65 - share * 0.5));

        self.drag(from, 0.0, height * share);
        self.wait(TURN);
    }

    fn hidden_actions(&self) -> Vec<String> {
        clickables(&every_item(&self.ui))
            .iter()
            .filter(|button| button.rect.height() < placed(&button.item).height() - 1.0)
            .map(|button| label(&button.control))
            .filter(|name| name == "Details" || name.starts_with("Resume"))
            .collect()
    }

    fn sign_of_a_missing_picture(&self) -> Option<LogicalRect> {
        let middle = self.size.width as f32 / 2.0;
        let bar = self.size.height as f32 - BAR;

        every_item(&self.ui)
            .iter()
            .filter(|item| item.downcast::<ImageItem>().is_some() && item.is_visible())
            .map(placed)
            .find(|sign| {
                SIGN.contains(&sign.width())
                    && (sign.center().x - middle).abs() < 1.0
                    && sign.center().y < bar
            })
    }

    fn written(&self, words: &str) -> Option<LogicalRect> {
        every_item(&self.ui)
            .iter()
            .filter(|item| is_a_text(item) && item.is_visible())
            .find(|item| label(item) == words)
            .map(placed)
    }

    fn cut_words(&self) -> Vec<String> {
        let adapter = WindowInner::from_pub(self.ui.window()).window_adapter();
        let items = every_item(&self.ui);
        let buttons: BTreeSet<_> = clickables(&items)
            .iter()
            .filter(|button| button.rect.height() <= TALLEST_PLACE)
            .map(|button| label(&button.control))
            .collect();

        items
            .iter()
            .filter(|item| is_a_text(item))
            .filter(|word| {
                let name = label(word);

                !shown(word).is_empty()
                    && (buttons.contains(&name) || name.starts_with(LINE_OF_A_CARD))
            })
            .filter(|word| {
                let whole = word
                    .borrow()
                    .as_ref()
                    .layout_info(Orientation::Horizontal, -1.0, &adapter, word)
                    .preferred;

                whole > placed(word).width() + 1.0
            })
            .map(label)
            .collect()
    }

    fn choices(&self) -> Vec<Choice> {
        let highest = if self.lies() { TOP_BAR } else { STATUS_BAR };
        let lowest = self.size.height as f32 - BAR;
        let says = |item: &ItemRc, what| {
            item.accessible_string_property(what)
                .is_some_and(|answer| answer == "true")
        };

        clickables(&every_item(&self.ui))
            .iter()
            .filter(|choice| (highest..lowest).contains(&choice.rect.center().y))
            .filter(|choice| says(&choice.control, AccessibleStringProperty::ItemSelectable))
            .map(|choice| Choice {
                name: label(&choice.control),
                at: choice.rect.center(),
                chosen: says(&choice.control, AccessibleStringProperty::ItemSelected),
            })
            .collect()
    }

    fn cards(&self) -> Vec<Card> {
        clickables(&every_item(&self.ui))
            .into_iter()
            .map(|clickable| Card {
                name: label(&clickable.control),
                at: clickable.rect.center(),
                size: clickable.rect.size,
            })
            .filter(|card| {
                card.size.width >= SMALLEST_CARD
                    && card.size.height >= SMALLEST_CARD
                    && card.at.y < self.size.height as f32 - BAR
            })
            .collect()
    }

    fn numbered_cards(&self) -> Vec<Numbered> {
        let covered = self.ui.global::<ShellLayout>().get_page_top();

        clickables(&every_item(&self.ui))
            .into_iter()
            .map(|card| (label(&card.control), placed(&card.item)))
            .filter(|(name, _)| name.starts_with(NUMBERED))
            .map(|(name, place)| Numbered {
                name,
                left: place.origin.x,
                from_the_top: (place.origin.y - covered) / place.size.height,
            })
            .collect()
    }

    fn pull_to_a_title(&self, pulls: usize) -> Numbered {
        let (width, height) = (self.size.width as f32, self.size.height as f32);

        let low = LogicalPoint::new(width * 0.5, height * 0.75);

        for _ in 1..pulls {
            self.drag(low, 0.0, height * UNEVEN_PULL);
        }

        (0..MOST_PULLS)
            .find_map(|_| {
                self.drag(low, 0.0, height * UNEVEN_PULL);
                self.wait(TURN);
                self.numbered_cards()
                    .into_iter()
                    .filter(Numbered::at_the_top)
                    .min_by(|a, b| {
                        let apart = |card: &Numbered| card.from_the_top.abs();

                        apart(a)
                            .total_cmp(&apart(b))
                            .then(a.left.total_cmp(&b.left))
                    })
            })
            .expect("a title at the top")
    }

    fn flickables(&self) -> impl Iterator<Item = ItemRc> {
        every_item(&self.ui).into_iter().filter(|item| {
            item.downcast::<Flickable>()
                .is_some_and(|flick| flick.as_pin_ref().interactive())
                && !shown(item).is_empty()
        })
    }

    fn page_scroller(&self) -> Option<ItemRc> {
        self.flickables()
            .filter(|item| {
                let flick = item.downcast::<Flickable>().unwrap();
                let rect = shown(item);

                flick.as_pin_ref().content_height().get() > placed(item).size.height + 40.0
                    && rect.size.height > self.size.height as f32 * 0.4
            })
            .max_by(|a, b| shown(a).area().total_cmp(&shown(b).area()))
    }

    fn shelf_card(&self) -> Option<Card> {
        let lowest = self.size.height as f32 - 120.0;
        let widest = self.size.width as f32 * 0.7;
        let cards = self.cards();

        cards
            .iter()
            .find(|card| {
                card.size.height > TALLEST_BUTTON
                    && card.size.width < widest
                    && card.at.y < lowest
                    && cards.iter().any(|next| {
                        next.at.x > card.at.x + card.size.width * 0.8
                            && (next.at.y - card.at.y).abs() < 1.0
                            && !next.name.is_empty()
                    })
            })
            .cloned()
    }

    fn pull_to_a_shelf(&self) -> Option<Card> {
        let (width, height) = (self.size.width as f32, self.size.height as f32);

        let start = LogicalPoint::new(width * 0.51, height * 0.66);

        for _ in 0..PULLS_TO_A_SHELF {
            if let Some(card) = self.shelf_card() {
                return Some(card);
            }
            self.drag(start, 0.0, -180.0);
        }

        self.shelf_card()
    }

    fn place_of(&self, name: &str, near: LogicalPoint) -> Option<LogicalPoint> {
        every_item(&self.ui)
            .iter()
            .filter(|item| label(item) == name)
            .map(|item| placed(item).center())
            .min_by(|a, b| (*a - near).length().total_cmp(&(*b - near).length()))
    }

    fn take(&self, style: &str, name: &str) {
        let Some(folder) = std::env::var_os("AKARU_SHEETS").map(PathBuf::from) else {
            return;
        };
        let folder = folder.join(format!("walk-{style}-{}", self.size.width));

        std::fs::create_dir_all(&folder).unwrap();
        save(&folder.join(format!("{name}.png")), &self.pump, self.size).unwrap();
    }
}

fn is_a_text(item: &ItemRc) -> bool {
    item.downcast::<ComplexText>().is_some() || item.downcast::<SimpleText>().is_some()
}

fn page() -> MangaImage {
    let pixels = slint::SharedPixelBuffer::<Rgb8Pixel>::new(720, 1080);

    MangaImage {
        artwork: slint::Image::from_rgb8(pixels),
        loaded: true,
        width_ratio: 720.0 / 1080.0,
        strip_height: 1.5,
        ..Default::default()
    }
}

struct Choice {
    name: String,
    at: LogicalPoint,
    chosen: bool,
}

#[derive(Clone)]
struct Card {
    name: String,
    at: LogicalPoint,
    size: LogicalSize,
}

struct Numbered {
    name: String,
    left: f32,
    from_the_top: f32,
}

impl Numbered {
    fn at_the_top(&self) -> bool {
        self.from_the_top.abs() < AT_THE_TOP
    }

    fn beside(&self, other: &Self) -> bool {
        (self.from_the_top - other.from_the_top).abs() < 0.01
    }
}

fn scroll_of(item: &ItemRc) -> (f32, f32) {
    let flick = item.downcast::<Flickable>().unwrap();
    let flick = flick.as_pin_ref();

    (flick.content_x().get(), flick.content_y().get())
}

fn room_below(item: &ItemRc) -> f32 {
    let flick = item.downcast::<Flickable>().unwrap();

    flick.as_pin_ref().content_height().get() - placed(item).size.height - 1.0
}

fn pages() -> [(Page, PageKind); 14] {
    [
        (Page::Home, PageKind::Home),
        (Page::Libraries, PageKind::Libraries),
        (Page::library("all"), PageKind::Library),
        (Page::Discover, PageKind::Discover),
        (Page::title(synthetic_key("1")), PageKind::Title),
        (Page::Schedule, PageKind::Schedule),
        (Page::MyLists(Default::default()), PageKind::MyLists),
        (Page::Manga, PageKind::Manga),
        (Page::Novels, PageKind::Novels),
        (Page::Books, PageKind::Books),
        (Page::Music, PageKind::Music),
        (Page::Downloads(Default::default()), PageKind::Downloads),
        (Page::Stats, PageKind::Stats),
        (
            Page::Settings(akaru_app::SettingsTab::App),
            PageKind::Settings,
        ),
    ]
}

fn each_page_scrolls(size: PhysicalSize) {
    let walk = Walk::new(size);
    let middle = size.width as f32 / 2.0;
    let mut stuck = Vec::new();
    let mut scrolled = 0;

    walk.settle();
    for style in walk.looks() {
        walk.wear(style);

        for (page, kind) in pages() {
            walk.open(page, kind);
            walk.take(style.key, &format!("{kind:?}-top"));

            let Some(scroller) = walk.page_scroller() else {
                continue;
            };

            if scroll_of(&scroller).1 < 0.0 {
                for down in [0.38, 0.5, 0.62, 0.7] {
                    let start = LogicalPoint::new(middle, size.height as f32 * down);

                    walk.drag(start, 0.0, 240.0);
                }
            }

            let before = scroll_of(&scroller).1;
            let hidden = room_below(&scroller);

            for down in [0.62, 0.5, 0.38] {
                let start = LogicalPoint::new(middle, size.height as f32 * down);

                walk.drag(start, 0.0, -160.0);
            }

            let after = scroll_of(&scroller).1;
            let visit = walk.ui.get_page_visit();

            walk.take(style.key, &format!("{kind:?}"));
            for down in [0.38, 0.5, 0.62] {
                if scroll_of(&scroller).1 < -1.0 {
                    let start = LogicalPoint::new(middle, size.height as f32 * down);

                    walk.drag(start, 0.0, 160.0);
                }
            }

            let moved = before - after;
            let returned = scroll_of(&scroller).1 - after;

            if walk.ui.get_page() != kind {
                stuck.push(format!("{} {kind:?} opened something", style.key));
            } else if moved < hidden.min(100.0) {
                stuck.push(format!("{} {kind:?} moved {moved}", style.key));
            } else if returned < moved.min(100.0) - 1.0 || walk.ui.get_page_visit() != visit {
                stuck.push(format!("{} {kind:?} came back {returned}", style.key));
            } else {
                scrolled += 1;
            }
        }
    }

    assert!(stuck.is_empty(), "{stuck:#?}");
    assert!(scrolled > 0);
}

#[test]
fn a_finger_scrolls_every_page_of_every_phone_style() {
    if runs_alone("a_finger_scrolls_every_page_of_every_phone_style") {
        each_page_scrolls(PHONE);
    }
}

#[test]
fn a_finger_scrolls_every_page_of_an_upright_tablet() {
    if runs_alone("a_finger_scrolls_every_page_of_an_upright_tablet") {
        each_page_scrolls(TABLET);
    }
}

#[test]
fn a_finger_scrolls_every_page_of_a_laid_tablet() {
    if runs_alone("a_finger_scrolls_every_page_of_a_laid_tablet") {
        each_page_scrolls(LAID_TABLET);
    }
}

fn each_page_runs_on(size: PhysicalSize) {
    let walk = Walk::new(size);
    let low = LogicalPoint::new(size.width as f32 / 2.0, size.height as f32 * 0.7);
    let results = query_page("orbit", SearchScope::All);
    let places = pages().into_iter().chain([(results, PageKind::Search)]);
    let mut stopped = Vec::new();
    let mut ran_on = 0;

    walk.settle();
    for (page, kind) in places {
        walk.open(page, kind);

        let Some(scroller) = walk.page_scroller() else {
            continue;
        };
        let before = scroll_of(&scroller).1;
        let room = room_below(&scroller);

        walk.flick(low, -FLICK);
        walk.wait(Duration::from_millis(1500));

        let moved = before - scroll_of(&scroller).1;

        if moved < room.min(FLICK * 1.2) - 1.0 {
            stopped.push(format!("{kind:?} moved {moved} of {room}"));
        } else {
            ran_on += 1;
        }
    }

    assert!(stopped.is_empty(), "{stopped:#?}");
    assert!(ran_on > 6, "{ran_on}");
}

#[test]
fn every_page_of_a_phone_runs_on_after_a_flick() {
    if runs_alone("every_page_of_a_phone_runs_on_after_a_flick") {
        each_page_runs_on(PHONE);
    }
}

#[test]
fn every_page_of_a_tablet_runs_on_after_a_flick() {
    if runs_alone("every_page_of_a_tablet_runs_on_after_a_flick") {
        each_page_runs_on(TABLET);
    }
}

fn only_the_top_is_pulled(size: PhysicalSize) {
    let walk = Walk::new(size);
    let middle = LogicalPoint::new(size.width as f32 / 2.0, size.height as f32 * 0.4);
    let asked = Rc::new(Cell::new(0));

    walk.settle();
    walk.open(Page::library("all"), PageKind::Library);
    walk.ui.on_navigate({
        let asked = asked.clone();
        let refresh = walk.ui.global::<Navigation>().get_refresh().key;

        move |key| asked.set(asked.get() + i32::from(key == refresh))
    });

    let scroller = walk.page_scroller().unwrap();
    let place = || scroll_of(&scroller).1;

    walk.drag(middle, 0.0, -PULL_DOWN);

    let below = place();

    assert!(below < -PULL_DOWN / 2.0, "{below}");
    assert_eq!(asked.get(), 0);

    walk.drag(middle, 0.0, PULL_DOWN * 1.8);

    assert_eq!(place(), 0.0);
    assert_eq!(asked.get(), 0);

    walk.drag(middle, PULL_DOWN / 2.0, PULL_DOWN / 4.0);
    walk.drag(middle, 0.0, PULL_DOWN / 4.0);

    assert_eq!(asked.get(), 0);

    walk.drag(middle, 0.0, PULL_DOWN);

    assert_eq!(place(), 0.0);
    assert_eq!(asked.get(), 1);

    walk.flick(middle, -PULL_DOWN);
    walk.wait(Duration::from_millis(1500));

    assert!(place() < -PULL_DOWN, "{}", place());
    assert_eq!(asked.get(), 1);
}

#[test]
fn a_phone_is_refreshed_only_by_a_pull_that_begins_at_the_top() {
    if runs_alone("a_phone_is_refreshed_only_by_a_pull_that_begins_at_the_top") {
        only_the_top_is_pulled(PHONE);
    }
}

#[test]
fn an_upright_tablet_is_refreshed_only_by_a_pull_that_begins_at_the_top() {
    if runs_alone("an_upright_tablet_is_refreshed_only_by_a_pull_that_begins_at_the_top") {
        only_the_top_is_pulled(TABLET);
    }
}

fn the_edge_scrolls_like_the_rest(size: PhysicalSize) {
    let walk = Walk::new(size);

    walk.settle();
    walk.open(Page::Settings(SettingsTab::Player), PageKind::Settings);

    let scroller = walk.page_scroller().unwrap();
    let edge = LogicalPoint::new(shown(&scroller).max_x() - 6.0, size.height as f32 * 0.6);
    let place = || scroll_of(&scroller).1;
    let before = place();

    walk.tap(edge);

    assert_eq!(place(), before, "a tap at the edge moved the page");

    walk.drag(edge, 0.0, -160.0);

    assert!(before - place() > 100.0, "{before} became {}", place());
}

#[test]
fn a_finger_at_the_edge_scrolls_a_page_of_a_phone_like_anywhere_else() {
    if runs_alone("a_finger_at_the_edge_scrolls_a_page_of_a_phone_like_anywhere_else") {
        the_edge_scrolls_like_the_rest(PHONE);
    }
}

#[test]
fn a_finger_at_the_edge_scrolls_a_page_of_a_tablet_like_anywhere_else() {
    if runs_alone("a_finger_at_the_edge_scrolls_a_page_of_a_tablet_like_anywhere_else") {
        the_edge_scrolls_like_the_rest(TABLET);
    }
}

fn every_control_is_heard(size: PhysicalSize) {
    let walk = Walk::new(size);
    let mut buried = BTreeSet::new();

    walk.settle();
    for style in walk.looks() {
        walk.wear(style);

        for (page, kind) in pages() {
            walk.open(page, kind);
            buried.extend(
                buried_controls(&walk.ui)
                    .into_iter()
                    .map(|(inner, outer)| format!("{kind:?}: {inner} inside {outer}")),
            );
        }
    }

    assert!(buried.is_empty(), "{buried:#?}");
}

#[test]
fn no_control_of_a_phone_hides_another_from_a_screen_reader() {
    if runs_alone("no_control_of_a_phone_hides_another_from_a_screen_reader") {
        every_control_is_heard(PHONE);
    }
}

#[test]
fn no_control_of_a_laid_tablet_hides_another_from_a_screen_reader() {
    if runs_alone("no_control_of_a_laid_tablet_hides_another_from_a_screen_reader") {
        every_control_is_heard(LAID_TABLET);
    }
}

fn every_choice_answers(size: PhysicalSize) {
    let walk = Walk::new(size);
    let middle = LogicalPoint::new(size.width as f32 / 2.0, size.height as f32 * 0.6);
    let mut silent = Vec::new();
    let mut answered = Vec::new();

    walk.settle();
    for (page, kind) in pages() {
        let mut tried = Vec::new();

        walk.open(page.clone(), kind);
        for _ in 0..SCREENS {
            while let Some(Choice { name, at, .. }) = walk
                .choices()
                .into_iter()
                .find(|choice| !choice.chosen && !tried.contains(&choice.name))
            {
                walk.tap(at);
                walk.settle();

                if walk
                    .choices()
                    .iter()
                    .any(|choice| choice.chosen && choice.name == name)
                {
                    answered.push(format!("{kind:?}: {name}"));
                } else {
                    silent.push(format!("{kind:?}: {name}"));
                }
                if walk.ui.get_page() != kind {
                    walk.open(page.clone(), kind);
                }
                tried.push(name);
            }

            walk.drag(middle, 0.0, -360.0);
            walk.settle();
        }
        walk.take("choices", &format!("{kind:?}"));
    }

    assert!(silent.is_empty(), "{silent:#?} beside {answered:#?}");
    assert!(answered.len() >= FEWEST_CHOICES, "{answered:#?}");
}

#[test]
fn every_choice_on_a_phone_answers_a_tap() {
    if runs_alone("every_choice_on_a_phone_answers_a_tap") {
        every_choice_answers(PHONE);
    }
}

#[test]
fn every_choice_on_a_tablet_answers_a_tap() {
    if runs_alone("every_choice_on_a_tablet_answers_a_tap") {
        every_choice_answers(TABLET);
    }
}

#[test]
fn every_choice_on_a_laid_tablet_answers_a_tap() {
    if runs_alone("every_choice_on_a_laid_tablet_answers_a_tap") {
        every_choice_answers(LAID_TABLET);
    }
}

fn every_place_opens(size: PhysicalSize) {
    let walk = Walk::new(size);
    let mut missing = Vec::new();

    walk.settle();
    for style in walk.looks() {
        walk.wear(style);
        walk.go_home();

        let navigation = walk.ui.global::<Navigation>();
        let refresh = navigation.get_refresh().key;

        let places: Vec<_> = navigation
            .get_places()
            .iter()
            .chain(navigation.get_others().iter())
            .filter(|place| !place.hidden && place.key != refresh)
            .collect();

        assert!(places.len() > 5, "{}: {}", style.key, places.len());

        for place in places {
            walk.go_home();

            if !walk.reach(&place.label) {
                missing.push(format!(
                    "{}: no {} in {:?}",
                    style.key,
                    place.label,
                    walk.offered()
                ));
            } else if walk.ui.global::<Navigation>().get_current() != place.key {
                missing.push(format!("{}: {} does nothing", style.key, place.label));
            }

            walk.show_places(false);
        }
    }

    assert!(missing.is_empty(), "{missing:#?}");
}

#[test]
fn every_place_opens_with_a_finger() {
    if runs_alone("every_place_opens_with_a_finger") {
        every_place_opens(PHONE);
    }
}

#[test]
fn every_place_opens_with_a_finger_on_a_laid_tablet() {
    if runs_alone("every_place_opens_with_a_finger_on_a_laid_tablet") {
        every_place_opens(LAID_TABLET);
    }
}

#[test]
fn every_place_opens_with_a_finger_in_the_smallest_window() {
    if runs_alone("every_place_opens_with_a_finger_in_the_smallest_window") {
        every_place_opens(SMALLEST_WINDOW);
    }
}

#[test]
fn every_place_opens_with_a_finger_in_half_a_phone() {
    if runs_alone("every_place_opens_with_a_finger_in_half_a_phone") {
        every_place_opens(HALF_A_PHONE);
    }
}

#[test]
fn every_place_opens_with_a_finger_in_a_third_of_a_phone() {
    if runs_alone("every_place_opens_with_a_finger_in_a_third_of_a_phone") {
        every_place_opens(THIRD_OF_A_PHONE);
    }
}

#[test]
fn a_low_window_cuts_no_button() {
    if !runs_alone("a_low_window_cuts_no_button") {
        return;
    }

    let mut walk = Walk::new(SMALLEST_WINDOW);
    let mut faults = Vec::new();

    walk.settle();
    for size in [SMALLEST_WINDOW, HALF_A_PHONE, THIRD_OF_A_PHONE] {
        walk.turn(size);
        for style in walk.looks() {
            let at = |what: String| format!("{} {}: {what}", style.key, size.height);

            walk.wear(style);
            walk.go_home();
            walk.take(style.key, &format!("home-{}", size.height));
            faults.extend(
                walk.hidden_actions()
                    .into_iter()
                    .chain(walk.cut_words())
                    .map(at),
            );

            walk.show_places(true);
            walk.take(style.key, &format!("places-{}", size.height));
            faults.extend(walk.cut_words().into_iter().map(at));

            if size != THIRD_OF_A_PHONE && style.key != FULL_PICTURE_LOOK {
                faults.extend(
                    walk.hidden_places()
                        .into_iter()
                        .map(|place| at(format!("no {place}"))),
                );
            }
            walk.show_places(false);
        }
    }

    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn the_sign_of_a_missing_picture_stands_clear_of_the_words() {
    if !runs_alone("the_sign_of_a_missing_picture_stands_clear_of_the_words") {
        return;
    }

    let mut walk = Walk::new(PHONE);
    let mut signs = 0;

    walk.settle();

    for size in [
        PHONE,
        SMALL_PHONE,
        TURNED,
        SMALLEST_WINDOW,
        HALF_A_PHONE,
        THIRD_OF_A_PHONE,
    ] {
        walk.turn(size);

        for style in walk.looks() {
            walk.wear(style);

            for (page, kind, title) in [
                (Page::Home, PageKind::Home, "Glass Harbor"),
                (
                    Page::title(synthetic_key("1")),
                    PageKind::Title,
                    "Orbit of Ash",
                ),
            ] {
                walk.open(page, kind);
                walk.take("sign", &format!("{}-{}-{kind:?}", style.key, size.height));

                let Some((sign, words)) = walk.sign_of_a_missing_picture().zip(walk.written(title))
                else {
                    continue;
                };

                signs += 1;

                assert!(
                    sign.intersection(&words).is_none(),
                    "{} {kind:?} at {size:?}: {sign:?} lies on {words:?}",
                    style.key
                );
            }
        }
    }

    assert!(signs > 10, "{signs}");
}

#[test]
fn a_third_of_a_phone_keeps_the_large_words_below_the_clock() {
    if !runs_alone("a_third_of_a_phone_keeps_the_large_words_below_the_clock") {
        return;
    }

    let walk = Walk::new(THIRD_OF_A_PHONE);
    let clock = edges(THIRD_OF_A_PHONE).top;

    walk.settle();
    walk.wear_named(LARGE_WORDS_LOOK);
    walk.show_places(true);
    walk.take("listed", "places-290");

    for word in LARGE_WORDS {
        let rect = walk
            .named(word)
            .unwrap_or_else(|| panic!("{word} is missing"));

        assert!(
            rect.min_y() >= clock && rect.height() >= 37.0,
            "{word}: {rect:?}"
        );
    }
}

#[test]
fn a_tap_beside_the_words_closes_a_low_list() {
    if !runs_alone("a_tap_beside_the_words_closes_a_low_list") {
        return;
    }

    let walk = Walk::new(THIRD_OF_A_PHONE);

    walk.settle();
    walk.wear_named(LARGE_WORDS_LOOK);
    walk.show_places(true);

    let beside = LogicalPoint::new(
        THIRD_OF_A_PHONE.width as f32 - 60.0,
        walk.named("Settings").unwrap().center().y,
    );

    walk.tap(beside);

    assert!(!walk.ui.global::<NavState>().get_more_open());
    assert_eq!(walk.ui.get_page(), PageKind::Home);
}

#[test]
fn the_words_of_a_bar_stand_apart_on_a_small_phone() {
    if !runs_alone("the_words_of_a_bar_stand_apart_on_a_small_phone") {
        return;
    }

    let walk = Walk::new(SMALL_PHONE);

    walk.settle();
    walk.wear_named("cinema");
    walk.open(Page::title(synthetic_key("1")), PageKind::Title);
    walk.take("words", "title-640");

    let words = WORDS_OF_A_BAR.map(|name| {
        walk.named(name)
            .unwrap_or_else(|| panic!("{name} is missing"))
    });

    for (left, right) in words.iter().zip(&words[1..]) {
        assert!(
            right.min_x() - left.max_x() + 2.0 * BESIDE_A_WORD > 7.0,
            "{left:?} and {right:?}"
        );
    }
}

fn cards_open_and_hold(size: PhysicalSize) {
    let walk = Walk::new(size);
    let menu = || walk.ui.global::<TitleMenu>().get_open();
    let titles = || {
        walk.cards()
            .into_iter()
            .filter(|card| card.name != "Home menu")
    };
    let mut missing = Vec::new();

    walk.settle();
    for style in walk.looks() {
        walk.wear(style);

        for (page, kind) in [
            (Page::Home, PageKind::Home),
            (Page::library("all"), PageKind::Library),
        ] {
            let here = format!("{} {kind:?}", style.key);
            let mut held = false;

            walk.open(page.clone(), kind);
            for card in titles() {
                walk.hold(card.at, Duration::from_millis(650));
                walk.wait(Duration::from_millis(400));

                if walk.ui.get_page() != kind {
                    missing.push(format!("{here}: holding opens {}", card.name));
                    walk.open(page.clone(), kind);
                }
                if menu() {
                    held = true;
                    break;
                }
            }

            walk.take(style.key, &format!("held-{kind:?}"));
            if !held {
                missing.push(format!("{here}: no menu"));
            }
            walk.ui.global::<TitleMenu>().set_open(false);
            walk.wait(Duration::from_millis(400));

            let pulled = walk
                .cards()
                .into_iter()
                .filter(|card| card.size.height > TALLEST_BUTTON)
                .find(|card| {
                    walk.drag(card.at, 0.0, PULL);
                    walk.drag(card.at, PULL, 0.0);
                    walk.ui.get_page() != kind
                });

            if let Some(card) = pulled {
                missing.push(format!("{here}: a pull opens {}", card.name));
                walk.open(page.clone(), kind);
            }

            let failure = || walk.ui.global::<PlaybackFailure>().get_visible();
            let opened = titles().any(|card| {
                walk.tap(card.at);
                walk.ui.get_page() != kind || failure()
            });

            if !opened {
                missing.push(format!("{here}: a tap opens nothing"));
                continue;
            }

            if failure() {
                walk.ui.global::<PlaybackFailure>().invoke_dismiss();
                walk.wait(Duration::from_millis(400));
                continue;
            }

            walk.back();
            if walk.ui.get_page() != kind {
                missing.push(format!("{here}: back is lost"));
            }
        }
    }

    assert!(missing.is_empty(), "{missing:#?}");
}

#[test]
fn a_card_opens_with_a_tap_and_shows_its_menu_when_held() {
    if runs_alone("a_card_opens_with_a_tap_and_shows_its_menu_when_held") {
        cards_open_and_hold(PHONE);
    }
}

#[test]
fn a_card_opens_and_shows_its_menu_on_a_laid_tablet() {
    if runs_alone("a_card_opens_and_shows_its_menu_on_a_laid_tablet") {
        cards_open_and_hold(LAID_TABLET);
    }
}

fn shelves_follow(size: PhysicalSize) {
    let walk = Walk::new(size);
    let mut missing = Vec::new();
    let mut bare = Vec::new();

    walk.settle();
    for style in walk.looks() {
        walk.wear(style);
        walk.open(Page::Home, PageKind::Home);

        let Some(card) = walk.pull_to_a_shelf() else {
            bare.push(style.key);
            continue;
        };
        let before = walk.place_of(&card.name, card.at).unwrap();
        let finger = walk.pull_and_hold(card.at, -120.0, 6.0);

        let expected = LogicalPoint::new(before.x - 120.0, before.y);
        let after = walk.place_of(&card.name, expected).unwrap();

        walk.take(style.key, "shelf");
        walk.let_go(finger);

        if before.x - after.x < 60.0 {
            missing.push(format!(
                "{}: {} went {}",
                style.key,
                card.name,
                before.x - after.x
            ));
        }
        if (after.y - before.y).abs() > 1.0 {
            missing.push(format!("{}: the page moved too", style.key));
        }
        if walk.ui.get_page() != PageKind::Home {
            missing.push(format!("{}: a card opened", style.key));
        }
    }

    assert!(missing.is_empty(), "{missing:#?}");
    assert!(bare.len() < 3, "{bare:?}");
}

#[test]
fn a_shelf_follows_the_finger_and_leaves_the_page_where_it_is() {
    if runs_alone("a_shelf_follows_the_finger_and_leaves_the_page_where_it_is") {
        shelves_follow(PHONE);
    }
}

#[test]
fn a_shelf_moves_with_the_first_steps_of_a_finger() {
    if !runs_alone("a_shelf_moves_with_the_first_steps_of_a_finger") {
        return;
    }

    let walk = Walk::new(PHONE);

    walk.settle();

    let card = walk.pull_to_a_shelf().unwrap();
    let aside = |x: f32| LogicalPoint::new(card.at.x - x, card.at.y);

    let place = |x: f32| walk.place_of(&card.name, aside(x)).unwrap().x;
    let before = place(0.0);

    walk.touch(card.at, TouchPhase::Started);
    for step in 1..=FIRST_STEPS {
        walk.touch(aside(STEP * f32::from(step)), TouchPhase::Moved);
    }

    let pulled = STEP * f32::from(FIRST_STEPS);
    let after = place(pulled);

    assert!(before - after > STEP, "from {before} to {after}");

    walk.touch(aside(pulled), TouchPhase::Ended);
    walk.wait(Duration::from_millis(400));

    assert!(before - place(pulled) > STEP);
    assert_eq!(walk.ui.get_page(), PageKind::Home);
}

#[test]
fn a_shelf_follows_the_finger_on_a_laid_tablet() {
    if runs_alone("a_shelf_follows_the_finger_on_a_laid_tablet") {
        shelves_follow(LAID_TABLET);
    }
}

#[test]
fn leaving_the_app_pauses_the_video_and_coming_back_does_not_start_it() {
    let (_pump, ui, _context) = super::window(PHONE);
    let video = ui.global::<VideoData>();
    let presses = Rc::new(Cell::new(0));
    let counted = presses.clone();

    form::connect(&ui, true);
    video.on_pause(move || counted.set(counted.get() + 1));
    video.set_paused(false);

    form::show_seen(&ui, false);

    assert_eq!(presses.get(), 1);

    video.set_paused(true);
    form::show_seen(&ui, true);

    assert_eq!(presses.get(), 1);
}

#[test]
fn a_time_finds_its_width_after_the_window_was_lost() {
    if !runs_alone("a_time_finds_its_width_after_the_window_was_lost") {
        return;
    }

    let walk = Walk::new(PHONE);
    let video = walk.ui.global::<VideoData>();
    let width = |time: &str| walk.words(time).unwrap().width();

    walk.settle();
    video.set_can_seek(true);
    video.set_time_elapsed("9:59".into());
    walk.ui.set_page(PageKind::Player);
    walk.wait(Duration::from_millis(900));

    let short = width("9:59");
    let scale_factor = walk.ui.window().scale_factor();

    lose_the_window(&walk.ui);
    form::measure_texts_again(&walk.ui);
    video.set_time_elapsed("1:02:03".into());
    walk.wait(Duration::from_millis(200));

    assert!(width("1:02:03") > short);
    assert_eq!(walk.ui.window().scale_factor(), scale_factor);
}

#[test]
fn a_long_message_wraps_in_the_reader_of_a_small_phone() {
    if !runs_alone("a_long_message_wraps_in_the_reader_of_a_small_phone") {
        return;
    }

    let walk = Walk::new(SMALL_PHONE);
    let reader = walk.ui.global::<MangaReaderData>();

    let plate = |message: &str| {
        reader.set_status(message.into());
        walk.wait(Duration::from_millis(600));
        walk.words(message).unwrap()
    };

    walk.settle();
    walk.ui.set_page(PageKind::MangaReader);

    let short = plate("Loading chapter…");
    let long = plate("Couldn’t open the file. Check that its drive is connected.");

    assert!(long.height() > short.height());
    assert!(long.min_x() > 0.0 && long.max_x() < SMALL_PHONE.width as f32);
}

#[test]
fn two_fingers_enlarge_a_manga_page_and_one_finger_moves_it() {
    if !runs_alone("two_fingers_enlarge_a_manga_page_and_one_finger_moves_it") {
        return;
    }

    let walk = Walk::new(PHONE);
    let middle = LogicalPoint::new(195.0, 420.0);
    let reader = walk.ui.global::<MangaReaderData>();
    let turns = Rc::new(Cell::new(0));
    let counted = turns.clone();

    walk.settle();
    reader.set_pages(ModelRc::new(VecModel::from(vec![page()])));
    reader.set_spread(ModelRc::new(VecModel::from(vec![page()])));
    reader.set_page_count(3);
    reader.set_mode(1);
    reader.set_zoom(1.0);
    reader.on_turn(move |_| counted.set(counted.get() + 1));
    walk.ui.set_page(PageKind::MangaReader);
    walk.wait(Duration::from_millis(900));

    let width = || walk.picture_width();
    let before = width();

    walk.pinch(middle, 60.0, 120.0);

    assert!(width() > before * 1.7, "{} from {before}", width());

    walk.drag(middle, -120.0, 0.0);

    assert_eq!(turns.get(), 0);
    assert!(walk.moved_aside());

    walk.pinch(middle, 160.0, 40.0);

    assert!((width() - before).abs() < 2.0, "{} from {before}", width());

    walk.drag(middle, -120.0, 0.0);

    assert_eq!(turns.get(), 1);

    reader.set_strip_length(1.5);
    reader.set_mode(0);
    walk.wait(Duration::from_millis(400));
    walk.pinch(middle, 60.0, 120.0);

    assert!(width() > before * 1.7, "{} from {before}", width());

    walk.drag(middle, -120.0, 0.0);

    assert!(walk.moved_aside());
}

fn the_keyboard_covers_no_field(size: PhysicalSize) {
    let walk = Walk::new(size);
    let mut hidden = Vec::new();

    walk.settle();
    for (page, kind) in pages() {
        walk.open(page, kind);
        hidden.extend(walk.hidden_fields(&format!("{kind:?}")));
    }

    walk.open(Page::MyLists(Default::default()), PageKind::MyLists);
    walk.ui.global::<MyListsData>().set_editing(true);
    walk.wait(Duration::from_millis(500));
    hidden.extend(walk.hidden_fields("List entry"));
    walk.ui.global::<MyListsData>().set_editing(false);

    walk.go_home();
    walk.ui.global::<SpotlightData>().set_open(true);
    walk.wait(Duration::from_millis(500));
    hidden.extend(walk.hidden_fields("Spotlight"));
    walk.ui.global::<SpotlightData>().set_open(false);

    walk.ui.global::<LinkData>().set_open(true);
    walk.wait(Duration::from_millis(500));
    hidden.extend(walk.hidden_fields("Link"));
    walk.ui.global::<LinkData>().set_open(false);

    walk.ui.global::<LinkData>().set_party("party".into());
    walk.ui.global::<LinkData>().set_chat_open(true);
    walk.wait(Duration::from_millis(500));
    hidden.extend(walk.hidden_fields("Chat"));
    walk.ui.global::<LinkData>().set_chat_open(false);

    walk.ui.global::<MetadataData>().set_editor_open(true);
    walk.wait(Duration::from_millis(500));
    hidden.extend(walk.hidden_fields("Details"));

    walk.ui.global::<MetadataData>().set_match_open(true);
    walk.wait(Duration::from_millis(500));
    hidden.extend(walk.hidden_fields("Match"));
    walk.ui.global::<MetadataData>().set_match_open(false);
    walk.ui.global::<MetadataData>().set_editor_open(false);

    for kind in [
        PageKind::Search,
        PageKind::SignIn,
        PageKind::Accounts,
        PageKind::Extensions,
        PageKind::AutoDownloader,
        PageKind::LiveTv,
    ] {
        walk.ui.set_page(kind);
        walk.wait(Duration::from_millis(900));
        hidden.extend(walk.hidden_fields(&format!("{kind:?}")));
    }

    assert!(hidden.is_empty(), "{hidden:#?}");
    assert!(walk.fields.get() > 15, "{}", walk.fields.get());
}

#[test]
fn return_and_scrolling_put_the_keyboard_away() {
    if !runs_alone("return_and_scrolling_put_the_keyboard_away") {
        return;
    }

    let walk = Walk::new(PHONE);
    let link = walk.ui.global::<LinkData>();
    let settings = walk.ui.global::<SettingsData>();

    walk.settle();
    for (page, kind, field) in [
        (
            Page::library("all"),
            PageKind::Library,
            "Search this library",
        ),
        (
            Page::Search {
                conditions: Box::default(),
                advanced: false,
            },
            PageKind::Search,
            "Search by title",
        ),
    ] {
        walk.open(page, kind);
        if !walk.writes() {
            walk.write_in(field);
        }

        assert!(walk.press(Key::Return));
        assert!(!walk.writes(), "{field}");

        walk.write_in(field);
        walk.drag(LogicalPoint::new(195.0, 640.0), 0.0, -200.0);

        assert!(!walk.writes(), "{field}");
    }

    walk.open(Page::Settings(SettingsTab::App), PageKind::Settings);
    walk.write_in("Search settings");
    settings.invoke_search_changed("a".into());
    walk.wait(Duration::from_millis(500));

    assert!(walk.writes());

    walk.drag(LogicalPoint::new(195.0, 640.0), 0.0, -200.0);

    assert!(!walk.writes(), "Search settings");

    link.set_party("party".into());
    link.set_chat_open(true);
    walk.wait(Duration::from_millis(500));
    walk.write_in("Write a message");

    assert!(walk.press(Key::Return));
    assert!(walk.writes());
}

#[test]
fn an_empty_shelf_of_home_says_so_above_the_next_one() {
    if !runs_alone("an_empty_shelf_of_home_says_so_above_the_next_one") {
        return;
    }

    let walk = Walk::new(SMALL_PHONE);
    let home = walk.ui.global::<HomeData>();
    let shelf = |title: &str, posters: ModelRc<Poster>| HomeRail {
        title: title.into(),
        empty: format!("Nothing in {title}").into(),
        posters,
        ..Default::default()
    };

    walk.settle();
    home.set_rails(ModelRc::new(VecModel::from(vec![
        shelf("Continue watching", ModelRc::default()),
        shelf("Next up", numbered_posters()),
    ])));
    walk.wait(Duration::from_millis(600));
    walk.drag(LogicalPoint::new(180.0, 400.0), 0.0, -300.0);
    walk.take("small", "home");

    let empty = walk.words("Nothing in Continue watching").unwrap();
    let next = walk.words("Next up").unwrap();

    assert!(empty.max_y() < next.min_y(), "{empty:?} and {next:?}");
    assert!(walk.words(&numbered(0)).unwrap().min_y() > next.max_y());
}

#[test]
fn a_small_phone_shows_the_names_of_what_it_found_above_the_keyboard() {
    if !runs_alone("a_small_phone_shows_the_names_of_what_it_found_above_the_keyboard") {
        return;
    }

    let walk = Walk::new(SMALL_PHONE);
    let spotlight = walk.ui.global::<SpotlightData>();

    walk.settle();
    spotlight.set_open(true);
    walk.wait(Duration::from_millis(500));
    spotlight.set_covers(numbered_rows(|index| SpotlightCover {
        id: index as i32,
        title: numbered(index),
        ..Default::default()
    }));
    walk.show_keyboard(walk.keyboard());
    walk.take("small", "found");

    let name = walk.words(&numbered(0)).unwrap();
    let keys = walk.size.height as f32 - walk.keyboard();

    assert!(name.max_y() < keys, "{name:?} under {keys}");
}

#[test]
fn a_long_search_shows_the_letters_written_last() {
    if !runs_alone("a_long_search_shows_the_letters_written_last") {
        return;
    }

    let walk = Walk::new(SMALL_PHONE);
    let spotlight = walk.ui.global::<SpotlightData>();

    walk.settle();
    spotlight.set_open(true);
    walk.wait(Duration::from_millis(500));

    walk.follows_a_long_search("spotlight");

    spotlight.set_open(false);
    walk.open(
        Page::Search {
            conditions: Box::default(),
            advanced: false,
        },
        PageKind::Search,
    );
    walk.write_in("Search by title");

    walk.follows_a_long_search("page");
}

#[test]
fn a_film_on_a_phone_offers_no_next_episode() {
    if !runs_alone("a_film_on_a_phone_offers_no_next_episode") {
        return;
    }

    let walk = Walk::new(SMALL_PHONE);
    let video = walk.ui.global::<VideoData>();
    let next = || walk.named("Next episode");

    walk.settle();
    video.set_can_seek(true);
    video.set_can_advance(true);
    video.set_series_title("Harbour Lights".into());
    video.set_episode_title("Second Signal".into());
    video.set_controls_visible(true);
    walk.ui.set_page(PageKind::Player);
    walk.wait(Duration::from_millis(900));

    assert!(next().is_some());

    video.set_series_title("Signal Over the Sound".into());
    video.set_episode_title("Signal Over the Sound".into());
    walk.wait(Duration::from_millis(400));
    walk.take("small", "film");

    assert!(next().is_none());
    assert!(walk.named("Forward 10 seconds").is_some());
}

struct WaysOut {
    name: &'static str,
    offline: bool,
    again: bool,
    another: bool,
    source: bool,
    slim: &'static [&'static str],
    wide: &'static [&'static str],
}

const WAYS_OUT: [WaysOut; 6] = [
    WaysOut {
        name: "nothing",
        offline: false,
        again: false,
        another: false,
        source: false,
        slim: &["Close"],
        wide: &["Close"],
    },
    WaysOut {
        name: "again",
        offline: false,
        again: true,
        another: false,
        source: false,
        slim: &["Close", "Try again"],
        wide: &["Close", "Try again"],
    },
    WaysOut {
        name: "again-or-another",
        offline: false,
        again: true,
        another: true,
        source: false,
        slim: &["Try again", "Try that copy"],
        wide: &["Close", "Try again", "Try that copy"],
    },
    WaysOut {
        name: "source",
        offline: false,
        again: false,
        another: false,
        source: true,
        slim: &["Close", "Choose source"],
        wide: &["Close", "Choose source"],
    },
    WaysOut {
        name: "offline",
        offline: true,
        again: true,
        another: false,
        source: false,
        slim: &["Close", "Go online"],
        wide: &["Close", "Go online"],
    },
    WaysOut {
        name: "offline-or-another",
        offline: true,
        again: true,
        another: true,
        source: false,
        slim: &["Try that copy", "Go online"],
        wide: &["Close", "Try that copy", "Go online"],
    },
];

fn stand_side_by_side(rects: &[LogicalRect]) -> bool {
    rects
        .iter()
        .zip(rects.iter().skip(1))
        .all(|(left, right)| left.max_x() + BETWEEN_BUTTONS <= right.min_x())
}

fn the_sheet_has_room_for_its_ways_out(size: PhysicalSize) {
    let walk = Walk::new(size);
    let sheet = walk.ui.global::<PlaybackFailure>();
    let is_slim = walk.ui.global::<Form>().get_slim();

    walk.settle();

    for ways in WAYS_OUT {
        let (reason, advice) = if ways.offline {
            (
                "Offline mode is on",
                "Choose a saved copy or turn off offline mode to stream.",
            )
        } else {
            (
                "The server didn’t send the film",
                "It may be busy or restarting. Wait a moment, then try again.",
            )
        };

        sheet.set_reason(reason.into());
        sheet.set_advice(advice.into());
        sheet.set_offline(ways.offline);
        sheet.set_can_try_again(ways.again);
        sheet.set_choose_source(ways.source);

        if ways.another {
            sheet
                .set_alternative("Another version (1080p) is available on the same server.".into());
        }

        sheet.set_visible(true);
        walk.wait(Duration::from_millis(600));
        walk.take("failure", ways.name);

        let below = walk.words(advice).unwrap().max_y();
        let mut buttons: Vec<_> = clickables(&every_item(&walk.ui))
            .into_iter()
            .map(|button| (label(&button.control), button.rect))
            .filter(|(name, rect)| !name.is_empty() && rect.min_y() > below)
            .collect();

        buttons.sort_by(|(_, one), (_, other)| one.min_x().total_cmp(&other.min_x()));

        let (names, rects): (Vec<_>, Vec<_>) = buttons.into_iter().unzip();
        let expected = if is_slim { ways.slim } else { ways.wide };

        assert_eq!(names, expected, "{}", ways.name);
        assert!(stand_side_by_side(&rects), "{}: {rects:?}", ways.name);
        assert!(
            rects.iter().all(|rect| rect.min_x() >= BETWEEN_BUTTONS
                && rect.max_x() + BETWEEN_BUTTONS <= size.width as f32),
            "{}: {rects:?}",
            ways.name
        );
        assert!(
            walk.cut_words().is_empty(),
            "{}: {:?}",
            ways.name,
            walk.cut_words()
        );

        assert!(walk.tap_named("Close"));

        walk.wait(Duration::from_millis(600));

        assert!(!sheet.get_visible(), "{}", ways.name);
    }
}

#[test]
fn the_sheet_of_a_film_that_breaks_off_fits_a_phone() {
    if runs_alone("the_sheet_of_a_film_that_breaks_off_fits_a_phone") {
        the_sheet_has_room_for_its_ways_out(PHONE);
    }
}

#[test]
fn the_sheet_of_a_film_that_breaks_off_fits_a_small_phone() {
    if runs_alone("the_sheet_of_a_film_that_breaks_off_fits_a_small_phone") {
        the_sheet_has_room_for_its_ways_out(SMALL_PHONE);
    }
}

#[test]
fn the_sheet_of_a_film_that_breaks_off_fits_a_tablet() {
    if runs_alone("the_sheet_of_a_film_that_breaks_off_fits_a_tablet") {
        the_sheet_has_room_for_its_ways_out(TABLET);
    }
}

fn the_next_episode_stands_free(size: PhysicalSize) {
    let walk = Walk::new(size);
    let video = walk.ui.global::<VideoData>();

    walk.settle();
    video.set_can_seek(true);
    video.set_time_total("24:00".into());
    video.set_series_title("Harbour Lights".into());
    video.set_episode_title("Opening Signal".into());
    walk.ui.set_page(PageKind::Player);
    walk.wait(Duration::from_millis(900));

    for style in [
        PlayerStyle::Islands,
        PlayerStyle::Floating,
        PlayerStyle::BigType,
    ] {
        video.set_style(style);

        for (visible, skip) in [(true, ""), (false, ""), (false, "Skip credits")] {
            let names = format!("{style:?}, controls {visible}, {skip:?}");
            let shown_texts = if visible { 2 } else { 1 };

            video.set_controls_visible(visible);
            video.set_skip_label(skip.into());
            video.set_next_title("The long way home across the harbour".into());
            video.set_next_detail("24m".into());
            video.set_next_art(still(200));
            video.set_countdown(8);
            video.set_up_next("S1 E2".into());
            walk.wait(Duration::from_millis(600));
            walk.take(
                "next",
                &format!("{style:?}-{visible}{}", skip.replace(' ', "-")),
            );

            let buttons: Vec<_> = [skip, "Play now", "Cancel"]
                .into_iter()
                .filter(|name| !name.is_empty())
                .map(|name| {
                    walk.named(name)
                        .unwrap_or_else(|| panic!("{names}: no {name}"))
                })
                .collect();
            let words = walk.words("Up next in 8s").unwrap();

            let card = LogicalRect::new(
                LogicalPoint::new(buttons[0].min_x(), words.min_y()),
                LogicalSize::new(
                    buttons[buttons.len() - 1].max_x() - buttons[0].min_x(),
                    buttons[0].max_y() - words.min_y(),
                ),
            );
            let within =
                LogicalRect::from_size(LogicalSize::new(size.width as f32, size.height as f32));

            assert!(within.contains_rect(&card), "{names}: {card:?}");
            assert!(stand_side_by_side(&buttons), "{names}: {buttons:?}");
            assert!(
                walk.cut_words().is_empty(),
                "{names}: {:?}",
                walk.cut_words()
            );

            let below: Vec<_> = clickables(&every_item(&walk.ui))
                .iter()
                .map(|button| (label(&button.control), button.rect))
                .filter(|(name, rect)| {
                    !name.is_empty() && !buttons.contains(rect) && rect.height() < TALLEST_PLACE
                })
                .filter(|(_, rect)| rect.intersects(&card))
                .collect();

            assert!(below.is_empty(), "{names}: {below:?}");

            let visible = |words: &str| {
                every_item(&walk.ui)
                    .iter()
                    .find(|item| label(item) == words && item.is_visible())
                    .map(shown)
            };

            for control in ["Pause", "Back 10 seconds", "Forward 10 seconds"] {
                let place = visible(control);

                assert!(
                    place.is_none_or(|rect| !rect.intersects(&card)),
                    "{names}: {control} at {place:?} under {card:?}"
                );
            }

            for text in ["Opening Signal", "24:00"].into_iter().take(shown_texts) {
                let place = visible(text);

                assert!(
                    place.is_some_and(|rect| rect.max_y() <= card.min_y()),
                    "{names}: {text} at {place:?} above {card:?}"
                );
            }

            video.set_up_next("".into());
            video.set_skip_label("".into());
            walk.wait(Duration::from_millis(600));
        }
    }
}

#[test]
fn the_next_episode_stands_free_on_a_phone() {
    if runs_alone("the_next_episode_stands_free_on_a_phone") {
        the_next_episode_stands_free(PHONE);
    }
}

#[test]
fn the_next_episode_stands_free_on_a_small_phone() {
    if runs_alone("the_next_episode_stands_free_on_a_small_phone") {
        the_next_episode_stands_free(SMALL_PHONE);
    }
}

#[test]
fn the_next_episode_stands_free_on_a_tablet() {
    if runs_alone("the_next_episode_stands_free_on_a_tablet") {
        the_next_episode_stands_free(TABLET);
    }
}

const UNUSED_ROOM: f32 = 100.0;

struct SubtitlePlace {
    picture: Cell<LogicalRect>,
    lifted: Cell<f32>,
}

impl SubtitlePlace {
    fn of(walk: &Walk) -> Rc<Self> {
        let place = Rc::new(Self {
            picture: Cell::default(),
            lifted: Cell::new(1.0),
        });
        let video = walk.ui.global::<VideoData>();
        let framed = place.clone();
        let told = place.clone();

        video.on_video_frame_changed(move |x, y, width, height, _| {
            framed.picture.set(LogicalRect::new(
                LogicalPoint::new(x, y),
                LogicalSize::new(width, height),
            ));
        });
        video.on_subtitles_lifted(move |share| told.lifted.set(share));

        place
    }

    fn end(&self) -> f32 {
        let picture = self.picture.get();

        picture.min_y() + picture.height() * (1.0 - self.lifted.get())
    }

    fn stands_above(&self, top: f32, what: &str) {
        let end = self.end();

        assert!(end <= top, "{what} begins at {top}, the words end at {end}");
        assert!(
            end > top - UNUSED_ROOM,
            "{what} begins at {top}, the words end far above at {end}"
        );
    }
}

fn subtitles_make_room(size: PhysicalSize, upright: PhysicalSize) {
    let mut walk = Walk::new(size);

    let place = SubtitlePlace::of(&walk);

    walk.settle();

    {
        let video = walk.ui.global::<VideoData>();

        video.set_can_seek(true);
        video.set_time_total("24:00".into());
        video.set_series_title("Harbour Lights".into());
        video.set_episode_title("Opening Signal".into());
    }

    walk.ui.set_page(PageKind::Player);
    walk.wait(Duration::from_millis(900));

    for style in [
        PlayerStyle::Islands,
        PlayerStyle::Floating,
        PlayerStyle::BigType,
    ] {
        let video = walk.ui.global::<VideoData>();
        let middle = walk.size.height as f32 / 2.0;

        video.set_style(style);
        video.set_controls_visible(true);
        walk.wait(Duration::from_millis(600));
        walk.take("subtitles", &format!("{style:?}-controls"));

        let top_of_the_bar = clickables(&every_item(&walk.ui))
            .iter()
            .map(|clickable| clickable.rect)
            .chain(
                ["24:00", "Harbour Lights", "Opening Signal"]
                    .iter()
                    .filter_map(|words| walk.words(words)),
            )
            .map(|rect| rect.min_y())
            .filter(|top| *top > middle)
            .min_by(f32::total_cmp)
            .unwrap();

        place.stands_above(top_of_the_bar, &format!("the bar of {style:?}"));

        for visible in [true, false] {
            let names = format!("{style:?} with controls {visible}");

            video.set_controls_visible(visible);
            video.set_skip_label("Skip intro".into());
            walk.wait(Duration::from_millis(600));
            walk.take("subtitles", &format!("{style:?}-skip-{visible}"));

            let skip = walk.named("Skip intro").unwrap();

            assert!(place.end() <= skip.min_y(), "{names}: {skip:?}");

            video.set_skip_label("".into());
            video.set_up_next("Episode 2".into());
            video.set_next_title("Second Signal".into());
            walk.wait(Duration::from_millis(600));
            walk.take("subtitles", &format!("{style:?}-next-{visible}"));

            let next = walk.words("Up next").unwrap();

            assert!(place.end() <= next.min_y(), "{names}: {next:?}");

            video.set_up_next("".into());
            video.set_next_title("".into());
            walk.wait(Duration::from_millis(600));
        }

        assert_eq!(place.lifted.get(), 0.0, "{style:?}");
    }

    if walk.ui.global::<Form>().get_phone() {
        walk.ui.global::<PlayerTouch>().set_locked(true);
        walk.wait(Duration::from_millis(600));
        walk.take("subtitles", "locked");

        let unlock = walk.named("Unlock the controls").unwrap();

        place.stands_above(unlock.min_y(), "the button that unlocks");

        walk.wait(Duration::from_millis(3200));

        assert_eq!(place.lifted.get(), 0.0);

        walk.ui.global::<PlayerTouch>().set_locked(false);
    }

    walk.ui.global::<VideoData>().set_controls_visible(true);
    walk.turn(upright);
    walk.wait(Duration::from_millis(600));
    walk.take("subtitles", "upright");

    let line = walk.words("24:00").unwrap();

    assert!(place.picture.get().contains(line.center()));

    place.stands_above(line.min_y(), "the line of an upright film");

    for visible in [true, false] {
        let video = walk.ui.global::<VideoData>();

        video.set_controls_visible(visible);
        video.set_skip_label("".into());
        walk.wait(Duration::from_millis(600));

        assert_eq!(place.lifted.get() > 0.0, visible);

        video.set_skip_label("Skip intro".into());
        walk.wait(Duration::from_millis(600));
        walk.take("subtitles", &format!("skip-{visible}"));

        let skip = walk.named("Skip intro").unwrap();

        assert!(place.picture.get().contains(skip.center()));

        if visible {
            let button = walk.named("Pause").or_else(|| walk.named("Play")).unwrap();

            place.stands_above(line.min_y(), "the line of an upright film");

            assert!(place.end() - LINE >= button.max_y());
        } else {
            place.stands_above(skip.min_y(), "the button that skips");
        }
    }

    let lifted = place.lifted.get();

    for is_small in [true, false] {
        walk.ui.global::<VideoData>().set_small_window(is_small);
        walk.wait(Duration::from_millis(600));

        assert_eq!(place.lifted.get(), if is_small { 0.0 } else { lifted });
    }
}

#[test]
fn subtitles_make_room_for_the_controls_of_a_phone() {
    if runs_alone("subtitles_make_room_for_the_controls_of_a_phone") {
        subtitles_make_room(TURNED, PHONE);
    }
}

#[test]
fn subtitles_make_room_for_the_controls_of_a_tablet() {
    if runs_alone("subtitles_make_room_for_the_controls_of_a_tablet") {
        subtitles_make_room(LAID_TABLET, TABLET);
    }
}

#[test]
fn a_screen_reader_hears_which_place_is_open_in_every_style_of_a_laid_tablet() {
    if !runs_alone("a_screen_reader_hears_which_place_is_open_in_every_style_of_a_laid_tablet") {
        return;
    }

    let walk = Walk::new(LAID_TABLET);

    let is_chosen = |name: &str| {
        every_item(&walk.ui)
            .iter()
            .filter(|item| item.is_visible() && label(item) == name)
            .any(|item| {
                [
                    AccessibleStringProperty::ItemSelectable,
                    AccessibleStringProperty::ItemSelected,
                ]
                .into_iter()
                .all(|property| {
                    item.accessible_string_property(property)
                        .is_some_and(|value| value == "true")
                })
            })
    };

    let mut styles_with_more = 0;

    walk.settle();
    for style in walk.looks() {
        walk.wear(style);
        walk.go_home();

        if walk.named("More").is_none() {
            continue;
        }

        assert!(is_chosen("Home"), "{}", style.key);
        assert!(!is_chosen("More"), "{}", style.key);

        walk.open(Page::Stats, PageKind::Stats);

        assert!(is_chosen("More"), "{}", style.key);
        assert!(!is_chosen("Home"), "{}", style.key);

        styles_with_more += 1;
    }

    assert!(styles_with_more > 0);
}

#[test]
fn return_leads_from_one_field_to_the_next() {
    if !runs_alone("return_leads_from_one_field_to_the_next") {
        return;
    }

    let walk = Walk::new(SMALL_PHONE);
    let sign_in = walk.ui.global::<SignInData>();
    let settings = walk.ui.global::<SettingsData>();
    let sent = Rc::new(Cell::new(0));

    walk.settle();
    sign_in.on_submit({
        let sent = sent.clone();

        move || sent.set(sent.get() + 1)
    });
    sign_in.set_backend("Jellyfin".into());
    sign_in.set_step(SignInStep::Server);
    walk.ui.set_page(PageKind::SignIn);
    walk.wait(Duration::from_millis(900));
    walk.show_keyboard(walk.keyboard());
    walk.return_leads_to("Username");
    walk.return_leads_to("Password");

    assert_eq!(sent.get(), 0);
    assert!(walk.press(Key::Return));
    assert!(!walk.writes());
    assert_eq!(sent.get(), 1);

    walk.show_keyboard(0.0);
    walk.open(
        Page::Settings(SettingsTab::TorrentClient),
        PageKind::Settings,
    );
    settings.set_torrent_client_edit(true);
    walk.wait(Duration::from_millis(600));
    walk.tap(placed(&walk.labelled_field("Address").unwrap()).center());
    walk.show_keyboard(walk.keyboard());
    walk.return_leads_to("Username");
    walk.return_leads_to("Password");

    assert!(walk.press(Key::Return));
    assert!(!walk.writes());
}

#[test]
fn a_scrolled_sheet_puts_the_keyboard_away() {
    if !runs_alone("a_scrolled_sheet_puts_the_keyboard_away") {
        return;
    }

    let walk = Walk::new(LAID_TABLET);
    let profiles = walk.ui.global::<ProfilesData>();
    let lists = walk.ui.global::<MyListsData>();

    walk.settle();
    profiles.set_editor_open(true);
    walk.wait(Duration::from_millis(600));
    walk.write_in("Four digits");
    walk.show_keyboard(walk.keyboard());

    assert!(walk.writes());

    walk.drag(walk.words("PIN lock").unwrap().center(), 0.0, -60.0);

    assert!(!walk.writes(), "the profile");

    profiles.set_editor_open(false);
    walk.show_keyboard(0.0);
    walk.open(Page::MyLists(Default::default()), PageKind::MyLists);
    lists.set_editing(true);
    walk.wait(Duration::from_millis(600));
    walk.write_in("2026-12-31");
    walk.show_keyboard(walk.keyboard());

    assert!(walk.writes());

    walk.drag(walk.words("Finish date").unwrap().center(), 0.0, -60.0);

    assert!(!walk.writes(), "the list entry");
}

#[test]
fn a_field_stays_in_sight_while_its_tablet_is_turned() {
    if !runs_alone("a_field_stays_in_sight_while_its_tablet_is_turned") {
        return;
    }

    let field = "Search this library";
    let mut walk = Walk::new(TABLET);

    walk.settle();
    walk.open(Page::library("all"), PageKind::Library);
    walk.write_in(field);
    walk.show_keyboard(walk.keyboard());
    walk.press("o");
    walk.settle();

    for size in [LAID_TABLET, TABLET] {
        walk.turn(size);
        walk.show_keyboard(walk.keyboard());
        walk.settle();

        let place = walk.words(field).unwrap();
        let bar = walk.ui.global::<ShellLayout>().get_page_top();
        let keys = size.height as f32 - walk.keyboard();

        assert!(walk.writes());
        assert!(
            place.min_y() >= bar && place.max_y() <= keys,
            "{place:?} between {bar} and {keys}"
        );
    }
}

#[test]
fn the_style_sheet_closes_in_every_style_of_a_laid_tablet() {
    if !runs_alone("the_style_sheet_closes_in_every_style_of_a_laid_tablet") {
        return;
    }

    let walk = Walk::new(LAID_TABLET);
    let home = walk.ui.global::<HomeData>();
    let panel = walk.ui.global::<Styles>().get_panel();
    let mut stays = Vec::new();

    walk.settle();
    for style in walk.looks() {
        walk.wear(style);
        home.invoke_open_panel(panel);
        walk.wait(Duration::from_millis(600));

        assert_eq!(home.get_panel(), panel);

        walk.tap_named("Done");
        walk.wait(Duration::from_millis(600));

        if home.get_panel() == panel {
            stays.push(style.key);
            home.invoke_open_panel(panel);
            walk.wait(Duration::from_millis(600));
        }
    }

    assert!(stays.is_empty(), "{stays:?}");
}

#[test]
fn a_closed_sheet_leaves_the_keyboard_away() {
    if !runs_alone("a_closed_sheet_leaves_the_keyboard_away") {
        return;
    }

    let walk = Walk::new(PHONE);
    let extensions = walk.ui.global::<ExtensionsData>();

    walk.settle();
    walk.open(Page::Extensions(Default::default()), PageKind::Extensions);
    walk.write_in("Search extensions");
    extensions.set_modal("consent".into());
    walk.wait(Duration::from_millis(600));

    assert!(!walk.writes());

    extensions.set_modal(Default::default());
    walk.wait(Duration::from_millis(600));

    assert!(!walk.writes());
}

#[test]
fn the_play_button_keeps_to_the_title_on_show() {
    if !runs_alone("the_play_button_keeps_to_the_title_on_show") {
        return;
    }

    let walk = Walk::new(PHONE);

    seed_pictures(&walk.session);
    walk.go_home();
    walk.open(Page::title(synthetic_key("2")), PageKind::Title);
    walk.go_home();

    let title = walk.ui.global::<BackdropSpotlightData>().get_item().title;
    let offer = walk.ui.global::<HomeData>().get_play_label();

    assert_eq!(
        (title.as_str(), offer.as_str()),
        ("Glass Harbor", "Resume episode 2")
    );
}

fn stand_apart(places: &[(String, LogicalRect)]) {
    for (index, (place, rect)) in places.iter().enumerate() {
        for (other, beside) in &places[index + 1..] {
            assert!(
                !beside.contains(rect.center()),
                "{place} lies under {other}"
            );
        }
    }
}

fn every_place_is_listed(size: PhysicalSize, safe: SafeEdges) {
    let walk = Walk::new(size);

    walk.ui.global::<Form>().set_safe(safe.clone());
    walk.settle();

    let screen = LogicalRect::new(
        LogicalPoint::new(safe.left, safe.top),
        LogicalSize::new(
            size.width as f32 - safe.left - safe.right,
            size.height as f32 - safe.top,
        ),
    );

    let listed = |names: &[&str]| {
        let places: Vec<_> = walk
            .whole_places()
            .into_iter()
            .filter(|(place, _)| names.contains(&place.as_str()))
            .collect();

        for (place, rect) in &places {
            assert!(screen.contains_rect(rect), "{place}: {rect:?}");
        }

        stand_apart(&places);

        places.into_iter().map(|(place, _)| place)
    };

    let bar: BTreeSet<_> = listed(&ON_THE_BAR).collect();

    assert_eq!(bar.len(), ON_THE_BAR.len(), "{bar:?}");

    walk.show_places(true);

    let mut sheet = BTreeSet::new();

    for pull in 0..PULLS_THROUGH_A_SHEET {
        walk.take("listed", &format!("places-{}-{pull}", size.height));
        sheet.extend(listed(&BEHIND_THE_PICTURE));
        walk.pull_the_sheet(-0.3);
    }

    assert_eq!(sheet.len(), BEHIND_THE_PICTURE.len(), "{sheet:?}");

    let begins = || {
        walk.whole_places()
            .iter()
            .any(|(place, _)| place == BEHIND_THE_PICTURE[0])
    };

    for _ in 0..PULLS_THROUGH_A_SHEET {
        if !begins() {
            walk.pull_the_sheet(0.3);
        }

        assert!(
            walk.ui.global::<NavState>().get_more_open(),
            "scrolling back closes the list"
        );
    }

    assert!(begins());

    walk.tap(LogicalPoint::new(size.width as f32 / 2.0, safe.top + 4.0));

    assert!(!walk.ui.global::<NavState>().get_more_open());
    assert_eq!(walk.ui.get_page(), PageKind::Home);
}

#[test]
fn a_turned_phone_lists_every_place() {
    if runs_alone("a_turned_phone_lists_every_place") {
        every_place_is_listed(
            TURNED,
            SafeEdges {
                left: 62.0,
                right: 62.0,
                bottom: 21.0,
                ..Default::default()
            },
        );
    }
}

#[test]
fn the_smallest_window_lists_every_place() {
    if runs_alone("the_smallest_window_lists_every_place") {
        every_place_is_listed(SMALLEST_WINDOW, edges(SMALLEST_WINDOW));
    }
}

#[test]
fn half_a_phone_lists_every_place() {
    if runs_alone("half_a_phone_lists_every_place") {
        every_place_is_listed(HALF_A_PHONE, edges(HALF_A_PHONE));
    }
}

#[test]
fn a_slim_phone_shows_the_tools_of_a_page() {
    if !runs_alone("a_slim_phone_shows_the_tools_of_a_page") {
        return;
    }

    let walk = Walk::new(PHONE);
    let mut cut = Vec::new();

    walk.settle();
    for (page, kind, tab, tools) in [
        (
            Page::Downloads(Default::default()),
            PageKind::Downloads,
            2,
            ["Check rules now", "Download settings"].as_slice(),
        ),
        (
            Page::Downloads(Default::default()),
            PageKind::Downloads,
            3,
            ["Download settings", "Show episodes"].as_slice(),
        ),
        (
            Page::Extensions(Default::default()),
            PageKind::Extensions,
            0,
            ["Add repository", "Refresh repositories"].as_slice(),
        ),
    ] {
        walk.open(page, kind);
        walk.ui.global::<DownloadsData>().set_tab(tab);
        walk.wait(Duration::from_millis(400));
        walk.take("tools", &format!("{kind:?}-{tab}"));
        for tool in tools {
            let right = walk.named(tool).map(|rect| rect.max_x());

            if right.is_none_or(|right| right > PHONE.width as f32) {
                cut.push(format!("{kind:?} {tool}: {right:?}"));
            }
        }
    }

    assert!(cut.is_empty(), "{cut:#?}");
}

#[test]
fn a_slim_phone_shows_the_names_in_a_playlist() {
    if !runs_alone("a_slim_phone_shows_the_names_in_a_playlist") {
        return;
    }

    let walk = Walk::new(PHONE);
    let home = walk.ui.global::<HomeData>();
    let film = MenuRow {
        label: "The Night Train to the End of the Line".into(),
        ..Default::default()
    };

    walk.go_home();
    home.set_panel(2);
    home.set_playlist_title("Weekend films".into());
    home.set_panel_rows(ModelRc::new(VecModel::from(vec![film])));
    walk.wait(Duration::from_millis(600));
    walk.take("playlist", "rows");

    let name = walk
        .words("The Night Train to the End of the Line")
        .unwrap();
    let tool = walk.named("Add to queue").unwrap();

    assert!(name.width() > 240.0, "{name:?}");
    assert!(!name.intersects(&tool), "{name:?} {tool:?}");
    assert!(tool.max_x() < PHONE.width as f32, "{tool:?}");
}

#[test]
fn a_slim_phone_lists_the_fields_of_the_auto_downloader_below_each_other() {
    if !runs_alone("a_slim_phone_lists_the_fields_of_the_auto_downloader_below_each_other") {
        return;
    }

    let walk = Walk::new(PHONE);

    walk.settle();
    walk.open(
        Page::AutoDownloader(AutoDownloaderTab::Settings),
        PageKind::AutoDownloader,
    );
    walk.take("downloader", "settings");

    let tabs = walk.named("Scoring").unwrap();

    assert!(tabs.max_y() < 160.0, "{tabs:?}");

    for legend in ["New releases", "Add an RSS feed"] {
        let left = walk.words(legend).unwrap().min_x();

        assert!(left < 80.0, "{legend}: {left}");
    }
}

#[test]
fn the_keyboard_never_covers_the_field_that_is_written_in() {
    if runs_alone("the_keyboard_never_covers_the_field_that_is_written_in") {
        the_keyboard_covers_no_field(PHONE);
    }
}

#[test]
fn the_keyboard_covers_no_field_on_a_laid_tablet() {
    if runs_alone("the_keyboard_covers_no_field_on_a_laid_tablet") {
        the_keyboard_covers_no_field(LAID_TABLET);
    }
}

fn back_closes_and_leaves(size: PhysicalSize) {
    let walk = Walk::new(size);
    let menu = walk.ui.global::<TitleMenu>();
    let link = walk.ui.global::<LinkData>();
    let spotlight = walk.ui.global::<SpotlightData>();

    walk.settle();
    walk.open(Page::title(synthetic_key("1")), PageKind::Title);

    assert!(walk.ui.global::<Form>().get_back_shown());

    menu.set_open(true);
    walk.wait(Duration::from_millis(400));

    assert!(walk.press_back());
    assert!(!menu.get_open());
    assert_eq!(walk.ui.get_page(), PageKind::Title);

    walk.show_places(true);

    assert!(walk.press_back());
    assert!(!walk.ui.global::<NavState>().get_more_open());
    assert_eq!(walk.ui.get_page(), PageKind::Title);

    link.set_open(true);
    walk.wait(Duration::from_millis(400));

    assert!(walk.press_back());
    assert!(!link.get_open());

    spotlight.set_open(true);
    walk.wait(Duration::from_millis(400));

    assert!(walk.press_back());
    assert!(!spotlight.get_open());

    assert!(walk.press_back());

    walk.settle();

    assert_eq!(walk.ui.get_page(), PageKind::Home);
    assert!(!walk.press_back());
    assert_eq!(walk.ui.get_page(), PageKind::Home);
}

#[test]
fn the_back_gesture_closes_what_is_open_and_leaves_the_app_from_home() {
    if runs_alone("the_back_gesture_closes_what_is_open_and_leaves_the_app_from_home") {
        back_closes_and_leaves(PHONE);
    }
}

#[test]
fn the_back_gesture_works_on_a_laid_tablet() {
    if runs_alone("the_back_gesture_works_on_a_laid_tablet") {
        back_closes_and_leaves(LAID_TABLET);
    }
}

#[test]
fn arrows_show_the_choice_of_a_question() {
    if !runs_alone("arrows_show_the_choice_of_a_question") {
        return;
    }

    let walk = Walk::new(PHONE);
    let question = FRONT_TO_BACK
        .iter()
        .find(|overlay| overlay.name == "rewatch")
        .unwrap();

    walk.settle();
    (question.open)(&walk.ui);
    walk.wait(TURN);

    assert!(!walk.shows_the_ring());

    walk.press(Key::RightArrow);

    assert!(walk.shows_the_ring());
    assert!(walk.ui.global::<RewatchData>().get_record_selected());
}

fn ways_back_missing(walk: &Walk, look: &str) -> Vec<String> {
    let form = walk.ui.global::<Form>();
    let mut missing = Vec::new();

    walk.go_home();

    if walk.named("Back").is_some() {
        missing.push(format!("{look}: Home leads back"));
    }

    for ((page, kind), (across, down)) in [
        (Page::library("all"), PageKind::Library),
        (Page::title(synthetic_key("1")), PageKind::Title),
        (Page::MangaTitle(A_MANGA), PageKind::MangaTitle),
        (Page::Books, PageKind::Books),
        (Page::Accounts, PageKind::Accounts),
        (
            Page::AutoDownloader(AutoDownloaderTab::Rules),
            PageKind::AutoDownloader,
        ),
    ]
    .into_iter()
    .zip(PARTS_OF_A_TARGET.into_iter().cycle())
    {
        walk.open(page, kind);

        assert!(form.get_back_shown());

        match walk.named("Back") {
            Some(sign) => {
                let part = LogicalSize::new(sign.width() * across, sign.height() * down);

                walk.tap(sign.origin + part);
                walk.settle();
            }
            None => missing.push(format!("{look}: {kind:?} has no sign")),
        }

        if walk.ui.get_page() != PageKind::Home {
            missing.push(format!("{look}: {kind:?} stays, {across} {down}"));
            walk.go_home();
        }
    }

    missing
}

fn leads_back_in_every_style(size: PhysicalSize) {
    let walk = Walk::new(size);
    let mut missing = Vec::new();

    walk.settle();
    for style in walk.looks() {
        walk.wear(style);
        missing.extend(ways_back_missing(&walk, style.key));
    }

    assert!(missing.is_empty(), "{missing:#?}");
}

#[test]
fn a_phone_leads_back_in_every_style() {
    if runs_alone("a_phone_leads_back_in_every_style") {
        leads_back_in_every_style(PHONE);
    }
}

#[test]
fn an_upright_tablet_leads_back_in_every_style() {
    if runs_alone("an_upright_tablet_leads_back_in_every_style") {
        leads_back_in_every_style(TABLET);
    }
}

#[test]
fn a_laid_tablet_leads_back_in_every_style_and_on_every_edge() {
    if !runs_alone("a_laid_tablet_leads_back_in_every_style_and_on_every_edge") {
        return;
    }

    let walk = Walk::new(LAID_TABLET);
    let layout = walk.ui.global::<ShellLayout>();
    let mut missing = Vec::new();

    walk.settle();
    for style in walk.looks() {
        walk.wear(style);
        missing.extend(ways_back_missing(&walk, style.key));

        if layout.get_styled() {
            continue;
        }

        for edge in [
            NavigationEdge::Left,
            NavigationEdge::Right,
            NavigationEdge::Bottom,
        ] {
            layout.set_edge(edge);
            walk.wait(Duration::from_millis(600));
            missing.extend(ways_back_missing(&walk, &format!("{} {edge:?}", style.key)));
        }
    }

    assert!(missing.is_empty(), "{missing:#?}");
}

fn same_picture(one: &[Rgb8Pixel], other: &[Rgb8Pixel]) -> bool {
    let near = |one: u8, other: u8| one.abs_diff(other) <= FAINT;

    one.iter()
        .zip(other)
        .all(|(one, other)| near(one.r, other.r) && near(one.g, other.g) && near(one.b, other.b))
}

fn a_turn_changes_nothing(size: PhysicalSize, turned: PhysicalSize) {
    let mut walk = Walk::new(size);
    let mut changed = Vec::new();
    let styles: Vec<_> = walk.looks().collect();
    let titles = [
        (Page::title(synthetic_key("1")), PageKind::Title),
        (Page::MangaTitle(A_MANGA), PageKind::MangaTitle),
    ];

    let visits = |first: bool| {
        let others = if first { pages().to_vec() } else { Vec::new() };

        titles.clone().into_iter().chain(others)
    };

    walk.settle();
    for (index, style) in styles.into_iter().enumerate() {
        walk.choose(style);

        for (page, kind) in visits(index == 0) {
            walk.open(page, kind);

            let before: BTreeSet<_> = walk.offered().into_iter().collect();
            let picture = walk.pump.pixels.borrow().clone();

            for size in [turned, size] {
                walk.turn(size);
                walk.wait(TURN);
            }

            let after: BTreeSet<_> = walk.offered().into_iter().collect();
            let told = |what, name: &str| format!("{} {kind:?} {what} {name}", style.key);

            changed.extend(before.difference(&after).map(|name| told("lost", name)));
            changed.extend(after.difference(&before).map(|name| told("gained", name)));

            if !same_picture(&picture, &walk.pump.pixels.borrow()) {
                changed.push(told("looks", "different"));
            }
        }
    }

    assert!(changed.is_empty(), "{changed:#?}");
}

#[test]
fn a_turn_and_back_changes_nothing_on_a_phone() {
    if runs_alone("a_turn_and_back_changes_nothing_on_a_phone") {
        a_turn_changes_nothing(PHONE, TURNED);
    }
}

#[test]
fn a_turn_and_back_changes_nothing_on_a_turned_phone() {
    if runs_alone("a_turn_and_back_changes_nothing_on_a_turned_phone") {
        a_turn_changes_nothing(TURNED, PHONE);
    }
}

#[test]
fn a_turn_and_back_changes_nothing_on_a_tablet() {
    if runs_alone("a_turn_and_back_changes_nothing_on_a_tablet") {
        a_turn_changes_nothing(TABLET, LAID_TABLET);
    }
}

#[test]
fn a_turn_and_back_changes_nothing_on_a_laid_tablet() {
    if runs_alone("a_turn_and_back_changes_nothing_on_a_laid_tablet") {
        a_turn_changes_nothing(LAID_TABLET, TABLET);
    }
}

fn numbered(index: usize) -> slint::SharedString {
    format!("{NUMBERED}{index:03}").into()
}

fn numbered_rows<T: Clone + 'static>(row: impl Fn(usize) -> T) -> ModelRc<T> {
    ModelRc::new(VecModel::from_iter((0..LONG_LIST).map(row)))
}

fn numbered_posters() -> ModelRc<Poster> {
    numbered_rows(|index| Poster {
        id: index as i32,
        title: numbered(index),
        ..Default::default()
    })
}

fn numbered_lists() -> ModelRc<ListSection> {
    let of_each = LONG_LIST / LIST_NAMES.len();
    let sections = LIST_NAMES.iter().enumerate().map(|(list, name)| {
        let entries = (0..of_each).map(|entry| ListRow {
            index: (list * of_each + entry) as i32,
            previous_slot: -1,
            name: numbered(list * of_each + entry),
            ..Default::default()
        });

        ListSection {
            name: (*name).into(),
            entries: ModelRc::new(VecModel::from_iter(entries)),
            ..Default::default()
        }
    });

    ModelRc::new(VecModel::from_iter(sections))
}

type LongList = (&'static str, fn(&Walk));

const LONG_LISTS: [LongList; 5] = [
    ("library", |walk| {
        walk.open(Page::library("all"), PageKind::Library);
        walk.ui
            .global::<LibraryData>()
            .set_posters(numbered_posters());
    }),
    ("my lists", |walk| {
        walk.open(Page::MyLists(Default::default()), PageKind::MyLists);
        walk.ui
            .global::<MyListsData>()
            .set_sections(numbered_lists());
    }),
    ("music", |walk| {
        let data = walk.ui.global::<MusicData>();

        walk.open(Page::Music, PageKind::Music);
        data.set_mode(MusicMode::Library);
        data.set_tab(1);
        data.set_cards(numbered_rows(|index| MusicCardData {
            title: numbered(index),
            ..Default::default()
        }));
    }),
    ("novels", |walk| {
        let data = walk.ui.global::<NovelsData>();

        walk.open(Page::Novels, PageKind::Novels);
        data.set_grid_cards(numbered_posters());
        data.set_grid(true);
    }),
    ("search", |walk| {
        let data = walk.ui.global::<SearchData>();
        let page = Page::Search {
            conditions: Default::default(),
            advanced: false,
        };

        walk.open(page, PageKind::Search);
        data.set_mode(SearchMode::Grid);
        data.set_empty_title("".into());
        data.set_cards(numbered_posters());
    }),
];

fn a_long_list_keeps_its_titles(size: PhysicalSize, turned: PhysicalSize) {
    let mut walk = Walk::new(size);
    let mut lost = Vec::new();

    walk.settle();
    for (list, show) in LONG_LISTS {
        show(&walk);
        walk.wait(TURN);

        for stop in 1..=3 {
            let title = walk.pull_to_a_title(stop * 2);
            let picture = walk.pump.pixels.borrow().clone();
            let row = walk
                .numbered_cards()
                .iter()
                .filter(|card| card.beside(&title))
                .count();

            walk.take("lists", &format!("{list}-{stop}"));
            walk.turn(turned);
            walk.wait(TURN);
            walk.take("lists", &format!("{list}-{stop}-turned"));

            let cards = walk.numbered_cards();
            let place = cards.iter().find(|card| card.name == title.name);

            walk.turn(size);
            walk.wait(TURN);

            if row < 2 {
                lost.push(format!("{list}: {} stands alone", title.name));
            }
            if !place.is_some_and(Numbered::at_the_top) {
                lost.push(format!("{list}, turned: {} left the top", title.name));
            }
            if !same_picture(&picture, &walk.pump.pixels.borrow()) {
                lost.push(format!("{list}, turned back: {} moved", title.name));
            }
        }
    }

    assert!(lost.is_empty(), "{lost:#?}");
}

#[test]
fn a_long_list_keeps_its_titles_when_a_phone_is_turned() {
    if runs_alone("a_long_list_keeps_its_titles_when_a_phone_is_turned") {
        a_long_list_keeps_its_titles(PHONE, TURNED);
    }
}

#[test]
fn a_long_list_keeps_its_titles_when_a_turned_phone_is_raised() {
    if runs_alone("a_long_list_keeps_its_titles_when_a_turned_phone_is_raised") {
        a_long_list_keeps_its_titles(TURNED, PHONE);
    }
}

#[test]
fn a_long_list_keeps_its_titles_when_a_tablet_is_turned() {
    if runs_alone("a_long_list_keeps_its_titles_when_a_tablet_is_turned") {
        a_long_list_keeps_its_titles(TABLET, LAID_TABLET);
    }
}

#[test]
fn a_long_list_keeps_its_titles_when_a_laid_tablet_is_raised() {
    if runs_alone("a_long_list_keeps_its_titles_when_a_laid_tablet_is_raised") {
        a_long_list_keeps_its_titles(LAID_TABLET, TABLET);
    }
}

fn what_is_open_turns_along(size: PhysicalSize, turned: PhysicalSize, closing: &[&str]) {
    let mut walk = Walk::new(size);
    let mut changed = Vec::new();
    let mut closed = Vec::new();

    let looks = |walk: &Walk| {
        let names: BTreeSet<_> = walk.offered().into_iter().collect();

        (names, walk.pump.pixels.borrow().clone())
    };
    let open = |walk: &Walk, overlay: &Overlay| {
        (overlay.open)(&walk.ui);
        walk.wait(TURN);
    };
    let close = |walk: &Walk, overlay: &Overlay| {
        walk.press_back();
        walk.settle();

        assert!(!(overlay.is_open)(&walk.ui), "{}", overlay.name);
    };

    walk.settle();
    for overlay in &FRONT_TO_BACK {
        open(&walk, overlay);
        walk.turn(turned);
        walk.wait(TURN);
        walk.take("open", &format!("{}-turned", overlay.name));

        if (overlay.is_open)(&walk.ui) {
            let (kept, picture) = looks(&walk);

            close(&walk, overlay);
            open(&walk, overlay);
            walk.take("open", &format!("{}-fresh", overlay.name));

            let (fresh, fresh_picture) = looks(&walk);
            let told = |what, name: &str| format!("{} {what} {name}", overlay.name);

            changed.extend(fresh.difference(&kept).map(|name| told("lost", name)));
            changed.extend(kept.difference(&fresh).map(|name| told("gained", name)));

            if !same_picture(&picture, &fresh_picture) {
                changed.push(told("looks", "different"));
            }

            close(&walk, overlay);
        } else {
            closed.push(overlay.name);
        }

        walk.turn(size);
        walk.wait(TURN);
    }

    assert!(changed.is_empty(), "{changed:#?}");
    assert_eq!(closed, closing);
}

#[test]
fn what_is_open_turns_along_with_a_phone() {
    if runs_alone("what_is_open_turns_along_with_a_phone") {
        what_is_open_turns_along(PHONE, TURNED, &[]);
    }
}

#[test]
fn what_is_open_turns_along_with_a_turned_phone() {
    if runs_alone("what_is_open_turns_along_with_a_turned_phone") {
        what_is_open_turns_along(TURNED, PHONE, &[]);
    }
}

#[test]
fn what_is_open_turns_along_with_a_tablet() {
    if runs_alone("what_is_open_turns_along_with_a_tablet") {
        what_is_open_turns_along(TABLET, LAID_TABLET, &["more menu"]);
    }
}

#[test]
fn what_is_open_turns_along_with_a_laid_tablet() {
    if runs_alone("what_is_open_turns_along_with_a_laid_tablet") {
        what_is_open_turns_along(LAID_TABLET, TABLET, &["more menu"]);
    }
}

fn every_card_answers_after_writing_and_a_turn(from: PhysicalSize, to: PhysicalSize) {
    let mut walk = Walk::new(from);
    let mut missing = Vec::new();

    walk.settle();
    walk.show_keyboard(walk.keyboard());
    walk.show_keyboard(0.0);
    walk.turn(to);
    walk.open(Page::library("all"), PageKind::Library);

    assert_eq!(walk.ui.global::<Form>().get_keyboard(), 0.0);

    let failure = walk.ui.global::<PlaybackFailure>();
    let titles: Vec<_> = walk
        .cards()
        .into_iter()
        .filter(|card| card.size.height > TALLEST_BUTTON)
        .collect();

    assert!(!titles.is_empty());

    for card in titles {
        walk.tap(card.at);

        if walk.ui.get_page() != PageKind::Library {
            walk.back();
        } else if failure.get_visible() {
            failure.invoke_dismiss();
            walk.wait(Duration::from_millis(400));
        } else if !card.name.is_empty() {
            missing.push(format!("{} at {:?}", card.name, card.at));
        }
    }

    assert!(missing.is_empty(), "{missing:#?}");
}

#[test]
fn every_card_answers_after_writing_on_a_turned_phone() {
    if runs_alone("every_card_answers_after_writing_on_a_turned_phone") {
        every_card_answers_after_writing_and_a_turn(TURNED, PHONE);
    }
}

#[test]
fn every_card_answers_after_writing_on_a_laid_tablet() {
    if runs_alone("every_card_answers_after_writing_on_a_laid_tablet") {
        every_card_answers_after_writing_and_a_turn(LAID_TABLET, TABLET);
    }
}

#[test]
fn a_keyboard_that_comes_back_after_a_turn_is_not_forgotten() {
    if !runs_alone("a_keyboard_that_comes_back_after_a_turn_is_not_forgotten") {
        return;
    }

    let mut walk = Walk::new(TURNED);

    walk.settle();
    walk.show_keyboard(walk.keyboard());
    walk.place_keyboard(0.0);
    walk.wait(FRAME);
    walk.turn(PHONE);
    walk.show_keyboard(walk.keyboard());

    assert_eq!(walk.ui.global::<Form>().get_keyboard(), walk.keyboard());
}

#[test]
fn a_keyboard_put_away_during_a_turn_is_forgotten() {
    if !runs_alone("a_keyboard_put_away_during_a_turn_is_forgotten") {
        return;
    }

    let mut walk = Walk::new(TURNED);

    walk.settle();
    walk.show_keyboard(walk.keyboard());
    walk.place_keyboard(0.0);
    walk.wait(FRAME);
    walk.turn(PHONE);
    walk.wait(Duration::from_millis(700));

    assert_eq!(walk.ui.global::<Form>().get_keyboard(), 0.0);
    assert!(walk.ui.window().virtual_keyboard(InternalToken).is_none());
}

#[test]
fn a_finger_from_the_left_edge_goes_back_on_a_laid_tablet() {
    if !runs_alone("a_finger_from_the_left_edge_goes_back_on_a_laid_tablet") {
        return;
    }

    let walk = Walk::new(LAID_TABLET);
    let mut stays = Vec::new();

    walk.settle();
    for style in walk.looks() {
        walk.wear(style);

        for height in [0.2, 0.4, 0.6, 0.8] {
            let edge = LogicalPoint::new(4.0, LAID_TABLET.height as f32 * height);

            walk.open(Page::title(synthetic_key("1")), PageKind::Title);
            for (across, down) in [(30.0, 0.0), (80.0, -120.0)] {
                walk.drag(edge, across, down);
                walk.settle();

                assert_eq!(
                    walk.ui.get_page(),
                    PageKind::Title,
                    "{} {height}: {across} {down}",
                    style.key
                );
            }

            walk.drag(edge, 160.0, 0.0);
            walk.settle();

            if walk.ui.get_page() != PageKind::Home {
                stays.push(format!("{} at {height}", style.key));
                walk.go_home();
            }
        }
    }

    assert!(stays.is_empty(), "{stays:#?}");
}

#[test]
fn a_title_still_starts_after_its_tablet_was_turned() {
    if !runs_alone("a_title_still_starts_after_its_tablet_was_turned") {
        return;
    }

    let mut walk = Walk::new(TABLET);

    walk.settle();
    walk.open(Page::title(synthetic_key("1")), PageKind::Title);
    walk.turn(LAID_TABLET);
    walk.settle();

    let label = walk.ui.global::<TitleData>().get_header().play_label;

    assert!(!walk.ui.global::<Form>().get_phone());
    assert!(walk.named(&label).is_some(), "{label}");
}

#[test]
fn the_back_key_leaves_a_settings_section_and_then_settings() {
    if !runs_alone("the_back_key_leaves_a_settings_section_and_then_settings") {
        return;
    }

    let walk = Walk::new(PHONE);
    let settings = walk.ui.global::<SettingsData>();

    walk.settle();

    for section in ["Accounts and sharing", "Look and feel"] {
        walk.open(Page::Settings(SettingsTab::App), PageKind::Settings);
        walk.tap(walk.named(section).unwrap().center());

        assert!(settings.get_inside());

        assert!(walk.press_back());
        assert_eq!(walk.ui.get_page(), PageKind::Settings);
        assert!(!settings.get_inside());

        assert!(walk.press_back());
        assert_eq!(walk.ui.get_page(), PageKind::Home);
    }
}

#[test]
fn one_step_back_leaves_what_was_opened_after_a_settings_section() {
    if !runs_alone("one_step_back_leaves_what_was_opened_after_a_settings_section") {
        return;
    }

    let walk = Walk::new(PHONE);
    let settings = walk.ui.global::<SettingsData>();

    walk.settle();
    walk.open(Page::Settings(SettingsTab::App), PageKind::Settings);
    walk.tap(walk.named("Accounts and sharing").unwrap().center());

    assert!(settings.get_inside());

    walk.open(Page::Accounts, PageKind::Accounts);
    walk.back();

    assert_eq!(walk.ui.get_page(), PageKind::Settings);
    assert!(settings.get_inside());

    walk.open(Page::title(synthetic_key("1")), PageKind::Title);
    walk.back();

    assert_eq!(walk.ui.get_page(), PageKind::Settings);
    assert!(settings.get_inside());

    walk.back();

    assert_eq!(walk.ui.get_page(), PageKind::Settings);
    assert!(!settings.get_inside());

    walk.back();

    assert_eq!(walk.ui.get_page(), PageKind::Home);
}

#[test]
fn a_sheet_of_a_phone_stands_at_the_thumb_and_goes_with_a_pull() {
    if !runs_alone("a_sheet_of_a_phone_stands_at_the_thumb_and_goes_with_a_pull") {
        return;
    }

    let walk = Walk::new(PHONE);
    let profiles = walk.ui.global::<ProfilesData>();

    let show = |open: bool| {
        profiles.set_editor_open(open);
        walk.wait(Duration::from_millis(600));
    };

    walk.settle();
    show(true);
    walk.take("sheet", "open");

    let grip = walk.grip();
    let last = walk.named("Done").unwrap();

    assert!(last.max_y() > PHONE.height as f32 - BAR, "{last:?}");

    walk.drag(grip, 0.0, 40.0);

    assert!(profiles.get_editor_open(), "a short pull");
    assert!((walk.grip().y - grip.y).abs() < 1.0);

    walk.drag(grip, 0.0, 180.0);
    walk.wait(Duration::from_millis(600));

    assert!(!profiles.get_editor_open(), "a long pull at the title");

    show(true);
    walk.drag(walk.words("PIN lock").unwrap().center(), 0.0, 180.0);
    walk.wait(Duration::from_millis(600));

    assert!(!profiles.get_editor_open(), "a long pull in the middle");

    show(true);
    walk.write_in("Four digits");
    walk.show_keyboard(walk.keyboard());
    walk.drag(walk.grip(), 0.0, 180.0);

    assert!(profiles.get_editor_open(), "a pull while writing");
    assert!(!walk.writes());
}

#[test]
fn a_panel_of_home_stands_at_the_thumb_and_goes_with_a_pull() {
    if !runs_alone("a_panel_of_home_stands_at_the_thumb_and_goes_with_a_pull") {
        return;
    }

    let walk = Walk::new(PHONE);
    let home = walk.ui.global::<HomeData>();

    walk.settle();
    home.invoke_open_panel(2);
    walk.wait(Duration::from_millis(600));
    walk.take("sheet", "home");

    let grip = walk.grip();

    assert_eq!(home.get_panel(), 2);
    assert!(grip.y > PHONE.height as f32 / 3.0, "{grip:?}");

    walk.drag(grip, 0.0, 40.0);

    assert_eq!(home.get_panel(), 2, "a short pull");

    walk.drag(grip, 0.0, 180.0);
    walk.wait(Duration::from_millis(600));

    assert_eq!(home.get_panel(), 0, "a long pull");
}

#[test]
fn the_small_menus_of_a_page_stand_at_the_thumb_and_go_with_a_pull() {
    if !runs_alone("the_small_menus_of_a_page_stand_at_the_thumb_and_go_with_a_pull") {
        return;
    }

    let walk = Walk::new(PHONE);
    let schedule = walk.ui.global::<ScheduleData>();
    let lists = walk.ui.global::<MyListsData>();

    let pull = |name: &str| {
        walk.wait(Duration::from_millis(600));
        walk.take("sheet", name);

        let grip = walk.grip();

        assert!(grip.y > PHONE.height as f32 / 5.0, "{name}: {grip:?}");

        walk.drag(grip, 0.0, 180.0);
        walk.wait(Duration::from_millis(600));
    };

    walk.settle();
    walk.open(Page::Schedule, PageKind::Schedule);
    schedule.invoke_toggle_settings();
    pull("schedule");

    assert!(!schedule.get_settings_open());

    walk.open(Page::MyLists(Default::default()), PageKind::MyLists);
    lists.set_filters_open(true);
    pull("lists");

    assert!(!lists.get_filters_open());

    let title = walk.ui.global::<TitleData>();

    walk.open(Page::title(synthetic_key("1")), PageKind::Title);
    title.set_episode_info_open(true);
    pull("episode");

    assert!(!title.get_episode_info_open());

    let home = walk.ui.global::<HomeData>();
    let style_panel = walk.ui.global::<Styles>().get_panel();

    walk.go_home();
    home.set_panel(style_panel);
    walk.wait(Duration::from_millis(600));
    walk.take("sheet", "style");

    let done = walk.named("Done").unwrap();
    let head = LogicalPoint::new(PHONE.width as f32 / 3.0, done.center().y);

    walk.drag(head, 0.0, 180.0);
    walk.wait(Duration::from_millis(600));

    assert_eq!(home.get_panel(), 0);
}

#[test]
fn a_finger_just_beside_a_small_control_presses_it() {
    if !runs_alone("a_finger_just_beside_a_small_control_presses_it") {
        return;
    }

    let walk = Walk::new(PHONE);
    let lists = walk.ui.global::<MyListsData>();
    let select = walk.ui.global::<SelectMenu>();
    let home = walk.ui.global::<HomeData>();

    let tap_edge = |name: &str| {
        let area = walk.named(name).unwrap();

        assert!(area.height() >= FINGER, "{name}: {area:?}");

        walk.tap(LogicalPoint::new(area.center().x, area.min_y() + 0.5));
        walk.wait(Duration::from_millis(600));
    };

    walk.settle();
    walk.open(Page::MyLists(Default::default()), PageKind::MyLists);
    tap_edge("List");

    assert!(select.get_open());

    for option in select.get_options().iter() {
        let row = walk.named(&option).unwrap();

        assert!(row.height() >= FINGER, "{option}: {row:?}");
    }

    select.set_open(false);
    walk.wait(Duration::from_millis(600));
    tap_edge("Manga");

    assert_eq!(lists.get_tab(), 1);

    lists.set_filters_open(true);
    walk.wait(Duration::from_millis(600));
    tap_edge("Done");

    assert!(!lists.get_filters_open());

    lists.set_menu_open(true);
    walk.wait(Duration::from_millis(600));

    let edit = walk.named("Edit list entry").unwrap();

    assert!(edit.height() >= FINGER, "{edit:?}");

    walk.go_home();
    home.invoke_open_panel(2);
    walk.wait(Duration::from_millis(600));
    tap_edge("Close");

    assert_eq!(home.get_panel(), 0);
}

#[test]
fn a_flick_puts_a_notification_away() {
    if !runs_alone("a_flick_puts_a_notification_away") {
        return;
    }

    let walk = Walk::new(PHONE);
    let notices = walk.ui.global::<NoticeData>();
    let dismissed = Rc::new(Cell::new(0));
    let kept = dismissed.clone();
    let heading = "Glass Harbor is on your list";

    let flick = |id: i32, across: f32, down: f32| {
        notices.set_toasts(ModelRc::new(VecModel::from(vec![NoticeRow {
            id,
            slot: id,
            heading: heading.into(),
            ..Default::default()
        }])));
        walk.wait(Duration::from_millis(600));
        walk.drag(walk.words(heading).unwrap().center(), across, down);
        notices.set_toasts(ModelRc::default());
        walk.wait(Duration::from_millis(600));

        dismissed.take()
    };

    walk.settle();
    notices.on_dismiss(move |id| kept.set(id));

    assert_eq!(flick(1, 24.0, 0.0), 0, "a slip");
    assert_eq!(flick(2, 0.0, 120.0), 0, "a pull down");
    assert_eq!(flick(3, 120.0, 0.0), 3, "to the right");
    assert_eq!(flick(4, -120.0, 0.0), 4, "to the left");
    assert_eq!(flick(5, 0.0, -40.0), 5, "up");
}

#[test]
fn a_list_in_a_sheet_scrolls_and_leaves_the_sheet_open() {
    if !runs_alone("a_list_in_a_sheet_scrolls_and_leaves_the_sheet_open") {
        return;
    }

    let walk = Walk::new(PHONE);
    let settings = walk.ui.global::<SettingsData>();
    let line = |index: usize| format!("Line {index} of a long licence");
    let text: Vec<_> = (0..200).map(line).collect();

    walk.settle();
    walk.open(Page::Settings(SettingsTab::App), PageKind::Settings);
    settings.set_license_title("Licence".into());
    settings.set_license(text.join("\n").into());
    walk.wait(Duration::from_millis(600));

    let grip = walk.grip();
    let middle = LogicalPoint::new(grip.x, grip.y + 300.0);

    walk.take("sheet", "list");
    walk.drag(middle, 0.0, -200.0);

    assert!(!settings.get_license().is_empty(), "a list pushed up");

    walk.drag(middle, 0.0, 150.0);

    assert!(!settings.get_license().is_empty(), "a list pulled down");

    walk.drag(grip, 0.0, 180.0);
    walk.wait(Duration::from_millis(600));

    assert!(settings.get_license().is_empty(), "a pull at the title");
}

#[test]
fn a_phone_searches_with_one_row_of_choices() {
    if !runs_alone("a_phone_searches_with_one_row_of_choices") {
        return;
    }

    let walk = Walk::new(PHONE);
    let page = Page::Search {
        conditions: Default::default(),
        advanced: false,
    };

    walk.settle();
    walk.open(page, PageKind::Search);
    walk.take("search", "choices");

    let filters = walk.named("Filters").unwrap();
    let everything = walk.named("Everything").unwrap();

    assert!(filters.max_x() < PHONE.width as f32 / 2.0, "{filters:?}");
    assert_eq!(filters.min_y(), everything.min_y());
    assert!(walk.named("Advanced").is_none());

    for _ in 0..3 {
        walk.drag(everything.center(), -150.0, 0.0);
    }

    let advanced = walk.named("Advanced").unwrap();

    assert_eq!(filters.min_y(), advanced.min_y());
}

#[test]
fn the_filters_of_a_search_stay_in_one_row_on_a_phone() {
    if !runs_alone("the_filters_of_a_search_stay_in_one_row_on_a_phone") {
        return;
    }

    let walk = Walk::new(PHONE);
    let search = walk.ui.global::<SearchData>();
    let page = Page::Search {
        conditions: Default::default(),
        advanced: false,
    };
    let chip = |label: &str| SearchChip {
        label: label.into(),
        ..Default::default()
    };
    let chosen = ["Finished", "Fantasy", "Adventure", "From 2015 to 2024"];

    walk.settle();
    walk.open(page, PageKind::Search);
    search.set_active(ModelRc::new(VecModel::from(
        chosen.map(chip).into_iter().collect::<Vec<_>>(),
    )));
    walk.wait(Duration::from_millis(600));
    walk.take("search", "filters");

    let first = walk.named(chosen[0]).unwrap();
    let third = walk.named(chosen[2]).unwrap();

    assert_eq!(first.min_y(), third.min_y());

    walk.drag(first.center(), -250.0, 0.0);

    let last = walk.named(chosen[3]).unwrap();

    assert_eq!(first.min_y(), last.min_y());
    assert!(last.max_x() <= PHONE.width as f32, "{last:?}");
}

#[test]
fn a_phone_without_a_server_shows_its_statistics_once() {
    if !runs_alone("a_phone_without_a_server_shows_its_statistics_once") {
        return;
    }

    let mut walk = Walk::new(PHONE);
    let shows = |walk: &Walk, words: &str| walk.words(words).is_some();

    walk.settle();
    walk.open(Page::Stats, PageKind::Stats);
    walk.wait(Duration::from_secs(1));
    walk.take("stats", "once");

    assert!(shows(&walk, "Watched in Akaru"));
    assert!(shows(&walk, "Show episodes"));
    assert!(!shows(&walk, "Overview"));

    walk.turn(TABLET);
    walk.settle();

    assert!(shows(&walk, "Overview"));
}

#[test]
fn a_library_of_a_phone_begins_with_its_titles() {
    if !runs_alone("a_library_of_a_phone_begins_with_its_titles") {
        return;
    }

    let walk = Walk::new(PHONE);
    let mut low = Vec::new();

    seed_pictures(&walk.session);
    walk.go_home();
    for style in walk.looks() {
        walk.wear(style);
        walk.open(Page::library("all"), PageKind::Library);
        walk.take("library", style.key);

        let field = walk.words("Search this library").unwrap();

        if field.max_y() > PHONE.height as f32 / 3.0 {
            low.push(format!("{}: {field:?}", style.key));
        }
    }

    assert!(low.is_empty(), "{low:#?}");
}

#[test]
fn an_album_of_a_phone_shows_all_it_can_do_and_goes_back_at_the_thumb() {
    if !runs_alone("an_album_of_a_phone_shows_all_it_can_do_and_goes_back_at_the_thumb") {
        return;
    }

    let walk = Walk::new(PHONE);
    let music = walk.ui.global::<MusicData>();
    let song = |index: usize| MusicCardData {
        title: numbered(index),
        position: slint::format!("{}", index + 1),
        duration: "3:21".into(),
        ..Default::default()
    };

    walk.settle();
    walk.open(Page::Music, PageKind::Music);

    assert!(!walk.ui.global::<Form>().get_back_shown());

    music.set_mode(MusicMode::Album);
    music.set_notice(Default::default());
    music.set_cards(Default::default());
    music.set_header(MusicCardData {
        title: "Music for Empty Stations".into(),
        subtitle: "Paper Lanterns".into(),
        ..Default::default()
    });
    music.set_tracks(numbered_rows(song));
    walk.wait(Duration::from_millis(600));
    walk.take("album", "tracks");

    assert!(walk.ui.global::<Form>().get_back_shown());
    assert!(walk.named("Back").unwrap().min_y() > PHONE.height as f32 - BAR);

    for name in [
        "Play",
        "Shuffle",
        "Instant mix",
        "Play next",
        "Add to queue",
    ] {
        let place = walk.named(name).unwrap();

        assert!(place.min_x() >= 20.0, "{name}: {place:?}");
        assert!(
            place.max_x() <= PHONE.width as f32 - 20.0,
            "{name}: {place:?}"
        );
        assert!(place.height() >= FINGER, "{name}: {place:?}");
    }
}

#[test]
fn a_shared_file_keeps_its_name_on_a_phone() {
    if !runs_alone("a_shared_file_keeps_its_name_on_a_phone") {
        return;
    }

    let name = "Orbital Garden, episode 1";
    let walk = Walk::new(PHONE);
    let link = walk.ui.global::<LinkData>();
    let file = LinkFileRow {
        name: name.into(),
        size: "1.4 GB".into(),
        ..Default::default()
    };

    walk.settle();
    link.set_open(true);
    link.set_tab(1);
    link.set_local_library(true);
    link.set_library("Shared by me".into());
    link.set_files(ModelRc::new(VecModel::from(vec![file])));
    walk.wait(Duration::from_millis(600));
    walk.take("link", "files");

    let words = walk.words(name).unwrap();
    let play = walk.named(&format!("Play {name}")).unwrap();

    assert!(words.width() > 180.0, "{words:?}");
    assert!(!words.intersects(&play), "{words:?} {play:?}");
}

#[test]
fn a_light_phone_is_light_on_every_page() {
    const BRIGHT: u8 = 200;

    if !runs_alone("a_light_phone_is_light_on_every_page") {
        return;
    }

    let walk = Walk::new(PHONE);
    let mut settings = ProfileSettings::default();
    let mut dark = Vec::new();

    settings.interface.theme.preset = ThemePreset::Default;
    settings.interface.theme.scheme = ThemeScheme::Light;

    walk.settle();
    for style in ["floating", "cinema", "big-type"] {
        settings.appearance.style = style.into();
        appearance::apply(&walk.ui, &settings, &[]);

        for (page, kind) in pages() {
            walk.open(page, kind);
            walk.take(&format!("light-{style}"), &format!("{kind:?}"));

            let row = (PHONE.height - 4) * PHONE.width;
            let foot = walk.pump.pixels.borrow()[row as usize + 4];

            if [foot.r, foot.g, foot.b].iter().any(|part| *part < BRIGHT) {
                dark.push(format!("{style} {kind:?}: {foot:?}"));
            }
        }
    }

    assert!(dark.is_empty(), "{dark:#?}");
}

#[test]
fn a_tap_at_the_clock_leads_to_the_top_of_every_page() {
    if !runs_alone("a_tap_at_the_clock_leads_to_the_top_of_every_page") {
        return;
    }

    let walk = Walk::new(PHONE);
    let place = walk.ui.global::<PagePlace>();
    let middle = LogicalPoint::new(PHONE.width as f32 / 2.0, PHONE.height as f32 * 0.6);
    let mut low = Vec::new();
    let mut returned = 0;

    walk.settle();
    for (page, kind) in pages() {
        walk.open(page, kind);

        let Some(scroller) = walk.page_scroller() else {
            continue;
        };

        walk.drag(middle, 0.0, -300.0);
        walk.wait(TURN);

        if scroll_of(&scroller).1 > -40.0 {
            continue;
        }

        place.invoke_return_to_top();
        walk.wait(Duration::from_millis(1200));

        let left = scroll_of(&scroller).1;

        if left < -1.0 {
            low.push(format!("{kind:?}: {left}"));
        }
        returned += 1;
    }

    assert!(low.is_empty(), "{low:#?}");
    assert!(returned > 5, "{returned}");
}

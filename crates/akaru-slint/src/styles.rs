use std::{num::NonZeroUsize, rc::Rc};

use akaru_app::HomeSection;
use akaru_focus::{Direction, Focus, Row, RowId};
use slint::{ComponentHandle, Image, Model, ModelExt, ModelRc, VecModel, Weak};

use crate::{
    AppWindow, BackdropForm, CaptionForm, ControlForm, Episode, EpisodeForm, Feed, Form,
    HeadingForm, HomeRail, LiftForm, PlayerForm, SectionForm, StyleOption, StylePreviewBlock,
    Styles, SurfaceForm, TabForm, TitleForm, navigation_look, pages::Context,
};

macro_rules! styles {
    ($($name:ident),+ $(,)?) => {
        $(mod $name;)+

        pub(crate) const STYLES: &[Style] = &[$($name::STYLE),+];
    };
}

macro_rules! look {
    ($($field:ident: $kind:ty, $get:ident, $set:ident;)+) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub(crate) struct Look {
            $(pub $field: $kind,)+
        }

        impl Look {
            fn show(&self, ui: &AppWindow) {
                let look = ui.global::<crate::Look>();

                $(look.$set(self.$field);)+
            }

            #[cfg(test)]
            pub fn shown(ui: &AppWindow) -> Self {
                let look = ui.global::<crate::Look>();

                Self { $($field: look.$get(),)+ }
            }
        }
    };
}

look! {
    card_corner: f32, get_card_corner, set_card_corner;
    panel_corner: f32, get_panel_corner, set_panel_corner;
    row_corner: f32, get_row_corner, set_row_corner;
    control_corner: f32, get_control_corner, set_control_corner;
    surface: SurfaceForm, get_surface, set_surface;
    control: ControlForm, get_control, set_control;
    tabs: TabForm, get_tabs, set_tabs;
    heading: HeadingForm, get_heading, set_heading;
    page_size: f32, get_page_size, set_page_size;
    page_weight: i32, get_page_weight, set_page_weight;
    page_tracking: f32, get_page_tracking, set_page_tracking;
    section: SectionForm, get_section, set_section;
    section_size: f32, get_section_size, set_section_size;
    section_weight: i32, get_section_weight, set_section_weight;
    spacing: f32, get_spacing, set_spacing;
    page_margin: f32, get_page_margin, set_page_margin;
    grid_gap: f32, get_grid_gap, set_grid_gap;
    row_height: f32, get_row_height, set_row_height;
    card_size: f32, get_card_size, set_card_size;
    caption: CaptionForm, get_caption, set_caption;
    lift: LiftForm, get_lift, set_lift;
    episodes: EpisodeForm, get_episodes, set_episodes;
    backdrop: BackdropForm, get_backdrop, set_backdrop;
    backdrop_strength: f32, get_backdrop_strength, set_backdrop_strength;
    title_form: TitleForm, get_title_form, set_title_form;
    player_form: PlayerForm, get_player_form, set_player_form;
}

const PILL: f32 = 999.0;
const SEMIBOLD: i32 = 600;
const BOLD: i32 = 700;

impl Look {
    const FLOATING: Self = Self {
        card_corner: 12.0,
        panel_corner: 20.0,
        row_corner: 12.0,
        control_corner: PILL,
        surface: SurfaceForm::Glass,
        control: ControlForm::Pill,
        tabs: TabForm::Boxed,
        heading: HeadingForm::Plain,
        page_size: 30.0,
        page_weight: BOLD,
        page_tracking: 0.0,
        section: SectionForm::Plain,
        section_size: 22.0,
        section_weight: SEMIBOLD,
        spacing: 1.0,
        page_margin: 1.0,
        grid_gap: 20.0,
        row_height: 60.0,
        card_size: 1.0,
        caption: CaptionForm::Below,
        lift: LiftForm::Zoom,
        episodes: EpisodeForm::Columns,
        backdrop: BackdropForm::Top,
        backdrop_strength: 1.0,
        title_form: TitleForm::Refined,
        player_form: PlayerForm::Islands,
    };
}

styles![
    floating, poster, cinema, big_type, mosaic, stage, magazine, compact, today,
];

pub(crate) struct Style {
    pub key: &'static str,
    pub name: &'static str,
    pub line: &'static str,
    pub preview: &'static [Block],
    pub follows: bool,
    pub words: bool,
    pub look: Look,
    pub navigation: Option<navigation_look::Look>,
    pub shows_day: bool,
    pub order: fn(Stops) -> Vec<Row>,
    pub arrange: fn(&[HomeRail]) -> Vec<i32>,
    pub step: fn(&[Row], Focus, Direction) -> Move,
    pub prepare: fn(&AppWindow),
    pub connect: fn(&Rc<Context>, &AppWindow),
    pub activate: fn(&AppWindow, Focus) -> bool,
    pub artwork: fn(&AppWindow, &str, &Image),
    pub phone: Option<&'static Style>,
}

impl Style {
    const PLAIN: Self = Self {
        key: "",
        name: "",
        line: "",
        preview: &[],
        follows: false,
        words: false,
        look: Look::FLOATING,
        navigation: None,
        shows_day: false,
        order: Stops::stacked,
        arrange: |_| Vec::new(),
        step: |_, _, _| Move::Usual,
        prepare: |_| {},
        connect: |_, _| {},
        activate: |_, _| false,
        artwork: |_, _, _| {},
        phone: None,
    };
}

pub(crate) struct Block(f32, f32, f32, f32, f32);

#[allow(dead_code)]
pub(crate) struct Stops {
    pub feature: Option<Row>,
    pub tools: Option<Row>,
    pub shelves: Vec<Shelf>,
    pub lead: usize,
    pub lead_first: usize,
    pub lanes: Option<(RowId, NonZeroUsize)>,
    pub day: Option<DayRows>,
}

pub(crate) struct DayRows {
    pub stops: Row,
    pub week: Option<Row>,
    pub stacked: bool,
}

#[allow(dead_code)]
pub(crate) struct Shelf {
    pub section: Option<HomeSection>,
    pub row: Row,
    pub state: ShelfState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShelfState {
    Ready,
    Loading,
    Retry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum Move {
    Usual,
    Stay,
    To(RowId, usize),
    Enter(RowId, usize),
    Leave,
}

impl Stops {
    pub fn stacked(self) -> Vec<Row> {
        self.feature
            .into_iter()
            .chain(self.tools)
            .chain(self.shelves.into_iter().map(|shelf| shelf.row))
            .collect()
    }
}

pub(crate) fn of(key: &str) -> &'static Style {
    find(STYLES, key)
}

fn find<'a>(styles: &'a [Style], key: &str) -> &'a Style {
    styles
        .iter()
        .find(|style| style.key == key)
        .unwrap_or(&styles[0])
}

pub(crate) fn fitting(ui: &AppWindow, key: &str) -> &'static Style {
    for_form(key, ui.global::<Form>().get_phone())
}

fn for_form(key: &str, phone: bool) -> &'static Style {
    if !phone {
        return of(key);
    }

    of(key)
        .phone
        .or(STYLES[0].phone)
        .expect("the first style has a phone form")
}

pub(crate) fn offered(phone: bool) -> impl Iterator<Item = &'static Style> {
    STYLES
        .iter()
        .filter_map(move |style| if phone { style.phone } else { Some(style) })
}

pub(crate) fn shown(ui: &AppWindow) -> &'static Style {
    fitting(ui, &ui.global::<Styles>().get_key())
}

pub(crate) fn bind_feeds(ui: &AppWindow) {
    let feed = ui.global::<Feed>();

    feed.on_as_rails(|shelves, states| {
        shelves.model_tracker().track_row_count_changes();

        let rails = (0..shelves.row_count())
            .filter_map(|index| {
                let shelf = shelves.row_data_tracked(index)?;
                let phase = states.row_data_tracked(index).unwrap_or_default();

                Some(HomeRail {
                    row: index as i32 + 1,
                    loading: phase == 1,
                    failed: phase == 2,
                    empty: if phase == 2 {
                        "This list couldn’t be loaded"
                    } else {
                        "No novels in this genre yet"
                    }
                    .into(),
                    title: shelf.title,
                    posters: shelf.entries,
                    ..Default::default()
                })
            })
            .collect::<Vec<_>>();
        ModelRc::new(VecModel::from(rails))
    });
    feed.on_names_of(|rails| {
        rails.model_tracker().track_row_count_changes();

        let names = (0..rails.row_count())
            .filter_map(|index| rails.row_data_tracked(index))
            .map(|rail| rail.title)
            .collect::<Vec<_>>();
        ModelRc::new(VecModel::from(names))
    });
    feed.on_as_lead(|posters| {
        ModelRc::new(posters.map(|poster| Episode {
            id: poster.id,
            series: poster.title,
            title: poster.season,
            badge: poster.action,
            progress: poster.progress,
            backdrop_url: poster.banner_url,
            thumbnail: poster.cover,
            ..Default::default()
        }))
    });
}

pub(crate) fn apply(ui: &AppWindow, style: &Style) {
    style.look.show(ui);
    ui.global::<Styles>().set_key(style.key.into());
}

pub(crate) fn by_name(name: &str) -> Option<&'static Style> {
    [false, true]
        .into_iter()
        .flat_map(offered)
        .find(|style| style.name == name)
}

pub(crate) fn offer(ui: &AppWindow) {
    bind_feeds(ui);
    for style in STYLES {
        (style.prepare)(ui);
    }

    list(ui);

    let weak = ui.as_weak();
    let styles = ui.global::<Styles>();

    styles.on_arrange(move |key, rails| {
        rails.model_tracker().track_row_count_changes();

        let shown_rails: Vec<_> = (0..rails.row_count())
            .filter_map(|index| rails.row_data_tracked(index))
            .collect();

        ModelRc::new(VecModel::from((arranging(&weak, &key).arrange)(
            &shown_rails,
        )))
    });
}

fn arranging(ui: &Weak<AppWindow>, key: &str) -> &'static Style {
    ui.upgrade().map_or_else(|| of(key), |ui| fitting(&ui, key))
}

pub(crate) fn list(ui: &AppWindow) {
    let options = offered(ui.global::<Form>().get_phone())
        .map(|style| StyleOption {
            key: style.key.into(),
            name: style.name.into(),
            line: style.line.into(),
            preview: ModelRc::new(VecModel::from(
                style
                    .preview
                    .iter()
                    .map(|&Block(x, y, width, height, light)| StylePreviewBlock {
                        x,
                        y,
                        width,
                        height,
                        light,
                    })
                    .collect::<Vec<_>>(),
            )),
        })
        .collect::<Vec<_>>();

    ui.global::<Styles>()
        .set_options(ModelRc::new(VecModel::from(options)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removed_style_falls_back_to_the_first() {
        let without_last = &STYLES[..STYLES.len() - 1];
        let removed = STYLES[STYLES.len() - 1].key;

        assert_eq!(find(STYLES, removed).key, removed);
        assert_eq!(find(without_last, removed).key, "floating");
        assert_eq!(of("").key, "floating");
        assert_eq!(of("never-existed").key, "floating");
    }

    #[test]
    fn a_style_without_a_phone_form_shows_the_first_one_on_a_phone() {
        assert_eq!(for_form("stage", false).key, "stage");
        assert_eq!(for_form("stage", true).key, "floating");
        assert_eq!(for_form("stage", true).name, "Deck");
        assert!(offered(true).count() < offered(false).count());
        assert_eq!(by_name("Deck").map(|style| style.key), Some("floating"));
    }

    #[test]
    fn a_phone_form_keeps_the_key_of_its_style_and_brings_its_navigation() {
        for style in STYLES {
            if let Some(phone) = style.phone {
                assert_eq!(phone.key, style.key);
                assert!(phone.navigation.is_some(), "{}", style.key);
            }
        }
    }
}

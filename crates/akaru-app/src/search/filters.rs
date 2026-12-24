use akaru_anilist::{Bounds, BrowseFilter, MediaKind as AniListKind, MediaSort};

use super::{
    conditions::{
        AdultChoice, Country, LibraryChoice, ListChoice, ReleaseFormat, ReleaseSeason,
        ReleaseStatus, SearchArea, SearchConditions, SearchSort, SourceMaterial, Span, Wish,
        Wishes,
    },
    stage::SearchSlot,
};
use crate::{Availability, Card, ServerId, TitleKey, TitleKind};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum FilterId {
    Area,
    Genre,
    Tag,
    Year,
    Season,
    Format,
    Status,
    Parts,
    Minutes,
    Score,
    Material,
    Country,
    List,
    Library,
    Watched,
    Downloaded,
    Adult,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchFacets {
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub servers: Vec<(ServerId, String)>,
    pub areas: Vec<SearchArea>,
    pub adult: bool,
    pub lists: bool,
    pub this_year: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterOption {
    pub label: String,
    pub wish: Wish,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpanView {
    pub least: u16,
    pub most: u16,
    pub step: u16,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterView {
    Options(Vec<FilterOption>),
    Span(SpanView),
}

pub(super) struct Candidate<'a> {
    pub card: &'a Card,
    pub owned: bool,
    pub list: Option<ListChoice>,
}

type Ask = fn(&SearchConditions, AniListKind, &mut BrowseFilter);
type Accepts = fn(&SearchConditions, &Candidate<'_>) -> bool;

enum Control {
    Options {
        read: fn(&SearchConditions, &SearchFacets) -> Vec<FilterOption>,
        pick: fn(&mut SearchConditions, &SearchFacets, usize),
    },
    Span {
        limits: fn(&SearchConditions, &SearchFacets) -> (u16, u16, u16),
        read: fn(&SearchConditions) -> Span,
        write: fn(&mut SearchConditions, Span),
    },
}

enum Remote {
    Asks(Ask),
    Checks,
}

pub struct FilterSpec {
    pub id: FilterId,
    pub heading: &'static str,
    pub searchable: bool,
    areas: &'static [SearchArea],
    shown: fn(&SearchConditions, &SearchFacets) -> bool,
    control: Control,
    ask: Remote,
    accepts: Option<Accepts>,
    say: fn(&SearchConditions, &SearchFacets) -> Vec<Phrase>,
    drop: fn(&mut SearchConditions, &str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Phrase {
    Before(String),
    After {
        opening: String,
        joiner: &'static str,
        values: Vec<Value>,
        closing: &'static str,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Value {
    key: String,
    text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveFilter {
    pub id: FilterId,
    pub key: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentencePart {
    pub text: String,
    pub filter: Option<FilterId>,
    pub key: Option<String>,
}

const EVERY: &[SearchArea] = SearchArea::ALL;
const TITLES: &[SearchArea] = &[
    SearchArea::Everything,
    SearchArea::Anime,
    SearchArea::Films,
    SearchArea::Shows,
    SearchArea::Manga,
    SearchArea::Novels,
];
const LISTED: &[SearchArea] = &[
    SearchArea::Everything,
    SearchArea::Anime,
    SearchArea::Films,
    SearchArea::Manga,
    SearchArea::Novels,
];
const MOVING: &[SearchArea] = &[SearchArea::Anime, SearchArea::Films];
const COUNTED: &[SearchArea] = &[SearchArea::Anime, SearchArea::Manga, SearchArea::Novels];
const FORMATTED: &[SearchArea] = &[SearchArea::Everything, SearchArea::Anime, SearchArea::Manga];
const DATED: &[SearchArea] = &[
    SearchArea::Everything,
    SearchArea::Anime,
    SearchArea::Films,
    SearchArea::Shows,
    SearchArea::Manga,
    SearchArea::Novels,
    SearchArea::Music,
    SearchArea::Requests,
];
const SCORED: &[SearchArea] = &[
    SearchArea::Everything,
    SearchArea::Anime,
    SearchArea::Films,
    SearchArea::Manga,
    SearchArea::Novels,
    SearchArea::Requests,
];
const PLAYED: &[SearchArea] = &[
    SearchArea::Everything,
    SearchArea::Anime,
    SearchArea::Films,
    SearchArea::Shows,
];

pub static FILTERS: &[FilterSpec] = &[
    FilterSpec {
        id: FilterId::Area,
        heading: "Kind",
        searchable: false,
        areas: EVERY,
        shown: |_, _| true,
        control: Control::Options {
            read: |conditions, facets| {
                facets
                    .areas
                    .iter()
                    .map(|area| option(area.label(), *area == conditions.area))
                    .collect()
            },
            pick: |conditions, facets, index| {
                if let Some(area) = facets.areas.get(index) {
                    conditions.enter(*area);
                }
            },
        },
        ask: Remote::Checks,
        accepts: Some(|conditions, candidate| kind_fits(conditions.area, candidate.card)),
        say: |_, _| Vec::new(),
        drop: |conditions, _| conditions.enter(SearchArea::Everything),
    },
    FilterSpec {
        id: FilterId::Library,
        heading: "My library",
        searchable: false,
        areas: EVERY,
        shown: |conditions, _| {
            !matches!(
                conditions.area,
                SearchArea::Requests | SearchArea::Extensions
            )
        },
        control: Control::Options {
            read: |conditions, facets| {
                library_choices(facets)
                    .into_iter()
                    .map(|(choice, label)| {
                        option(&label, conditions.library.as_ref() == Some(&choice))
                    })
                    .collect()
            },
            pick: |conditions, facets, index| {
                let choice = library_choices(facets)
                    .into_iter()
                    .nth(index)
                    .map(|(choice, _)| choice);

                toggle(&mut conditions.library, choice);
            },
        },
        ask: Remote::Checks,
        accepts: Some(|conditions, candidate| {
            conditions
                .library
                .as_ref()
                .is_none_or(|choice| choice.fits(candidate.card, candidate.owned))
        }),
        say: |conditions, facets| {
            conditions
                .library
                .iter()
                .flat_map(|choice| {
                    let text = match choice {
                        LibraryChoice::Owned => "in my library".to_owned(),
                        LibraryChoice::Missing => "not in my library".to_owned(),
                        LibraryChoice::Device => "on this device".to_owned(),
                        LibraryChoice::Server(id) => format!("on {}", server_name(facets, id)),
                    };

                    single(text)
                })
                .collect()
        },
        drop: |conditions, _| conditions.library = None,
    },
    FilterSpec {
        id: FilterId::Genre,
        heading: "Genres",
        searchable: false,
        areas: TITLES,
        shown: |_, facets| !facets.genres.is_empty(),
        control: Control::Options {
            read: |conditions, facets| wishes(&conditions.genres, &facets.genres),
            pick: |conditions, facets, index| {
                if let Some(genre) = facets.genres.get(index) {
                    conditions.genres.turn(genre);
                }
            },
        },
        ask: Remote::Asks(|conditions, _, filter| {
            filter.genres.clone_from(&conditions.genres.with);
            filter
                .excluded_genres
                .clone_from(&conditions.genres.without);
        }),
        accepts: Some(|conditions, candidate| {
            let has = |wanted: &String| {
                candidate
                    .card
                    .genres
                    .iter()
                    .any(|genre| same_genre(genre, wanted))
            };

            conditions.genres.with.iter().all(has) && !conditions.genres.without.iter().any(has)
        }),
        say: |conditions, _| said_wishes(&conditions.genres),
        drop: |conditions, key| conditions.genres.set(key, Wish::Any),
    },
    FilterSpec {
        id: FilterId::Tag,
        heading: "Tags",
        searchable: true,
        areas: LISTED,
        shown: |_, facets| !facets.tags.is_empty(),
        control: Control::Options {
            read: |conditions, facets| wishes(&conditions.tags, &facets.tags),
            pick: |conditions, facets, index| {
                if let Some(tag) = facets.tags.get(index) {
                    conditions.tags.turn(tag);
                }
            },
        },
        ask: Remote::Asks(|conditions, _, filter| {
            filter.tags.clone_from(&conditions.tags.with);
            filter.excluded_tags.clone_from(&conditions.tags.without);
        }),
        accepts: None,
        say: |conditions, _| said_wishes(&conditions.tags),
        drop: |conditions, key| conditions.tags.set(key, Wish::Any),
    },
    FilterSpec {
        id: FilterId::Year,
        heading: "Year",
        searchable: false,
        areas: DATED,
        shown: |_, _| true,
        control: Control::Span {
            limits: |_, facets| (1950, facets.this_year + 2, 1),
            read: |conditions| conditions.years,
            write: |conditions, span| conditions.years = span,
        },
        ask: Remote::Asks(|conditions, _, filter| {
            let single =
                conditions.years.from.is_some() && conditions.years.from == conditions.years.to;

            if single && conditions.season.is_some() {
                filter.year = conditions.years.from;
            } else {
                filter.first_year = conditions.years.from;
                filter.last_year = conditions.years.to;
            }
        }),
        accepts: Some(|conditions, candidate| {
            conditions.years.is_open()
                || (candidate.card.year > 0 && conditions.years.holds(candidate.card.year))
        }),
        say: |conditions, _| {
            said_span(conditions.years, |span| match (span.from, span.to) {
                (Some(from), Some(to)) if from == to => format!("from {from}"),
                (Some(from), Some(to)) => format!("from {from} to {to}"),
                (Some(from), None) => format!("from {from} on"),
                (None, Some(to)) => format!("up to {to}"),
                (None, None) => String::new(),
            })
        },
        drop: |conditions, _| conditions.years = Span::default(),
    },
    FilterSpec {
        id: FilterId::Season,
        heading: "Season",
        searchable: false,
        areas: MOVING,
        shown: |_, _| true,
        control: Control::Options {
            read: |conditions, _| {
                ReleaseSeason::ALL
                    .iter()
                    .map(|season| option(season.label(), conditions.season == Some(*season)))
                    .collect()
            },
            pick: |conditions, _, index| {
                toggle(
                    &mut conditions.season,
                    ReleaseSeason::ALL.get(index).copied(),
                );
            },
        },
        ask: Remote::Asks(|conditions, _, filter| {
            filter.season = conditions.season.map(ReleaseSeason::wire);
        }),
        accepts: None,
        say: |conditions, _| {
            conditions
                .season
                .iter()
                .flat_map(|season| single(format!("in {}", season.label().to_lowercase())))
                .collect()
        },
        drop: |conditions, _| conditions.season = None,
    },
    FilterSpec {
        id: FilterId::Status,
        heading: "Status",
        searchable: false,
        areas: LISTED,
        shown: |_, _| true,
        control: Control::Options {
            read: |conditions, _| {
                many(
                    ReleaseStatus::ALL,
                    &conditions.statuses,
                    ReleaseStatus::label,
                )
            },
            pick: |conditions, _, index| flip(&mut conditions.statuses, ReleaseStatus::ALL, index),
        },
        ask: Remote::Asks(|conditions, _, filter| {
            filter.statuses = conditions
                .statuses
                .iter()
                .map(|status| status.wire())
                .collect();
        }),
        accepts: None,
        say: |conditions, _| {
            said_before(conditions.statuses.iter().map(|status| match status {
                ReleaseStatus::Finished => "finished",
                ReleaseStatus::Releasing => "releasing",
                ReleaseStatus::Upcoming => "upcoming",
                ReleaseStatus::Paused => "paused",
                ReleaseStatus::Cancelled => "cancelled",
            }))
        },
        drop: |conditions, key| {
            conditions.statuses.retain(|status| match status {
                ReleaseStatus::Finished => key != "finished",
                ReleaseStatus::Releasing => key != "releasing",
                ReleaseStatus::Upcoming => key != "upcoming",
                ReleaseStatus::Paused => key != "paused",
                ReleaseStatus::Cancelled => key != "cancelled",
            });
        },
    },
    FilterSpec {
        id: FilterId::Format,
        heading: "Format",
        searchable: false,
        areas: FORMATTED,
        shown: |_, _| true,
        control: Control::Options {
            read: |conditions, _| {
                many(
                    formats(conditions.area),
                    &conditions.formats,
                    ReleaseFormat::label,
                )
            },
            pick: |conditions, _, index| {
                let area = conditions.area;

                flip(&mut conditions.formats, formats(area), index);
            },
        },
        ask: Remote::Asks(|conditions, kind, filter| {
            let chosen = conditions
                .formats
                .iter()
                .copied()
                .filter(|format| format_kind(*format) == kind);

            filter.formats = chosen.map(ReleaseFormat::wire).collect();
        }),
        accepts: None,
        say: |conditions, _| {
            said_after(
                "released as",
                " or ",
                conditions.formats.iter().map(|format| Value {
                    key: format.label().to_owned(),
                    text: match format {
                        ReleaseFormat::Tv => "TV".to_owned(),
                        ReleaseFormat::Ova | ReleaseFormat::Ona => format!("an {}", format.label()),
                        other => format!("a {}", lowered(other.label())),
                    },
                }),
            )
        },
        drop: |conditions, key| conditions.formats.retain(|format| format.label() != key),
    },
    FilterSpec {
        id: FilterId::Parts,
        heading: "Episodes or chapters",
        searchable: false,
        areas: COUNTED,
        shown: |_, _| true,
        control: Control::Span {
            limits: |conditions, _| match conditions.area {
                SearchArea::Manga | SearchArea::Novels => (1, 500, 5),
                _ => (1, 200, 1),
            },
            read: |conditions| conditions.parts,
            write: |conditions, span| conditions.parts = span,
        },
        ask: Remote::Asks(|conditions, kind, filter| {
            let bounds = bounds(conditions.parts);

            match kind {
                AniListKind::Anime => filter.episodes = bounds,
                AniListKind::Manga => filter.chapters = bounds,
            }
        }),
        accepts: Some(|conditions, candidate| {
            conditions.parts.is_open()
                || u16::try_from(candidate.card.episode_count)
                    .is_ok_and(|count| count > 0 && conditions.parts.holds(count))
        }),
        say: |conditions, _| {
            let unit = match conditions.area {
                SearchArea::Manga | SearchArea::Novels => "chapters",
                _ => "episodes",
            };

            said_span(conditions.parts, |span| counted(span, unit))
        },
        drop: |conditions, _| conditions.parts = Span::default(),
    },
    FilterSpec {
        id: FilterId::Minutes,
        heading: "Episode length in minutes",
        searchable: false,
        areas: MOVING,
        shown: |_, _| true,
        control: Control::Span {
            limits: |_, _| (1, 180, 1),
            read: |conditions| conditions.minutes,
            write: |conditions, span| conditions.minutes = span,
        },
        ask: Remote::Asks(|conditions, _, filter| filter.minutes = bounds(conditions.minutes)),
        accepts: None,
        say: |conditions, _| said_span(conditions.minutes, |span| counted(span, "minutes each")),
        drop: |conditions, _| conditions.minutes = Span::default(),
    },
    FilterSpec {
        id: FilterId::Score,
        heading: "Score",
        searchable: false,
        areas: SCORED,
        shown: |_, _| true,
        control: Control::Span {
            limits: |_, _| (0, 100, 1),
            read: |conditions| conditions.score,
            write: |conditions, span| conditions.score = span,
        },
        ask: Remote::Asks(|conditions, _, filter| {
            filter.minimum_score = conditions
                .score
                .from
                .and_then(|score| u8::try_from(score).ok());
            filter.maximum_score = conditions
                .score
                .to
                .and_then(|score| u8::try_from(score).ok());
        }),
        accepts: Some(|conditions, candidate| {
            conditions.score.is_open()
                || candidate
                    .card
                    .score
                    .is_some_and(|score| conditions.score.holds(score.into()))
        }),
        say: |conditions, _| {
            said_span(conditions.score, |span| match (span.from, span.to) {
                (Some(from), Some(to)) => format!("scored {from} to {to}"),
                (Some(from), None) => format!("scored {from} or more"),
                (None, Some(to)) => format!("scored {to} or less"),
                (None, None) => String::new(),
            })
        },
        drop: |conditions, _| conditions.score = Span::default(),
    },
    FilterSpec {
        id: FilterId::Material,
        heading: "Based on",
        searchable: false,
        areas: LISTED,
        shown: |_, _| true,
        control: Control::Options {
            read: |conditions, _| {
                many(
                    SourceMaterial::ALL,
                    &conditions.material,
                    SourceMaterial::label,
                )
            },
            pick: |conditions, _, index| flip(&mut conditions.material, SourceMaterial::ALL, index),
        },
        ask: Remote::Asks(|conditions, _, filter| {
            filter.materials = conditions
                .material
                .iter()
                .map(|material| material.wire())
                .collect();
        }),
        accepts: None,
        say: |conditions, _| {
            said_after(
                "based on",
                " or ",
                conditions.material.iter().map(|material| Value {
                    key: material.label().to_owned(),
                    text: match material {
                        SourceMaterial::Original => "an original story".to_owned(),
                        SourceMaterial::Anime => "an anime".to_owned(),
                        SourceMaterial::LiveAction => "live action".to_owned(),
                        SourceMaterial::Other => "something else".to_owned(),
                        other => format!("a {}", other.label().to_lowercase()),
                    },
                }),
            )
        },
        drop: |conditions, key| {
            conditions
                .material
                .retain(|material| material.label() != key)
        },
    },
    FilterSpec {
        id: FilterId::Country,
        heading: "Country",
        searchable: false,
        areas: LISTED,
        shown: |_, _| true,
        control: Control::Options {
            read: |conditions, _| many(Country::ALL, &conditions.countries, Country::label),
            pick: |conditions, _, index| flip(&mut conditions.countries, Country::ALL, index),
        },
        ask: Remote::Asks(|conditions, _, filter| {
            filter.countries = conditions
                .countries
                .iter()
                .map(|country| country.wire().to_owned())
                .collect();
        }),
        accepts: None,
        say: |conditions, _| {
            said_after(
                "made in",
                " or ",
                conditions.countries.iter().map(|country| Value {
                    key: country.label().to_owned(),
                    text: country.label().to_owned(),
                }),
            )
        },
        drop: |conditions, key| {
            conditions
                .countries
                .retain(|country| country.label() != key)
        },
    },
    FilterSpec {
        id: FilterId::List,
        heading: "My list",
        searchable: false,
        areas: LISTED,
        shown: |_, facets| facets.lists,
        control: Control::Options {
            read: |conditions, _| {
                LISTS
                    .iter()
                    .map(|(choice, label, _)| option(label, conditions.list == Some(*choice)))
                    .collect()
            },
            pick: |conditions, _, index| {
                toggle(
                    &mut conditions.list,
                    LISTS.get(index).map(|(choice, ..)| *choice),
                );
            },
        },
        ask: Remote::Checks,
        accepts: Some(|conditions, candidate| {
            conditions
                .list
                .is_none_or(|choice| list_fits(choice, candidate.list))
        }),
        say: |conditions, _| {
            LISTS
                .iter()
                .filter(|(choice, ..)| conditions.list == Some(*choice))
                .flat_map(|(_, _, text)| single((*text).to_owned()))
                .collect()
        },
        drop: |conditions, _| conditions.list = None,
    },
    FilterSpec {
        id: FilterId::Watched,
        heading: "Watched",
        searchable: false,
        areas: PLAYED,
        shown: |_, _| true,
        control: Control::Options {
            read: |conditions, _| yes_or_no(conditions.watched, "Watched", "Not watched"),
            pick: |conditions, _, index| toggle(&mut conditions.watched, Some(index == 0)),
        },
        ask: Remote::Checks,
        accepts: Some(|conditions, candidate| {
            conditions.watched.is_none_or(|watched| {
                watched == (candidate.card.watched || candidate.list == Some(ListChoice::Finished))
            })
        }),
        say: |conditions, _| said_choice(conditions.watched, "already watched", "not watched yet"),
        drop: |conditions, _| conditions.watched = None,
    },
    FilterSpec {
        id: FilterId::Downloaded,
        heading: "Downloaded",
        searchable: false,
        areas: PLAYED,
        shown: |_, _| true,
        control: Control::Options {
            read: |conditions, _| yes_or_no(conditions.downloaded, "Downloaded", "Not downloaded"),
            pick: |conditions, _, index| toggle(&mut conditions.downloaded, Some(index == 0)),
        },
        ask: Remote::Checks,
        accepts: Some(|conditions, candidate| {
            conditions
                .downloaded
                .is_none_or(|downloaded| downloaded == on_device(candidate.card))
        }),
        say: |conditions, _| said_choice(conditions.downloaded, "downloaded", "not downloaded"),
        drop: |conditions, _| conditions.downloaded = None,
    },
    FilterSpec {
        id: FilterId::Adult,
        heading: "Adult titles",
        searchable: false,
        areas: LISTED,
        shown: |_, facets| facets.adult,
        control: Control::Options {
            read: |conditions, _| {
                [
                    ("Leave out", AdultChoice::Without),
                    ("Only these", AdultChoice::Only),
                ]
                .into_iter()
                .map(|(label, choice)| option(label, conditions.adult == Some(choice)))
                .collect()
            },
            pick: |conditions, _, index| {
                let choice = [AdultChoice::Without, AdultChoice::Only]
                    .get(index)
                    .copied();

                toggle(&mut conditions.adult, choice);
            },
        },
        ask: Remote::Asks(|conditions, _, filter| match conditions.adult {
            None => {}
            Some(AdultChoice::Without) => filter.is_adult = false,
            Some(AdultChoice::Only) => filter.only_adult = true,
        }),
        accepts: None,
        say: |conditions, _| {
            conditions
                .adult
                .iter()
                .flat_map(|choice| {
                    single(
                        match choice {
                            AdultChoice::Without => "without adult titles",
                            AdultChoice::Only => "for adults only",
                        }
                        .to_owned(),
                    )
                })
                .collect()
        },
        drop: |conditions, _| conditions.adult = None,
    },
];

const SAID: &[FilterId] = &[
    FilterId::Status,
    FilterId::Genre,
    FilterId::Tag,
    FilterId::Season,
    FilterId::Year,
    FilterId::Score,
    FilterId::Format,
    FilterId::Parts,
    FilterId::Minutes,
    FilterId::Material,
    FilterId::Country,
    FilterId::List,
    FilterId::Library,
    FilterId::Watched,
    FilterId::Downloaded,
    FilterId::Adult,
];

const LISTS: &[(ListChoice, &str, &str)] = &[
    (ListChoice::Planned, "Planned", "that I plan to start"),
    (
        ListChoice::Watching,
        "In progress",
        "that I am in the middle of",
    ),
    (ListChoice::Finished, "Finished", "that I have finished"),
    (ListChoice::Listed, "On my list", "on my list"),
    (ListChoice::Unlisted, "Not on my list", "not on my list"),
];

impl FilterSpec {
    pub fn find(id: FilterId) -> &'static Self {
        FILTERS
            .iter()
            .find(|spec| spec.id == id)
            .unwrap_or(&FILTERS[0])
    }

    pub fn fits(&self, conditions: &SearchConditions, facets: &SearchFacets) -> bool {
        self.areas.contains(&conditions.area) && (self.shown)(conditions, facets)
    }

    pub fn view(&self, conditions: &SearchConditions, facets: &SearchFacets) -> FilterView {
        match &self.control {
            Control::Options { read, .. } => FilterView::Options(read(conditions, facets)),
            Control::Span { limits, read, .. } => {
                let (least, most, step) = limits(conditions, facets);

                FilterView::Span(SpanView {
                    least,
                    most,
                    step,
                    span: read(conditions),
                })
            }
        }
    }

    pub fn pick(&self, conditions: &mut SearchConditions, facets: &SearchFacets, index: usize) {
        if let Control::Options { pick, .. } = &self.control {
            pick(conditions, facets, index);
        }
    }

    pub fn stretch(
        &self,
        conditions: &mut SearchConditions,
        facets: &SearchFacets,
        from: u16,
        to: u16,
    ) {
        if let Control::Span { limits, write, .. } = &self.control {
            let (least, most, _) = limits(conditions, facets);

            let span = Span {
                from: (from > least).then_some(from),
                to: (to < most).then_some(to),
            };

            write(conditions, span);
        }
    }

    fn active(&self, conditions: &SearchConditions, facets: &SearchFacets) -> bool {
        self.id != FilterId::Area
            && self.areas.contains(&conditions.area)
            && !(self.say)(conditions, facets).is_empty()
    }

    fn answered_by(&self, slot: SearchSlot) -> bool {
        match slot {
            SearchSlot::Anime | SearchSlot::Manga => true,
            SearchSlot::Library | SearchSlot::Servers => self.accepts.is_some(),
            SearchSlot::Requests => matches!(self.id, FilterId::Year | FilterId::Score),
            SearchSlot::Music => matches!(self.id, FilterId::Year | FilterId::Library),
            SearchSlot::WebNovels => matches!(
                self.id,
                FilterId::Genre | FilterId::Year | FilterId::Score | FilterId::Format
            ),
            SearchSlot::Extensions => false,
        }
    }
}

impl SearchConditions {
    pub fn enter(&mut self, area: SearchArea) {
        self.area = area;
        self.parts = Span::default();
        self.formats.retain(|format| formats(area).contains(format));
    }

    pub fn active(&self, facets: &SearchFacets) -> Vec<ActiveFilter> {
        self.said(facets)
            .flat_map(|(id, phrases)| {
                phrases.into_iter().flat_map(move |phrase| match phrase {
                    Phrase::Before(text) => vec![ActiveFilter {
                        id,
                        label: capitalized(&text),
                        key: text,
                    }],
                    Phrase::After {
                        opening,
                        values,
                        closing,
                        ..
                    } => values
                        .into_iter()
                        .map(|value| {
                            let label = match id {
                                FilterId::Genre | FilterId::Tag if opening == "without" => {
                                    format!("Not {}", value.text)
                                }
                                FilterId::Genre | FilterId::Tag => value.text,
                                _ => [opening.as_str(), &value.text, closing]
                                    .into_iter()
                                    .filter(|part| !part.is_empty())
                                    .collect::<Vec<_>>()
                                    .join(" "),
                            };

                            ActiveFilter {
                                id,
                                key: value.key,
                                label: capitalized(&label),
                            }
                        })
                        .collect(),
                })
            })
            .collect()
    }

    pub fn is_filtered(&self) -> bool {
        FILTERS
            .iter()
            .any(|spec| spec.active(self, &SearchFacets::default()))
    }

    pub fn remove(&mut self, id: FilterId, key: &str) {
        (FilterSpec::find(id).drop)(self, key);
    }

    pub fn reset(&mut self) {
        *self = Self {
            query: std::mem::take(&mut self.query),
            ..Self::default()
        };
    }

    pub fn sentence(&self, facets: &SearchFacets) -> Vec<SentencePart> {
        let mut before = Vec::new();
        let mut after = Vec::new();

        for (id, phrases) in self.said(facets) {
            for phrase in phrases {
                match phrase {
                    Phrase::Before(text) => before.push((id, text)),
                    Phrase::After {
                        opening,
                        joiner,
                        values,
                        closing,
                    } => after.push((id, opening, joiner, values, closing)),
                }
            }
        }

        let mut parts = Vec::new();
        let total = before.len();

        for (index, (id, text)) in before.into_iter().enumerate() {
            parts.push(SentencePart {
                text: text.clone(),
                filter: Some(id),
                key: Some(text),
            });
            parts.push(plain(if index + 1 < total { " or " } else { " " }));
        }
        parts.push(SentencePart {
            text: self.noun().to_owned(),
            filter: Some(FilterId::Area),
            key: None,
        });

        for (index, (id, opening, joiner, values, closing)) in after.into_iter().enumerate() {
            let last = values.len().saturating_sub(1);

            parts.push(plain(if index == 0 { " " } else { ", " }));
            if !opening.is_empty() {
                parts.push(plain(&format!("{opening} ")));
            }
            for (place, value) in values.into_iter().enumerate() {
                if place > 0 {
                    parts.push(plain(if place == last { joiner } else { ", " }));
                }
                parts.push(SentencePart {
                    text: value.text,
                    filter: Some(id),
                    key: Some(value.key),
                });
            }
            if !closing.is_empty() {
                parts.push(plain(&format!(" {closing}")));
            }
        }

        if let Some(first) = parts.first_mut() {
            first.text = capitalized(&first.text);
        }
        parts
    }

    pub fn sort_label(&self) -> &'static str {
        self.sort.label(self.reversed)
    }

    pub(super) fn unanswered(&self, slot: SearchSlot) -> Option<&'static str> {
        FILTERS
            .iter()
            .filter(|spec| spec.active(self, &SearchFacets::default()))
            .find(|spec| !spec.answered_by(slot))
            .map(|spec| spec.heading)
    }

    pub(super) fn has_formats_of(&self, kind: AniListKind) -> bool {
        let chosen = &self.formats;

        chosen.is_empty()
            || !FORMATTED.contains(&self.area)
            || chosen.iter().any(|format| format_kind(*format) == kind)
    }

    pub(super) fn browse(&self, kind: AniListKind, adult: bool) -> BrowseFilter {
        let mut filter = BrowseFilter {
            kind,
            search: (!self.text().is_empty()).then(|| self.text().to_owned()),
            is_adult: adult,
            sort: vec![self.sort.wire(self.text().is_empty(), self.reversed)],
            ..Default::default()
        };

        for spec in FILTERS
            .iter()
            .filter(|spec| spec.areas.contains(&self.area))
        {
            if let Remote::Asks(ask) = &spec.ask {
                ask(self, kind, &mut filter);
            }
        }
        if !adult {
            filter.is_adult = false;
            filter.only_adult = false;
        }
        if filter.formats.is_empty() {
            filter.formats = match self.area {
                SearchArea::Films => vec![ReleaseFormat::Film.wire()],
                SearchArea::Manga => {
                    vec![ReleaseFormat::Manga.wire(), ReleaseFormat::OneShot.wire()]
                }
                SearchArea::Novels => vec![ReleaseFormat::Novel.wire()],
                _ => Vec::new(),
            };
        }
        filter
    }

    pub(super) fn accepts(&self, candidate: &Candidate<'_>) -> bool {
        FILTERS
            .iter()
            .filter(|spec| spec.areas.contains(&self.area))
            .filter_map(|spec| spec.accepts)
            .all(|accepts| accepts(self, candidate))
    }

    pub(super) fn confirms(&self, candidate: &Candidate<'_>) -> bool {
        FILTERS
            .iter()
            .filter(|spec| spec.areas.contains(&self.area))
            .filter(|spec| spec.id != FilterId::Area && matches!(spec.ask, Remote::Checks))
            .filter_map(|spec| spec.accepts)
            .all(|accepts| accepts(self, candidate))
    }

    fn noun(&self) -> &'static str {
        match self.area {
            SearchArea::Everything => "everything",
            SearchArea::Anime => "anime",
            SearchArea::Films => "films",
            SearchArea::Shows => "TV shows",
            SearchArea::Manga => "manga",
            SearchArea::Novels => "novels",
            SearchArea::Music => "music",
            SearchArea::Requests => "titles to request",
            SearchArea::Extensions => "extensions",
        }
    }

    fn said(&self, facets: &SearchFacets) -> impl Iterator<Item = (FilterId, Vec<Phrase>)> {
        SAID.iter()
            .map(|id| FilterSpec::find(*id))
            .filter(|spec| spec.areas.contains(&self.area))
            .map(|spec| (spec.id, (spec.say)(self, facets)))
    }
}

impl SearchSort {
    pub const ALL: &'static [Self] = &[
        Self::Relevant,
        Self::Score,
        Self::Popular,
        Self::Trending,
        Self::Year,
        Self::Title,
    ];

    pub fn label(self, reversed: bool) -> &'static str {
        match (self, reversed) {
            (Self::Relevant, _) => "Best match",
            (Self::Score, false) => "Highest score",
            (Self::Score, true) => "Lowest score",
            (Self::Popular, false) => "Most popular",
            (Self::Popular, true) => "Least popular",
            (Self::Trending, false) => "Trending now",
            (Self::Trending, true) => "Least trending",
            (Self::Year, false) => "Newest first",
            (Self::Year, true) => "Oldest first",
            (Self::Title, false) => "Title A to Z",
            (Self::Title, true) => "Title Z to A",
        }
    }

    fn wire(self, browsing: bool, reversed: bool) -> MediaSort {
        match (self, reversed) {
            (Self::Relevant, _) if browsing => MediaSort::ScoreDesc,
            (Self::Relevant, _) => MediaSort::SearchMatch,
            (Self::Score, false) => MediaSort::ScoreDesc,
            (Self::Score, true) => MediaSort::Score,
            (Self::Popular, false) => MediaSort::PopularityDesc,
            (Self::Popular, true) => MediaSort::Popularity,
            (Self::Trending, false) => MediaSort::TrendingDesc,
            (Self::Trending, true) => MediaSort::Trending,
            (Self::Year, false) => MediaSort::StartDateDesc,
            (Self::Year, true) => MediaSort::StartDate,
            (Self::Title, false) => MediaSort::TitleRomaji,
            (Self::Title, true) => MediaSort::TitleRomajiDesc,
        }
    }
}

fn option(label: &str, chosen: bool) -> FilterOption {
    FilterOption {
        label: label.to_owned(),
        wish: if chosen { Wish::With } else { Wish::Any },
    }
}

fn wishes(chosen: &Wishes, names: &[String]) -> Vec<FilterOption> {
    names
        .iter()
        .map(|name| FilterOption {
            label: name.clone(),
            wish: chosen.of(name),
        })
        .collect()
}

fn many<T: Copy + PartialEq>(
    all: &[T],
    chosen: &[T],
    label: fn(T) -> &'static str,
) -> Vec<FilterOption> {
    all.iter()
        .map(|value| option(label(*value), chosen.contains(value)))
        .collect()
}

fn flip<T: Copy + PartialEq>(chosen: &mut Vec<T>, all: &[T], index: usize) {
    let Some(value) = all.get(index).copied() else {
        return;
    };

    if chosen.contains(&value) {
        chosen.retain(|other| *other != value);
    } else {
        chosen.push(value);
    }
}

fn toggle<T: PartialEq>(slot: &mut Option<T>, choice: Option<T>) {
    *slot = if *slot == choice { None } else { choice };
}

fn yes_or_no(chosen: Option<bool>, yes: &str, no: &str) -> Vec<FilterOption> {
    vec![
        option(yes, chosen == Some(true)),
        option(no, chosen == Some(false)),
    ]
}

fn formats(area: SearchArea) -> &'static [ReleaseFormat] {
    let split = ReleaseFormat::ALL.len() - 3;

    match area {
        SearchArea::Anime => &ReleaseFormat::ALL[..split],
        SearchArea::Manga => &ReleaseFormat::ALL[split..split + 2],
        SearchArea::Everything => ReleaseFormat::ALL,
        _ => &[],
    }
}

fn format_kind(format: ReleaseFormat) -> AniListKind {
    match format {
        ReleaseFormat::Manga | ReleaseFormat::OneShot | ReleaseFormat::Novel => AniListKind::Manga,
        _ => AniListKind::Anime,
    }
}

fn bounds(span: Span) -> Bounds {
    Bounds {
        least: span.from,
        most: span.to,
    }
}

fn library_choices(facets: &SearchFacets) -> Vec<(LibraryChoice, String)> {
    let shared = [
        (LibraryChoice::Owned, "In my library".to_owned()),
        (LibraryChoice::Missing, "Not in my library".to_owned()),
        (LibraryChoice::Device, "On this device".to_owned()),
    ];
    let servers = facets
        .servers
        .iter()
        .map(|(id, name)| (LibraryChoice::Server(id.clone()), name.clone()));

    shared.into_iter().chain(servers).collect()
}

fn server_name<'a>(facets: &'a SearchFacets, id: &'a ServerId) -> &'a str {
    facets
        .servers
        .iter()
        .find(|(server, _)| server == id)
        .map_or("a removed server", |(_, name)| name)
}

impl LibraryChoice {
    pub(super) fn fits(&self, card: &Card, owned: bool) -> bool {
        match self {
            Self::Owned => owned,
            Self::Missing => !owned,
            Self::Device => on_device(card),
            Self::Server(id) => card.playable_sources.iter().any(
                |source| matches!(source, Availability::ServerItem { server, .. } if server == id),
            ),
        }
    }
}

pub(super) fn on_device(card: &Card) -> bool {
    card.playable_sources
        .iter()
        .any(|source| matches!(source, Availability::LocalFile(_)))
}

fn list_fits(choice: ListChoice, state: Option<ListChoice>) -> bool {
    match choice {
        ListChoice::Listed => state.is_some(),
        ListChoice::Unlisted => state.is_none(),
        choice => state == Some(choice),
    }
}

fn kind_fits(area: SearchArea, card: &Card) -> bool {
    let kind = card.kind;
    let anime = kind == TitleKind::Anime
        || kind != TitleKind::Manga && matches!(card.key, TitleKey::AniList(_));

    match area {
        SearchArea::Everything => true,
        SearchArea::Anime => anime,
        SearchArea::Films => kind == TitleKind::Movie,
        SearchArea::Shows => kind == TitleKind::Show && !anime,
        SearchArea::Manga | SearchArea::Novels => kind == TitleKind::Manga,
        SearchArea::Music | SearchArea::Requests | SearchArea::Extensions => false,
    }
}

fn same_genre(left: &str, right: &str) -> bool {
    fn plain(genre: &str) -> String {
        let genre = genre.trim().to_lowercase();

        match genre.as_str() {
            "science fiction" | "sci fi" | "sci-fi & fantasy" => "sci-fi".to_owned(),
            _ => genre,
        }
    }

    plain(left) == plain(right)
}

fn single(text: String) -> Vec<Phrase> {
    vec![Phrase::After {
        opening: String::new(),
        joiner: "",
        values: vec![Value {
            key: text.clone(),
            text,
        }],
        closing: "",
    }]
}

fn said_before<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<Phrase> {
    texts.map(|text| Phrase::Before(text.to_owned())).collect()
}

fn said_after(
    opening: &str,
    joiner: &'static str,
    values: impl Iterator<Item = Value>,
) -> Vec<Phrase> {
    let values = values.collect::<Vec<_>>();

    if values.is_empty() {
        return Vec::new();
    }

    vec![Phrase::After {
        opening: opening.to_owned(),
        joiner,
        values,
        closing: "",
    }]
}

fn said_wishes(wishes: &Wishes) -> Vec<Phrase> {
    let named = |name: &String| Value {
        key: name.clone(),
        text: name.clone(),
    };

    [
        said_after("with", " and ", wishes.with.iter().map(named)),
        said_after("without", " or ", wishes.without.iter().map(named)),
    ]
    .concat()
}

fn said_span(span: Span, text: impl Fn(Span) -> String) -> Vec<Phrase> {
    if span.is_open() {
        Vec::new()
    } else {
        single(text(span))
    }
}

fn said_choice(chosen: Option<bool>, yes: &str, no: &str) -> Vec<Phrase> {
    chosen
        .into_iter()
        .flat_map(|chosen| single(if chosen { yes } else { no }.to_owned()))
        .collect()
}

fn counted(span: Span, unit: &str) -> String {
    match (span.from, span.to) {
        (Some(from), Some(to)) if from == to => format!("with {from} {unit}"),
        (Some(from), Some(to)) => format!("with {from} to {to} {unit}"),
        (Some(from), None) => format!("with at least {from} {unit}"),
        (None, Some(to)) => format!("with at most {to} {unit}"),
        (None, None) => String::new(),
    }
}

fn plain(text: &str) -> SentencePart {
    SentencePart {
        text: text.to_owned(),
        filter: None,
        key: None,
    }
}

fn lowered(label: &str) -> String {
    if label.starts_with("TV") {
        label.to_owned()
    } else {
        label.to_lowercase()
    }
}

fn capitalized(text: &str) -> String {
    let mut letters = text.chars();

    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

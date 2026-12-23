use std::{
    cell::RefCell,
    collections::HashMap,
    num::NonZeroUsize,
    rc::Rc,
    time::{Duration, Instant},
};

use akaru_app::{
    Card, HistoryChartKind, HistoryPoint, HistoryProvider, LibraryId, LibraryInventory,
    LibraryQuery, ProfileId, ServerId, ServerLibrary, ServerLibraryKind, TitleKind,
};
use akaru_focus::{Flow, Focus, Row, RowId, Target};
use futures_util::{StreamExt, stream};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};

use super::{Context, Controller, backdrop::Backdrop};
use crate::{
    AppWindow, Ids, LibrariesData, LibraryTile, StatsSource,
    artwork::Kind,
    focus::{self, Exit, PageFocus},
    navigation::Page,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shelf {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: Option<TitleKind>,
}

const MATCH_INBOX: i32 = -1;
const LOCAL_SOURCE: &str = "On this device";
const COVER_TTL: Duration = Duration::from_secs(600);
const EMPTY_COVER_TTL: Duration = Duration::from_secs(45);
const COVER_CACHE_LIMIT: usize = 128;
type CoverKey = (Option<ProfileId>, ServerId, LibraryId);

struct CoverSample {
    cards: Vec<Card>,
    total: Option<usize>,
    sampled: Instant,
}

#[derive(Default)]
pub(crate) struct LibraryCoverCache {
    samples: HashMap<CoverKey, CoverSample>,
    previous: HashMap<CoverKey, String>,
}

impl LibraryCoverCache {
    fn sample(&self, key: &CoverKey) -> Option<&CoverSample> {
        self.samples.get(key).filter(|sample| {
            let ttl = if sample.cards.len() > 1 {
                COVER_TTL
            } else {
                EMPTY_COVER_TTL
            };
            sample.sampled.elapsed() < ttl
        })
    }

    fn insert(&mut self, key: CoverKey, cards: Vec<Card>, total: Option<usize>) {
        if self.samples.len() >= COVER_CACHE_LIMIT
            && let Some(oldest) = self
                .samples
                .iter()
                .min_by_key(|(_, entry)| entry.sampled)
                .map(|(key, _)| key.clone())
        {
            self.samples.remove(&oldest);
            self.previous.remove(&oldest);
        }
        self.samples.insert(
            key,
            CoverSample {
                cards,
                total,
                sampled: Instant::now(),
            },
        );
    }
}

fn entropy() -> u64 {
    uuid::Uuid::new_v4().as_u128() as u64
}

// Keep the index, not just the URL: the spotlight needs the grid poster
// from this exact card, even when two candidates share a backdrop.
fn choose_artwork(choices: &[(String, bool)], previous: Option<&str>, seed: u64) -> Option<usize> {
    let pick = |wide_only: bool, new_only: bool| {
        let mut eligible = choices.iter().enumerate().filter(|(_, (url, wide))| {
            !url.is_empty()
                && (!wide_only || *wide)
                && (!new_only || previous != Some(url.as_str()))
        });

        let count = eligible.clone().count();
        (count > 0).then(|| eligible.nth((seed as usize) % count).unwrap().0)
    };
    pick(true, true)
        .or_else(|| pick(false, true))
        .or_else(|| pick(false, false))
}

#[cfg(test)]
#[test]
fn library_cover_prefers_landscapes_without_repeating_the_previous_pick() {
    let titles = vec![
        ("poster".to_owned(), false),
        ("landscape-one".to_owned(), true),
        ("".to_owned(), true),
        ("landscape-two".to_owned(), true),
    ];

    assert_eq!(choose_artwork(&titles, None, 0), Some(1));
    assert_eq!(choose_artwork(&titles, None, 1), Some(3));
    assert_eq!(choose_artwork(&titles, Some("landscape-one"), 0), Some(3));
    assert_eq!(
        choose_artwork(&titles[..2], Some("landscape-one"), 0),
        Some(0)
    );
    assert_eq!(
        choose_artwork(&titles[1..2], Some("landscape-one"), 0),
        Some(0)
    );
    assert_eq!(choose_artwork(&titles[2..3], None, 0), None);
    assert_eq!(
        choose_artwork(&[titles[1].clone(), titles[1].clone()], None, 1),
        Some(1)
    );
}

fn set_artwork(ctx: &Context, key: &CoverKey, titles: &[Card], tile: &mut LibraryTile) {
    let choices = titles
        .iter()
        .map(|card| ctx.cards.library_tile_artwork(card))
        .collect::<Vec<_>>();
    let mut cache = ctx.library_covers.borrow_mut();

    let previous = cache.previous.get(key).map(String::as_str);
    if let Some(index) = choose_artwork(&choices, previous, entropy()) {
        let (url, wide) = &choices[index];

        cache.previous.insert(key.clone(), url.clone());

        let kind = if *wide { Kind::Banner } else { Kind::Cover };

        tile.artwork = ctx.cards.artwork.image(url, kind);
        tile.artwork_url = url.as_str().into();
        tile.poster_url = ctx.cards.cover_url(&titles[index]).into();
    } else {
        tile.artwork = Image::default();
        tile.artwork_url = Default::default();
        tile.poster_url = Default::default();
    }
}

pub const SHELVES: [Shelf; 4] = [
    Shelf {
        id: "all",
        name: "All titles",
        kind: None,
    },
    Shelf {
        id: "anime",
        name: "Anime",
        kind: Some(TitleKind::Anime),
    },
    Shelf {
        id: "shows",
        name: "Shows",
        kind: Some(TitleKind::Show),
    },
    Shelf {
        id: "movies",
        name: "Movies",
        kind: Some(TitleKind::Movie),
    },
];

impl Shelf {
    pub fn find(id: &str) -> Option<Self> {
        SHELVES.iter().find(|shelf| shelf.id == id).copied()
    }

    pub fn query(self) -> LibraryQuery {
        LibraryQuery {
            kind: self.kind,
            ..LibraryQuery::default()
        }
    }
}

pub struct LibrariesController {
    ctx: Rc<Context>,
    focus: RefCell<PageFocus>,
    inbox_row: RowId,
    row: RowId,
    tiles: Rc<VecModel<LibraryTile>>,
    backdrop: Rc<Backdrop>,
    inventory: RefCell<Option<tokio::task::AbortHandle>>,
    previews: RefCell<Option<tokio::task::AbortHandle>>,
    destinations: Vec<Page>,
}

impl LibrariesController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow, remote: Option<Vec<ServerLibrary>>) -> Rc<Self> {
        let ids = ui.global::<Ids>();
        let profile = ctx.app.active_profile().map(|profile| profile.id);
        let mut banner_url = String::new();

        let mut heading = LOCAL_SOURCE.to_owned();
        let inventory_targets = remote.clone();

        let (destinations, tiles): (Vec<_>, Vec<_>) = if let Some(libraries) = remote {
            let servers: HashMap<_, _> = ctx
                .app
                .servers()
                .unwrap_or_default()
                .into_iter()
                .map(|server| (server.id, server.name))
                .collect();
            let mut shown: Vec<&str> = libraries
                .iter()
                .filter_map(|library| servers.get(&library.server).map(String::as_str))
                .collect();

            shown.sort_unstable();
            shown.dedup();
            heading = match shown.as_slice() {
                [only] => (*only).to_owned(),
                _ => "Your libraries".to_owned(),
            };

            libraries
                .into_iter()
                .enumerate()
                .map(|(index, library)| {
                    let detail = match library.kind {
                        ServerLibraryKind::Movies => "Movies",
                        ServerLibraryKind::Shows => "Shows",
                        ServerLibraryKind::Mixed => "Library",
                    };
                    let tile = LibraryTile {
                        key: i32::try_from(index).unwrap_or_default(),
                        name: library.name.into(),
                        detail: detail.into(),
                        source: servers
                            .get(&library.server)
                            .cloned()
                            .unwrap_or_default()
                            .into(),
                        ..Default::default()
                    };
                    let page = Page::Library {
                        server: library.server,
                        library: library.id,
                    };

                    (page, tile)
                })
                .unzip()
        } else {
            SHELVES
                .iter()
                .enumerate()
                .map(|(index, shelf)| {
                    let (candidates, count) = ctx
                        .app
                        .local_library_cover_candidates(&shelf.query(), entropy());
                    let cover_key = (
                        profile.clone(),
                        ServerId::new(crate::navigation::SYNTHETIC_SERVER),
                        LibraryId::new(shelf.id),
                    );
                    let mut tile = LibraryTile {
                        key: i32::try_from(index).unwrap_or_default(),
                        name: shelf.name.into(),
                        detail: count_text(count).into(),
                        source: LOCAL_SOURCE.into(),
                        ..Default::default()
                    };

                    set_artwork(ctx, &cover_key, &candidates, &mut tile);
                    if banner_url.is_empty() {
                        banner_url = tile.artwork_url.to_string();
                    }

                    (Page::library(shelf.id), tile)
                })
                .unzip()
        };

        let controller = Rc::new_cyclic(|weak: &std::rc::Weak<Self>| Self {
            ctx: ctx.clone(),
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ids.get_libraries()),
                Exit::ToRail,
            )),
            inbox_row: focus::row(ids.get_libraries_inbox_row()),
            row: focus::row(ids.get_libraries_tiles_row()),
            tiles: Rc::new(VecModel::from(tiles)),
            backdrop: Backdrop::new(
                ui,
                ctx.cards.artwork.clone(),
                |ui, image| {
                    ui.global::<LibrariesData>().set_banner(image);
                },
                {
                    let weak = weak.clone();
                    move || {
                        weak.upgrade().map_or_else(Vec::new, |this| {
                            this.tiles
                                .iter()
                                .map(|tile| tile.artwork_url.to_string())
                                .collect()
                        })
                    }
                },
                {
                    let weak = weak.clone();
                    move |url| {
                        weak.upgrade()
                            .and_then(|this| {
                                this.tiles
                                    .iter()
                                    .find(|tile| tile.artwork_url == url)
                                    .map(|tile| crate::Slide {
                                        id: tile.key,
                                        title: tile.name,
                                        cover: if tile.poster_url.is_empty() {
                                            tile.artwork
                                        } else {
                                            this.ctx
                                                .cards
                                                .artwork
                                                .image(tile.poster_url.as_str(), Kind::Cover)
                                        },
                                        episodes: tile.detail,
                                        synopsis: tile.source,
                                        ..Default::default()
                                    })
                            })
                            .unwrap_or_default()
                    }
                },
            ),
            inventory: RefCell::default(),
            previews: RefCell::new(None),
            destinations,
        });
        let data = ui.global::<LibrariesData>();

        data.set_heading(heading.into());
        controller.backdrop.connect(ui, banner_url);
        data.set_inventory_dashboard(StatsSource::default());
        data.set_storage_status("Reading library inventory…".into());

        let weak = Rc::downgrade(&controller.backdrop);

        data.on_focus_backdrop(move |url| {
            if let Some(backdrop) = weak.upgrade() {
                backdrop.focus(url.as_str());
            }
        });
        data.set_tiles(ModelRc::from(controller.tiles.clone()));
        data.set_scroll(0.0);

        let weak = Rc::downgrade(&controller);

        data.on_open_library(move |key| {
            if let Some(controller) = weak.upgrade() {
                controller.open_shelf(key);
            }
        });

        let weak = Rc::downgrade(&controller);

        data.on_grid_resized(move |columns| {
            if let Some(controller) = weak.upgrade() {
                controller.set_columns(columns);
            }
        });
        controller.set_columns(ui.get_library_tile_columns());

        let mut focus = controller.focus.borrow_mut();

        let content = focus.content();

        focus.prefer(Target::row(content, controller.row));
        drop(focus);

        controller.load_previews();
        controller.load_inventory(inventory_targets);
        controller
    }

    fn set_columns(&self, columns: i32) {
        let columns = NonZeroUsize::new(columns.max(1) as usize).unwrap_or(NonZeroUsize::MIN);

        self.focus.borrow_mut().set_rows([
            Row::new(self.inbox_row, Flow::Horizontal, focus::indexed(1)),
            Row::new(
                self.row,
                Flow::Grid { columns },
                focus::indexed(self.destinations.len()),
            ),
        ]);
    }

    fn load_previews(self: &Rc<Self>) {
        let profile = self.ctx.app.active_profile().map(|profile| profile.id);
        let mut missing = Vec::new();

        for (index, page) in self.destinations.iter().enumerate() {
            let Page::Library { server, library } = page else {
                continue;
            };

            if server.as_str() == crate::navigation::SYNTHETIC_SERVER {
                continue;
            }

            let key = (profile.clone(), server.clone(), library.clone());
            let cached = self
                .ctx
                .library_covers
                .borrow()
                .sample(&key)
                .map(|sample| (sample.cards.clone(), sample.total));
            if let Some((cards, total)) = cached {
                self.set_tile_cover(index, &key, &cards, total);
            } else {
                missing.push((index, key));
            }
        }
        self.backdrop.refresh();
        if missing.is_empty() {
            return;
        }

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        let task = self.ctx.spawn(
            async move {
                stream::iter(missing)
                    .map(|(index, key)| {
                        let app = app.clone();

                        async move {
                            let result = app
                                .server_library_cover_candidates(key.1.clone(), key.2.clone())
                                .await;
                            (index, key, result)
                        }
                    })
                    .buffered(4)
                    .collect::<Vec<_>>()
                    .await
            },
            move |previews| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                for (index, key, result) in previews {
                    if let Ok((cards, total)) = result {
                        controller.set_tile_cover(index, &key, &cards, total);
                        controller
                            .ctx
                            .library_covers
                            .borrow_mut()
                            .insert(key, cards, total);
                    } else {
                        let cached = controller
                            .ctx
                            .library_covers
                            .borrow()
                            .samples
                            .get(&key)
                            .map(|sample| (sample.cards.clone(), sample.total));
                        if let Some((cards, total)) = cached {
                            controller.set_tile_cover(index, &key, &cards, total);
                        }
                    }
                }
                controller.backdrop.refresh();
            },
        );

        *self.previews.borrow_mut() = Some(task);
    }

    fn set_tile_cover(&self, index: usize, key: &CoverKey, cards: &[Card], count: Option<usize>) {
        let Some(mut tile) = self.tiles.row_data(index) else {
            return;
        };

        if let Some(count) = count {
            tile.detail = count_text(count).into();
        }
        set_artwork(&self.ctx, key, cards, &mut tile);
        self.tiles.set_row_data(index, tile);
    }

    fn load_inventory(self: &Rc<Self>, targets: Option<Vec<ServerLibrary>>) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let task = self.ctx.spawn(
            async move {
                if let Some(targets) = targets {
                    stream::iter(targets)
                        .map(|target| {
                            let app = app.clone();
                            async move {
                                let name = target.name;
                                let result = tokio::time::timeout(
                                    std::time::Duration::from_secs(30),
                                    app.server_library_inventory(
                                        target.server,
                                        target.id,
                                        target.kind,
                                    ),
                                )
                                .await;
                                (name, result.ok().and_then(Result::ok))
                            }
                        })
                        .buffered(3)
                        .collect::<Vec<_>>()
                        .await
                } else {
                    let result =
                        tokio::task::spawn_blocking(move || app.local_library_inventory()).await;
                    vec![(
                        "Indexed media on this device".into(),
                        result.ok().and_then(Result::ok),
                    )]
                }
            },
            move |rows| {
                let Some(this) = weak.upgrade() else { return };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<LibrariesData>();

                data.set_storage_status(if rows.is_empty() {
                    "No libraries available.".into()
                } else {
                    "".into()
                });
                data.set_inventory_dashboard(storage_dashboard(rows));
            },
        );

        *self.inventory.borrow_mut() = Some(task);
    }

    fn open_shelf(&self, key: i32) {
        if key == MATCH_INBOX {
            self.ctx
                .open(Page::MatchInbox(akaru_app::MatchInboxTab::ToReview));
            return;
        }
        if let Some(page) = usize::try_from(key)
            .ok()
            .and_then(|index| self.destinations.get(index))
        {
            self.ctx.open(page.clone());
        }
    }
}

pub(crate) fn storage_dashboard(rows: Vec<(String, Option<LibraryInventory>)>) -> StatsSource {
    use std::collections::BTreeMap;

    use super::stats::{accent, metric, plot};

    let mut storage_resolution = BTreeMap::<String, u64>::new();
    let mut storage_codec = BTreeMap::<String, u64>::new();
    let mut storage_title = BTreeMap::<String, u64>::new();
    let mut files = 0u64;
    let mut runtime = 0u64;
    let mut total = 0u64;
    let mut bytes = 0u64;
    let mut sized = 0u64;
    let mut types = [0u64; 4];
    let mut known = Vec::new();
    let mut coverage = Vec::new();
    let mut incomplete = 0;

    for (name, data) in rows.iter() {
        let Some(data) = data else {
            coverage.push(metric(
                name.as_str(),
                "Unavailable",
                "The server did not return this library.",
            ));
            incomplete += 1;
            continue;
        };

        files = files.saturating_add(data.file_count);
        runtime = runtime.saturating_add(data.video_runtime_ms);
        for (total, breakdown) in [
            (&mut storage_resolution, &data.bytes_by_resolution),
            (&mut storage_codec, &data.bytes_by_codec),
            (&mut storage_title, &data.bytes_by_title),
        ] {
            for (name, amount) in breakdown {
                let bytes = total.entry(name.clone()).or_default();

                *bytes = bytes.saturating_add(*amount);
            }
        }
        total = total.saturating_add(data.items());
        bytes = bytes.saturating_add(data.known_bytes);
        sized = sized.saturating_add(data.sized_items);
        for (sum, n) in types
            .iter_mut()
            .zip([data.movies, data.episodes, data.tracks, data.other])
        {
            *sum = sum.saturating_add(n);
        }
        if data.partial {
            incomplete += 1;
        }
        if data.sized_items > 0 {
            let mut point = HistoryPoint::new(name, data.known_bytes);

            point.detail = format!(
                "{} of {} items have file sizes{}",
                data.sized_items,
                data.items(),
                if data.partial { " · Partial scan" } else { "" }
            );
            known.push(point);
        } else {
            coverage.push(metric(
                name.as_str(),
                "No file sizes",
                format!("{} items listed", data.items()),
            ));
        }
    }

    let tone = accent(HistoryProvider::Akaru);
    let mix = ["Movies", "Episodes", "Music tracks", "Other"]
        .into_iter()
        .zip(types)
        .zip([0xffb5a2ff, 0xff8dbcf5, 0xff80dbc5, 0xfff3bd76])
        .filter(|((_, count), _)| *count > 0)
        .map(|((label, count), color)| (HistoryPoint::new(label, count), color))
        .collect::<Vec<_>>();
    let mut charts = Vec::new();

    if let Some(chart) = storage_plot(
        "Resolution footprint",
        "Share of reported video bytes by resolution",
        HistoryChartKind::Ring,
        storage_resolution,
        8,
    ) {
        charts.push(chart);
    } else if mix.len() > 1 {
        charts.push(plot(
            "Content mix",
            "Share of all listed items by type",
            HistoryChartKind::Ring,
            &mix,
            false,
        ));
    }
    if !known.is_empty() {
        known.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.label.cmp(&b.label)));

        let entries = known
            .into_iter()
            .map(|point| (point, tone))
            .collect::<Vec<_>>();

        charts.push(format_storage_plot(
            plot(
                "Storage by library",
                "Known file sizes, largest first",
                HistoryChartKind::Ranking,
                &entries,
                false,
            ),
            &entries,
            false,
        ));
    }
    if let Some(chart) = storage_plot(
        "Space by video codec",
        "Known video bytes by encoding format",
        HistoryChartKind::Ranking,
        storage_codec,
        8,
    ) {
        charts.push(chart);
    }
    if let Some(chart) = storage_plot(
        "Biggest films and series",
        "All known file versions, with episodes grouped by series",
        HistoryChartKind::Ranking,
        storage_title,
        10,
    ) {
        charts.push(chart);
    }
    if mix.len() > 1
        && charts
            .first()
            .is_some_and(|chart| chart.title != "Content mix")
    {
        charts.push(plot(
            "Content mix",
            "Share of all listed items by type",
            HistoryChartKind::Ring,
            &mix,
            false,
        ));
    }

    let mut metrics = vec![
        metric(
            "Known media size",
            if sized > 0 {
                storage_size(bytes)
            } else {
                "Unavailable".into()
            },
            format!("File sizes for {sized} of {total} items"),
        ),
        metric(
            "Listed items",
            total.to_string(),
            "Across all scanned libraries",
        ),
        metric(
            "Libraries",
            rows.len().to_string(),
            if incomplete > 0 {
                format!("{incomplete} unavailable or partial")
            } else {
                "Inventory available".into()
            },
        ),
    ];

    if files > 0 {
        metrics.push(metric(
            "Sized file parts",
            files.to_string(),
            "Distinct parts within the scanned libraries",
        ));
    }
    if runtime > 0 {
        metrics.push(metric(
            "Video runtime",
            akaru_app::stats_duration(runtime),
            "Sum of listed films and episodes with runtimes",
        ));
    }
    StatsSource {
        name: "Library inventory".into(),
        scope: "Known file sizes and content mix. Overlapping libraries may count the same file more than once.".into(),
        color: slint::Color::from_argb_encoded(tone),
        metrics: ModelRc::from(metrics.as_slice()),
        insights: ModelRc::from(coverage.as_slice()),
        charts: ModelRc::from(charts.as_slice()),
        ..Default::default()
    }
}

fn storage_plot(
    title: &str,
    subtitle: &str,
    kind: HistoryChartKind,
    breakdown: std::collections::BTreeMap<String, u64>,
    limit: usize,
) -> Option<crate::StatsPlot> {
    const COLORS: [u32; 8] = [
        0xffb7a5ff, 0xff70d5be, 0xff82b9ef, 0xffefb66c, 0xffef92b1, 0xffacd17d, 0xffc898df,
        0xff9ca3af,
    ];

    let mut points = breakdown
        .into_iter()
        .filter(|(_, bytes)| *bytes > 0)
        .collect::<Vec<_>>();

    points.sort_by(|(a, bytes_a), (b, bytes_b)| bytes_b.cmp(bytes_a).then_with(|| a.cmp(b)));
    if points.is_empty() {
        return None;
    }
    if kind == HistoryChartKind::Ring && points.len() > limit {
        let other = points
            .drain(limit - 1..)
            .fold(0u64, |sum, (_, bytes)| sum.saturating_add(bytes));

        points.push(("Other".into(), other));
    } else {
        points.truncate(limit);
    }

    let sized = points
        .into_iter()
        .enumerate()
        .map(|(index, (label, bytes))| {
            (
                HistoryPoint::new(label, bytes),
                COLORS[index % COLORS.len()],
            )
        })
        .collect::<Vec<_>>();
    Some(format_storage_plot(
        super::stats::plot(title, subtitle, kind, &sized, false),
        &sized,
        kind == HistoryChartKind::Ring,
    ))
}

fn format_storage_plot(
    mut chart: crate::StatsPlot,
    entries: &[(HistoryPoint, u32)],
    ring: bool,
) -> crate::StatsPlot {
    use slint::Model;

    let points = chart
        .points
        .iter()
        .zip(entries)
        .map(|(mut point, (entry, _))| {
            point.value = storage_size(entry.count).into();
            point
        })
        .collect::<Vec<_>>();

    chart.points = ModelRc::from(points.as_slice());
    if ring {
        let total = entries
            .iter()
            .fold(0u64, |sum, (entry, _)| sum.saturating_add(entry.count));

        chart.center = storage_size(total).into();
    }
    chart
}

fn storage_size(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = "B";

    for next in ["KiB", "MiB", "GiB", "TiB", "PiB"] {
        if value < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit = next;
    }
    format!("{value:.1} {unit}")
}

fn count_text(count: usize) -> String {
    match count {
        1 => "1 title".to_owned(),
        count => format!("{count} titles"),
    }
}

impl Controller for LibrariesController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, focus: Focus) -> bool {
        self.open_shelf(if focus.row == self.inbox_row {
            MATCH_INBOX
        } else {
            focus::item_value(focus)
        });
        true
    }

    fn artwork(&self, url: &str, image: &Image) {
        for row in 0..self.tiles.row_count() {
            if let Some(mut tile) = self
                .tiles
                .row_data(row)
                .filter(|tile| tile.artwork_url == url)
            {
                tile.artwork = image.clone();
                self.tiles.set_row_data(row, tile);
            }
        }

        self.backdrop.artwork(url, image);
    }

    fn leave(&self) {
        if let Some(task) = self.inventory.borrow_mut().take() {
            task.abort();
        }
        if let Some(task) = self.previews.borrow_mut().take() {
            task.abort();
        }
    }

    fn restore(&self, saved: super::Saved) {
        if let Some(focus) = saved.focus {
            self.focus
                .borrow_mut()
                .prefer(Target::item(focus.section, focus.row, focus.item));
        }
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<LibrariesData>().set_scroll(saved.scroll);
        }
    }

    fn scroll(&self) -> f32 {
        self.ctx
            .ui
            .upgrade()
            .map_or(0.0, |ui| ui.global::<LibrariesData>().get_scroll())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelves_resolve_by_route_id() {
        assert_eq!(
            Shelf::find("movies").map(|shelf| shelf.kind),
            Some(Some(TitleKind::Movie))
        );
        assert_eq!(Shelf::find("all").map(|shelf| shelf.kind), Some(None));
        assert_eq!(Shelf::find("music"), None);
    }

    #[test]
    fn counts_are_pluralised() {
        assert_eq!(count_text(1), "1 title");
        assert_eq!(count_text(48), "48 titles");
    }
}

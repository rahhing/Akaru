use std::{cell::RefCell, collections::HashMap, num::NonZeroUsize, rc::Rc};

use futures_util::{StreamExt, stream};
use satra_app::{LibraryQuery, ServerLibrary, ServerLibraryKind, ServerLibraryQuery, TitleKind};
use satra_focus::{Flow, Focus, Row, RowId, Target};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};

use super::{Context, Controller, logical_width};
use crate::{
    AppWindow, Ids, LibrariesData, LibraryTile,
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

const LOCAL_SOURCE: &str = "On this device";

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

pub fn tile_columns(width: f32) -> usize {
    if width >= 1536.0 {
        4
    } else if width >= 1024.0 {
        3
    } else {
        2
    }
}

pub struct LibrariesController {
    ctx: Rc<Context>,
    focus: RefCell<PageFocus>,
    row: RowId,
    tiles: Rc<VecModel<LibraryTile>>,
    banner_url: RefCell<String>,
    previews: RefCell<Option<tokio::task::AbortHandle>>,
    destinations: Vec<Page>,
}

impl LibrariesController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow, remote: Option<Vec<ServerLibrary>>) -> Rc<Self> {
        let ids = ui.global::<Ids>();
        let mut banner_url = String::new();

        let mut heading = LOCAL_SOURCE.to_owned();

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
                    let collection = ctx.app.library(LibraryQuery {
                        page_size: Some(1),
                        ..shelf.query()
                    });
                    let artwork_url = collection
                        .view()
                        .snapshot()
                        .front()
                        .map(|card| ctx.cards.banner(card))
                        .unwrap_or_default();

                    if banner_url.is_empty() {
                        banner_url = artwork_url.clone();
                    }

                    let tile = LibraryTile {
                        key: i32::try_from(index).unwrap_or_default(),
                        name: shelf.name.into(),
                        detail: count_text(collection.total_count().unwrap_or_default()).into(),
                        source: LOCAL_SOURCE.into(),
                        artwork: ctx.cards.artwork.image(&artwork_url, Kind::Banner),
                        artwork_url: artwork_url.into(),
                    };

                    (Page::library(shelf.id), tile)
                })
                .unzip()
        };

        let controller = Rc::new(Self {
            ctx: ctx.clone(),
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ids.get_libraries()),
                Exit::ToRail,
            )),
            row: focus::row(ids.get_libraries_tiles_row()),
            tiles: Rc::new(VecModel::from(tiles)),
            banner_url: RefCell::new(banner_url.clone()),
            previews: RefCell::new(None),
            destinations,
        });
        let data = ui.global::<LibrariesData>();

        data.set_heading(heading.into());
        data.set_banner(ctx.cards.artwork.image(&banner_url, Kind::Banner));
        data.set_tiles(ModelRc::from(controller.tiles.clone()));
        data.set_scroll(0.0);

        let weak = Rc::downgrade(&controller);

        data.on_open_library(move |key| {
            if let Some(controller) = weak.upgrade() {
                controller.open_shelf(key);
            }
        });

        let columns =
            NonZeroUsize::new(tile_columns(logical_width(ui))).unwrap_or(NonZeroUsize::MIN);
        let mut focus = controller.focus.borrow_mut();

        focus.set_rows([Row::new(
            controller.row,
            Flow::Grid { columns },
            focus::indexed(controller.destinations.len()),
        )]);

        let content = focus.content();

        focus.prefer(Target::row(content, controller.row));
        drop(focus);

        controller.load_previews();
        controller
    }

    fn load_previews(self: &Rc<Self>) {
        let pages = self.destinations.clone();
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        let task =
            self.ctx.spawn(
                async move {
                    stream::iter(pages.into_iter().enumerate().filter_map(
                        |(index, page)| match page {
                            Page::Library { server, library }
                                if server.as_str() != crate::navigation::SYNTHETIC_SERVER =>
                            {
                                Some((index, server, library))
                            }
                            _ => None,
                        },
                    ))
                    .map(|(index, server, library)| {
                        let app = app.clone();

                        async move {
                            let query = ServerLibraryQuery {
                                page_size: Some(1),
                                ..Default::default()
                            };
                            let collection =
                                app.server_library(server, library, query).await.ok()?;
                            let card = collection.view().snapshot().front().cloned();

                            Some((index, card, collection.total_count()))
                        }
                    })
                    .buffered(4)
                    .filter_map(std::future::ready)
                    .collect::<Vec<_>>()
                    .await
                },
                move |previews| {
                    let Some(controller) = weak.upgrade() else {
                        return;
                    };

                    for (index, card, count) in previews {
                        let Some(mut tile) = controller.tiles.row_data(index) else {
                            continue;
                        };

                        if let Some(count) = count {
                            tile.detail = count_text(count).into();
                        }
                        if let Some(card) = card {
                            let url = controller.ctx.cards.banner(&card);

                            tile.artwork = controller.ctx.cards.artwork.image(&url, Kind::Banner);
                            tile.artwork_url = url.as_str().into();

                            if !url.is_empty()
                                && controller.banner_url.borrow().is_empty()
                                && let Some(ui) = controller.ctx.ui.upgrade()
                            {
                                ui.global::<LibrariesData>()
                                    .set_banner(tile.artwork.clone());
                                *controller.banner_url.borrow_mut() = url;
                            }
                        }

                        controller.tiles.set_row_data(index, tile);
                    }
                },
            );

        *self.previews.borrow_mut() = Some(task);
    }

    fn open_shelf(&self, key: i32) {
        if let Some(page) = usize::try_from(key)
            .ok()
            .and_then(|index| self.destinations.get(index))
        {
            self.ctx.open(page.clone());
        }
    }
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
        self.open_shelf(focus::item_value(focus));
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

        if url == *self.banner_url.borrow()
            && let Some(ui) = self.ctx.ui.upgrade()
        {
            ui.global::<LibrariesData>().set_banner(image.clone());
        }
    }

    fn leave(&self) {
        if let Some(task) = self.previews.borrow_mut().take() {
            task.abort();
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
    fn tile_columns_follow_breakpoints() {
        assert_eq!(tile_columns(900.0), 2);
        assert_eq!(tile_columns(1440.0), 3);
        assert_eq!(tile_columns(1920.0), 4);
    }

    #[test]
    fn counts_are_pluralised() {
        assert_eq!(count_text(1), "1 title");
        assert_eq!(count_text(48), "48 titles");
    }
}

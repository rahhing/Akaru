use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use akaru_app::{
    BookFormat, BookItem, BookSource, BookTarget, MangaChapter, MangaSource, MangaTitle,
    NovelSearchResult, OpdsCatalog, OpdsLink, ReadingProfile, ReadingProvider, ReadingUnit,
    novel_chapter_item,
};
use akaru_focus::{Flow, Focus, Row};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use url::Url;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    AppWindow, BookShelfRow, BooksData, Ids,
    focus::{self, Exit, PageFocus},
    navigation::Page,
    pages::{Context, Controller, book_reader::BookRequest, manga_reader::ReaderRequest},
};

enum Item {
    Book(BookItem),
    Catalog(OpdsCatalog),
    CatalogLink(Uuid, Url),
    Novel(ReadingProvider, NovelSearchResult),
}

pub struct BooksController {
    ctx: Rc<Context>,
    profile: ReadingProfile,
    focus: RefCell<PageFocus>,
    providers: Vec<ReadingProvider>,
    local: RefCell<Vec<BookItem>>,
    remote: RefCell<Vec<BookItem>>,
    rows: RefCell<Vec<(BookShelfRow, Option<Item>)>>,
    linking: RefCell<Option<BookItem>>,
    matches: RefCell<Vec<MangaTitle>>,
    request: Cell<u64>,
}

impl BooksController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow) -> Result<Rc<Self>, akaru_app::ReadingError> {
        let profile = ctx.app.reading_profile()?;
        let providers = ctx.app.novel_providers().unwrap_or_default();
        let data = ui.global::<BooksData>();
        let provider_names = providers
            .iter()
            .map(|provider| SharedString::from(provider.name.as_str()))
            .collect::<Vec<_>>();

        let controller = Rc::new(Self {
            ctx: ctx.clone(),
            profile,
            providers,
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ui.global::<Ids>().get_manga()),
                Exit::ToRail,
            )),
            local: RefCell::default(),
            remote: RefCell::default(),
            rows: RefCell::default(),
            linking: RefCell::default(),
            matches: RefCell::default(),
            request: Cell::default(),
        });

        data.set_providers(ModelRc::new(VecModel::from(provider_names)));
        data.set_provider_index(0);
        data.set_add_catalog(false);
        data.set_link_book(false);
        data.set_query("".into());
        controller.connect(&data);
        controller.home();
        controller.load_libraries();

        Ok(controller)
    }

    fn connect(self: &Rc<Self>, data: &BooksData<'_>) {
        let weak = Rc::downgrade(self);

        data.on_action(move |action, index| {
            if let Some(this) = weak.upgrade() {
                this.action(action.as_str(), index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_search(move |query| {
            if let Some(this) = weak.upgrade() {
                this.search(query.to_string());
            }
        });

        let weak = Rc::downgrade(self);

        data.on_add(move |name, url, user, password| {
            if let Some(this) = weak.upgrade() {
                this.add_catalog(
                    name.to_string(),
                    url.to_string(),
                    user.to_string(),
                    Zeroizing::new(password.to_string()),
                );
            }
        });

        let weak = Rc::downgrade(self);

        data.on_match_search(move |query| {
            if let Some(this) = weak.upgrade() {
                this.search_matches(query.to_string());
            }
        });

        let weak = Rc::downgrade(self);

        data.on_match_save(move |index, volume, number| {
            if let Some(this) = weak.upgrade() {
                this.save_match(index, volume, number.as_str());
            }
        });
    }

    fn load_libraries(self: &Rc<Self>) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx
            .spawn(async move { app.local_books().await }, move |books| {
                let Some(this) = weak.upgrade() else { return };

                match books {
                    Ok(books) => {
                        *this.local.borrow_mut() = books;
                        this.update_home();
                    }
                    Err(error) => this.status(&error.to_string()),
                }
            });

        if !self.ctx.offline.get() {
            let app = self.ctx.app.clone();
            let weak = Rc::downgrade(self);

            self.ctx
                .spawn(async move { app.server_books().await }, move |books| {
                    let Some(this) = weak.upgrade() else { return };

                    if let Ok(books) = books {
                        *this.remote.borrow_mut() = books;
                        this.update_home();
                    }
                });
        }
    }

    fn action(self: &Rc<Self>, action: &str, index: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<BooksData>();

        match action {
            "home" => {
                self.next_request();
                self.home();
            }
            "manga" => self.ctx.open(Page::Manga),
            "catalog-form" => data.set_add_catalog(!data.get_add_catalog()),
            "link-close" => {
                self.linking.borrow_mut().take();
                data.set_link_book(false);
            }
            _ => self.item_action(action, index),
        }
    }

    fn item_action(self: &Rc<Self>, action: &str, index: i32) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let rows = self.rows.borrow();

        let Some((_, Some(item))) = rows.get(index) else {
            return;
        };

        match (action, item) {
            ("open", Item::Book(book)) => self.ctx.open(book_page(book.clone())),
            ("open", Item::Catalog(catalog)) => {
                let id = catalog.id;

                drop(rows);
                self.catalog(id, None);
            }
            ("open", Item::CatalogLink(id, url)) => {
                let (id, url) = (*id, url.clone());

                drop(rows);
                self.catalog(id, Some(url));
            }
            ("open", Item::Novel(provider, novel)) => {
                let (provider, id) = (provider.clone(), novel.id.clone());

                drop(rows);
                self.novel(provider, id);
            }
            ("download", Item::Book(book)) => self.download(book.clone()),
            ("link", Item::Book(book)) => self.link(book.clone()),
            ("remove-catalog", Item::Catalog(catalog)) => self.remove_catalog(catalog.id),
            _ => {}
        }
    }

    fn home(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<BooksData>();

        data.set_heading("Books".into());
        data.set_source_page(false);
        data.set_link_book(false);
        self.update_home();
    }

    fn update_home(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        if ui.global::<BooksData>().get_source_page() {
            return;
        }

        let mut rows = Vec::new();
        let downloads: Vec<_> = self
            .ctx
            .app
            .downloads()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|job| self.ctx.app.saved_book(&job.global_key))
            .collect();

        book_section(&mut rows, "Saved books", &downloads);
        book_section(&mut rows, "Local library", &self.local.borrow());
        book_section(&mut rows, "Jellyfin and Emby", &self.remote.borrow());

        if let Ok(catalogs) = self.ctx.app.opds_catalogs()
            && !catalogs.is_empty()
        {
            rows.push(section("OPDS catalogs"));

            rows.extend(catalogs.into_iter().map(|catalog| {
                let row = BookShelfRow {
                    title: catalog.name.as_str().into(),
                    catalog: true,
                    ..Default::default()
                };

                (row, Some(Item::Catalog(catalog)))
            }));
        }

        self.status(if rows.is_empty() {
            "Add a library folder, connect a Books library, or add an OPDS catalog."
        } else {
            ""
        });
        self.set_rows(rows);
    }

    fn add_catalog(
        self: &Rc<Self>,
        name: String,
        url: String,
        user: String,
        password: Zeroizing<String>,
    ) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.add_opds_catalog(name, url, user, password).await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };

                match result {
                    Ok(_) => {
                        if let Some(ui) = this.ctx.ui.upgrade() {
                            ui.global::<BooksData>().set_add_catalog(false);
                        }

                        this.home();
                    }
                    Err(error) => this.status(&error.to_string()),
                }
            },
        );
    }

    fn remove_catalog(self: &Rc<Self>, id: Uuid) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move { app.remove_opds_catalog(id).await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };

                match result {
                    Ok(()) => this.home(),
                    Err(error) => this.status(&error.to_string()),
                }
            },
        );
    }

    fn catalog(self: &Rc<Self>, id: Uuid, page: Option<Url>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let request = self.next_request();

        ui.global::<BooksData>().set_source_page(true);
        self.status("Loading catalog…");

        self.ctx.spawn(
            async move { app.opds_feed(id, page).await },
            move |result| {
                let Some(this) = weak.upgrade().filter(|this| this.request.get() == request) else {
                    return;
                };

                match result {
                    Ok((feed, books)) => {
                        let Some(ui) = this.ctx.ui.upgrade() else {
                            return;
                        };
                        let mut rows = Vec::new();

                        ui.global::<BooksData>().set_heading(feed.title.into());

                        for OpdsLink { title, url } in feed.navigation {
                            rows.push((
                                BookShelfRow {
                                    title: title.into(),
                                    detail: "Catalog".into(),
                                    ..Default::default()
                                },
                                Some(Item::CatalogLink(id, url)),
                            ));
                        }

                        book_section(&mut rows, "Publications", &books);

                        if let Some(next) = feed.next {
                            rows.push((
                                BookShelfRow {
                                    title: "Next page".into(),
                                    ..Default::default()
                                },
                                Some(Item::CatalogLink(id, next)),
                            ));
                        }

                        this.status(if rows.is_empty() {
                            "No publications or catalog links on this page."
                        } else {
                            ""
                        });
                        this.set_rows(rows);
                    }
                    Err(error) => this.status(&error.to_string()),
                }
            },
        );
    }

    fn search(self: &Rc<Self>, query: String) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<BooksData>();
        let index = data.get_provider_index().max(0) as usize;
        let Some(provider) = self.providers.get(index).cloned() else {
            return;
        };
        let weak = Rc::downgrade(self);
        let app = self.ctx.app.clone();
        let request = self.next_request();

        if query.trim().is_empty() {
            return;
        }

        self.status("Searching web novels…");

        self.ctx.spawn(
            async move {
                let results = app.search_novels(&provider.id, query).await;

                (provider, results)
            },
            move |(provider, result)| {
                let Some(this) = weak.upgrade().filter(|this| this.request.get() == request) else {
                    return;
                };

                match result {
                    Ok(results) => {
                        let Some(ui) = this.ctx.ui.upgrade() else {
                            return;
                        };
                        let rows = results
                            .into_iter()
                            .map(|novel| {
                                let row = BookShelfRow {
                                    title: novel.title.as_str().into(),
                                    detail: novel.synopsis.as_str().into(),
                                    ..Default::default()
                                };

                                (row, Some(Item::Novel(provider.clone(), novel)))
                            })
                            .collect::<Vec<_>>();

                        ui.global::<BooksData>().set_source_page(true);
                        ui.global::<BooksData>().set_heading("Web novels".into());
                        this.status(if rows.is_empty() {
                            "No web novels found."
                        } else {
                            ""
                        });
                        this.set_rows(rows);
                    }
                    Err(error) => this.status(&error.to_string()),
                }
            },
        );
    }

    fn novel(self: &Rc<Self>, provider: ReadingProvider, id: String) {
        let weak = Rc::downgrade(self);
        let app = self.ctx.app.clone();
        let request = self.next_request();

        self.status("Loading chapters…");

        self.ctx.spawn(
            async move {
                let novel = app.novel(&provider.id, &id).await;

                (provider, novel)
            },
            move |(provider, result)| {
                let Some(this) = weak.upgrade().filter(|this| this.request.get() == request) else {
                    return;
                };

                match result {
                    Ok((novel, chapters)) => {
                        let Some(ui) = this.ctx.ui.upgrade() else {
                            return;
                        };
                        let books: Vec<_> = chapters
                            .iter()
                            .map(|chapter| novel_chapter_item(&provider.id, &novel, chapter))
                            .collect();
                        let mut rows = Vec::new();

                        ui.global::<BooksData>().set_heading(novel.title.into());
                        book_section(&mut rows, "Chapters", &books);
                        this.status(if rows.is_empty() {
                            "No chapters available."
                        } else {
                            &novel.synopsis
                        });
                        this.set_rows(rows);
                    }
                    Err(error) => this.status(&error.to_string()),
                }
            },
        );
    }

    fn download(&self, book: BookItem) {
        let app = self.ctx.app.clone();
        let ctx = self.ctx.clone();

        self.ctx.spawn(
            async move {
                let request = app.book_download_request(book).await?;

                app.request_reading_download(request).await
            },
            move |result| match result {
                Ok(_) => ctx.toast("Book added to Downloads"),
                Err(error) => ctx.toast(&error.to_string()),
            },
        );
    }

    fn link(self: &Rc<Self>, book: BookItem) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<BooksData>();
        let query = if matches!(book.source, BookSource::Chapter { .. }) {
            book.detail.clone()
        } else {
            book.title.clone()
        };

        *self.linking.borrow_mut() = Some(book);
        data.set_link_book(true);
        data.set_match_query(query.as_str().into());
        self.search_matches(query);
    }

    fn search_matches(self: &Rc<Self>, query: String) {
        let weak = Rc::downgrade(self);
        let request = self.next_request();
        let profile = self.profile.clone();

        self.ctx.spawn(
            async move { profile.light_novel_matches(query).await },
            move |result| {
                let Some(this) = weak.upgrade().filter(|this| this.request.get() == request) else {
                    return;
                };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };

                match result {
                    Ok(matches) => {
                        let labels = matches
                            .iter()
                            .map(|entry| SharedString::from(entry.title.as_str()))
                            .collect::<Vec<_>>();

                        this.status(if matches.is_empty() {
                            "No AniList light novels match that title."
                        } else {
                            ""
                        });
                        *this.matches.borrow_mut() = matches;
                        ui.global::<BooksData>()
                            .set_matches(ModelRc::new(VecModel::from(labels)));
                    }
                    Err(error) => this.status(&error.to_string()),
                }
            },
        );
    }

    fn save_match(&self, index: i32, volume: bool, number: &str) {
        let matches = self.matches.borrow();
        let Some(title) = usize::try_from(index)
            .ok()
            .and_then(|index| matches.get(index))
        else {
            return;
        };
        let Ok(number) = number.parse::<u32>() else {
            self.status("Enter a positive volume or chapter number.");
            return;
        };
        let unit = if volume {
            ReadingUnit::Volume
        } else {
            ReadingUnit::Chapter
        };
        let total = if volume { title.volumes } else { title.total };
        let Some(book) = self.linking.borrow().clone() else {
            return;
        };

        if number == 0 || total.is_some_and(|total| total > 0 && number > total) {
            self.status("Enter a valid volume or chapter number.");
            return;
        }

        match self.profile.save_book_target(
            &book.key,
            BookTarget {
                id: title.id,
                unit,
                number,
                total,
            },
        ) {
            Ok(()) => {
                self.linking.borrow_mut().take();

                if let Some(ui) = self.ctx.ui.upgrade() {
                    ui.global::<BooksData>().set_link_book(false);
                }

                self.status("AniList match saved.");
            }
            Err(error) => self.status(&error.to_string()),
        }
    }

    fn next_request(&self) -> u64 {
        let request = self.request.get().wrapping_add(1);

        self.request.set(request);

        request
    }

    fn status(&self, message: &str) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<BooksData>().set_status(message.into());
        }
    }

    fn set_rows(&self, mut rows: Vec<(BookShelfRow, Option<Item>)>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        for (index, (row, _)) in rows.iter_mut().enumerate() {
            row.index = index as i32;
        }

        let focus_rows = rows
            .iter()
            .filter(|(_, item)| item.is_some())
            .map(|(row, _)| Row::new(focus::row(row.index + 1), Flow::Vertical, focus::indexed(1)));

        self.focus.borrow_mut().set_rows(focus_rows);
        self.focus.borrow().sync(&ui);

        ui.global::<BooksData>()
            .set_rows(ModelRc::new(VecModel::from(
                rows.iter().map(|(row, _)| row.clone()).collect::<Vec<_>>(),
            )));
        *self.rows.borrow_mut() = rows;
    }
}

impl Controller for BooksController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        if focus.section != self.focus.borrow().content() {
            return false;
        }

        ui.global::<BooksData>()
            .invoke_action("open".into(), focus.row.0 as i32 - 1);

        true
    }
}

pub(super) fn book_page(item: BookItem) -> Page {
    if item.format == BookFormat::Epub {
        return Page::BookReader(BookRequest { item });
    }

    let title = item.title.clone();
    let chapter = MangaChapter {
        number: String::new(),
        title: title.clone(),
        language: String::new(),
        scanlator: String::new(),
        source: MangaSource::Book(Box::new(item)),
    };

    Page::MangaReader(ReaderRequest {
        title,
        target: None,
        chapters: vec![chapter].into(),
        index: 0,
        resume: true,
    })
}

fn section(label: &str) -> (BookShelfRow, Option<Item>) {
    (
        BookShelfRow {
            title: label.into(),
            heading: true,
            ..Default::default()
        },
        None,
    )
}

fn book_section(rows: &mut Vec<(BookShelfRow, Option<Item>)>, label: &str, books: &[BookItem]) {
    if !books.is_empty() {
        rows.push(section(label));

        rows.extend(books.iter().map(|book| {
            let row = BookShelfRow {
                title: book.title.as_str().into(),
                detail: book.detail.as_str().into(),
                linkable: book.format == BookFormat::Epub,
                downloadable: !matches!(book.source, BookSource::Local(_) | BookSource::Saved(_)),
                ..Default::default()
            };

            (row, Some(Item::Book(book.clone())))
        }));
    }
}

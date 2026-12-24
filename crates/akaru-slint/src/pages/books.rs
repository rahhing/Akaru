use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use akaru_app::{
    BookFormat, BookItem, BookSource, BookTarget, MangaChapter, MangaSource, MangaTitle,
    OpdsCatalog, OpdsLink, ReadingProfile, ReadingUnit,
};
use akaru_focus::{Flow, Focus, Row};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use url::Url;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    AppWindow, BookShelfRow, BooksData, DownloadPhase, Ids, Notice, NoticeAct,
    focus::{self, Exit, PageFocus},
    navigation::Page,
    pages::{
        Context, Controller,
        book_reader::BookRequest,
        downloads::live::{self, LiveDownloads},
        manga_reader::ReaderRequest,
        notice, reading,
    },
    presence::ReadingContext,
};

enum Item {
    Book(BookItem),
    Catalog(OpdsCatalog),
    CatalogLink(Uuid, Url),
}

pub(super) type CatalogPage = (Uuid, Option<Url>);

pub struct BooksController {
    me: Weak<Self>,
    ctx: Rc<Context>,
    profile: ReadingProfile,
    downloads: Rc<LiveDownloads>,
    focus: RefCell<PageFocus>,
    local: RefCell<Vec<BookItem>>,
    remote: RefCell<Vec<BookItem>>,
    rows: RefCell<Vec<(BookShelfRow, Option<Item>)>>,
    linking: RefCell<Option<BookItem>>,
    matches: RefCell<Vec<MangaTitle>>,
    request: Cell<u64>,
    catalog_page: RefCell<Option<CatalogPage>>,
    failed_page: RefCell<Option<CatalogPage>>,
    failed_home: RefCell<Option<Notice>>,
}

impl BooksController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow) -> Result<Rc<Self>, akaru_app::ReadingError> {
        let profile = ctx.app.reading_profile()?;
        let data = ui.global::<BooksData>();
        let controller = Rc::new_cyclic(|me: &Weak<Self>| Self {
            me: me.clone(),
            ctx: ctx.clone(),
            profile,
            downloads: {
                let weak = me.clone();

                LiveDownloads::watch(ctx, move |key, before, after| {
                    let Some(this) = weak.upgrade() else { return };
                    let Some(ui) = this.ctx.ui.upgrade() else {
                        return;
                    };
                    let data = ui.global::<BooksData>();

                    if !data.get_source_page()
                        && (before.book || after.book)
                        && (before.phase == DownloadPhase::Done)
                            != (after.phase == DownloadPhase::Done)
                    {
                        this.update_home();
                        return;
                    }

                    for (index, (row, _)) in this.rows.borrow_mut().iter_mut().enumerate() {
                        if row.downloadable && row.transfer.key == key {
                            row.transfer = this.downloads.reading(key);
                            data.get_rows().set_row_data(index, row.clone());
                        }
                    }
                })
            },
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
            catalog_page: RefCell::default(),
            failed_page: RefCell::default(),
            failed_home: RefCell::default(),
        });

        data.set_add_catalog(false);
        data.set_link_book(false);
        controller.connect(&data);
        match ctx.left_catalog.take() {
            Some((id, page)) => controller.catalog(id, page),
            None => controller.home(),
        }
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
                    Err(error) => this.home_failed(notice::failure("Your books", &error)),
                }
            });

        if !self.ctx.offline.get() {
            let app = self.ctx.app.clone();
            let weak = Rc::downgrade(self);

            self.ctx
                .spawn(async move { app.server_books().await }, move |books| {
                    let Some(this) = weak.upgrade() else { return };

                    match books {
                        Ok(books) => {
                            *this.remote.borrow_mut() = books;
                            this.update_home();
                        }
                        Err(error) => {
                            this.home_failed(notice::failure("Books from your servers", &error));
                        }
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
            ("privacy", Item::Book(book)) => match self.profile.book_presence(book) {
                Ok(media) => {
                    drop(rows);
                    self.ctx.toggle_privacy(&media);
                    self.set_rows(self.rows.take());
                }
                Err(error) => self.status(&crate::text::explain(&error)),
            },
            ("open", Item::Book(book)) => {
                self.ctx
                    .left_catalog
                    .replace(self.catalog_page.borrow().clone());
                self.ctx.open(book_page(book.clone()));
            }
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
            ("download", Item::Book(book)) => {
                let book = book.clone();

                drop(rows);
                download(&self.ctx, &self.downloads, book);
            }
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

        self.catalog_page.take();
        self.failed_page.take();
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
        book_section(&mut rows, "On this device", &self.local.borrow());
        book_section(&mut rows, "Jellyfin and Emby", &self.remote.borrow());

        if let Ok(catalogs) = self.ctx.app.opds_catalogs()
            && !catalogs.is_empty()
        {
            rows.push(section("Book catalogs"));

            rows.extend(catalogs.into_iter().map(|catalog| {
                let row = BookShelfRow {
                    title: catalog.name.as_str().into(),
                    catalog: true,
                    ..Default::default()
                };

                (row, Some(Item::Catalog(catalog)))
            }));
        }

        self.status("");
        self.notify(if let Some(failed) = self.failed_home.borrow().clone() {
            failed
        } else if rows.is_empty() {
            notice::empty(
                "No books here yet",
                "Add a library folder, connect a server with books or add a catalog.",
                "Open settings",
                NoticeAct::Settings,
            )
        } else {
            Notice::default()
        });
        self.set_rows(rows);
    }

    pub(crate) fn home_failed(&self, notice: Notice) {
        *self.failed_home.borrow_mut() = Some(notice);
        self.update_home();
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
                    Err(error) => this.status(&crate::text::explain(&error)),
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
                    Err(error) => this.status(&crate::text::explain(&error)),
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
        let retry = page.clone();

        self.catalog_page.replace(Some((id, page.clone())));
        ui.global::<BooksData>().set_source_page(true);
        self.failed_page.borrow_mut().take();
        self.status("");
        self.set_rows(Vec::new());
        self.notify(notice::loading());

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

                        book_section(&mut rows, "Books", &books);

                        if let Some(next) = feed.next {
                            rows.push((
                                BookShelfRow {
                                    title: "Next page".into(),
                                    ..Default::default()
                                },
                                Some(Item::CatalogLink(id, next)),
                            ));
                        }

                        this.notify(if rows.is_empty() {
                            notice::empty(
                                "This catalog page is empty",
                                "Go back to Sources and pick another catalog.",
                                "",
                                NoticeAct::None,
                            )
                        } else {
                            Notice::default()
                        });
                        this.set_rows(rows);
                    }
                    Err(error) => {
                        *this.failed_page.borrow_mut() = Some((id, retry));
                        this.notify(reading::failure("This catalog", &error));
                    }
                }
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
                            "No light novels on AniList match that title."
                        } else {
                            ""
                        });
                        *this.matches.borrow_mut() = matches;
                        ui.global::<BooksData>()
                            .set_matches(ModelRc::new(VecModel::from(labels)));
                    }
                    Err(error) => this.status(&crate::text::explain(&error)),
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
            self.status("Enter a volume or chapter number above 0.");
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
            self.status("Enter a volume or chapter number, such as 3.");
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

                self.set_rows(self.rows.take());
                self.status("Match saved.");
            }
            Err(error) => self.status(&crate::text::explain(&error)),
        }
    }

    fn next_request(&self) -> u64 {
        let request = self.request.get().wrapping_add(1);

        self.request.set(request);

        request
    }

    fn notify(&self, notice: Notice) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<BooksData>().set_notice(notice.clone());
            notice::offer(&self.focus, &ui, &notice);
        }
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

        let discord = ui.global::<crate::DiscordData>().get_enabled();

        for (index, (row, item)) in rows.iter_mut().enumerate() {
            row.index = index as i32;
            if row.downloadable
                && let Some(Item::Book(book)) = item
            {
                row.transfer = self.downloads.reading(&book.key);
            }
            row.book = matches!(item, Some(Item::Book(_)));
            if discord && let Some(Item::Book(book)) = item {
                row.hidden = self
                    .profile
                    .book_presence(book)
                    .is_ok_and(|media| self.ctx.presence.hidden(&media));
            }
        }

        let focus_rows = rows
            .iter()
            .filter(|(_, item)| item.is_some())
            .map(|(row, _)| {
                Row::new(
                    focus::row(row.index + 1),
                    Flow::Horizontal,
                    focus::indexed(if discord && row.book { 2 } else { 1 }),
                )
            });

        self.focus.borrow_mut().set_rows(focus_rows);
        self.focus.borrow().sync(&ui);

        let data = ui.global::<BooksData>();

        data.set_featured(
            rows.iter()
                .find(|(row, _)| row.book)
                .map_or(-1, |(row, _)| row.index),
        );
        data.set_rows(ModelRc::new(VecModel::from(
            rows.iter().map(|(row, _)| row.clone()).collect::<Vec<_>>(),
        )));
        *self.rows.borrow_mut() = rows;
    }
}

impl Controller for BooksController {
    fn retry(&self) -> bool {
        let Some((id, page)) = self.failed_page.borrow_mut().take() else {
            return false;
        };
        let Some(this) = self.me.upgrade() else {
            return false;
        };

        this.catalog(id, page);
        true
    }

    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        if focus.section != self.focus.borrow().content() {
            return false;
        }

        let action = if focus::item_index(focus) == 1 {
            "privacy"
        } else {
            "open"
        };

        ui.global::<BooksData>()
            .invoke_action(action.into(), focus.row.0 as i32 - 1);

        true
    }
}

pub(super) fn download(context: &Rc<Context>, downloads: &Rc<LiveDownloads>, book: BookItem) {
    let key = book.key.clone();

    if !live::selectable(downloads.reading(&key).phase) {
        return;
    }
    downloads.pending(&key, DownloadPhase::Queued);

    let weak = Rc::downgrade(downloads);
    let app = context.app.clone();
    let ctx = context.clone();

    context.spawn(
        async move {
            let request = app.book_download_request(book).await?;

            app.request_reading_download(request).await
        },
        move |result| match result {
            Ok(_) => ctx.toast("Book added to Downloads"),
            Err(error) => {
                if let Some(downloads) = weak.upgrade() {
                    downloads.pending(&key, DownloadPhase::Rejected);
                }
                ctx.toast(&crate::text::explain(&error));
            }
        },
    );
}

pub(super) fn book_page(item: BookItem) -> Page {
    reading_page(item, ReadingContext::default())
}

pub(super) fn reading_page(item: BookItem, reading: ReadingContext) -> Page {
    if item.format == BookFormat::Epub {
        return Page::BookReader(Box::new(BookRequest { item, reading }));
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
        cover: None,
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

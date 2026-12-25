use std::rc::Rc;

use akaru_app::{
    AniListId, AniListKind, App, Card, CatalogError, CollectionView, ConnectionStatus, HomeView,
    LibraryId, MediaError, SearchTitleError, ServerError, ServerId, ServerItemId, ServerLibrary,
    ServerSummary, ServerTitleView, TitleKey, TitleView,
};

use super::{Router, Video};
use crate::{
    AppWindow, SettingsPanel,
    navigation::{Page, SYNTHETIC_SERVER},
    pages::{
        Controller,
        accounts::AccountsController,
        autodl::AutoDownloaderController,
        book_reader::BookReader,
        books::BooksController,
        downloads::DownloadsController,
        extensions::ExtensionsController,
        home::HomeController,
        libraries::{LibrariesController, Shelf},
        library::{LibraryController, Source as LibrarySource},
        live_tv::LiveTvController,
        manga::MangaController,
        manga_reader::MangaReader,
        match_inbox::MatchInboxController,
        music::MusicController,
        my_lists::MyListsController,
        novels::NovelsController,
        onboarding::OnboardingController,
        player::{PlayerController, PlayerHost, Surface},
        profiles::ProfilePickerController,
        schedule::ScheduleController,
        search::SearchController,
        settings::SettingsController,
        sign_in::SignInController,
        stats::StatsController,
        title::TitleController,
    },
    playback::{self, PlayError, Prepared},
};

#[derive(Debug, thiserror::Error)]
pub(super) enum PageError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error(transparent)]
    Play(#[from] PlayError),
    #[error("no media server is connected. Add one in Settings")]
    NoServer,
    #[error("couldn’t reach {0}. Check that it is running")]
    ServerUnreachable(String),
    #[error("{0} doesn’t accept your sign-in any more. Sign in again in Settings")]
    SignInRefused(String),
    #[error(transparent)]
    Profile(#[from] akaru_app::ProfileError),
    #[error("this library is no longer available")]
    NoLibrary,
    #[error("this title is no longer available")]
    NoTitle,
    #[error(transparent)]
    SearchTitle(#[from] SearchTitleError),
}

pub(super) enum Content {
    Immediate,
    Unanswered(String),
    Home(Box<HomeView>),
    Libraries(Vec<ServerLibrary>),
    Library(ServerLibrary, CollectionView),
    Title(Box<ServerTitleView>),
    Player(Prepared),
}

impl Router {
    pub(super) fn controller(
        &self,
        ui: &AppWindow,
        page: &Page,
        content: Content,
        season: Option<&TitleKey>,
    ) -> Result<Option<Rc<dyn Controller>>, String> {
        let controller: Rc<dyn Controller> = match (page, content) {
            (_, Content::Home(view)) => {
                HomeController::open(&self.ctx, ui, *view, None, &self.discover)
            }
            (_, Content::Libraries(libraries)) => {
                LibrariesController::open(&self.ctx, ui, Some(libraries))
            }
            (_, Content::Library(library, collection)) => LibraryController::open(
                &self.ctx,
                ui,
                LibrarySource::Server(library),
                Some(collection),
            ),
            (_, Content::Title(view)) => TitleController::open(
                &self.ctx,
                ui,
                view.title,
                view.seasons.snapshot().iter().cloned().collect(),
                season,
            ),
            (_, Content::Player(prepared)) => {
                let surface = match self.video {
                    Video::Still => Surface::Still,
                    #[cfg(test)]
                    Video::Headless => Surface::Headless,
                    Video::Live if prepared.trailer.is_some() => Surface::Live(
                        PlayerHost::for_a_trailer(ui)
                            .map_err(|error| crate::text::explain(&error))?,
                    ),
                    Video::Live => Surface::Live(self.player_host(ui)?),
                };

                PlayerController::open(&self.ctx, ui, prepared, surface)
                    .map_err(|error| crate::text::explain(&error))?
            }
            (Page::Discover, _) => return Ok(None),
            (Page::Home, content) => {
                let failure = match content {
                    Content::Unanswered(reason) => Some(reason),
                    _ => None,
                };
                let view = if self.ctx.sample.get() {
                    self.ctx.app.home()
                } else {
                    let mut view = self.ctx.app.home();

                    view.rails.clear();
                    view
                };

                HomeController::open(&self.ctx, ui, view, failure, &self.discover)
            }
            (Page::Libraries, _) => LibrariesController::open(&self.ctx, ui, None),
            (Page::Library { library, .. }, _) => {
                let shelf = Shelf::find(library.as_str())
                    .ok_or_else(|| crate::text::explain(&PageError::NoLibrary))?;

                LibraryController::open(&self.ctx, ui, LibrarySource::Offline(shelf), None)
            }
            (Page::Title(key), _) => {
                let view: TitleView = self
                    .ctx
                    .app
                    .title(key)
                    .ok_or_else(|| crate::text::explain(&PageError::NoTitle))?;

                TitleController::open(&self.ctx, ui, view, Vec::new(), None)
            }
            (Page::MatchInbox(tab), _) => MatchInboxController::open(&self.ctx, ui, *tab),
            (Page::SignIn, _) => SignInController::open(&self.ctx, ui),
            (Page::Profiles, _) => ProfilePickerController::open(&self.ctx, ui, &self.profiles),
            (Page::Onboarding, _) => {
                OnboardingController::open(&self.ctx, ui, self.profiles.clone())
            }
            (Page::Accounts, _) => AccountsController::open(&self.ctx, ui)
                .map_err(|error| crate::text::explain(&error))?,
            (Page::Manga, _) => MangaController::open(&self.ctx, ui, None)
                .map_err(|error| crate::text::explain(&error))?,
            (Page::MangaTitle(id), _) => MangaController::open(&self.ctx, ui, Some(*id))
                .map_err(|error| crate::text::explain(&error))?,
            (Page::MangaReader(request), _) => MangaReader::open(&self.ctx, ui, request.clone())
                .map_err(|error| crate::text::explain(&error))?,
            (Page::Novels, _) => NovelsController::open(&self.ctx, ui, Default::default())
                .map_err(|error| crate::text::explain(&error))?,
            (Page::Novel(request), _) => NovelsController::open(&self.ctx, ui, *request.clone())
                .map_err(|error| crate::text::explain(&error))?,
            (Page::Books, _) => BooksController::open(&self.ctx, ui)
                .map_err(|error| crate::text::explain(&error))?,
            (Page::BookReader(request), _) => BookReader::open(&self.ctx, ui, (**request).clone())
                .map_err(|error| crate::text::explain(&error))?,
            (Page::MyLists(tab), _) => MyListsController::open(&self.ctx, ui, *tab)
                .map_err(|error| crate::text::explain(&error))?,
            (Page::Stats, _) => StatsController::open(&self.ctx, ui),
            (Page::Schedule, _) => ScheduleController::open(&self.ctx, ui),
            (Page::LiveTv(tab), _) => LiveTvController::open(&self.ctx, ui, *tab),
            (Page::Downloads(tab), _) => DownloadsController::open(&self.ctx, ui, *tab),
            (Page::AutoDownloader(tab), _) => {
                AutoDownloaderController::open(&self.ctx, ui, *tab, None)
            }
            (Page::AutoDownloadRule(key, title, cover), _) => AutoDownloaderController::open(
                &self.ctx,
                ui,
                Default::default(),
                Some((key.clone(), title.clone(), cover.clone())),
            ),
            (Page::Extensions(tab), _) => ExtensionsController::open(&self.ctx, ui, *tab)
                .map_err(|error| crate::text::explain(&error))?,
            (Page::Marketplace(shelf), _) => {
                ExtensionsController::open_shelf(&self.ctx, ui, *shelf)
                    .map_err(|error| crate::text::explain(&error))?
            }
            (Page::Music, _) => MusicController::open(&self.ctx, ui, &self.music, None),
            (Page::MusicDetail { key, kind }, _) => {
                MusicController::open(&self.ctx, ui, &self.music, Some((key.clone(), *kind)))
            }
            (Page::Settings(tab), _) => {
                let panel = crate::pages::settings::panel(*tab)
                    .ok_or_else(|| crate::text::explain(&PageError::NoTitle))?;

                self.settings.enter(ui, *tab);
                self.settings.show(ui, panel);

                if panel == SettingsPanel::Requests {
                    self.seerr.show_settings();
                }

                match panel {
                    SettingsPanel::Accounts => AccountsController::open(&self.ctx, ui)
                        .map_err(|error| crate::text::explain(&error))?,
                    SettingsPanel::Servers => SignInController::open(&self.ctx, ui),
                    _ => SettingsController::open(ui, &self.settings),
                }
            }
            (
                Page::Search {
                    conditions,
                    advanced,
                },
                _,
            ) => SearchController::open(&self.ctx, ui, conditions, *advanced),
            (Page::InstalledExtension(id), _) => {
                ExtensionsController::open_installed(&self.ctx, ui, id)
                    .map_err(|error| crate::text::explain(&error))?
            }
            (
                Page::Player(_) | Page::ServerTitle(_) | Page::FirstLibrary(_),
                Content::Immediate | Content::Unanswered(_),
            ) => return Err(crate::text::explain(&PageError::NoTitle)),
        };

        Ok(Some(controller))
    }

    pub(super) fn play_again(&self) {
        let page = self.current();

        if matches!(page, Page::Player(_)) {
            self.start(page);
        }
    }

    fn player_host(&self, ui: &AppWindow) -> Result<Rc<PlayerHost>, String> {
        let before = self.host.borrow().clone();

        if let Some(host) = before.as_ref().filter(|host| !host.is_stuck()) {
            return Ok(host.clone());
        }

        let host = if before.is_some() {
            PlayerHost::start_in_software(ui)
        } else {
            PlayerHost::start(ui)
        }
        .map_err(|error| crate::text::explain(&error))?;

        *self.host.borrow_mut() = Some(host.clone());
        Ok(host)
    }
}

pub(crate) fn anilist_preview(title: crate::catalog::Title, id: AniListId) -> (Card, String) {
    let kind = if title.format.as_deref() == Some("MOVIE") {
        akaru_app::TitleKind::Movie
    } else {
        akaru_app::TitleKind::Anime
    };
    (
        Card {
            key: TitleKey::AniList(id),
            title: title.title,
            kind,
            year: title
                .year
                .and_then(|year| year.try_into().ok())
                .unwrap_or_default(),
            score: title.score,
            artwork: akaru_app::ArtworkSet {
                poster: title.cover,
                backdrop: title.banner,
                logo: None,
            },
            genres: title.genres,
            episode_count: title.episodes.unwrap_or_default(),
            watched: false,
            progress: None,
            playable_sources: Vec::new(),
            server_copy: None,
            episode: None,
        },
        title.synopsis,
    )
}

pub(super) fn requires_load(page: &Page, has_preview: bool, offline: bool) -> bool {
    match page {
        Page::Home | Page::Libraries => !offline,
        Page::Library { server, .. } => server.as_str() != SYNTHETIC_SERVER,
        Page::Title(_) => has_preview || !offline,
        Page::FirstLibrary(_) | Page::ServerTitle(_) | Page::Player(_) => true,
        _ => false,
    }
}

pub(super) async fn load(
    app: &App,
    page: Page,
    clip: Option<std::path::PathBuf>,
    first: bool,
    preview: Option<(Card, String)>,
) -> Result<(Page, Content), PageError> {
    let (page, content) = match page {
        Page::Home => {
            if first && let Some(entry) = entry(app).await? {
                return Ok((entry, Content::Immediate));
            }

            let servers = app.restore_servers().await?;

            if !app.is_offline_mode()
                && let Some(problem) = why_none_answers(&servers)
            {
                return Err(problem);
            }

            (
                Page::Home,
                Content::Home(Box::new(app.server_home(None).await?)),
            )
        }
        Page::Libraries if app.is_offline_mode() => (Page::Libraries, Content::Immediate),
        Page::Libraries => (Page::Libraries, Content::Libraries(libraries(app).await?)),
        Page::Library { .. } | Page::FirstLibrary(_) | Page::ServerTitle(_)
            if app.is_offline_mode() =>
        {
            return Err(MediaError::Server(ServerError::Offline).into());
        }
        Page::FirstLibrary(id) => {
            let libraries = libraries(app).await?;
            let library = if id.as_str() == "all" {
                libraries.into_iter().next()
            } else {
                libraries.into_iter().find(|library| library.id == id)
            }
            .ok_or(PageError::NoLibrary)?;

            load_library(app, library).await?
        }
        Page::Library { server, library } => {
            let library = one_library(app, server, library).await?;

            load_library(app, library).await?
        }
        Page::Title(TitleKey::AniList(id)) => {
            let mut view = app
                .anilist_search_title_with_preview(id, AniListKind::Anime, preview)
                .await?;

            view.title.overview = crate::text::strip_markup(&view.title.overview);

            (
                Page::Title(TitleKey::AniList(id)),
                Content::Title(Box::new(view)),
            )
        }
        Page::Title(key) => {
            let view = app.catalog_title(key.clone()).await?;

            let key = if app.server_episode_has_parent(&key).is_some() {
                view.title.card.key.clone()
            } else {
                key
            };
            (Page::Title(key), Content::Title(Box::new(view)))
        }
        Page::ServerTitle(item) => {
            let servers = app.restore_servers().await?;
            let problem = why_none_answers(&servers).unwrap_or(PageError::NoServer);

            let server = servers
                .into_iter()
                .find(|server| server.status == ConnectionStatus::Online)
                .ok_or(problem)?;
            let key = TitleKey::Server {
                server: server.id,
                item: ServerItemId::new(item),
            };
            let view = app.catalog_title(key.clone()).await?;

            let key = if app.server_episode_has_parent(&key).is_some() {
                view.title.card.key.clone()
            } else {
                key
            };
            (Page::Title(key), Content::Title(Box::new(view)))
        }
        Page::Player(request) => {
            let prepared = playback::prepare(app, request.clone(), clip).await?;

            (Page::Player(request), Content::Player(prepared))
        }
        page => (page, Content::Immediate),
    };

    Ok((page, content))
}

async fn entry(app: &App) -> Result<Option<Page>, PageError> {
    let profiles = app.list_profiles().await?;

    Ok(match app.active_profile() {
        None => Some(Page::Profiles),
        Some(_) if profiles.len() > 1 => Some(Page::Profiles),
        Some(profile) if !profile.set_up => Some(Page::Onboarding),
        Some(_) => None,
    })
}

fn why_none_answers(servers: &[ServerSummary]) -> Option<PageError> {
    let first = servers.first()?;
    let answers = servers
        .iter()
        .any(|server| server.status == ConnectionStatus::Online);

    (!answers).then(|| match first.status {
        ConnectionStatus::Online | ConnectionStatus::Offline => {
            PageError::ServerUnreachable(first.name.clone())
        }
        ConnectionStatus::Unauthorized
        | ConnectionStatus::Forbidden
        | ConnectionStatus::CredentialsUnavailable => PageError::SignInRefused(first.name.clone()),
    })
}

async fn libraries(app: &App) -> Result<Vec<ServerLibrary>, PageError> {
    let servers = app.restore_servers().await?;
    let problem = why_none_answers(&servers).unwrap_or(PageError::NoServer);
    let mut libraries = Vec::new();
    let mut failure = None;
    let mut loaded = false;

    for server in servers
        .into_iter()
        .filter(|server| server.status == ConnectionStatus::Online)
    {
        match app.server_libraries(server.id).await {
            Ok(items) => {
                loaded = true;
                libraries.extend(items);
            }
            Err(error) => {
                failure.get_or_insert(error);
            }
        }
    }

    if loaded {
        Ok(libraries)
    } else {
        Err(failure.map_or(problem, PageError::from))
    }
}

async fn one_library(
    app: &App,
    server: ServerId,
    id: LibraryId,
) -> Result<ServerLibrary, PageError> {
    app.server_libraries(server)
        .await?
        .into_iter()
        .find(|library| library.id == id)
        .ok_or(PageError::NoLibrary)
}

async fn load_library(app: &App, library: ServerLibrary) -> Result<(Page, Content), PageError> {
    let page = Page::Library {
        server: library.server.clone(),
        library: library.id.clone(),
    };
    let collection = app
        .server_library(
            library.server.clone(),
            library.id.clone(),
            Default::default(),
        )
        .await?;

    Ok((page, Content::Library(library, collection)))
}

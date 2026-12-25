mod books;
mod epub;
mod language;
mod local;
mod novels;
pub(crate) mod sources;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

pub use akaru_anilist::ReadingUnit;
use akaru_anilist::{ListMedia, MediaFormat, MediaKind, MediaSummary, ReadingProgress};
use akaru_core::remembered_path;
use akaru_downloads::{EnqueueOutcome, SourceAuth, extension_from_url};
use akaru_ext_seanime::{ExtensionKind, SeanimeProvider, types::MangaSearchOptions};
pub use akaru_ext_seanime::{
    NovelKind,
    types::{
        ChapterDetails, MangaSearchResult, NovelCategory, NovelChapter, NovelDetails, NovelGroup,
        NovelSearchResult,
    },
};
use akaru_images::LoadError;
use akaru_net::{ClientProfile, FetchRequest, FetchResponse, ScopedClient};
use akaru_secrets::{SecretId, SecretValue};
use akaru_store::{Record, Store, StoreError, TableSpec};
use akaru_types::AniListId;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use url::Url;
use uuid::Uuid;

pub use self::{
    books::{
        BookFormat, BookItem, BookMode, BookSettings, BookSource, BookTarget, BookTheme,
        SavedBookPosition, novel_chapter_item,
    },
    epub::{Book, BookBlock, BookBlockKind, BookPosition, BookSpine, BookTocEntry},
    local::{LocalReadingItem, local_pages},
    novels::{
        CatalogueBook, CataloguePage, NOVEL_GENRES, NovelCatalogue, NovelList, WebNovel, WebNovels,
    },
    sources::{OpdsCatalog, OpdsFeed, OpdsLink, OpdsPublication, parse_opds},
};
use crate::{
    AniListEntry, AniListKind, AniListStatus, App, CachedImage, Country, DownloadError,
    ExtensionId, FileSetDownloadFile, FileSetDownloadRequest, ImageError, ImageFit, ImageSize,
    ProfileId, ProfilePreferenceError, Timestamp, TitleKey, TrackingError, TrackingProfile,
    anilist::active_scope, context::ProfilePreference, extensions::ExtensionError,
};

const MANGA_POSITIONS: TableSpec<&str, MangaPosition> = TableSpec::new("manga_reader_positions");
const MANGA_MATCHES: TableSpec<&str, MangaMatch> = TableSpec::new("manga_reader_matches");

#[derive(Debug, thiserror::Error)]
pub enum ReadingError {
    #[error(transparent)]
    MangaBaka(#[from] akaru_metadata::mangabaka::Error),
    #[error(transparent)]
    NovelRequest(#[from] akaru_anilist::RequestError),
    #[error("couldn’t read this list of novels")]
    NovelResponse(#[from] serde_json::Error),
    #[error("offline mode is on. Turn it off in Downloads to load this")]
    Offline,
    #[error("there’s no saved list of novels yet")]
    NoSavedNovels,
    #[error("AniList left out a list of novels. Try again")]
    MissingNovelRow { row: usize },
    #[error(transparent)]
    Tracking(#[from] TrackingError),
    #[error(transparent)]
    Media(#[from] crate::MediaError),
    #[error("couldn’t load or update your AniList reading list. Try again")]
    AniList(#[from] akaru_anilist::Error),
    #[error("AniList doesn’t have this manga")]
    UnknownManga,
    #[error("couldn’t open your library folders. Try again")]
    Roots(#[from] crate::LocalLibraryError),
    #[error("couldn’t load or save your reading. Try again")]
    Store(#[from] StoreError),
    #[error("couldn’t open the file. Check that its drive is connected")]
    File {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("couldn’t open this comic. The file may be damaged")]
    Archive(#[from] zip::result::ZipError),
    #[error("the downloaded chapter is gone. Download it again")]
    MissingSavedChapter,
    #[error("this chapter has no pages")]
    NoPages,
    #[error("this page is too large to show")]
    PageTooLarge,
    #[error("couldn’t open this page")]
    ExpectedLocalPage,
    #[error("something went wrong while reading. Try again")]
    Worker(#[from] tokio::task::JoinError),
    #[error("the provider for this title isn’t installed. Install it in Extensions")]
    ProviderUnavailable { id: String },
    #[error(transparent)]
    Extension(#[from] ExtensionError),
    #[error(transparent)]
    Preference(#[from] ProfilePreferenceError),
    #[error("the provider had a problem. Try again or choose another source")]
    Provider(#[from] akaru_ext_seanime::ProviderError),
    #[error("this provider doesn’t work with Akaru. Choose another source")]
    ProviderMethods {
        id: String,
        missing: Vec<&'static str>,
    },
    #[error("the provider sent a page Akaru can’t open. Choose another source")]
    PageUrl,
    #[error("couldn’t load the pictures. Check your connection and try again")]
    Network(#[from] akaru_net::FetchError),
    #[error(transparent)]
    Image(#[from] ImageError),
    #[error("this can’t be downloaded")]
    LocalDownload,
    #[error(transparent)]
    Download(#[from] DownloadError),
    #[error("this source doesn’t allow downloads. Choose another source")]
    PrivateDownloadHeader { name: String },
    #[error("this book is damaged or incomplete")]
    EpubPackage,
    #[error("this book is damaged or incomplete")]
    EpubReference,
    #[error("this book has no text to read")]
    EmptyBook,
    #[error("part of this book is too large to open")]
    BookEntryTooLarge { path: PathBuf },
    #[error("part of this book can’t be read")]
    BookEncoding {
        path: PathBuf,
        #[source]
        source: std::string::FromUtf8Error,
    },
    #[error("this book can’t be read. The file may be damaged")]
    ReadingXml(#[from] roxmltree::Error),
    #[error("the downloaded book is gone. Download it again")]
    MissingSavedBook,
    #[error("the book server had a problem. Try again later")]
    BookHttp { status: u16 },
    #[error("this book has no file Akaru can open")]
    BookDownloadUnavailable,
    #[error("a picture in this book is missing")]
    MissingBookImage,
    #[error("couldn’t save the book. Check your free space")]
    EpubWrite(#[source] std::io::Error),
    #[error("enter an address that starts with https://, without a password in it")]
    OpdsUrl,
    #[error("this username has a character that can’t be used")]
    OpdsUsername,
    #[error("this book catalog was removed")]
    OpdsCatalogMissing,
    #[error("this link leads away from the book catalog")]
    OpdsOrigin,
    #[error("the sign-in for this book catalog is missing. Remove it and add it again")]
    OpdsCredentials,
    #[error("the book catalog’s address keeps leading elsewhere. Check it")]
    OpdsRedirects,
    #[error("this address doesn’t lead to a book catalog")]
    OpdsFeed,
    #[error("this book catalog can’t be read")]
    OpdsEncoding(#[source] std::str::Utf8Error),
    #[error("this book catalog can’t be read")]
    OpdsJson(#[source] serde_json::Error),
    #[error(transparent)]
    Secret(#[from] crate::SecretError),
    #[error(transparent)]
    Server(#[from] crate::ServerError),
    #[error("couldn’t start the download. Try again")]
    DownloadCredentials(#[source] serde_json::Error),
    #[error("the profile changed. Start the download again")]
    ProfileChanged,
    #[error("Category {category} in {provider} novel {novel} references unknown group {group}")]
    UnknownCategoryGroup {
        provider: String,
        novel: String,
        category: String,
        group: String,
    },
    #[error("Novel {novel} from {provider} declares duplicate category group {group}")]
    DuplicateCategoryGroup {
        provider: String,
        novel: String,
        group: String,
    },
    #[error("Novel {novel} from {provider} declares an empty category group id or title")]
    InvalidCategoryGroup {
        provider: String,
        novel: String,
        group: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingProvider {
    pub id: String,
    pub name: String,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct ReadingFile {
    pub url: Url,
    pub headers: BTreeMap<String, String>,
    pub auth: SourceAuth,
}

impl std::fmt::Debug for ReadingFile {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ReadingFile")
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub struct ReadingDownloadRequest {
    profile: ProfileId,
    request: FileSetDownloadRequest,
    secrets: Vec<(SecretId, SecretValue)>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ComicArchive {
    bytes: Arc<[u8]>,
    key: String,
}

impl std::fmt::Debug for ComicArchive {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ComicArchive")
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MangaPage {
    File(PathBuf),
    Archive { path: PathBuf, index: usize },
    MemoryArchive { source: ComicArchive, index: usize },
    Remote(ReadingFile),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MangaSource {
    Local(PathBuf),
    Book(Box<BookItem>),
    Saved(String),
    Provider { provider: String, chapter: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MangaChapter {
    pub number: String,
    pub title: String,
    pub language: String,
    pub scanlator: String,
    pub source: MangaSource,
}

impl MangaChapter {
    pub fn tracking_number(&self) -> Option<u32> {
        self.number
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite() && *number >= 1.0 && *number <= f64::from(i32::MAX))
            .map(|number| number.floor() as u32)
    }

    pub fn key(&self) -> String {
        match &self.source {
            MangaSource::Local(path) => format!("local:{}", remembered_path(path).display()),
            MangaSource::Book(item) => item.key.clone(),
            MangaSource::Saved(key) => key.clone(),
            MangaSource::Provider { provider, chapter } => manga_download_key(provider, chapter),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MangaTitle {
    pub id: AniListId,
    pub title: String,
    pub aliases: Vec<String>,
    pub description: String,
    pub cover: String,
    pub banner: String,
    pub year: i64,
    pub total: Option<u32>,
    pub volumes: Option<u32>,
    pub novel: bool,
    pub origin: Option<Country>,
    pub details: MangaDetails,
}

#[derive(Clone, Debug, Default)]
pub struct MangaDetails {
    pub alternate_title: Option<String>,
    pub release: Option<String>,
    pub score: Option<u8>,
    pub genres: Vec<String>,
    pub rankings: Vec<String>,
    pub characters: Vec<crate::TitleCharacter>,
}

impl MangaTitle {
    fn from_summary(summary: &MediaSummary) -> Self {
        let media = ListMedia::from_summary(summary);
        let aliases = summary
            .title
            .iter()
            .flat_map(|title| [&title.romaji, &title.english, &title.native])
            .flatten()
            .cloned()
            .collect();

        Self {
            id: summary.id(),
            title: media
                .title
                .unwrap_or_else(|| format!("AniList #{}", summary.id())),
            aliases,
            description: String::new(),
            cover: media.cover_url.unwrap_or_default(),
            banner: summary.banner_image.clone().unwrap_or_default(),
            year: summary
                .start_date
                .as_ref()
                .and_then(|date| date.year)
                .map_or(0, i64::from),
            total: media.chapters,
            volumes: media.volumes,
            novel: summary.format == Some(MediaFormat::Novel),
            origin: None,
            details: MangaDetails::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum MangaMode {
    Strip,
    Single,
    Double,
    #[default]
    Auto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum MangaDirection {
    #[default]
    Auto,
    LeftToRight,
    RightToLeft,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum MangaFit {
    #[default]
    Contain,
    Larger,
    Cover,
    TrueSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct MangaReaderSettings {
    pub mode: MangaMode,
    pub direction: MangaDirection,
    pub fit: MangaFit,
    pub stretch: bool,
    pub gap: bool,
    pub zoom: u16,
    pub offset: bool,
    pub gap_shadow: bool,
    pub progress_bar: bool,
}

#[derive(Deserialize)]
struct MangaReaderSettingsV1 {
    mode: MangaMode,
    rtl: bool,
    fit: MangaFit,
    stretch: bool,
    gap: bool,
    zoom: u16,
    offset: bool,
}

#[derive(Deserialize)]
struct MangaReaderSettingsV2 {
    first: MangaReaderSettingsV1,
    gap_shadow: bool,
    progress_bar: bool,
}

impl From<MangaReaderSettingsV1> for MangaReaderSettings {
    fn from(old: MangaReaderSettingsV1) -> Self {
        Self {
            mode: match old.mode {
                MangaMode::Strip => MangaMode::Auto,
                chosen => chosen,
            },
            direction: if old.rtl {
                MangaDirection::RightToLeft
            } else {
                MangaDirection::Auto
            },
            fit: old.fit,
            stretch: old.stretch,
            gap: old.gap,
            zoom: old.zoom,
            offset: old.offset,
            ..Self::default()
        }
    }
}

impl Default for MangaReaderSettings {
    fn default() -> Self {
        Self {
            mode: MangaMode::Auto,
            direction: MangaDirection::Auto,
            fit: MangaFit::Contain,
            stretch: false,
            gap: true,
            zoom: 100,
            offset: false,
            gap_shadow: true,
            progress_bar: false,
        }
    }
}

impl Record for MangaReaderSettings {
    const VERSION: u16 = 3;

    fn upgrade(version: u16, payload: &[u8]) -> Result<Self, akaru_store::RecordError> {
        match version {
            1 => Ok(akaru_store::RecordError::decode::<MangaReaderSettingsV1>(payload)?.into()),
            2 => {
                let old = akaru_store::RecordError::decode::<MangaReaderSettingsV2>(payload)?;

                Ok(Self {
                    gap_shadow: old.gap_shadow,
                    progress_bar: old.progress_bar,
                    ..old.first.into()
                })
            }
            found => Err(akaru_store::RecordError::UnsupportedVersion {
                found,
                current: Self::VERSION,
            }),
        }
    }
}

impl ProfilePreference for MangaReaderSettings {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("manga_reader_settings");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct MangaPosition {
    pub page: u32,
    pub complete: bool,
    pub updated: Timestamp,
}

impl Record for MangaPosition {}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct MangaMatch {
    pub provider: String,
    pub title: String,
}

impl Record for MangaMatch {}

pub(crate) struct Reading {
    client: Mutex<Option<ScopedClient>>,
}

#[derive(Clone)]
pub struct ReadingProfile {
    profile: Arc<TrackingProfile>,
    store: Arc<Store>,
}

impl Reading {
    pub(crate) fn new() -> Self {
        Self {
            client: Mutex::default(),
        }
    }

    async fn client(&self) -> Result<ScopedClient, ReadingError> {
        let mut client = self.client.lock().await;

        if let Some(client) = client.as_ref() {
            return Ok(client.clone());
        }

        let created = ScopedClient::new(ClientProfile::default())?;

        *client = Some(created.clone());
        Ok(created)
    }
}

impl App {
    fn ensure_reading_online(&self) -> Result<(), ReadingError> {
        if self.is_offline_mode() {
            Err(ReadingError::Offline)
        } else {
            Ok(())
        }
    }

    async fn reading_client(&self) -> Result<ScopedClient, ReadingError> {
        self.ensure_reading_online()?;
        self.reading.client().await
    }

    async fn reading_provider(
        &self,
        id: &str,
        kind: ExtensionKind,
    ) -> Result<SeanimeProvider, ReadingError> {
        self.ensure_reading_online()?;

        let extensions = self.extensions()?;
        let revision = extensions
            .streaming_providers(kind)?
            .into_iter()
            .find_map(|(installed, _, revision)| (installed == id).then_some(revision))
            .ok_or_else(|| ReadingError::ProviderUnavailable { id: id.to_owned() })?;

        let provider = extensions.streaming_provider(id, kind, revision).await?;
        let missing = provider.probe().await?.missing_essential_methods(kind);

        if !missing.is_empty() {
            return Err(ReadingError::ProviderMethods {
                id: id.to_owned(),
                missing,
            });
        }

        Ok(provider)
    }

    pub fn manga_reader_settings(&self) -> Result<MangaReaderSettings, ReadingError> {
        Ok(self.preference()?)
    }

    pub async fn set_manga_reader_settings(
        &self,
        profile: ProfileId,
        mut settings: MangaReaderSettings,
    ) -> Result<(), ReadingError> {
        settings.zoom = settings.zoom.clamp(50, 300);

        Ok(self.set_preference(profile, settings).await?)
    }

    pub fn reading_profile(&self) -> Result<ReadingProfile, ReadingError> {
        Ok(ReadingProfile {
            profile: self.tracking()?,
            store: self.scope.store(),
        })
    }

    pub async fn local_manga(&self) -> Result<Vec<LocalReadingItem>, ReadingError> {
        let roots = self
            .library_roots()?
            .into_iter()
            .map(|root| root.directory)
            .collect();

        Ok(tokio::task::spawn_blocking(move || local::scan_manga(roots)).await?)
    }

    pub fn manga_providers(&self) -> Result<Vec<ReadingProvider>, ReadingError> {
        Ok(self
            .extensions()?
            .streaming_providers(ExtensionKind::MangaProvider)?
            .into_iter()
            .map(|(id, name, _)| ReadingProvider { id, name })
            .collect())
    }

    pub async fn manga_provider_search(
        &self,
        provider: &str,
        query: String,
        year: i64,
    ) -> Result<Vec<MangaSearchResult>, ReadingError> {
        Ok(self
            .reading_provider(provider, ExtensionKind::MangaProvider)
            .await?
            .search_manga(&MangaSearchOptions { query, year })
            .await?)
    }

    pub async fn manga_chapters(
        &self,
        matched: &MangaMatch,
    ) -> Result<Vec<MangaChapter>, ReadingError> {
        let chapters = self
            .reading_provider(&matched.provider, ExtensionKind::MangaProvider)
            .await?
            .find_chapters(&matched.title)
            .await?;

        Ok(chapters
            .into_iter()
            .filter(|chapter| !chapter.id.is_empty())
            .map(|chapter| MangaChapter {
                number: chapter.chapter,
                title: chapter.title,
                language: chapter.language,
                scanlator: chapter.scanlator,
                source: MangaSource::Provider {
                    provider: matched.provider.clone(),
                    chapter: chapter.id,
                },
            })
            .collect())
    }

    pub async fn manga_pages(&self, source: MangaSource) -> Result<Vec<MangaPage>, ReadingError> {
        match source {
            MangaSource::Local(path) => self.manga_pages_local(path).await,
            MangaSource::Book(item) => self.comic_pages(*item).await,
            MangaSource::Saved(key) => {
                let directory = self
                    .saved_manga_directory(&key)
                    .ok_or(ReadingError::MissingSavedChapter)?;

                self.manga_pages_local(directory).await
            }
            MangaSource::Provider { provider, chapter } => {
                if let Some(directory) =
                    self.saved_manga_directory(&manga_download_key(&provider, &chapter))
                {
                    return self.manga_pages_local(directory).await;
                }

                let mut pages = self
                    .reading_provider(&provider, ExtensionKind::MangaProvider)
                    .await?
                    .find_chapter_pages(&chapter)
                    .await?;

                pages.sort_by_key(|page| page.index);

                if pages.is_empty() {
                    return Err(ReadingError::NoPages);
                }

                pages
                    .into_iter()
                    .map(|page| {
                        let url = http_url(&page.url).ok_or(ReadingError::PageUrl)?;

                        Ok(MangaPage::Remote(ReadingFile {
                            url,
                            headers: page.headers,
                            auth: SourceAuth::Anonymous,
                        }))
                    })
                    .collect()
            }
        }
    }

    async fn manga_pages_local(&self, path: PathBuf) -> Result<Vec<MangaPage>, ReadingError> {
        tokio::task::spawn_blocking(move || local_pages(&path)).await?
    }

    fn saved_manga_directory(&self, key: &str) -> Option<PathBuf> {
        let copy = self.local_copy_by_key(key)?;

        if copy.metadata.media_kind != akaru_downloads::DownloadMediaKind::MangaChapter {
            return None;
        }

        if copy.primary_path.is_dir() {
            Some(copy.primary_path)
        } else {
            copy.primary_path.parent().map(Path::to_owned)
        }
    }

    pub fn saved_manga_chapter(
        &self,
        key: &str,
    ) -> Option<(MangaChapter, String, Option<AniListId>)> {
        let copy = self.local_copy_by_key(key)?;

        if copy.metadata.media_kind != akaru_downloads::DownloadMediaKind::MangaChapter {
            return None;
        }

        let number = copy.metadata.chapter.unwrap_or_default();
        let title = copy
            .metadata
            .series_title
            .unwrap_or_else(|| copy.metadata.title.clone());
        let target = match copy.canonical_title {
            Some(TitleKey::AniList(id)) => Some(id),
            _ => None,
        };
        let chapter = MangaChapter {
            title: if number.is_empty() {
                copy.metadata.title
            } else {
                String::new()
            },
            number,
            language: String::new(),
            scanlator: String::new(),
            source: MangaSource::Saved(key.to_owned()),
        };

        Some((chapter, title, target))
    }

    pub async fn manga_image(&self, page: MangaPage) -> Result<CachedImage, ReadingError> {
        let size = ImageSize {
            width: 1440,
            height: 3500,
            fit: ImageFit::Contain,
            blurred: false,
        };
        let key = match &page {
            MangaPage::Remote(file) => format!("{}:{:?}", file.url, file.headers),
            MangaPage::MemoryArchive { source, index } => format!("memory:{}:{index}", source.key),
            MangaPage::File(path) => format!("file:{}", path.display()),
            MangaPage::Archive { path, index } => format!("archive:{}:{index}", path.display()),
        };

        self.media
            .as_ref()
            .ok_or(crate::MediaError::Synthetic)?
            .images
            .load(&["manga"], &key, size, || async {
                match page {
                    MangaPage::Remote(file) => {
                        let mut request = FetchRequest::get(file.url.as_str());

                        request.headers = file.headers.into_iter().collect();
                        Ok(self.reading_client().await?.fetch(request).await?)
                    }
                    page => {
                        let body =
                            tokio::task::spawn_blocking(move || local::page_bytes(&page)).await??;

                        Ok(FetchResponse {
                            status: 200,
                            status_text: String::new(),
                            url: String::new(),
                            redirected: false,
                            headers: Vec::new(),
                            body: body.into(),
                        })
                    }
                }
            })
            .await
            .map_err(|error| match error {
                LoadError::Fetch(error) => error,
                LoadError::Image(error) => ReadingError::Image(error),
            })
    }

    pub async fn reading_download_request(
        &self,
        chapter: MangaChapter,
        title: String,
        media: Option<AniListId>,
    ) -> Result<ReadingDownloadRequest, ReadingError> {
        let profile = self.reading_profile()?.profile_id().clone();
        let MangaSource::Provider {
            provider,
            chapter: chapter_id,
        } = &chapter.source
        else {
            return Err(ReadingError::LocalDownload);
        };

        let global_key = manga_download_key(provider, chapter_id);
        let unit_title = if chapter.number.is_empty() {
            chapter.title.clone()
        } else {
            format!("Chapter {}", chapter.number)
        };
        let mut secrets = Vec::new();

        let files = self
            .manga_pages(chapter.source.clone())
            .await?
            .into_iter()
            .enumerate()
            .map(|(index, page)| {
                let MangaPage::Remote(file) = page else {
                    return Err(ReadingError::LocalDownload);
                };
                let extension = extension_from_url(file.url.as_str(), "jpg");
                let extension = if ["jpg", "jpeg", "png", "webp", "gif", "avif", "bmp"]
                    .contains(&extension.as_str())
                {
                    extension.as_str()
                } else {
                    "jpg"
                };
                let (file, secret) =
                    file.private_download(format!("{:06}.{extension}", index + 1), &profile, true)?;

                secrets.push(secret);

                Ok(file)
            })
            .collect::<Result<Vec<_>, ReadingError>>()?;
        let request = FileSetDownloadRequest {
            global_key,
            title_key: media.map(TitleKey::AniList),
            category: "Manga".into(),
            series_title: title,
            unit_title,
            provider_id: ExtensionId::new(provider),
            is_book: false,
            files,
            cover_url: None,
            cover_headers: Vec::new(),
            chapter: (!chapter.number.is_empty()).then_some(chapter.number),
            inline_epub: None,
        };

        Ok(ReadingDownloadRequest {
            profile,
            request,
            secrets,
        })
    }

    pub async fn request_reading_download(
        &self,
        input: ReadingDownloadRequest,
    ) -> Result<EnqueueOutcome, ReadingError> {
        let _switch = self.profile_switch.lock().await;

        if !self
            .active_profile()
            .is_some_and(|profile| profile.id == input.profile)
        {
            return Err(ReadingError::ProfileChanged);
        }

        if input.secrets.is_empty() {
            return Ok(self.enqueue_file_set(input.request)?);
        }

        let media = self.media.as_ref().ok_or(crate::MediaError::Synthetic)?;
        let store = media.secrets();
        let mut written = Vec::new();

        for (id, value) in input.secrets {
            if let Err(error) = store.set(&id, &value) {
                for id in written {
                    let _removed = store.delete(&id);
                }

                return Err(error.into());
            }

            written.push(id);
        }

        let result = self.enqueue_file_set(input.request);

        if !matches!(result, Ok(EnqueueOutcome::Enqueued(_))) {
            for id in written {
                let _removed = store.delete(&id);
            }
        }

        Ok(result?)
    }
}

impl ReadingFile {
    fn private_download(
        self,
        filename: String,
        profile: &ProfileId,
        public_only: bool,
    ) -> Result<(FileSetDownloadFile, (SecretId, SecretValue)), ReadingError> {
        let id = SecretId::new(format!("reading-downloads/{profile}/{}", Uuid::new_v4()))?;
        let bytes = serde_json::to_vec(&self).map_err(ReadingError::DownloadCredentials)?;
        let request = FileSetDownloadFile {
            filename,
            url: self.url.origin().ascii_serialization(),
            headers: Vec::new(),
            auth: SourceAuth::PrivateReading {
                secret: id.as_str().to_owned(),
                public_only,
            },
            expected_bytes: None,
        };

        Ok((request, (id, SecretValue::new(bytes))))
    }

    fn download_file(self, filename: String) -> Result<FileSetDownloadFile, ReadingError> {
        for name in self.headers.keys() {
            if ![
                "referer",
                "origin",
                "user-agent",
                "accept",
                "accept-language",
            ]
            .iter()
            .any(|allowed| name.eq_ignore_ascii_case(allowed))
            {
                return Err(ReadingError::PrivateDownloadHeader { name: name.clone() });
            }
        }

        Ok(FileSetDownloadFile {
            url: self.url.into(),
            headers: self.headers.into_iter().collect(),
            filename,
            expected_bytes: None,
            auth: self.auth,
        })
    }
}

fn http_url(raw: &str) -> Option<Url> {
    Url::parse(raw).ok().filter(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn manga_download_key(provider: &str, chapter: &str) -> String {
    format!(
        "manga:{}",
        akaru_market::sha256_hex(format!("{provider:?}/{chapter:?}").as_bytes())
    )
}

impl ReadingProfile {
    pub fn profile_id(&self) -> &ProfileId {
        self.profile.profile_id()
    }

    pub fn manga_list(&self) -> Result<Vec<AniListEntry>, ReadingError> {
        let scope = self.profile.anilist_active_scope()?;
        let view = self.profile.anilist_list(scope, AniListKind::Manga)?;

        Ok(view.snapshot().iter().cloned().collect())
    }

    pub fn manga_in_progress(&self) -> Result<Vec<AniListEntry>, ReadingError> {
        let anilist = self.profile.anilist()?;
        let scope = active_scope(anilist.as_ref());

        let mut entries = anilist.snapshot(scope, AniListKind::Manga)?.entries;

        entries.retain(|entry| entry.status == AniListStatus::Current);
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.updated_at));

        Ok(entries)
    }

    pub async fn trending_manga(&self) -> Result<Vec<MangaTitle>, ReadingError> {
        let anilist = self.profile.anilist()?;
        let media = anilist.trending_manga().await?;
        Ok(media.iter().map(MangaTitle::from_summary).collect())
    }

    pub async fn manga_title(&self, id: AniListId) -> Result<MangaTitle, ReadingError> {
        let anilist = self.profile.anilist()?;
        let cancellation = self.profile.scope.cancellation();

        let details = tokio::select! {
            biased;
            () = cancellation.cancelled() => return Err(TrackingError::from(crate::ScopeClosed).into()),
            result = anilist.public_title_info(id, MediaKind::Manga) => result?,
        };
        let details = details.ok_or(ReadingError::UnknownManga)?;

        let presentation = crate::search::title_presentation(details.clone(), MediaKind::Manga);
        let origin = details
            .country_of_origin
            .as_ref()
            .and_then(|code| Country::from_code(&code.0));
        let (summary, description, synonyms) = details.into_parts(MediaKind::Manga);

        if summary.is_adult == Some(true) && !self.profile.allows_adult_content() {
            return Err(ReadingError::UnknownManga);
        }

        let mut title = MangaTitle::from_summary(&summary);

        title.origin = origin;
        title.aliases.extend(synonyms);
        title.description = description.unwrap_or_default();
        title.details = MangaDetails {
            alternate_title: presentation.alternate_title,
            release: presentation.release,
            score: summary
                .weighted_score
                .and_then(|score| u8::try_from(score).ok()),
            genres: summary.genres,
            rankings: presentation.rankings,
            characters: presentation.characters,
        };
        Ok(title)
    }

    pub fn manga_match(&self, id: AniListId) -> Result<Option<MangaMatch>, ReadingError> {
        self.read(&MANGA_MATCHES, &format!("{}:{id}", self.profile_id()))
    }

    pub fn save_manga_match(
        &self,
        id: AniListId,
        matched: &MangaMatch,
    ) -> Result<(), ReadingError> {
        self.write(
            &MANGA_MATCHES,
            &format!("{}:{id}", self.profile_id()),
            matched,
        )
    }

    pub fn manga_position(
        &self,
        chapter: &MangaChapter,
    ) -> Result<Option<MangaPosition>, ReadingError> {
        self.read(&MANGA_POSITIONS, &self.chapter_key(chapter))
    }

    pub fn save_manga_position(
        &self,
        chapter: &MangaChapter,
        page: u32,
        complete: bool,
        target: Option<(AniListId, Option<u32>)>,
    ) -> Result<(), ReadingError> {
        let updated = Timestamp::now();
        let write = self.store.write()?;
        let key = self.chapter_key(chapter);

        {
            let mut table = write.open(&MANGA_POSITIONS)?;

            let previous = table.get(key.as_str())?;

            table.insert(
                key.as_str(),
                &MangaPosition {
                    page,
                    complete: complete || previous.is_some_and(|position| position.complete),
                    updated,
                },
            )?;
        }

        write.commit()?;

        if complete && let Some(((id, total), number)) = target.zip(chapter.tracking_number()) {
            self.complete_reading(id, ReadingUnit::Chapter, number, total)?;
        }

        Ok(())
    }

    pub fn complete_reading(
        &self,
        id: AniListId,
        unit: ReadingUnit,
        number: u32,
        total: Option<u32>,
    ) -> Result<(), ReadingError> {
        let anilist = self.profile.anilist()?;

        anilist.record_reading(
            active_scope(&anilist),
            id,
            ReadingProgress {
                unit,
                number,
                total,
            },
            Timestamp::now(),
        )?;
        self.profile.anilist_changed(&anilist);

        Ok(())
    }

    fn chapter_key(&self, chapter: &MangaChapter) -> String {
        format!("{}:{}", self.profile_id(), chapter.key())
    }

    fn read<T: Record>(
        &self,
        table: &TableSpec<&'static str, T>,
        key: &str,
    ) -> Result<Option<T>, ReadingError> {
        Ok(self.store.load(table, key)?)
    }

    fn write<T: Record>(
        &self,
        table: &TableSpec<&'static str, T>,
        key: &str,
        value: &T,
    ) -> Result<(), ReadingError> {
        Ok(self.store.save(table, key, value)?)
    }
}

pub fn best_manga_match<'a>(
    title: &MangaTitle,
    results: &'a [MangaSearchResult],
) -> Option<&'a MangaSearchResult> {
    let titles: Vec<_> = std::iter::once(&title.title)
        .chain(&title.aliases)
        .map(|name| reading_title_key(name))
        .collect();

    results
        .iter()
        .filter(|result| !result.id.is_empty())
        .filter_map(|result| {
            let exact = std::iter::once(&result.title)
                .chain(&result.synonyms)
                .map(|name| reading_title_key(name))
                .any(|name| !name.is_empty() && titles.contains(&name));

            exact.then_some((result, title.year > 0 && result.year == title.year))
        })
        .max_by(|(left, left_year), (right, right_year)| {
            left_year
                .cmp(right_year)
                .then_with(|| left.search_rating.total_cmp(&right.search_rating))
        })
        .map(|(result, _)| result)
}

pub fn reading_title_key(title: &str) -> String {
    title
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn reading_status(status: AniListStatus) -> &'static str {
    match status {
        AniListStatus::Current => "Reading",
        AniListStatus::Completed => "Completed",
        AniListStatus::Paused => "Paused",
        AniListStatus::Dropped => "Dropped",
        AniListStatus::Planning => "Planned",
        AniListStatus::Repeating => "Rereading",
    }
}

pub(crate) fn completed_reading(
    store: &Store,
    profile: &ProfileId,
) -> Result<(u32, u32), StoreError> {
    let prefix = format!("{profile}:");
    let end = format!("{profile};");
    let read = store.read()?;
    let mut chapters = 0u32;

    if let Some(table) = read.open_if_exists(&MANGA_POSITIONS)? {
        for row in table.range(prefix.as_str()..end.as_str())? {
            if row?.1.complete {
                chapters = chapters.saturating_add(1);
            }
        }
    }
    Ok((chapters, books::completed_books(&read, &prefix, &end)?))
}

#[cfg(test)]
mod tests {
    use akaru_store::{Record, RecordError};
    use akaru_types::AniListId;

    use super::{
        Country, MangaDirection, MangaFit, MangaMode, MangaReaderSettings, MangaSearchResult,
        MangaTitle, best_manga_match,
    };

    #[test]
    fn reader_settings_from_every_version_keep_their_choices() {
        let first = MangaReaderSettings::upgrade(1, &[2, 1, 3, 1, 0, 140, 1, 1]).unwrap();
        let second = MangaReaderSettings::upgrade(2, &[1, 1, 1, 1, 0, 140, 1, 1, 0, 1]).unwrap();
        let third: MangaReaderSettings =
            RecordError::decode(&[1, 2, 1, 1, 0, 140, 1, 1, 0, 1]).unwrap();
        let customised = MangaReaderSettings {
            mode: MangaMode::Single,
            direction: MangaDirection::RightToLeft,
            fit: MangaFit::Larger,
            stretch: true,
            gap: false,
            zoom: 140,
            offset: true,
            gap_shadow: false,
            progress_bar: true,
        };

        assert_eq!(MangaReaderSettings::VERSION, 3);
        assert_eq!(
            first,
            MangaReaderSettings {
                mode: MangaMode::Double,
                fit: MangaFit::TrueSize,
                gap_shadow: true,
                progress_bar: false,
                ..customised
            }
        );
        assert_eq!(second, customised);
        assert_eq!(third, customised);
        assert!(MangaReaderSettings::upgrade(4, &[]).is_err());
    }

    #[test]
    fn the_old_defaults_of_the_reader_become_automatic() {
        let untouched = MangaReaderSettings::upgrade(2, &[0, 0, 0, 0, 1, 100, 0, 1, 0]).unwrap();

        assert_eq!(untouched, MangaReaderSettings::default());
        assert_eq!(untouched.mode, MangaMode::Auto);
        assert_eq!(untouched.direction, MangaDirection::Auto);
    }

    #[test]
    fn a_title_knows_where_it_was_first_published() {
        assert_eq!(Country::from_code("JP"), Some(Country::Japan));
        assert_eq!(Country::from_code("KR"), Some(Country::SouthKorea));
        assert_eq!(Country::from_code("FR"), None);
    }

    #[test]
    fn provider_matching_uses_aliases_and_prefers_the_release_year() {
        let title = MangaTitle {
            id: AniListId::new(1),
            title: "Star Cartographer".into(),
            aliases: vec!["Carte des étoiles".into()],
            description: String::new(),
            cover: String::new(),
            banner: String::new(),
            year: 2019,
            total: None,
            volumes: None,
            novel: false,
            origin: None,
            details: Default::default(),
        };
        let results = [
            MangaSearchResult {
                id: "unrelated".into(),
                title: "Star Cartographer: Sequel".into(),
                year: 2019,
                search_rating: 100.0,
                ..Default::default()
            },
            MangaSearchResult {
                id: "remake".into(),
                title: "Star Cartographer".into(),
                year: 2024,
                search_rating: 99.0,
                ..Default::default()
            },
            MangaSearchResult {
                id: "original".into(),
                title: "Carte des étoiles!".into(),
                year: 2019,
                search_rating: 3.0,
                ..Default::default()
            },
        ];

        assert_eq!(best_manga_match(&title, &results).unwrap().id, "original");
        assert!(best_manga_match(&title, &results[..1]).is_none());
    }
}

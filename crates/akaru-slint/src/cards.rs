use std::{borrow::Cow, cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

use akaru_app::{
    Availability, Card, EpisodeCard, EpisodeRef, MediaDuration, MetadataOverride, SavedCardKey,
    TitleKey, TitleKind,
};
use slint::{Image, ModelRc, SharedString, VecModel};

use crate::{
    Episode, EpisodeRow, Poster, TitleHeader, artwork::Kind, artwork_store::ArtworkStore,
    concealed::Concealed, diff_model::DiffModel, frames::Frames, text,
};

const FIRST_ID: i32 = 1 << 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fetch {
    Now,
    Later,
}

#[derive(Debug, Default)]
pub struct Registry {
    ids: HashMap<TitleKey, i32>,
    keys: Vec<TitleKey>,
}

impl Registry {
    pub fn id(&mut self, key: &TitleKey) -> i32 {
        if let Some(id) = self.ids.get(key) {
            return *id;
        }

        let id = FIRST_ID.saturating_add(i32::try_from(self.keys.len()).unwrap_or(i32::MAX));

        self.ids.insert(key.clone(), id);
        self.keys.push(key.clone());
        id
    }

    pub fn key(&self, id: i32) -> Option<&TitleKey> {
        let index = usize::try_from(id.checked_sub(FIRST_ID)?).ok()?;

        self.keys.get(index)
    }
}

pub struct Cards {
    pub registry: RefCell<Registry>,
    pub artwork: Rc<ArtworkStore>,
    pub frames: Frames,
    pub concealed: Rc<Concealed>,
    overrides: RefCell<HashMap<TitleKey, MetadataOverride>>,
}

impl Cards {
    pub fn new(artwork: Rc<ArtworkStore>, frames: Frames) -> Rc<Self> {
        Rc::new(Self {
            registry: RefCell::new(Registry::default()),
            artwork,
            frames,
            concealed: Rc::default(),
            overrides: RefCell::new(HashMap::new()),
        })
    }

    pub fn id(&self, key: &TitleKey) -> i32 {
        self.registry.borrow_mut().id(key)
    }

    pub fn key(&self, id: i32) -> Option<TitleKey> {
        self.registry.borrow().key(id).cloned()
    }

    pub fn conceals(&self, id: i32, title: &str) -> bool {
        self.concealed.holds_card(0, id, title)
            || (self.concealed.holds_some()
                && self
                    .key(id)
                    .is_some_and(|key| self.concealed.holds(&SavedCardKey::Title(key))))
    }

    fn image(&self, url: &str, kind: Kind, fetch: Fetch) -> Image {
        match fetch {
            Fetch::Now => self.artwork.image(url, kind),
            Fetch::Later => self.artwork.cached(url),
        }
    }

    pub fn set_overrides(&self, overrides: HashMap<TitleKey, MetadataOverride>) {
        *self.overrides.borrow_mut() = overrides;
    }

    pub fn has_override(&self, key: &TitleKey) -> bool {
        self.overrides.borrow().contains_key(key)
    }

    pub fn shown<'a>(&self, card: &'a Card) -> Cow<'a, Card> {
        match self.overrides.borrow().get(&card.key) {
            Some(saved) => {
                let mut card = card.clone();

                saved.apply(&mut card);
                Cow::Owned(card)
            }
            None => Cow::Borrowed(card),
        }
    }

    fn art(&self, card: &Card, path: Option<&str>, kind: Kind) -> String {
        let chosen = path.is_some_and(|path| {
            self.overrides.borrow().get(&card.key).is_some_and(|saved| {
                saved.poster.as_deref() == Some(path) || saved.backdrop.as_deref() == Some(path)
            })
        });

        match path {
            Some(path) if chosen => path.to_owned(),
            Some(path)
                if path.starts_with('/')
                    && !path.starts_with("//")
                    && !matches!(card.key, TitleKey::Server { .. }) =>
            {
                let copy = card.server_copy.as_ref().and_then(|copy| match copy {
                    TitleKey::Server { server, .. } => Some(server),
                    _ => None,
                });
                let server = copy.or_else(|| {
                    card.playable_sources
                        .iter()
                        .find_map(|source| match source {
                            Availability::ServerItem { server, .. } => Some(server),
                            _ => None,
                        })
                });

                self.artwork.server_key(path, kind, server)
            }
            _ => self.artwork.key(&card.key, path, kind),
        }
    }

    pub fn banner(&self, card: &Card) -> String {
        let card = self.shown(card);

        self.art(&card, card.artwork.backdrop.as_deref(), Kind::Banner)
    }

    pub fn library_tile_artwork(&self, card: &Card) -> (String, bool) {
        let card = self.shown(card);
        let banner = self.art(&card, card.artwork.backdrop.as_deref(), Kind::Banner);

        if !banner.is_empty() {
            return (banner, true);
        }

        let poster = self.art(&card, card.artwork.poster.as_deref(), Kind::Cover);
        (poster, false)
    }

    pub fn cover_url(&self, card: &Card) -> String {
        let card = self.shown(card);
        self.art(&card, card.artwork.poster.as_deref(), Kind::Cover)
    }

    pub fn poster(&self, card: &Card, fetch: Fetch) -> Poster {
        let card = &*self.shown(card);
        let cover_url = self.art(card, card.artwork.poster.as_deref(), Kind::Cover);
        let banner_url = self.banner(card);
        let progress = card.progress.as_ref().map_or(0.0, |progress| {
            fraction(progress.position, progress.duration)
        });

        Poster {
            id: self.id(&card.key),
            title: card.title.as_str().into(),
            alt_title: SharedString::new(),
            season: card.year.to_string().into(),
            format_line: format_line(card).into(),
            cover: self.image(&cover_url, Kind::Cover, fetch),
            banner: self.artwork.cached(&banner_url),
            has_banner: !banner_url.is_empty(),
            score: card.score.map_or(0, i32::from),
            score_text: card.score.map(text::score_text).unwrap_or_default().into(),
            releasing: false,
            next_episode: SharedString::new(),
            action: play_label(card).into(),
            cover_url: cover_url.into(),
            banner_url: banner_url.into(),
            progress,
            progress_text: poster_counter(card).into(),
            library: !card.playable_sources.is_empty(),
            status_label: SharedString::new(),
        }
    }

    pub fn wide(&self, card: &Card) -> Episode {
        let card = &*self.shown(card);
        let thumbnail_url = card
            .progress
            .as_ref()
            .and_then(|progress| {
                let position = Duration::from_millis(progress.position.as_millis());

                self.frames.resume_frame(&card.key, position)
            })
            .unwrap_or_else(|| self.wide_cover(card));
        let (progress, left) = card
            .progress
            .as_ref()
            .map_or((0.0, String::new()), |progress| {
                (
                    fraction(progress.position, progress.duration),
                    minutes_left(progress.position, progress.duration),
                )
            });
        let caption = wide_caption(card);
        let id = self.id(&card.key);

        Episode {
            key: id,
            id,
            unseen: !card.watched
                && card.kind != TitleKind::Movie
                && (card.episode.is_some() || caption.episode > 0),
            anonymous_series: card.episode.as_ref().is_some_and(|episode| {
                episode
                    .series
                    .as_deref()
                    .is_none_or(|name| name.trim().is_empty() || name == card.title)
            }),
            series: caption.series.into(),
            season: caption.season,
            episode: caption.episode,
            total: total_text(card).into(),
            length: SharedString::new(),
            badge: SharedString::new(),
            thumbnail: self.image(&thumbnail_url, Kind::Banner, Fetch::Now),
            progress,
            left: left.into(),
            title: caption.title.into(),
            thumbnail_url: thumbnail_url.into(),
            backdrop_url: self.banner(card).into(),
        }
    }

    fn wide_cover(&self, card: &Card) -> String {
        let backdrop = self.art(card, card.artwork.backdrop.as_deref(), Kind::Still);

        if backdrop.is_empty() {
            self.art(card, card.artwork.poster.as_deref(), Kind::Still)
        } else {
            backdrop
        }
    }

    pub fn aired(&self, episode: &EpisodeCard, series: &str) -> Episode {
        let thumbnail_url = if let Some(path) = episode
            .thumbnail
            .as_deref()
            .filter(|path| path.starts_with('/') && !path.starts_with("//"))
            && !matches!(episode.title_key, TitleKey::Server { .. })
        {
            let server = episode.availability.iter().find_map(|source| match source {
                Availability::ServerItem { server, .. } => Some(server),
                _ => None,
            });
            self.artwork.server_key(path, Kind::Still, server)
        } else {
            self.artwork.key(
                &episode.title_key,
                episode.thumbnail.as_deref(),
                Kind::Still,
            )
        };
        let id = self.id(&episode.title_key);

        Episode {
            key: id,
            id,
            unseen: !matches!(episode.reference, EpisodeRef::Movie),
            anonymous_series: false,
            series: series.into(),
            season: 0,
            episode: episode_number(&episode.reference),
            total: SharedString::new(),
            length: episode.duration.map(length_text).unwrap_or_default().into(),
            badge: SharedString::new(),
            thumbnail: self.image(&thumbnail_url, Kind::Banner, Fetch::Now),
            progress: 0.0,
            left: SharedString::new(),
            title: episode.title.as_str().into(),
            thumbnail_url: thumbnail_url.into(),
            backdrop_url: SharedString::new(),
        }
    }

    pub fn episode_row(&self, episode: &EpisodeCard, watched: bool) -> EpisodeRow {
        let thumbnail_url = if let Some(path) = episode
            .thumbnail
            .as_deref()
            .filter(|path| path.starts_with('/') && !path.starts_with("//"))
            && !matches!(episode.title_key, TitleKey::Server { .. })
        {
            let server = episode.availability.iter().find_map(|source| match source {
                Availability::ServerItem { server, .. } => Some(server),
                _ => None,
            });
            self.artwork.server_key(path, Kind::Still, server)
        } else {
            self.artwork.key(
                &episode.title_key,
                episode.thumbnail.as_deref(),
                Kind::Still,
            )
        };
        let number = episode_number(&episode.reference);
        let sources: Vec<SharedString> = episode
            .availability
            .iter()
            .map(|source| source_name(source).into())
            .collect();
        let label = match episode.reference {
            EpisodeRef::Movie => String::new(),
            _ => episode_label(&episode.reference),
        };
        let title = if episode.title.trim().is_empty() {
            label.clone()
        } else {
            episode.title.trim().to_owned()
        };

        EpisodeRow {
            key: number,
            number,
            label: label.into(),
            title: title.into(),
            summary: episode.overview.as_str().into(),
            file: episode
                .availability
                .iter()
                .find_map(|source| match source {
                    Availability::LocalFile(file) => Some(format!("{}.mkv", file.as_str())),
                    _ => None,
                })
                .unwrap_or_default()
                .into(),
            thumbnail: self.image(&thumbnail_url, Kind::Banner, Fetch::Now),
            thumbnail_url: thumbnail_url.into(),
            length: episode.duration.map(length_text).unwrap_or_default().into(),
            date: Default::default(),
            progress: 0.0,
            watched,
            playable: !episode.availability.is_empty(),
            sources: ModelRc::from(Rc::new(VecModel::from(sources))),
            transfer: Default::default(),
        }
    }

    pub fn header(&self, card: &Card, overview: &str) -> TitleHeader {
        let saved = self.overrides.borrow().get(&card.key).cloned();
        let overview = saved
            .as_ref()
            .map_or(overview, |saved| saved.overview(overview));
        let card = &*self.shown(card);
        let cover_url = self.art(card, card.artwork.poster.as_deref(), Kind::Cover);
        let banner_url = self.banner(card);
        let genres: Vec<SharedString> = card
            .genres
            .iter()
            .map(|genre| genre.as_str().into())
            .collect();
        let seasons: Vec<SharedString> = if matches!(card.kind, TitleKind::Movie | TitleKind::Manga)
        {
            Vec::new()
        } else {
            vec!["Season 1".into()]
        };
        let (watched_count, total) = episode_counter(card);

        TitleHeader {
            id: self.id(&card.key),
            title: card.title.as_str().into(),
            alt_title: SharedString::new(),
            kind: kind_name(card.kind).into(),
            format_line: format_line(card).into(),
            score: card.score.map_or(0, i32::from),
            score_text: card.score.map(text::score_text).unwrap_or_default().into(),
            genres: ModelRc::from(Rc::new(VecModel::from(genres))),
            synopsis: overview.into(),
            cover: self.artwork.large_cover(&cover_url),
            banner: self.artwork.image(&banner_url, Kind::Banner),
            cover_url: cover_url.into(),
            banner_url: banner_url.into(),
            progress_text: watched_count.into(),
            total_text: total.into(),
            watched: card.watched,
            playable: !card.playable_sources.is_empty(),
            in_library: !card.playable_sources.is_empty(),
            play_label: play_label(card).into(),
            next_line: card
                .progress
                .as_ref()
                .map(|progress| {
                    format!(
                        "{} · {}",
                        episode_label(&progress.episode),
                        minutes_left(progress.position, progress.duration)
                    )
                })
                .unwrap_or_default()
                .into(),
            seasons: ModelRc::from(Rc::new(VecModel::from(seasons))),
            ..Default::default()
        }
    }
}

pub fn install_poster_art(model: &DiffModel<Poster>, url: &str, image: &Image) -> usize {
    model.patch(|poster| {
        let mut changed = false;

        if poster.cover_url == url {
            poster.cover = image.clone();
            changed = true;
        }

        if poster.banner_url == url {
            poster.banner = image.clone();
            changed = true;
        }

        changed
    })
}

pub fn install_episode_art(model: &DiffModel<Episode>, url: &str, image: &Image) -> usize {
    model.patch(|episode| {
        let matches = episode.thumbnail_url == url;

        if matches {
            episode.thumbnail = image.clone();
        }

        matches
    })
}

pub fn kind_name(kind: TitleKind) -> &'static str {
    match kind {
        TitleKind::Anime => "Anime",
        TitleKind::Show => "Show",
        TitleKind::Movie => "Movie",
        TitleKind::Manga => "Manga",
    }
}

pub fn episode_number(reference: &EpisodeRef) -> i32 {
    match reference {
        EpisodeRef::Main { number } => i32::try_from(*number).unwrap_or(i32::MAX),
        EpisodeRef::Creditless { index, .. } => i32::try_from(*index).unwrap_or(i32::MAX),
        EpisodeRef::Special { .. } | EpisodeRef::Movie => 1,
    }
}

pub fn episode_label(reference: &EpisodeRef) -> String {
    match reference {
        EpisodeRef::Main { number } => format!("Episode {number}"),
        EpisodeRef::Special { .. } => "Special".to_owned(),
        EpisodeRef::Creditless { index, .. } => format!("Creditless {index}"),
        EpisodeRef::Movie => "Movie".to_owned(),
    }
}

#[derive(Debug, PartialEq, Eq)]
struct WideCaption {
    series: String,
    season: i32,
    episode: i32,
    title: String,
}

fn wide_caption(card: &Card) -> WideCaption {
    let count =
        |value: Option<u32>| value.map_or(0, |value| i32::try_from(value).unwrap_or(i32::MAX));

    if let Some(episode) = &card.episode {
        let generic = episode
            .number
            .is_some_and(|number| card.title == format!("Episode {number}"));

        return WideCaption {
            series: episode.series.clone().unwrap_or_else(|| card.title.clone()),
            season: count(episode.season),
            episode: count(episode.number),
            title: if generic {
                String::new()
            } else {
                card.title.clone()
            },
        };
    }

    if card.kind == TitleKind::Movie {
        return WideCaption {
            series: card.title.clone(),
            season: 0,
            episode: 0,
            title: if card.year == 0 {
                kind_name(card.kind).to_owned()
            } else {
                card.year.to_string()
            },
        };
    }

    WideCaption {
        series: card.title.clone(),
        season: 0,
        episode: card
            .progress
            .as_ref()
            .map_or(0, |progress| episode_number(&progress.episode)),
        title: String::new(),
    }
}

pub fn play_label(card: &Card) -> String {
    match (&card.progress, card.kind) {
        (Some(_), TitleKind::Movie) => "Resume".to_owned(),
        (Some(progress), _) => match progress.episode {
            EpisodeRef::Main { number } => format!("Resume episode {number}"),
            _ => "Resume".to_owned(),
        },
        (None, TitleKind::Movie) => "Play".to_owned(),
        (None, _) => "Play episode 1".to_owned(),
    }
}

fn poster_counter(card: &Card) -> String {
    let (watched, total) = episode_counter(card);

    if total.is_empty() {
        String::new()
    } else {
        format!("{watched}/{total}")
    }
}

fn episode_counter(card: &Card) -> (String, String) {
    let total = total_text(card);

    if total.is_empty() {
        return (String::new(), total);
    }

    let watched = card
        .progress
        .as_ref()
        .map_or(0, |progress| episode_number(&progress.episode));

    (watched.to_string(), total)
}

fn total_text(card: &Card) -> String {
    if card.episode_count == 0 || card.kind == TitleKind::Movie {
        String::new()
    } else {
        card.episode_count.to_string()
    }
}

fn format_line(card: &Card) -> String {
    if card.year == 0 {
        kind_name(card.kind).to_owned()
    } else {
        format!("{} · {}", card.year, kind_name(card.kind))
    }
}

fn source_name(source: &Availability) -> &'static str {
    match source {
        Availability::LocalFile(_) => "Local",
        Availability::ServerItem { .. } => "Server",
        Availability::DebridCached { .. } => "Debrid",
        Availability::TorrentCandidate(_) => "Torrent",
        Availability::Online { .. } => "Online",
        Availability::Peer { .. } => "Peer",
    }
}

pub fn fraction(position: MediaDuration, duration: MediaDuration) -> f32 {
    let total = duration.as_millis();

    if total == 0 {
        return 0.0;
    }

    (position.as_millis() as f64 / total as f64).clamp(0.0, 1.0) as f32
}

fn minutes_left(position: MediaDuration, duration: MediaDuration) -> String {
    let left = Duration::from_millis(duration.as_millis().saturating_sub(position.as_millis()));

    format!("{} left", crate::text::length(left.as_secs().div_ceil(60)))
}

fn length_text(duration: MediaDuration) -> String {
    crate::text::length(Duration::from_millis(duration.as_millis()).as_secs() / 60)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use akaru_app::{
        AniListId, App, ArtworkSet, CustomItemId, ExtensionId, Progress, SeriesEpisode, ServerId,
        ServerItemId,
    };

    use super::*;

    fn synthetic(item: &str) -> TitleKey {
        TitleKey::Custom {
            source: ExtensionId::new("akaru-synthetic"),
            item: CustomItemId::new(item),
        }
    }

    #[test]
    fn registry_ids_are_stable_and_clear_of_anilist_ids() {
        let mut registry = Registry::default();

        let first = registry.id(&synthetic("1"));
        let second = registry.id(&synthetic("2"));

        assert_eq!(registry.id(&synthetic("1")), first);
        assert_ne!(first, second);
        assert!(first >= FIRST_ID);
        assert_eq!(registry.key(second), Some(&synthetic("2")));
        assert_eq!(registry.key(171_018), None);
    }

    #[test]
    fn progress_is_a_clamped_fraction() {
        let half = fraction(
            MediaDuration::from_millis(500),
            MediaDuration::from_millis(1000),
        );
        let over = fraction(
            MediaDuration::from_millis(1500),
            MediaDuration::from_millis(1000),
        );

        assert!((half - 0.5).abs() < f32::EPSILON);
        assert!((over - 1.0).abs() < f32::EPSILON);
        assert_eq!(
            fraction(MediaDuration::from_millis(1), MediaDuration::from_millis(0)),
            0.0
        );
    }

    #[test]
    fn remaining_time_rounds_up_to_minutes() {
        let left = minutes_left(
            MediaDuration::from_millis(60_000),
            MediaDuration::from_millis(150_000),
        );

        assert_eq!(left, "2m left");
    }

    #[test]
    fn episode_labels_follow_the_reference() {
        assert_eq!(episode_label(&EpisodeRef::Main { number: 3 }), "Episode 3");
        assert_eq!(episode_label(&EpisodeRef::Movie), "Movie");
        assert_eq!(episode_number(&EpisodeRef::Main { number: 7 }), 7);
    }

    fn titled(kind: TitleKind, episode_count: u32, progress: Option<EpisodeRef>) -> Card {
        Card {
            key: synthetic("counter"),
            title: "Counter".to_owned(),
            kind,
            year: 2024,
            score: None,
            artwork: ArtworkSet::default(),
            genres: Vec::new(),
            episode_count,
            watched: false,
            progress: progress.map(|episode| Progress {
                episode,
                position: MediaDuration::from_millis(1_000),
                duration: MediaDuration::from_millis(60_000),
            }),
            playable_sources: Vec::new(),
            server_copy: None,
            episode: None,
        }
    }

    #[test]
    fn a_show_known_by_its_catalog_id_takes_its_cover_from_the_server() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let app = Arc::new(App::synthetic().unwrap());

        let artwork = ArtworkStore::install(runtime.handle().clone(), app).unwrap();
        let cards = Cards::new(artwork, Frames::open(directory.path().join("frames")));
        let mut show = titled(TitleKind::Show, 0, None);

        show.key = TitleKey::AniList(AniListId::new(7));
        show.artwork.poster = Some("/library/metadata/1/thumb/2".to_owned());

        let unknown = cards.cover_url(&show);

        show.server_copy = Some(TitleKey::Server {
            server: ServerId::new("home"),
            item: ServerItemId::new("1"),
        });

        assert_eq!(unknown, "/library/metadata/1/thumb/2");
        assert!(cards.cover_url(&show).starts_with("server-artwork:"));
    }

    #[test]
    fn wide_cards_name_the_show_and_the_episode() {
        let mut episode = titled(TitleKind::Show, 0, Some(EpisodeRef::Main { number: 15 }));
        let movie = titled(TitleKind::Movie, 1, Some(EpisodeRef::Movie));

        episode.title = "From Deserts to Grasslands".to_owned();
        episode.episode = Some(SeriesEpisode {
            series: Some("Planet Earth".to_owned()),
            season: Some(2),
            number: Some(15),
        });

        assert_eq!(
            wide_caption(&episode),
            WideCaption {
                series: "Planet Earth".to_owned(),
                season: 2,
                episode: 15,
                title: "From Deserts to Grasslands".to_owned(),
            }
        );

        episode.title = "Episode 15".to_owned();

        assert_eq!(wide_caption(&episode).title, "");
        assert_eq!(
            wide_caption(&movie),
            WideCaption {
                series: "Counter".to_owned(),
                season: 0,
                episode: 0,
                title: "2024".to_owned(),
            }
        );
    }

    #[test]
    fn the_episode_counter_needs_a_known_total() {
        let movie = titled(TitleKind::Movie, 1, Some(EpisodeRef::Movie));
        let unknown = titled(TitleKind::Show, 0, Some(EpisodeRef::Main { number: 2 }));
        let started = titled(TitleKind::Show, 12, Some(EpisodeRef::Main { number: 3 }));
        let fresh = titled(TitleKind::Anime, 24, None);

        assert_eq!(episode_counter(&movie), (String::new(), String::new()));
        assert_eq!(episode_counter(&unknown), (String::new(), String::new()));
        assert_eq!(episode_counter(&started), ("3".to_owned(), "12".to_owned()));
        assert_eq!(episode_counter(&fresh), ("0".to_owned(), "24".to_owned()));
    }
}

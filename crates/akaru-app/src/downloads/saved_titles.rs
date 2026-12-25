use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

use akaru_core::ViewScope;
use akaru_downloads::{
    AttachmentKind, DownloadJob, DownloadMediaKind, LocalCopy, resolve_relative,
};
use akaru_types::{
    ArtworkSet, CustomItemId, ExtensionId, MediaDuration, SeasonMetadata, ServerId, TitleKind,
};
use url::Url;

use super::saved_copy_id;
use crate::{
    App, Availability, Card, EpisodeCard, EpisodeRef, ServerSeason, ServerTitleView, SpecialCode,
    TitleKey, TitleView, View,
};

const SAVED_SHOW: &str = "You can watch the episodes you saved on this device.";

impl App {
    pub(crate) fn saved_title(&self, requested: &TitleKey) -> Option<ServerTitleView> {
        let profile = self.scope.current_profile();
        let copies = self
            .downloads
            .local_copies(&profile.as_ref()?.profile().id)
            .ok()?;
        let saved = SavedTitle::find(copies, requested, self.known_show(requested).as_ref())?;

        Some(saved.view(|| self.view_scope(&profile)))
    }

    pub fn saved_poster(&self, job: &DownloadJob) -> Option<String> {
        let poster = job.attachments.iter().find(|picture| {
            picture.kind == AttachmentKind::Poster
                && job
                    .resolved_attachment_paths
                    .contains(&picture.relative_path)
        })?;
        let path = resolve_relative(&self.downloads.root(), &poster.relative_path).ok()?;

        file_url(&path)
    }

    fn known_show(&self, key: &TitleKey) -> Option<Show> {
        let TitleKey::Server { server, .. } = key else {
            return None;
        };
        let (_, profile) = self.media_profile().ok()?;
        let items = profile.items.read();

        Some(Show {
            server: server.clone(),
            title: items.get(key)?.title.clone(),
        })
    }
}

#[derive(PartialEq, Eq)]
struct Show {
    server: ServerId,
    title: String,
}

impl Show {
    fn of(copy: &LocalCopy) -> Option<Self> {
        Some(Self {
            server: copy.metadata.server_id.clone()?,
            title: copy.metadata.series_title.clone()?,
        })
    }
}

struct SavedTitle {
    key: TitleKey,
    copies: Vec<LocalCopy>,
}

impl SavedTitle {
    fn find(mut copies: Vec<LocalCopy>, requested: &TitleKey, show: Option<&Show>) -> Option<Self> {
        copies.retain(|copy| {
            matches!(
                copy.metadata.media_kind,
                DownloadMediaKind::Movie | DownloadMediaKind::Episode
            )
        });
        number_seasons_like_the_server(&mut copies);
        copies.sort_by_key(|copy| {
            let season = season_of(copy);

            (season == 0, season, copy.metadata.episode)
        });

        let wanted = copies
            .iter()
            .find(|copy| {
                copy.canonical_title.as_ref() == Some(requested)
                    || copy.metadata.server_item().as_ref() == Some(requested)
                    || show.is_some_and(|show| Show::of(copy).as_ref() == Some(show))
            })?
            .clone();
        let key = match requested {
            TitleKey::Server { .. } => wanted
                .canonical_title
                .clone()
                .unwrap_or_else(|| requested.clone()),
            _ => requested.clone(),
        };

        copies.retain(|copy| belong_together(copy, &wanted));

        Some(Self { key, copies })
    }

    fn view(&self, scope: impl Fn() -> ViewScope) -> ServerTitleView {
        let first = &self.copies[0];
        let is_movie = first.metadata.media_kind == DownloadMediaKind::Movie;

        let title = first
            .metadata
            .series_title
            .as_ref()
            .filter(|_| !is_movie)
            .unwrap_or(&first.metadata.title);

        let episodes = if is_movie {
            Vec::new()
        } else {
            self.copies
                .iter()
                .filter(|copy| {
                    !matches!(self.key, TitleKey::AniList(_))
                        || copy.canonical_title.as_ref() == Some(&self.key)
                })
                .map(|copy| self.episode(copy, reference(copy)))
                .collect()
        };
        let seasons = if is_movie {
            Vec::new()
        } else {
            self.seasons(&scope)
        };
        let card = Card {
            key: self.key.clone(),
            title: title.clone(),
            kind: if is_movie {
                TitleKind::Movie
            } else {
                TitleKind::Show
            },
            year: self.year(),
            score: None,
            artwork: self.artwork(),
            genres: Vec::new(),
            episode_count: u32::try_from(episodes.len()).unwrap_or(u32::MAX),
            watched: false,
            progress: None,
            playable_sources: self.copies.iter().map(source).collect(),
            server_copy: None,
            episode: None,
        };

        ServerTitleView {
            title: TitleView {
                card,
                overview: if is_movie { "" } else { SAVED_SHOW }.to_owned(),
                episodes: View::new(scope(), episodes),
            },
            seasons: View::new(scope(), seasons),
        }
    }

    fn seasons(&self, scope: impl Fn() -> ViewScope) -> Vec<ServerSeason> {
        let mut seasons = BTreeMap::<u32, Vec<EpisodeCard>>::new();

        for copy in &self.copies {
            let reference = copy
                .metadata
                .episode
                .map_or_else(|| reference(copy), |number| EpisodeRef::Main { number });

            seasons
                .entry(season_of(copy))
                .or_default()
                .push(self.episode(copy, reference));
        }

        seasons
            .into_iter()
            .map(|(number, episodes)| ServerSeason {
                key: TitleKey::Custom {
                    source: ExtensionId::new("downloads"),
                    item: CustomItemId::new(format!("{:?} season {number}", self.key)),
                },
                number: Some(number),
                name: match number {
                    0 => "Specials".to_owned(),
                    number => format!("Season {number}"),
                },
                metadata: SeasonMetadata::default(),
                episodes: View::new(scope(), episodes),
            })
            .collect()
    }

    fn episode(&self, copy: &LocalCopy, reference: EpisodeRef) -> EpisodeCard {
        EpisodeCard {
            title_key: self.key.clone(),
            reference,
            season: copy.metadata.season,
            title: copy.metadata.title.clone(),
            overview: String::new(),
            thumbnail: picture(copy, &AttachmentKind::Thumb),
            duration: copy.metadata.duration_ms.map(MediaDuration::from_millis),
            availability: vec![source(copy)],
        }
    }

    fn artwork(&self) -> ArtworkSet {
        let find = |kind| self.copies.iter().find_map(|copy| picture(copy, &kind));
        let still = || self.copies.iter().find_map(still_kept_as_poster);

        ArtworkSet {
            poster: find(AttachmentKind::Poster),
            backdrop: find(AttachmentKind::Backdrop).or_else(still),
            logo: None,
        }
    }

    fn year(&self) -> u16 {
        self.copies
            .iter()
            .filter(|copy| season_of(copy) == 1)
            .filter_map(|copy| copy.metadata.year?.try_into().ok())
            .min()
            .unwrap_or_default()
    }
}

fn belong_together(copy: &LocalCopy, wanted: &LocalCopy) -> bool {
    let is_the_same_kind = copy.metadata.media_kind == wanted.metadata.media_kind;
    let has_the_same_title =
        copy.canonical_title.is_some() && copy.canonical_title == wanted.canonical_title;
    let is_from_the_same_show = Show::of(copy).is_some()
        && Show::of(copy) == Show::of(wanted)
        && !are_two_shows(
            copy.canonical_title.as_ref(),
            wanted.canonical_title.as_ref(),
        );

    copy.global_key == wanted.global_key
        || is_the_same_kind && (has_the_same_title || is_from_the_same_show)
}

fn are_two_shows(first: Option<&TitleKey>, second: Option<&TitleKey>) -> bool {
    first != second
        && matches!(
            (first, second),
            (Some(TitleKey::Tmdb(_)), Some(TitleKey::Tmdb(_)))
                | (Some(TitleKey::Server { .. }), Some(TitleKey::Server { .. }))
        )
}

fn number_seasons_like_the_server(copies: &mut [LocalCopy]) {
    let seasons: HashMap<TitleKey, u32> = copies
        .iter()
        .filter_map(|copy| {
            Some((
                copy.canonical_title.clone()?,
                copy.metadata.server_season()?,
            ))
        })
        .collect();

    for copy in copies {
        if copy.metadata.server_item_id.is_none()
            && let Some(title) = &copy.canonical_title
            && let Some(season) = seasons.get(title)
        {
            copy.metadata.season = Some(*season);
        }
    }
}

fn season_of(copy: &LocalCopy) -> u32 {
    copy.metadata.season.unwrap_or(1)
}

fn reference(copy: &LocalCopy) -> EpisodeRef {
    copy.canonical_episode.clone().unwrap_or_else(|| {
        copy.metadata.episode.map_or_else(
            || EpisodeRef::Special {
                code: SpecialCode::new(copy.global_key.as_str()),
            },
            |number| EpisodeRef::Main { number },
        )
    })
}

fn source(copy: &LocalCopy) -> Availability {
    match copy.metadata.server_item() {
        Some(TitleKey::Server { server, item }) => Availability::ServerItem {
            server,
            item,
            version: None,
        },
        _ => Availability::LocalFile(saved_copy_id(&copy.global_key)),
    }
}

fn picture(copy: &LocalCopy, kind: &AttachmentKind) -> Option<String> {
    copy.attachments
        .iter()
        .find(|picture| picture.kind == *kind && !is_still_kept_as_poster(copy, &picture.path))
        .and_then(|picture| file_url(&picture.path))
}

fn still_kept_as_poster(copy: &LocalCopy) -> Option<String> {
    copy.attachments
        .iter()
        .find(|picture| {
            picture.kind == AttachmentKind::Poster && is_still_kept_as_poster(copy, &picture.path)
        })
        .and_then(|picture| file_url(&picture.path))
}

fn is_still_kept_as_poster(copy: &LocalCopy, picture: &Path) -> bool {
    let is_beside_the_video = picture.parent() == copy.primary_path.parent();
    let is_named_poster = picture.file_stem().is_some_and(|name| name == "poster");

    copy.metadata.server_id.is_some()
        && copy.metadata.media_kind == DownloadMediaKind::Episode
        && is_beside_the_video
        && is_named_poster
}

fn file_url(path: &Path) -> Option<String> {
    Url::from_file_path(path).ok().map(Into::into)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use akaru_core::AppScope;
    use akaru_downloads::{DownloadItemMetadata, LocalAttachment};
    use akaru_types::{AniListId, ServerItemId, TmdbKey, TmdbKind};

    use super::*;
    use crate::MemorySecretStore;

    const FOLDER: &str = "/saved/Shows/Lanterns";

    fn first_episode_of(season: u32, title: &TitleKey) -> LocalCopy {
        LocalCopy {
            global_key: format!("home:s{season}e1"),
            canonical_title: Some(title.clone()),
            canonical_episode: Some(EpisodeRef::Main { number: 1 }),
            primary_path: Path::new(FOLDER).join(format!("Season {season}/Episode 1.mkv")),
            part_paths: Vec::new(),
            attachments: Vec::new(),
            metadata: DownloadItemMetadata {
                title: format!("Season {season} begins"),
                series_title: Some("Lanterns".to_owned()),
                media_kind: DownloadMediaKind::Episode,
                season: Some(season),
                episode: Some(1),
                chapter: None,
                year: Some(2020 + season),
                duration_ms: None,
                server_id: Some(ServerId::new("home")),
                server_item_id: Some(ServerItemId::new(format!("s{season}e1"))),
                library_id: None,
                library_title: None,
                media_source_id: None,
                quality_label: None,
            },
            total_bytes: 1,
            completed_at: None,
        }
    }

    fn anime(id: u32) -> TitleKey {
        TitleKey::AniList(AniListId::new(id))
    }

    #[test]
    fn a_still_that_was_kept_as_poster_is_only_a_backdrop() {
        let mut copy = first_episode_of(1, &anime(1));

        let mut artwork_with = |poster: &str| {
            let path = Path::new(FOLDER).join(poster);
            let address = file_url(&path);

            copy.attachments = vec![LocalAttachment {
                kind: AttachmentKind::Poster,
                path,
            }];

            let saved = SavedTitle::find(vec![copy.clone()], &anime(1), None).unwrap();

            (saved.artwork(), address)
        };

        let (old, still) = artwork_with("Season 1/poster.jpg");
        let (new, poster) = artwork_with("poster.jpg");

        assert_eq!((old.poster, old.backdrop), (None, still));
        assert_eq!((new.poster, new.backdrop), (poster, None));
    }

    #[test]
    fn seasons_with_their_own_entries_are_one_show() {
        let scope = AppScope::in_memory(Arc::new(MemorySecretStore::default())).unwrap();
        let copies = vec![
            first_episode_of(2, &anime(2)),
            first_episode_of(1, &anime(1)),
        ];

        let view = SavedTitle::find(copies, &anime(2), None)
            .unwrap()
            .view(|| scope.view_scope());
        let listed = view.title.episodes.snapshot();
        let seasons = view.seasons.snapshot();

        assert_eq!(view.title.card.key, anime(2));
        assert_eq!(view.title.card.year, 2021);
        assert!(
            listed
                .iter()
                .map(|episode| episode.title.as_str())
                .eq(["Season 2 begins"])
        );
        assert!(
            seasons
                .iter()
                .map(|season| season.number)
                .eq([Some(1), Some(2)])
        );
    }

    #[test]
    fn a_torrent_joins_the_season_its_server_knows() {
        let scope = AppScope::in_memory(Arc::new(MemorySecretStore::default())).unwrap();
        let mut torrent = first_episode_of(1, &anime(2));

        torrent.global_key = "torrent:2".to_owned();
        torrent.canonical_episode = Some(EpisodeRef::Main { number: 2 });
        torrent.metadata.episode = Some(2);
        torrent.metadata.server_id = None;
        torrent.metadata.server_item_id = None;

        let copies = vec![torrent, first_episode_of(2, &anime(2))];

        let view = SavedTitle::find(copies, &anime(2), None)
            .unwrap()
            .view(|| scope.view_scope());
        let seasons = view.seasons.snapshot();
        let episodes = seasons[0].episodes.snapshot();

        assert_eq!((seasons.len(), seasons[0].number), (1, Some(2)));
        assert!(
            episodes
                .iter()
                .map(|episode| &episode.reference)
                .eq([1, 2].map(|number| EpisodeRef::Main { number }).iter())
        );
    }

    #[test]
    fn two_shows_of_the_same_name_stay_apart() {
        let show = |id| {
            TitleKey::Tmdb(TmdbKey {
                kind: TmdbKind::Tv,
                id,
            })
        };
        let copies = vec![first_episode_of(1, &show(1)), first_episode_of(2, &show(2))];

        let saved = SavedTitle::find(copies, &show(1), None).unwrap();

        assert!(
            saved
                .copies
                .iter()
                .map(|copy| copy.metadata.season)
                .eq([Some(1)])
        );
    }
}

use akaru_anilist::{MediaFormat, MediaKind as AniListKind, MediaSummary};

use crate::{ArtworkSet, Card, TitleKey, TitleKind};

pub(crate) fn anilist_card(media: MediaSummary, kind: AniListKind) -> Option<(Card, Vec<String>)> {
    let id = media.id();
    let titles = media.title?;
    let mut titles = [
        titles.user_preferred,
        titles.english,
        titles.romaji,
        titles.native,
    ]
    .into_iter()
    .flatten()
    .filter(|title| !title.trim().is_empty());

    let title = titles.next()?;
    let aliases = titles.collect();
    let (kind, count) = match (kind, media.format) {
        (AniListKind::Manga, _) => (TitleKind::Manga, media.chapters),
        (AniListKind::Anime, Some(MediaFormat::Movie)) => (TitleKind::Movie, media.episodes),
        (AniListKind::Anime, _) => (TitleKind::Anime, media.episodes),
    };
    let artwork = ArtworkSet {
        poster: media
            .cover_image
            .and_then(|image| image.extra_large.or(image.large).or(image.medium)),
        backdrop: media.banner_image,
        logo: None,
    };

    let card = Card {
        key: TitleKey::AniList(id),
        title,
        kind,
        year: media
            .season_year
            .or_else(|| media.start_date.and_then(|date| date.year))
            .and_then(|year| u16::try_from(year).ok())
            .unwrap_or_default(),
        score: media
            .weighted_score
            .and_then(|score| u8::try_from(score).ok()),
        artwork,
        genres: media.genres,
        episode_count: count
            .and_then(|count| u32::try_from(count).ok())
            .unwrap_or_default(),
        watched: false,
        progress: None,
        playable_sources: Vec::new(),
        server_copy: None,
        episode: None,
    };
    (id.get() != 0).then_some((card, aliases))
}

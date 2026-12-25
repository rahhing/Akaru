use akaru_app::{
    AniListSeason, Card, FILTERS, FilterView, HitIdentity, SearchConditions, SearchFacets,
    SearchFailure, SearchHit, SearchShelf, SearchSkip, SearchSource, StageHit, TitleKey, TitleKind,
    Wish,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{
    Episode, HomeData, Poster, SearchBest, SearchChip, SearchFilterGroup, SearchSide, SentenceWord,
    cards::{Cards, Fetch, kind_name, play_label},
    navigation::Page,
    pages::{Context, home::episode_action, novels::NovelRequest, seerr},
};

const TAG_CHOICES: usize = 18;

pub fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

pub fn texts<'a>(values: impl IntoIterator<Item = &'a str>) -> ModelRc<SharedString> {
    model(values.into_iter().map(SharedString::from).collect())
}

pub fn chip(id: usize, label: &str, wish: Wish) -> SearchChip {
    SearchChip {
        id: id as i32,
        label: label.into(),
        icon: SharedString::new(),
        state: match wish {
            Wish::Any => 0,
            Wish::With => 1,
            Wish::Without => 2,
        },
    }
}

pub fn filter_groups(
    conditions: &SearchConditions,
    facets: &SearchFacets,
    tag_query: &str,
) -> Vec<SearchFilterGroup> {
    FILTERS
        .iter()
        .enumerate()
        .map(|(id, spec)| {
            let mut group = SearchFilterGroup {
                id: id as i32,
                heading: spec.heading.into(),
                shown: spec.fits(conditions, facets),
                searchable: spec.searchable,
                ..Default::default()
            };

            match spec.view(conditions, facets) {
                FilterView::Span(view) => {
                    group.span = true;
                    group.least = view.least.into();
                    group.most = view.most.into();
                    group.step = view.step.into();
                    group.low = view.span.from.unwrap_or(view.least).into();
                    group.high = view.span.to.unwrap_or(view.most).into();
                }
                FilterView::Options(options) => {
                    let count = |wish| options.iter().filter(|option| option.wish == wish).count();
                    let (with, without) = (count(Wish::With), count(Wish::Without));
                    let needle = tag_query.trim().to_lowercase();

                    group.summary = match (with, without) {
                        (_, 0) => String::new(),
                        (0, without) => format!("{without} without"),
                        (with, without) => format!("{with} with, {without} without"),
                    }
                    .into();

                    let mut chips = options
                        .iter()
                        .enumerate()
                        .map(|(index, option)| chip(index, &option.label, option.wish))
                        .collect::<Vec<_>>();

                    if spec.searchable {
                        chips.retain(|chip| {
                            chip.state != 0
                                || (!needle.is_empty()
                                    && chip.label.to_lowercase().contains(&needle))
                        });
                        chips.sort_by_key(|chip| {
                            (
                                chip.state == 0,
                                !chip.label.to_lowercase().starts_with(&needle),
                            )
                        });
                        chips.truncate(TAG_CHOICES);
                    }
                    group.options = model(chips);
                }
            }
            group
        })
        .collect()
}

pub fn sentence(conditions: &SearchConditions, facets: &SearchFacets) -> Vec<SentenceWord> {
    let active = conditions.active(facets);

    conditions
        .sentence(facets)
        .into_iter()
        .map(|part| {
            let filter = part
                .filter
                .and_then(|id| FILTERS.iter().position(|spec| spec.id == id));
            let removable = active.iter().position(|chip| {
                Some(chip.id) == part.filter && Some(chip.key.as_str()) == part.key.as_deref()
            });

            SentenceWord {
                text: part.text.into(),
                filter: filter.map_or(-1, |index| index as i32),
                active: removable.map_or(-1, |index| index as i32),
            }
        })
        .collect()
}

fn home_entry(ctx: &Context, key: &TitleKey) -> Option<(TitleKey, Episode)> {
    let ui = ctx.ui.upgrade()?;
    let episodes = ui.global::<HomeData>().get_continue_watching();

    episodes.iter().find_map(|episode| {
        let entry = ctx.cards.key(episode.id)?;
        let show = ctx.app.server_show(&entry).unwrap_or_else(|| entry.clone());

        (entry == *key || show == *key || ctx.app.canonical_title(&show) == *key)
            .then_some((entry, episode))
    })
}

pub fn start_label(ctx: &Context, key: &TitleKey) -> String {
    home_entry(ctx, key).map_or_else(
        || "Play".to_owned(),
        |(_, episode)| episode_action(&episode),
    )
}

pub fn card_label(ctx: &Context, card: &Card) -> String {
    if card.progress.is_some() {
        play_label(card)
    } else {
        start_label(ctx, &card.key)
    }
}

pub fn start_page(ctx: &Context, key: TitleKey, known: Option<TitleKey>, series: String) -> Page {
    let copy = home_entry(ctx, &key)
        .map(|(entry, _)| entry)
        .or(known)
        .or_else(|| ctx.app.server_copy(&key));

    match copy {
        Some(copy) => Page::resume(copy, Some(series)),
        None => Page::title(key),
    }
}

pub fn poster(cards: &Cards, hit: &StageHit, id: i32) -> Poster {
    match &hit.hit {
        SearchHit::Title { card, .. } => {
            let mut poster = cards.poster(card, Fetch::Later);

            poster.id = id;
            poster.releasing = hit.releasing;
            poster.alt_title = hit.alternate_title.clone().unwrap_or_default().into();
            poster.format_line = match &hit.credit {
                Some(credit) => credit.clone(),
                None => detail(hit),
            }
            .into();
            poster.season = poster.format_line.clone();
            poster.action = match (hit.credit.is_some(), card.kind) {
                (true, _) => "Open".to_owned(),
                (false, TitleKind::Manga) => "Read".to_owned(),
                (false, _) if hit.owned && card.progress.is_some() => play_label(card),
                (false, _) if hit.owned => "Play".to_owned(),
                (false, _) => "Details".to_owned(),
            }
            .into();

            if let Some(progress) = hit.tracked_progress.filter(|_| card.progress.is_none()) {
                poster.progress_text = if card.episode_count > 0 {
                    format!("{progress}/{}", card.episode_count)
                } else {
                    progress.to_string()
                }
                .into();
            }
            poster
        }
        SearchHit::Extension { name, kind, .. } => Poster {
            id,
            title: name.into(),
            season: kind.into(),
            format_line: kind.into(),
            action: "Open".into(),
            ..Default::default()
        },
        SearchHit::Request(summary) => {
            let detail = SharedString::from(seerr::request_detail(summary));
            let url = seerr::poster_url(summary.poster_path.as_deref());

            Poster {
                id,
                title: summary.title.as_str().into(),
                season: detail.clone(),
                format_line: detail,
                cover: cards.artwork.cached(&url),
                cover_url: url.into(),
                action: "View request".into(),
                ..Default::default()
            }
        }
    }
}

pub fn best(ctx: &Context, hit: &StageHit, id: i32) -> SearchBest {
    let poster = poster(&ctx.cards, hit, id);
    let Some(card) = hit.card() else {
        return SearchBest::default();
    };
    let genres = card
        .genres
        .iter()
        .take(3)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let amount = match (card.kind, card.episode_count) {
        (_, 0) | (TitleKind::Movie, _) => String::new(),
        (TitleKind::Manga, 1) => "1 chapter".to_owned(),
        (TitleKind::Manga, count) => format!("{count} chapters"),
        (_, 1) => "1 episode".to_owned(),
        (_, count) => format!("{count} episodes"),
    };
    let year = if card.year == 0 {
        String::new()
    } else {
        card.year.to_string()
    };

    let detail = [
        year,
        hit.credit
            .clone()
            .unwrap_or_else(|| format_name(hit, card).to_owned()),
        amount,
        genres,
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let reading = card.kind == TitleKind::Manga && hit.credit.is_none();

    SearchBest {
        id,
        title: poster.title,
        eyebrow: if hit.owned {
            "Best match · In your library"
        } else {
            "Best match"
        }
        .into(),
        detail: detail.into(),
        action: match (hit.credit.is_some(), reading, hit.owned) {
            (true, ..) | (_, false, false) => String::new(),
            (_, true, _) => "Read".to_owned(),
            _ => card_label(ctx, card),
        }
        .into(),
        reading,
        wide: poster.banner,
        wide_url: poster.banner_url,
        cover: poster.cover,
        cover_url: poster.cover_url,
    }
}

pub fn side(cards: &Cards, hit: &StageHit, id: i32) -> SearchSide {
    let poster = poster(cards, hit, id);
    let playable = hit.credit.is_none() && hit.owned;

    SearchSide {
        id,
        title: poster.title,
        detail: poster.format_line,
        action: if playable { "Play" } else { "" }.into(),
        cover: poster.cover,
        cover_url: poster.cover_url,
    }
}

pub fn destination(hit: &StageHit) -> Option<Page> {
    let SearchHit::Title { card, route } = &hit.hit else {
        return None;
    };
    let title = card.title.clone();
    let cover = card.artwork.poster.clone().unwrap_or_default();
    let banner = card.artwork.backdrop.clone().unwrap_or_default();

    let request = match hit.identity {
        HitIdentity::WebNovel(id) => NovelRequest::Catalogue {
            id,
            title,
            cover,
            banner,
        },
        HitIdentity::Manga(id) if hit.shelf == SearchShelf::Novels => NovelRequest::AniList {
            id,
            title,
            cover,
            banner,
        },
        _ => return Page::from_route(route.clone()).ok(),
    };

    Some(Page::Novel(Box::new(request)))
}

pub fn format_name(hit: &StageHit, card: &Card) -> &'static str {
    match hit.identity {
        HitIdentity::WebNovel(_) => "Web novel",
        HitIdentity::Manga(_) if hit.shelf == SearchShelf::Novels => "Light novel",
        _ => kind_name(card.kind),
    }
}

pub fn detail(hit: &StageHit) -> String {
    let Some(card) = hit.card() else {
        return String::new();
    };
    let release = match (hit.season, card.year) {
        (_, 0) => String::new(),
        (Some(season), year) => format!("{} {year}", season_name(season)),
        (None, year) => year.to_string(),
    };

    if release.is_empty() {
        format_name(hit, card).to_owned()
    } else {
        format!("{release} · {}", format_name(hit, card))
    }
}

fn season_name(season: AniListSeason) -> &'static str {
    match season {
        AniListSeason::Winter => "Winter",
        AniListSeason::Spring => "Spring",
        AniListSeason::Summer => "Summer",
        AniListSeason::Fall => "Fall",
    }
}

pub fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

pub fn notice(failures: &[String], skips: &[SearchSkip]) -> String {
    let failed = (!failures.is_empty()).then(|| format!("Could not reach {}.", listed(failures)));
    let left_out = skips.first().map(|skip| {
        let names = skips
            .iter()
            .filter(|other| other.filter == skip.filter)
            .map(|other| other.slot.name().to_owned())
            .collect::<Vec<_>>();
        let mut names = listed(&names);

        if let Some(first) = names.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        format!(
            "{names} cannot be searched by {}.",
            skip.filter.to_lowercase()
        )
    });

    [failed, left_out]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn failure_name(failure: &SearchFailure) -> String {
    match &failure.source {
        SearchSource::LocalLibrary => "your library".to_owned(),
        SearchSource::Server { name, .. } => name.clone(),
        SearchSource::AniListAnime | SearchSource::AniListManga => "AniList".to_owned(),
        SearchSource::InstalledExtensions => "extensions".to_owned(),
        SearchSource::MediaServers => "your servers".to_owned(),
        SearchSource::MangaBaka => "MangaBaka".to_owned(),
        SearchSource::Requests => "Seerr".to_owned(),
    }
}

pub fn completion<'a>(query: &str, titles: impl IntoIterator<Item = &'a str>) -> String {
    let typed = query.trim_start();

    if typed.chars().count() < 2 {
        return String::new();
    }

    let wanted = typed.to_lowercase();

    titles
        .into_iter()
        .find_map(|title| {
            let rest = title
                .chars()
                .skip(typed.chars().count())
                .collect::<String>();
            let start = title
                .chars()
                .take(typed.chars().count())
                .collect::<String>();

            (start.to_lowercase() == wanted && !rest.is_empty()).then_some(rest)
        })
        .unwrap_or_default()
}

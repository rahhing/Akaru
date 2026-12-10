use std::{collections::BTreeSet, sync::Arc};

use satra_types::{CreditlessKind, EpisodeRef, SpecialCode, TitleKey};

use crate::{
    matching::{CandidateFormat, CandidateIndex},
    model::{EpisodeMarker, EpisodeSpan, ParsedRelease, ReviewReason},
};

const MAX_EPISODE_SPAN: u32 = 512;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EpisodeNumbering {
    pub episode_count: Option<u32>,
    pub absolute_offset: Option<u32>,
    pub sequel: Option<TitleKey>,
}

pub trait EpisodeMetadata: Send + Sync {
    fn numbering(&self, title: &TitleKey) -> Option<EpisodeNumbering>;
}

impl<M: EpisodeMetadata + ?Sized> EpisodeMetadata for Arc<M> {
    fn numbering(&self, title: &TitleKey) -> Option<EpisodeNumbering> {
        (**self).numbering(title)
    }
}

pub struct NoEpisodeMetadata;

impl EpisodeMetadata for NoEpisodeMetadata {
    fn numbering(&self, _: &TitleKey) -> Option<EpisodeNumbering> {
        None
    }
}

pub(crate) fn hydrate(
    catalog: &CandidateIndex,
    metadata: &dyn EpisodeMetadata,
    title: &TitleKey,
    release: &ParsedRelease,
    offset: i32,
) -> Result<(TitleKey, EpisodeSpan), ReviewReason> {
    let format = catalog
        .get(title)
        .map(|candidate| candidate.format)
        .unwrap_or_default();
    let marker = release.episode_marker;

    if format == CandidateFormat::Movie || marker == EpisodeMarker::Movie {
        return Ok((title.clone(), EpisodeSpan::single(EpisodeRef::Movie)));
    }

    if matches!(marker, EpisodeMarker::Opening | EpisodeMarker::Ending) {
        let index = release
            .episode_tokens
            .first()
            .map(|token| {
                token
                    .parse::<u32>()
                    .map_err(|_| ReviewReason::InvalidEpisodeNumber)
            })
            .transpose()?
            .unwrap_or(1);
        let kind = if marker == EpisodeMarker::Opening {
            CreditlessKind::Opening
        } else {
            CreditlessKind::Ending
        };

        return Ok((
            title.clone(),
            EpisodeSpan::single(EpisodeRef::Creditless { kind, index }),
        ));
    }

    let numbers = numbers(release, offset)?;
    let special = match marker {
        EpisodeMarker::Special if release.season == Some(0) => Some("s00e"),
        EpisodeMarker::Special => Some("sp"),
        EpisodeMarker::Ova => Some("ova"),
        EpisodeMarker::Oad => Some("oad"),
        _ => None,
    };

    if let Some(prefix) = special {
        let episodes = numbers
            .map(|number| EpisodeRef::Special {
                code: SpecialCode::new(format!("{prefix}{number}")),
            })
            .collect();

        return span(title.clone(), episodes);
    }

    let mut resolved_title = None;
    let mut episodes = Vec::new();

    for number in numbers {
        let (episode_title, number) = regular(catalog, metadata, title, number, release.season)?;

        if resolved_title
            .as_ref()
            .is_some_and(|resolved| resolved != &episode_title)
        {
            return Err(ReviewReason::CrossTitleSpan);
        }

        resolved_title = Some(episode_title);
        episodes.push(EpisodeRef::Main { number });
    }

    span(
        resolved_title.ok_or(ReviewReason::MissingEpisode)?,
        episodes,
    )
}

fn span(
    title: TitleKey,
    episodes: Vec<EpisodeRef>,
) -> Result<(TitleKey, EpisodeSpan), ReviewReason> {
    let episodes = EpisodeSpan::try_from(episodes).map_err(|_| ReviewReason::MissingEpisode)?;

    Ok((title, episodes))
}

fn numbers(
    release: &ParsedRelease,
    offset: i32,
) -> Result<std::ops::RangeInclusive<u32>, ReviewReason> {
    let parse = |number: &str| {
        number
            .parse::<u32>()
            .ok()
            .and_then(|value| value.checked_add_signed(offset))
            .ok_or(ReviewReason::InvalidEpisodeNumber)
    };
    let (first, last) = match release.episode_tokens.as_slice() {
        [] => return Err(ReviewReason::MissingEpisode),
        [number] => {
            let number = parse(number)?;

            (number, number)
        }
        [first, last] => (parse(first)?, parse(last)?),
        _ => return Err(ReviewReason::InvalidEpisodeNumber),
    };

    if last < first || last - first >= MAX_EPISODE_SPAN {
        return Err(ReviewReason::InvalidEpisodeNumber);
    }

    Ok(first..=last)
}

fn regular(
    catalog: &CandidateIndex,
    metadata: &dyn EpisodeMetadata,
    first: &TitleKey,
    number: u32,
    season: Option<u32>,
) -> Result<(TitleKey, u32), ReviewReason> {
    let mut title = first.clone();
    let mut visited = BTreeSet::new();
    let mut inherited_offset = 0_u32;

    loop {
        if !visited.insert(title.clone()) {
            return Err(ReviewReason::AmbiguousNumbering);
        }

        let numbering = metadata.numbering(&title).unwrap_or_default();
        let count = numbering.episode_count.or_else(|| {
            catalog
                .get(&title)
                .and_then(|candidate| candidate.episode_count)
        });
        let offset = numbering.absolute_offset.unwrap_or(inherited_offset);

        if &title == first
            && count.is_none_or(|count| number <= count)
            && (season.is_some() || number == 0 || offset == 0 || number <= offset)
        {
            return Ok((title, number));
        }

        if let Some(local) = number.checked_sub(offset).filter(|local| *local > 0)
            && count.is_none_or(|count| local <= count)
        {
            return Ok((title, local));
        }

        inherited_offset = offset
            .checked_add(count.ok_or(ReviewReason::EpisodeOutsideLayout)?)
            .ok_or(ReviewReason::EpisodeOutsideLayout)?;
        title = match numbering.sequel {
            Some(sequel) => sequel,
            None => catalog
                .sequel(&title)
                .map_err(|_| ReviewReason::AmbiguousNumbering)?
                .ok_or(ReviewReason::EpisodeOutsideLayout)?,
        };
    }
}

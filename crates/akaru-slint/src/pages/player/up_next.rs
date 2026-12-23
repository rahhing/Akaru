use std::{rc::Rc, time::Duration};

use akaru_app::{Availability, EpisodeCard, EpisodeRef, TitleKey};
use slint::{Image, SharedString};

use super::{Binge, NextItem, PlayerController, shelf::Secrets};
use crate::{VideoData, artwork::Kind};

#[derive(Default)]
pub(super) struct Card {
    pub episode: SharedString,
    pub title: SharedString,
    pub detail: SharedString,
    pub art: Image,
    number: SharedString,
    unseen: bool,
    numbered: bool,
}

impl Card {
    pub(super) fn for_episode(
        episode: &EpisodeCard,
        series: &str,
        season: Option<u32>,
        art: Image,
        unseen: bool,
    ) -> Self {
        let number = match episode.reference {
            EpisodeRef::Main { number } => Some(number),
            _ => None,
        };
        let mut card = labels(
            &episode.title,
            series,
            season,
            number,
            episode.duration.map(Duration::from),
        );

        card.art = art;
        card.unseen = unseen;
        card
    }

    pub(super) fn publish(&self, data: &VideoData<'_>, secrets: Secrets) {
        let hidden = self.unseen && secrets.titles;
        let episode = if hidden && !self.numbered {
            "Next episode".into()
        } else {
            self.episode.clone()
        };

        if data.get_up_next() != episode {
            data.set_up_next(episode);
        }
        self.publish_details(data, secrets);
    }

    pub(super) fn publish_details(&self, data: &VideoData<'_>, secrets: Secrets) {
        let hidden = self.unseen && secrets.titles;
        let title = if hidden {
            SharedString::default()
        } else {
            self.title.clone()
        };
        let detail = if hidden && !self.numbered {
            SharedString::default()
        } else {
            self.detail.clone()
        };
        let art = if self.unseen && secrets.thumbnails {
            Image::default()
        } else {
            self.art.clone()
        };

        if data.get_next_number() != self.number {
            data.set_next_number(self.number.clone());
        }
        if data.get_next_title() != title {
            data.set_next_title(title);
        }
        if data.get_next_detail() != detail {
            data.set_next_detail(detail);
        }
        if data.get_next_art() != art {
            data.set_next_art(art);
        }
    }
}

fn labels(
    name: &str,
    series: &str,
    season: Option<u32>,
    number: Option<u32>,
    duration: Option<Duration>,
) -> Card {
    let name = name.trim();
    let series = series.trim();
    let mut detail = Vec::new();
    let (episode, title) = if let Some(number) = number {
        let episode = format!("Episode {number}");
        if let Some(season) = season {
            detail.push(format!("Season {season}"));
        }
        let generic = name.eq_ignore_ascii_case(&episode)
            || name == number.to_string()
            || season.is_some_and(|s| name.eq_ignore_ascii_case(&format!("S{s:02}E{number:02}")));
        (episode, if generic { "" } else { name })
    } else {
        (if name.is_empty() { series } else { name }.to_owned(), "")
    };
    if let Some(seconds) = duration.map(|d| d.as_secs()).filter(|s| *s > 0) {
        detail.push(crate::text::length(seconds.div_ceil(60)));
    }
    if title.is_empty() && !series.is_empty() && !series.eq_ignore_ascii_case(&episode) {
        detail.push(series.to_owned());
    }
    Card {
        episode: if episode.is_empty() {
            "Next item".into()
        } else {
            episode.into()
        },
        title: title.into(),
        detail: detail.join(" · ").into(),
        art: Image::default(),
        number: match (season, number) {
            (Some(season), Some(number)) => format!("S{season} E{number}").into(),
            (None, Some(number)) => format!("E{number}").into(),
            _ => SharedString::default(),
        },
        numbered: number.is_some(),
        unseen: false,
    }
}

pub(super) fn clear(data: &VideoData<'_>) {
    data.set_up_next("".into());
    data.set_next_number("".into());
    data.set_next_title("".into());
    data.set_next_detail("".into());
    data.set_next_art(Image::default());
    data.set_countdown(0);
    data.set_next_choose_source(false);
}

impl Binge {
    pub(super) fn invalidate(&mut self) {
        self.ticket = Rc::new(());
        self.card = None;
        self.ready = None;
        for task in [self.task.take(), self.art_task.take()]
            .into_iter()
            .flatten()
        {
            task.abort();
        }
    }

    pub(super) fn current(&self, ticket: &Rc<()>) -> bool {
        Rc::ptr_eq(&self.ticket, ticket)
    }
}

impl PlayerController {
    pub(super) fn prepare_card(&self, binge: &mut Binge, next: &NextItem) {
        let store = &self.ctx.cards.artwork;
        let (mut card, primary, fallback, unseen) = match next {
            NextItem::Server(ready) => {
                let next = &ready.1;
                let Some(remote) = &next.remote else { return };
                let item = remote.session();
                let info = item.episode();
                let art = item.artwork();
                (
                    labels(
                        &item.source.title,
                        &next.series,
                        info.and_then(|e| e.season),
                        info.and_then(|e| e.number),
                        item.duration().map(Duration::from),
                    ),
                    store.key(item.key(), art.poster.as_deref(), Kind::Banner),
                    store.key(item.key(), art.backdrop.as_deref(), Kind::Banner),
                    self.ctx.app.server_item_watched(item.key()) != Some(true),
                )
            }
            NextItem::Stream(next) => {
                let episode = &next.episode;
                let number = match episode.reference {
                    EpisodeRef::Main { number } => Some(number),
                    _ => None,
                };
                let key = &episode.title_key;
                let still = episode.thumbnail.as_deref().unwrap_or_default();
                let primary = if still.starts_with('/')
                    && !still.starts_with("//")
                    && !matches!(key, TitleKey::Server { .. })
                {
                    let server = episode.availability.iter().find_map(|source| match source {
                        Availability::ServerItem { server, .. } => Some(server),
                        _ => None,
                    });
                    store.server_key(still, Kind::Banner, server)
                } else {
                    store.key(key, Some(still), Kind::Banner)
                };
                let view = self.ctx.app.title(key);
                let unseen = !matches!(episode.reference, EpisodeRef::Movie)
                && !view.as_ref().is_some_and(|view| {
                    view.card.watched || matches!(
                        (view.card.progress.as_ref().map(|progress| &progress.episode), &episode.reference),
                        (Some(EpisodeRef::Main { number: current }), EpisodeRef::Main { number }) if number < current
                    )
                });
                let fallback = view
                    .map(|view| {
                        let art = view.card.artwork;
                        store.key(
                            key,
                            art.backdrop.as_deref().or(art.poster.as_deref()),
                            Kind::Banner,
                        )
                    })
                    .unwrap_or_default();
                (
                    labels(
                        &episode.title,
                        &next.series,
                        None,
                        number,
                        episode.duration.map(Duration::from),
                    ),
                    primary,
                    fallback,
                    unseen,
                )
            }
        };

        card.unseen = unseen;
        // Cached exact still wins. A cached series backdrop is useful while a
        // small missing still loads; the countdown never waits for artwork.
        let hit = store.get(&primary);
        let cached = store.get(&fallback);
        let fetch_primary = hit.is_none() && !primary.is_empty();
        let fetch_fallback =
            hit.is_none() && cached.is_none() && !fallback.is_empty() && fallback != primary;
        card.art = hit.or(cached).unwrap_or_default();
        binge.card = Some(card);
        if !fetch_primary && !fetch_fallback {
            return;
        }

        let first = fetch_primary.then(|| store.preview_pixels(&primary));
        let second = fetch_fallback.then(|| store.preview_pixels(&fallback));
        let weak = self.me.clone();
        let ticket = binge.ticket.clone();
        binge.art_task = Some(self.ctx.spawn(
            async move {
                for work in [first, second].into_iter().flatten() {
                    if let Some(pixels) = work.await {
                        return Some(pixels);
                    }
                }
                None
            },
            move |pixels| {
                let Some(controller) = weak.upgrade().filter(|c| !c.left.get()) else {
                    return;
                };
                let mut binge = controller.binge.borrow_mut();
                if !binge.current(&ticket) {
                    return;
                }
                binge.art_task.take();
                if let (Some(card), Some(pixels)) = (&mut binge.card, pixels) {
                    card.art = Image::from_rgba8(pixels);
                }
            },
        ));
    }
}

// A marker ending before the final scene is not a countdown to the next
// episode. Wait until EOF in that case, even after Skip credits is used.
pub(super) fn credit_gate(
    cues: impl Iterator<Item = (Duration, Duration)>,
    duration: Duration,
) -> Option<Duration> {
    cues.filter(|&(start, end)| start < end && start < duration)
        .max_by_key(|&(start, _)| start)
        .and_then(|(start, end)| {
            if end < duration {
                Some(duration)
            } else {
                akaru_app::BingeCountdown::prefetch_at(start, duration).then_some(start)
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn next_card_preserves_real_title_and_avoids_repeating_generic_episode_labels() {
        let card = labels(
            "One more day",
            "Series",
            Some(2),
            Some(20),
            Some(Duration::from_secs(1420)),
        );
        assert_eq!(card.episode.as_str(), "Episode 20");
        assert_eq!(card.title.as_str(), "One more day");
        assert_eq!(card.detail.as_str(), "Season 2 · 24m");
        assert_eq!(card.number.as_str(), "S2 E20");

        let generic = labels("Episode 20", "Series", None, Some(20), None);
        assert!(generic.title.is_empty());
        assert_eq!(generic.detail.as_str(), "Series");
        assert_eq!(
            labels("Film", "Film", None, None, None).episode.as_str(),
            "Film"
        );
    }

    #[test]
    fn old_artwork_and_resolution_tickets_die_on_cancel_or_replacement() {
        let mut binge = Binge::default();
        let ticket = binge.ticket.clone();
        assert!(binge.current(&ticket));
        binge.card = Some(Card::default());
        binge.invalidate();
        assert!(!binge.current(&ticket));
        assert!(binge.card.is_none());
        assert!(!Binge::default().current(&binge.ticket));
    }

    #[test]
    fn credits_before_a_stinger_never_start_an_early_countdown() {
        let at = Duration::from_secs;
        let gate = |a, b| credit_gate([(at(a), at(b))].into_iter(), at(100));
        assert_eq!(gate(90, 97), Some(at(100)));
        assert_eq!(gate(90, 100), Some(at(90)));
        assert_eq!(gate(91, 91), None);
        assert_eq!(gate(2, 100), None);
    }
}

use std::time::Duration;

use akaru_metadata::{AniSkipProvider, MarkerKind, MetadataEndpoints};
use akaru_net::{ClientProfile, ScopedClient};
use akaru_servers::{Item, MediaKind, PlaybackMarker};
use akaru_types::MalId;

use crate::{
    PlaybackCue, PlaybackPreferences, ServerItemId, TitleKey, context::media_time,
    media::MediaProfile,
};

const ANISKIP_TIMEOUT: Duration = Duration::from_millis(1500);

#[derive(Clone)]
pub(crate) struct EpisodeLocation {
    pub kind: MediaKind,
    pub parent: Option<ServerItemId>,
    pub series: Option<ServerItemId>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
}

impl From<&Item> for EpisodeLocation {
    fn from(item: &Item) -> Self {
        Self {
            kind: item.kind,
            parent: item.parent.clone(),
            series: item.series.clone(),
            season: item.season,
            episode: item.episode,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SkipKind {
    Intro,
    Recap,
    Credits,
}

impl SkipKind {
    pub(crate) fn parse(kind: &str) -> Option<Self> {
        match kind.to_ascii_lowercase().as_str() {
            "intro" | "opening" => Some(Self::Intro),
            "recap" => Some(Self::Recap),
            "outro" | "ending" | "credit" | "credits" => Some(Self::Credits),
            _ => None,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Intro => "intro",
            Self::Recap => "recap",
            Self::Credits => "credits",
        }
    }

    pub(crate) fn automatic(self, preferences: PlaybackPreferences) -> bool {
        match self {
            Self::Intro => preferences.auto_skip_intro,
            Self::Recap => preferences.auto_skip_recap,
            Self::Credits => preferences.auto_skip_credits,
        }
    }
}

pub(crate) async fn aniskip_cues(profile: &MediaProfile, item: &Item) -> Vec<PlaybackCue> {
    let result = tokio::time::timeout(ANISKIP_TIMEOUT, async {
        let episode = item.episode.filter(|number| *number > 0)?;
        let mal = match item.ids.mal {
            Some(mal) => mal,
            None => anime_id(profile, item)?,
        };
        let endpoint = MetadataEndpoints::default().ani_skip;
        let client = ScopedClient::new(ClientProfile {
            request_timeout: ANISKIP_TIMEOUT,
            connect_timeout: ANISKIP_TIMEOUT,
            max_body_bytes: 64 * 1024,
            ..ClientProfile::default()
        })
        .ok()?;

        let provider = AniSkipProvider::new(client, endpoint);

        fetch_aniskip(&provider, mal, episode, item.duration)
            .await
            .ok()
    })
    .await;

    result.ok().flatten().unwrap_or_default()
}

fn anime_id(profile: &MediaProfile, item: &Item) -> Option<MalId> {
    let TitleKey::Server { server, .. } = &item.key else {
        return None;
    };
    let items = profile.items.read();

    let mal = |item: &ServerItemId| {
        items
            .get(&TitleKey::Server {
                server: server.clone(),
                item: item.clone(),
            })
            .and_then(|item| item.ids.mal)
    };

    item.parent.as_ref().and_then(mal).or_else(|| {
        if item.season.is_none_or(|season| season == 1) {
            item.series.as_ref().and_then(mal)
        } else {
            None
        }
    })
}

async fn fetch_aniskip(
    provider: &AniSkipProvider,
    mal: MalId,
    episode: u32,
    duration: Option<Duration>,
) -> Result<Vec<PlaybackCue>, akaru_metadata::MetadataError> {
    Ok(provider
        .markers(mal, episode)
        .await?
        .into_iter()
        .filter(|marker| {
            marker
                .episode_length
                .zip(duration)
                .is_none_or(|(length, duration)| {
                    let source = Duration::from(length);
                    let tolerance = Duration::from_secs(15).max(duration.mul_f64(0.08));

                    source.is_zero() || source.abs_diff(duration) <= tolerance
                })
        })
        .map(|marker| PlaybackCue {
            kind: match marker.kind {
                MarkerKind::Opening | MarkerKind::MixedOpening => "intro",
                MarkerKind::Ending | MarkerKind::MixedEnding => "credits",
                MarkerKind::Recap => "recap",
            }
            .to_owned(),
            start: marker.start,
            end: marker.end,
        })
        .collect())
}

pub(crate) fn merge_cues(
    server: Vec<PlaybackMarker>,
    aniskip: Vec<PlaybackCue>,
    duration: Option<Duration>,
) -> Vec<PlaybackCue> {
    let duration = duration.map(media_time);
    let bounds = |mut cue: PlaybackCue| {
        if let Some(duration) = duration {
            cue.end = cue.end.min(duration);
        }

        (cue.start < cue.end).then_some(cue)
    };
    let mut cues = server
        .into_iter()
        .filter_map(|marker| {
            let kind = SkipKind::parse(&marker.kind).map_or_else(
                || marker.kind.to_ascii_lowercase(),
                |kind| kind.name().to_owned(),
            );

            bounds(PlaybackCue {
                kind,
                start: media_time(marker.start),
                end: media_time(marker.end),
            })
        })
        .collect::<Vec<_>>();

    for cue in aniskip.into_iter().filter_map(bounds) {
        if !cues.iter().any(|existing| {
            existing.kind == cue.kind && existing.start < cue.end && cue.start < existing.end
        }) {
            cues.push(cue);
        }
    }

    cues.sort_by_key(|cue| (cue.start, cue.end));

    cues
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use akaru_metadata::AniSkipProvider;
    use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
    use akaru_servers::PlaybackMarker;
    use akaru_types::MalId;
    use serde_json::json;

    use super::{fetch_aniskip, merge_cues};
    use crate::{MediaDuration, PlaybackCue, media_tests::replay::Replay, skip_target};

    #[tokio::test]
    async fn aniskip_adds_missing_cues_and_preserves_overlapping_server_markers() {
        let response = json!([{
            "method": "GET",
            "path": "/v2/skip-times/420/1",
            "query": {"episodeLength": "0"},
            "query_contains": {"types": ["op"]},
            "response": {"results": [
                {"skipType": "op", "interval": {"startTime": 12, "endTime": 24}, "episodeLength": 100},
                {"skipType": "recap", "interval": {"startTime": 0, "endTime": 8}, "episodeLength": 100},
                {"skipType": "ed", "interval": {"startTime": 90, "endTime": 105}, "episodeLength": 100},
                {"skipType": "mixed-op", "interval": {"startTime": 35, "endTime": 45}, "episodeLength": 200}
            ]}
        }]);
        let server = Replay::start(&response.to_string());
        let client = ScopedClient::new(ClientProfile {
            address_policy: AddressPolicy::AllowPrivate,
            ..ClientProfile::default()
        })
        .unwrap();
        let endpoint = server.base.join("v2/skip-times/").unwrap();

        let provider = AniSkipProvider::new(client, endpoint.into());
        let duration = Some(Duration::from_secs(100));

        let aniskip = fetch_aniskip(&provider, MalId::new(420), 1, duration)
            .await
            .unwrap();
        let cues = merge_cues(
            vec![PlaybackMarker {
                kind: "Opening".to_owned(),
                start: Duration::from_secs(10),
                end: Duration::from_secs(20),
            }],
            aniskip,
            duration,
        );
        let time = |seconds: u64| MediaDuration::from_millis(seconds * 1000);
        let cue = |kind: &str, start, end| PlaybackCue {
            kind: kind.to_owned(),
            start: time(start),
            end: time(end),
        };

        assert_eq!(
            cues,
            [
                cue("recap", 0, 8),
                cue("intro", 10, 20),
                cue("credits", 90, 100),
            ]
        );
        assert_eq!(skip_target(&cues[1], time(10)), Some(time(20)));
        assert_eq!(skip_target(&cues[1], time(20)), None);

        server.finish();
    }
}

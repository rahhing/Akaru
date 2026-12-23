use crate::model::{
    Availability, MediaDetails, MediaInfo, MediaKind, RequestStatus, RequestSummary,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    Requestable,
    Available,
    Partial,
    Requested,
    Blocklisted,
}

impl Coverage {
    pub fn is_requestable(self) -> bool {
        self == Self::Requestable
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeasonChoice {
    pub number: u32,
    pub name: String,
    pub episode_count: u32,
    pub coverage: Coverage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Available4k,
    Available,
    Seasons { available: u32, total: u32 },
    Partial,
    PendingApproval,
    RequestFailed,
    Processing,
    Requested,
    Requested4k,
    Declined,
}

impl Badge {
    pub fn label(self) -> String {
        match self {
            Self::Available4k => "Available in 4K".to_owned(),
            Self::Available => "Available".to_owned(),
            Self::Seasons { available, total } => format!("{available} of {total} seasons"),
            Self::Partial => "Partly available".to_owned(),
            Self::PendingApproval => "Waiting for approval".to_owned(),
            Self::RequestFailed => "Request failed".to_owned(),
            Self::Processing => "Being added".to_owned(),
            Self::Requested => "Requested".to_owned(),
            Self::Requested4k => "Requested in 4K".to_owned(),
            Self::Declined => "Declined".to_owned(),
        }
    }

    pub fn is_available(self) -> bool {
        matches!(
            self,
            Self::Available4k | Self::Available | Self::Seasons { .. } | Self::Partial
        )
    }
}

pub fn movie_coverage(media: Option<&MediaInfo>, is_4k: bool) -> Coverage {
    let Some(media) = media else {
        return Coverage::Requestable;
    };
    let status = if is_4k { media.status_4k } else { media.status };

    coverage(status, covering(&media.requests, is_4k, None))
}

pub fn season_choices(details: &MediaDetails, is_4k: bool) -> Vec<SeasonChoice> {
    let media = details.summary.media.as_ref();

    details
        .seasons
        .iter()
        .map(|season| {
            let status = media
                .and_then(|media| {
                    media
                        .seasons
                        .iter()
                        .find(|known| known.number == season.number)
                })
                .map_or(Availability::Unknown, |known| {
                    if is_4k { known.status_4k } else { known.status }
                });
            let requests = media.map_or(&[][..], |media| media.requests.as_slice());

            SeasonChoice {
                number: season.number,
                name: season.name.clone(),
                episode_count: season.episode_count,
                coverage: coverage(status, covering(requests, is_4k, Some(season.number))),
            }
        })
        .collect()
}

pub fn badge(
    kind: MediaKind,
    media: Option<&MediaInfo>,
    total_seasons: Option<u32>,
) -> Option<Badge> {
    let media = media?;

    if media.status_4k == Availability::Available {
        return Some(Badge::Available4k);
    }

    if media.status == Availability::Available {
        return Some(Badge::Available);
    }

    if media.status == Availability::Partial {
        let available = media
            .seasons
            .iter()
            .filter(|season| season.number > 0 && season.status == Availability::Available)
            .count() as u32;

        return Some(match (kind, total_seasons) {
            (MediaKind::Show, Some(total)) if available > 0 && total > 0 => {
                Badge::Seasons { available, total }
            }
            _ => Badge::Partial,
        });
    }

    request_badge(media, true).or_else(|| request_badge(media, false))
}

fn request_badge(media: &MediaInfo, is_4k: bool) -> Option<Badge> {
    let requests = media
        .requests
        .iter()
        .filter(|request| request.is_4k == is_4k)
        .collect::<Vec<_>>();
    let status = if is_4k { media.status_4k } else { media.status };
    let has = |wanted: RequestStatus| requests.iter().any(|request| request.status == wanted);

    if has(RequestStatus::Pending) {
        Some(Badge::PendingApproval)
    } else if has(RequestStatus::Failed) && !has(RequestStatus::Approved) {
        Some(Badge::RequestFailed)
    } else if status == Availability::Processing {
        Some(Badge::Processing)
    } else if has(RequestStatus::Approved) || status == Availability::Pending {
        Some(if is_4k {
            Badge::Requested4k
        } else {
            Badge::Requested
        })
    } else if has(RequestStatus::Declined) {
        Some(Badge::Declined)
    } else {
        None
    }
}

struct Covering {
    active: bool,
    only_failed: bool,
}

fn covering(requests: &[RequestSummary], is_4k: bool, season: Option<u32>) -> Covering {
    let matching = requests
        .iter()
        .filter(|request| request.is_4k == is_4k)
        .filter(|request| {
            season.is_none_or(|number| {
                request.seasons.is_empty() || request.seasons.contains(&number)
            })
        })
        .collect::<Vec<_>>();

    Covering {
        active: matching.iter().any(|request| request.status.is_active()),
        only_failed: !matching.is_empty()
            && matching
                .iter()
                .all(|request| request.status == RequestStatus::Failed),
    }
}

fn coverage(status: Availability, requests: Covering) -> Coverage {
    match status {
        Availability::Available => Coverage::Available,
        Availability::Partial => Coverage::Partial,
        Availability::Blocklisted => Coverage::Blocklisted,
        Availability::Pending | Availability::Processing if requests.only_failed => {
            Coverage::Requestable
        }
        Availability::Pending | Availability::Processing => Coverage::Requested,
        Availability::Unknown | Availability::Deleted if requests.active => Coverage::Requested,
        Availability::Unknown | Availability::Deleted => Coverage::Requestable,
    }
}

#[cfg(test)]
mod tests {
    use super::{Badge, Coverage, badge, movie_coverage, season_choices};
    use crate::model::{
        Availability, MediaDetails, MediaInfo, MediaKind, MediaSummary, RequestStatus,
        RequestSummary, SeasonDetails, SeasonStatus,
    };

    fn info(
        status: Availability,
        seasons: &[(u32, Availability)],
        requests: Vec<RequestSummary>,
    ) -> MediaInfo {
        MediaInfo {
            status,
            status_4k: Availability::Unknown,
            seasons: seasons
                .iter()
                .map(|&(number, status)| SeasonStatus {
                    number,
                    status,
                    status_4k: Availability::Unknown,
                })
                .collect(),
            requests,
        }
    }

    fn request(status: RequestStatus, seasons: &[u32]) -> RequestSummary {
        RequestSummary {
            id: 1,
            status,
            is_4k: false,
            seasons: seasons.to_vec(),
        }
    }

    fn show(media: MediaInfo, seasons: u32) -> MediaDetails {
        MediaDetails {
            summary: MediaSummary {
                kind: MediaKind::Show,
                tmdb_id: 1,
                title: "Show".into(),
                year: None,
                overview: String::new(),
                poster_path: None,
                backdrop_path: None,
                vote_average: 0.0,
                media: Some(media),
            },
            tagline: None,
            genres: Vec::new(),
            seasons: (1..=seasons)
                .map(|number| SeasonDetails {
                    number,
                    name: format!("Season {number}"),
                    episode_count: 10,
                })
                .collect(),
            anime: false,
        }
    }

    #[test]
    fn seasons_on_the_server_or_requested_cannot_be_requested_again() {
        let media = info(
            Availability::Partial,
            &[(1, Availability::Available), (2, Availability::Processing)],
            vec![
                request(RequestStatus::Approved, &[2]),
                request(RequestStatus::Pending, &[3]),
            ],
        );
        let choices = season_choices(&show(media, 4), false);

        assert_eq!(
            choices
                .iter()
                .map(|choice| choice.coverage)
                .collect::<Vec<_>>(),
            [
                Coverage::Available,
                Coverage::Requested,
                Coverage::Requested,
                Coverage::Requestable
            ]
        );
    }

    #[test]
    fn a_season_whose_only_request_failed_can_be_requested_again() {
        let media = info(
            Availability::Processing,
            &[(1, Availability::Processing)],
            vec![request(RequestStatus::Failed, &[1])],
        );

        assert_eq!(
            season_choices(&show(media, 1), false)[0].coverage,
            Coverage::Requestable
        );
    }

    #[test]
    fn a_movie_without_media_info_is_requestable_and_a_blocklisted_one_is_not() {
        let blocklisted = info(Availability::Blocklisted, &[], Vec::new());

        assert_eq!(movie_coverage(None, false), Coverage::Requestable);
        assert_eq!(
            movie_coverage(Some(&blocklisted), false),
            Coverage::Blocklisted
        );
    }

    #[test]
    fn badges_prefer_availability_then_the_request_state() {
        let partial = info(
            Availability::Partial,
            &[(1, Availability::Available), (2, Availability::Unknown)],
            Vec::new(),
        );
        let pending = info(
            Availability::Unknown,
            &[],
            vec![request(RequestStatus::Pending, &[])],
        );
        let approved = info(
            Availability::Pending,
            &[],
            vec![request(RequestStatus::Approved, &[])],
        );

        assert_eq!(
            badge(MediaKind::Show, Some(&partial), Some(2)),
            Some(Badge::Seasons {
                available: 1,
                total: 2
            })
        );
        assert_eq!(
            badge(MediaKind::Movie, Some(&pending), None),
            Some(Badge::PendingApproval)
        );
        assert_eq!(
            badge(MediaKind::Movie, Some(&approved), None),
            Some(Badge::Requested)
        );
        assert_eq!(badge(MediaKind::Movie, None, None), None);
    }
}

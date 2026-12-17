//! Release metadata and deterministic local ordering. No provider calls are needed to
//! reorder results, and displayed row indices always map back to the original release.
use std::cmp::Ordering;

use akaru_ext_seanime::types::AnimeTorrent;
use akaru_parse::habari::Metadata;
use time::{
    OffsetDateTime,
    format_description::well_known::{Rfc2822, Rfc3339},
};

use super::{StreamingEpisode, StreamingError, StreamingProvider, TorrentQuery, TorrentRelease};

#[derive(Clone, Debug, Default, PartialEq, Eq, Copy)]
pub enum TorrentSort {
    #[default]
    Recommended,
    Seeders,
    Size,
    Date,
    Resolution,
}

pub struct TorrentSearch {
    pub releases: Vec<TorrentRelease>,
    /// Unavailable providers and those that only completed part of the search.
    pub failed_providers: Vec<String>,
    pub searched: usize,
}

impl TorrentSearch {
    pub fn notice(&self) -> String {
        match (self.releases.is_empty(), self.failed_providers.len()) {
            (false, 0) => String::new(),
            (true, 0) => "No matching releases. Try a different title or fewer filters.".into(),
            (true, _) => "No matches so far. Some searches failed. Try again.".into(),
            (false, 1) if self.searched == 1 => {
                "Only part of this search finished. Try again.".into()
            }
            (false, failed) => format!(
                "{failed} of {} providers returned incomplete results.",
                self.searched
            ),
        }
    }
}

impl TorrentQuery {
    /// Canonicalize explicit provider sets for both cache identity and request scope.
    /// Disabling an extension must never widen a search to unrelated extensions.
    pub(super) fn select_providers(
        &mut self,
        available: &mut Vec<StreamingProvider>,
    ) -> Result<Vec<String>, StreamingError> {
        if available.is_empty() {
            return Err(StreamingError::NoTorrentProviders);
        }
        self.query = self.query.trim().to_owned();
        self.release_group = self.release_group.trim().to_owned();
        self.resolution = self.resolution.trim().to_owned();
        if self.resolution.eq_ignore_ascii_case("any") {
            self.resolution.clear();
        }
        if self.title_wide {
            self.smart_search = false;
        }
        let Some(primary) = self.provider.as_ref() else {
            self.additional_providers.clear();
            return Ok(Vec::new());
        };
        self.additional_providers
            .retain(|id| id != primary && !id.is_empty());
        self.additional_providers.sort_unstable();
        self.additional_providers.dedup();
        available.retain(|provider| {
            provider.id == *primary
                || self
                    .additional_providers
                    .binary_search(&provider.id)
                    .is_ok()
        });
        if available.is_empty() {
            return Err(StreamingError::ProviderUnavailable);
        }
        Ok(std::iter::once(primary)
            .chain(&self.additional_providers)
            .filter(|id| !available.iter().any(|provider| provider.id == **id))
            .cloned()
            .collect())
    }
}

impl TorrentRelease {
    pub fn sorted_indices(releases: &[Self], sort: TorrentSort, ascending: bool) -> Vec<usize> {
        let mut order: Vec<_> = (0..releases.len()).collect();
        if sort == TorrentSort::Recommended {
            return order;
        }
        order.sort_by(|&left, &right| {
            let key = |release: &Self| match sort {
                TorrentSort::Recommended => None,
                TorrentSort::Seeders => u64::try_from(release.seeders).ok(),
                TorrentSort::Size => release.size_bytes,
                TorrentSort::Date => release.published_at.and_then(|ts| u64::try_from(ts).ok()),
                TorrentSort::Resolution => {
                    (release.resolution_height != 0).then_some(u64::from(release.resolution_height))
                }
            };
            // Unknown values are last in both directions. Equal keys retain recommendation order.
            match (key(&releases[left]), key(&releases[right])) {
                (Some(a), Some(b)) if ascending => a.cmp(&b),
                (Some(a), Some(b)) => b.cmp(&a),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            }
        });
        order
    }

    pub(super) fn identity(&self) -> (String, String) {
        let row = &self.torrent;
        let hash = row.info_hash.trim();
        let id = if hash.len() == 40 && hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            hash.to_ascii_lowercase()
        } else if let Some(hash) = super::magnet_hash(row.magnet_link.trim()) {
            hash.as_str().to_owned()
        } else {
            [&row.magnet_link, &row.download_url, &row.link, &self.name]
                .into_iter()
                .map(|s| s.trim())
                .find(|s| !s.is_empty())
                .unwrap_or_default()
                .to_owned()
        };
        (self.provider.id.clone(), id)
    }

    /// Avoid contacting a swarm or starting a transfer just to identify a batch.
    /// A debrid candidate still requires a provider cache check at resolution time.
    pub fn automatic_candidate(&self, episode: &StreamingEpisode, debrid: bool) -> bool {
        !self.batch
            && (debrid || self.seeders > 0)
            && self.episode.map_or(
                episode.media.format.eq_ignore_ascii_case("MOVIE"),
                |number| number == episode.number,
            )
    }

    pub fn check_episode(&self, episode: u32) -> Result<(), StreamingError> {
        if !self.batch && self.episode.is_some_and(|number| number != episode) {
            return Err(StreamingError::EpisodeMismatch);
        }
        Ok(())
    }
}

/// Keep a bounded set of small successful pages. Large result sets stay fully
/// browsable but are not retained, and an empty result can be retried immediately.
pub(super) fn cacheable(rows: &[TorrentRelease]) -> bool {
    const PAGE_BUDGET: usize = 512 * 1024;
    let mut bytes = std::mem::size_of_val(rows);
    if rows.is_empty() || bytes > PAGE_BUDGET {
        return false;
    }
    for row in rows {
        let raw = &row.torrent;
        bytes += std::mem::size_of::<AnimeTorrent>()
            + [
                &row.provider.id,
                &row.provider.name,
                &row.name,
                &row.resolution,
                &row.release_group,
                &row.size,
                &row.date,
                &row.codec,
                &row.audio,
                &row.subtitles,
                &raw.provider,
                &raw.name,
                &raw.resolution,
                &raw.release_group,
                &raw.date,
                &raw.formatted_size,
                &raw.link,
                &raw.download_url,
                &raw.magnet_link,
                &raw.info_hash,
            ]
            .into_iter()
            .map(String::capacity)
            .sum::<usize>();
        if bytes > PAGE_BUDGET {
            return false;
        }
    }
    true
}

pub(super) fn first_label(field: &str, fallback: String) -> String {
    let field = field.trim();
    if field.is_empty() || field.eq_ignore_ascii_case("unknown") || field == "?" {
        fallback
    } else {
        field.to_owned()
    }
}

pub(super) fn resolution_height(value: &str) -> u32 {
    let value = value.trim();
    let height = value.rsplit(['x', 'X', '×']).next().unwrap_or(value).trim();
    match height {
        "2K" | "2k" => 1440,
        "8K" | "8k" => 4320,
        _ => crate::streaming::resolution(height.trim_end_matches(['i', 'I'])),
    }
}

pub(super) fn release_badges(parsed: &Metadata) -> (String, String, String) {
    let mut codec = "";
    let mut audio = "";
    let mut subtitles = "";
    for label in parsed
        .video_term
        .iter()
        .chain(&parsed.audio_term)
        .chain(&parsed.subtitles)
    {
        let compact = label.replace([' ', '-', '_', '.'], "").to_ascii_uppercase();
        match compact.as_str() {
            "H265" | "X265" | "HEVC" | "HEVC2" => codec = "HEVC",
            "H264" | "X264" | "AVC" => codec = "AVC",
            "XVID" => codec = "Xvid",
            "AV1" => codec = "AV1",
            "VP9" => codec = "VP9",
            "DIVX" => codec = "DivX",
            "DUALAUDIO" => audio = "Dual audio",
            "MULTIAUDIO" => audio = "Multi audio",
            "DUB" | "DUBBED" if audio.is_empty() => audio = "Dubbed",
            "MULTISUB" | "MULTISUBS" | "MULTIPLESUBTITLE" | "MULTIPLESUBTITLES" => {
                subtitles = "Multi subs"
            }
            "HARDSUB" | "HARDSUBS" | "SOFTSUB" | "SOFTSUBS" | "SUB" | "SUBBED" | "SUBTITLED"
                if subtitles.is_empty() =>
            {
                subtitles = "Subtitles"
            }
            _ => {}
        }
    }
    (codec.into(), audio.into(), subtitles.into())
}

fn formatted_bytes(label: &str) -> Option<u64> {
    let split = label.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let (number, unit) = label.split_at(split);
    let scale = match unit.trim().to_ascii_uppercase().as_str() {
        "B" => 1,
        "KB" => 1_000,
        "MB" => 1_000_000,
        "GB" => 1_000_000_000,
        "TB" => 1_000_000_000_000,
        "KIB" => 1_u64 << 10,
        "MIB" => 1_u64 << 20,
        "GIB" => 1_u64 << 30,
        "TIB" => 1_u64 << 40,
        _ => return None,
    };
    let bytes = number.parse::<f64>().ok()? * scale as f64;
    (bytes >= 1.0 && bytes < u64::MAX as f64).then(|| bytes.round() as u64)
}

pub(super) fn release_size(torrent: &AnimeTorrent) -> (String, Option<u64>) {
    let label = torrent.formatted_size.trim();
    let from_label = formatted_bytes(label);
    let bytes = u64::try_from(torrent.size)
        .ok()
        .filter(|n| *n > 0)
        .or(from_label);
    let Some(size) = bytes else {
        return (String::new(), None);
    };
    let label = if from_label.is_some() {
        label.to_owned()
    } else if size >= 1 << 30 {
        format!("{:.1} GiB", size as f64 / (1_u64 << 30) as f64)
    } else if size >= 1 << 20 {
        format!("{:.1} MiB", size as f64 / (1_u64 << 20) as f64)
    } else if size >= 1 << 10 {
        format!("{:.1} KiB", size as f64 / 1024.0)
    } else {
        format!("{size} B")
    };
    (label, Some(size))
}

pub(super) fn release_date(date: &str) -> (String, Option<i64>) {
    let date = date.trim();
    if date.is_empty() {
        return (String::new(), None);
    }
    let timestamp = match date.len() {
        10 | 13 if date.bytes().all(|b| b.is_ascii_digit()) => date[..10]
            .parse::<i64>()
            .ok()
            .filter(|n| *n > 0)
            .and_then(|seconds| OffsetDateTime::from_unix_timestamp(seconds).ok()),
        10 => OffsetDateTime::parse(&format!("{date}T00:00:00Z"), &Rfc3339).ok(),
        16 | 19 if matches!(date.as_bytes()[10], b' ' | b'T') => {
            let suffix = if date.len() == 16 { ":00Z" } else { "Z" };
            OffsetDateTime::parse(&format!("{}{suffix}", date.replace(' ', "T")), &Rfc3339).ok()
        }
        _ => OffsetDateTime::parse(date, &Rfc3339)
            .or_else(|_| OffsetDateTime::parse(date, &Rfc2822))
            .ok(),
    };
    match timestamp {
        Some(instant) => (instant.date().to_string(), Some(instant.unix_timestamp())),
        None => (date.to_owned(), None),
    }
}

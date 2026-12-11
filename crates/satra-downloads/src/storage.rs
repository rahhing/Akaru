use std::{
    env, fs,
    path::{Component, Path, PathBuf},
};

use md5::{Digest, Md5};
use rustix::fs::statvfs;

use crate::{
    error::StorageError,
    model::{BestSourceCandidate, SourcePreferenceTier},
};

const MAX_COMPONENT_LEN: usize = 120;

const WINDOWS_RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

pub fn default_downloads_root() -> Result<PathBuf, StorageError> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let base = absolute("XDG_DATA_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/share")))
        .ok_or(StorageError::DataDirectoryUnavailable)?;

    Ok(base.join("satra").join("downloads"))
}

pub fn download_tag(global_key: &str) -> String {
    let digest = Md5::digest(global_key.as_bytes());
    let [a, b, c, d, ..] = &digest[..] else {
        unreachable!()
    };

    format!("{a:02x}{b:02x}{c:02x}{d:02x}")
}

pub fn sanitize_component(raw: &str, max_len: usize) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    let mut last_space = false;

    for ch in raw.chars() {
        let mapped = if ch.is_control()
            || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        {
            '_'
        } else {
            ch
        };

        if mapped.is_whitespace() {
            if !last_space {
                cleaned.push(' ');
                last_space = true;
            }
        } else {
            cleaned.push(mapped);
            last_space = false;
        }
    }

    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    let mut out = if trimmed.is_empty() {
        "item".to_owned()
    } else {
        trimmed.to_owned()
    };

    let stem = out.split('.').next().unwrap_or(&out);

    if WINDOWS_RESERVED
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
    {
        out.insert(0, '_');
    }

    truncate_chars(&out, max_len.max(8))
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_owned();
    }

    value
        .chars()
        .take(max_chars)
        .collect::<String>()
        .trim_end_matches(['.', ' '])
        .to_owned()
}

pub fn normalize_extension(ext: &str) -> String {
    let trimmed = ext.trim().trim_start_matches('.');
    let clean: String = trimmed
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .take(10)
        .collect();

    if clean.is_empty() {
        "bin".to_owned()
    } else {
        clean.to_ascii_lowercase()
    }
}

pub fn extension_from_url(url: &str, fallback: &str) -> String {
    let candidate = url
        .split(['?', '#'])
        .next()
        .and_then(|path| path.rsplit('/').next())
        .and_then(|name| name.rsplit_once('.').map(|(_, ext)| ext));

    match candidate {
        Some(ext) if !ext.is_empty() && ext.len() <= 8 => normalize_extension(ext),
        _ => normalize_extension(fallback),
    }
}

pub fn movie_relative_path(
    library: Option<&str>,
    title: &str,
    year: Option<u32>,
    tag: &str,
    ext: &str,
) -> String {
    let lib_dir = library.map_or_else(|| "Movies".to_owned(), |name| sanitize_component(name, 48));
    let title_part = match year {
        Some(year) => format!("{title} ({year})"),
        None => title.to_owned(),
    };
    let clean_title = sanitize_component(&title_part, MAX_COMPONENT_LEN - 12);
    let folder = format!("{clean_title} [{tag}]");
    let ext = normalize_extension(ext);
    let file = format!("{clean_title} [{tag}].{ext}");

    format!("{lib_dir}/{folder}/{file}")
}

pub fn episode_relative_path(
    library: Option<&str>,
    series: &str,
    season: Option<u32>,
    episode: Option<u32>,
    tag: &str,
    ext: &str,
) -> String {
    let lib_dir = library.map_or_else(|| "Shows".to_owned(), |name| sanitize_component(name, 48));
    let clean_series = sanitize_component(series, MAX_COMPONENT_LEN - 28);
    let season_dir = match season {
        Some(0) => "Specials".to_owned(),
        Some(num) => format!("Season {num:02}"),
        None => "Season 01".to_owned(),
    };
    let code = match (season, episode) {
        (Some(s), Some(e)) => format!("S{s:02}E{e:02}"),
        (None, Some(e)) => format!("E{e:02}"),
        (Some(s), None) => format!("S{s:02}"),
        (None, None) => "Item".to_owned(),
    };
    let ext = normalize_extension(ext);
    let file = format!("{clean_series} {code} [{tag}].{ext}");

    format!("{lib_dir}/{clean_series}/{season_dir}/{file}")
}

pub fn part_relative_path(primary: &str, part_index: usize, tag: &str, ext: &str) -> String {
    let ext = normalize_extension(ext);
    let (dir, filename) = match primary.rsplit_once('/') {
        Some((dir, file)) => (Some(dir), file),
        None => (None, primary),
    };
    let stem = filename.rsplit_once('.').map_or(filename, |(stem, _)| stem);
    let tag_suffix = format!(" [{tag}]");

    let base_stem = stem.strip_suffix(&tag_suffix).unwrap_or(stem);
    let clean_base = sanitize_component(base_stem, MAX_COMPONENT_LEN - 24);
    let part_num = part_index + 1;
    let file = format!("{clean_base} Part {part_num} [{tag}].{ext}");

    match dir {
        Some(dir) => format!("{dir}/{file}"),
        None => file,
    }
}

pub fn file_set_relative_dir(category: &str, title: &str, unit: &str, tag: &str) -> String {
    let clean_cat = sanitize_component(category, 32);
    let clean_title = sanitize_component(title, MAX_COMPONENT_LEN - 16);
    let clean_unit = sanitize_component(unit, MAX_COMPONENT_LEN - 16);

    format!("{clean_cat}/{clean_title}/{clean_unit} [{tag}]")
}

pub fn sidecar_relative_path(media_relative_path: &str, suffix: &str, ext: &str) -> String {
    let ext = normalize_extension(ext);
    let clean_suffix = sanitize_component(suffix, 48);

    match media_relative_path.rsplit_once('.') {
        Some((stem, _)) => format!("{stem}.{clean_suffix}.{ext}"),
        None => format!("{media_relative_path}.{clean_suffix}.{ext}"),
    }
}

pub fn media_folder_attachment_path(media_relative_path: &str, name: &str, ext: &str) -> String {
    let ext = normalize_extension(ext);
    let clean_name = sanitize_component(name, 48);

    match media_relative_path.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{clean_name}.{ext}"),
        None => format!("{clean_name}.{ext}"),
    }
}

pub fn resolve_relative(root: &Path, relative: &str) -> Result<PathBuf, StorageError> {
    if relative.is_empty() || relative.contains('\\') {
        return Err(StorageError::PathEscape {
            path: PathBuf::from(relative),
        });
    }

    let candidate = Path::new(relative);

    if candidate.is_absolute() {
        return Err(StorageError::AbsolutePath {
            path: candidate.to_path_buf(),
        });
    }

    let mut out = root.to_path_buf();

    for component in candidate.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(StorageError::PathEscape {
                    path: candidate.to_path_buf(),
                });
            }
        }
    }

    Ok(out)
}

pub fn part_temp_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().map_or_else(
        || "download".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );

    name.push_str(".part");

    target.with_file_name(name)
}

pub fn hls_state_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().map_or_else(
        || "download".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );

    name.push_str(".hls.json");

    target.with_file_name(name)
}

pub fn prune_empty_parents(path: &Path, root: &Path) {
    let mut current = path.parent();

    while let Some(dir) = current {
        if dir == root || !dir.starts_with(root) {
            break;
        }

        if fs::remove_dir(dir).is_err() {
            break;
        }

        current = dir.parent();
    }
}

pub trait DiskSpaceProbe: Send + Sync {
    fn available_bytes(&self, path: &Path) -> Result<u64, StorageError>;
}

pub struct StatvfsProbe;

impl DiskSpaceProbe for StatvfsProbe {
    fn available_bytes(&self, path: &Path) -> Result<u64, StorageError> {
        let mut probe_path = path.to_path_buf();

        while !probe_path.exists() {
            if let Some(parent) = probe_path.parent() {
                probe_path = parent.to_path_buf();
            } else {
                break;
            }
        }

        let stat = statvfs(&probe_path).map_err(|err| StorageError::Io {
            path: probe_path,
            source: err.into(),
        })?;

        Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
    }
}

pub fn rank_candidates<T>(
    candidates: &mut [BestSourceCandidate<T>],
    preference: &[SourcePreferenceTier],
) {
    candidates.sort_by(|left, right| {
        let left_tier = tier_rank(SourcePreferenceTier::of(&left.source), preference);
        let right_tier = tier_rank(SourcePreferenceTier::of(&right.source), preference);

        left_tier
            .cmp(&right_tier)
            .then_with(|| right.is_lan.cmp(&left.is_lan))
            .then_with(|| right.quality_score.cmp(&left.quality_score))
    });
}

pub fn pick_best_candidate<T>(
    mut candidates: Vec<BestSourceCandidate<T>>,
    preference: &[SourcePreferenceTier],
) -> Option<BestSourceCandidate<T>> {
    rank_candidates(&mut candidates, preference);
    candidates.into_iter().next()
}

fn tier_rank(tier: SourcePreferenceTier, preference: &[SourcePreferenceTier]) -> usize {
    preference
        .iter()
        .position(|item| *item == tier)
        .unwrap_or(preference.len())
}

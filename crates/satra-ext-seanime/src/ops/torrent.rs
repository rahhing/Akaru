use sha1::{Digest, Sha1};
use sha2::Sha256;

use super::bencode::{self, BencodeError, Node};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TorrentError {
    #[error("torrent data is not valid bencode")]
    Bencode(#[from] BencodeError),
    #[error("torrent has no info dictionary")]
    MissingInfo,
    #[error("torrent info is neither a v1 nor a v2 torrent")]
    UnknownVersion,
}

pub fn magnet_link(data: &[u8]) -> Result<String, TorrentError> {
    let root = bencode::parse(data)?;
    let info = root.get(b"info").ok_or(TorrentError::MissingInfo)?;

    if info.get(b"name").is_none()
        && info.get(b"pieces").is_none()
        && info.get(b"meta version").is_none()
    {
        return Err(TorrentError::MissingInfo);
    }

    let info_bytes = &data[info.span.clone()];

    let mut exact_topics = Vec::new();

    if has_v1(info) {
        exact_topics.push(format!(
            "xt=urn:btih:{}",
            hex::encode(Sha1::digest(info_bytes))
        ));
    }
    if has_v2(info) {
        exact_topics.push(format!(
            "xt=urn:btmh:1220{}",
            hex::encode(Sha256::digest(info_bytes))
        ));
    }
    if exact_topics.is_empty() {
        return Err(TorrentError::UnknownVersion);
    }

    let mut parameters: Vec<(&str, String)> = Vec::new();

    if let Some(name) = best_name(info).filter(|name| !name.is_empty()) {
        parameters.push(("dn", name));
    }
    parameters.extend(trackers(&root).into_iter().map(|tracker| ("tr", tracker)));
    parameters.sort_by(|left, right| left.0.cmp(right.0));

    let mut query = exact_topics.join("&");

    for (key, value) in parameters {
        query.push('&');
        query.push_str(key);
        query.push('=');
        query.push_str(&query_escape(&value));
    }
    Ok(format!("magnet:?{query}"))
}

fn meta_version(info: &Node<'_>) -> i64 {
    info.get(b"meta version")
        .and_then(Node::as_integer)
        .unwrap_or(0)
}

fn has_v1(info: &Node<'_>) -> bool {
    matches!(meta_version(info), 0 | 1)
        || info.get(b"files").is_some()
        || info.get(b"length").and_then(Node::as_integer).unwrap_or(0) != 0
        || info
            .get(b"pieces")
            .and_then(Node::as_bytes)
            .is_some_and(|pieces| !pieces.is_empty())
}

fn has_v2(info: &Node<'_>) -> bool {
    meta_version(info) == 2
}

fn best_name(info: &Node<'_>) -> Option<String> {
    info.get(b"name.utf-8")
        .and_then(Node::as_text)
        .filter(|name| !name.is_empty())
        .or_else(|| info.get(b"name").and_then(Node::as_text))
}

fn trackers(root: &Node<'_>) -> Vec<String> {
    let tiers: Vec<Vec<String>> = root
        .get(b"announce-list")
        .and_then(Node::as_list)
        .map(|tiers| {
            tiers
                .iter()
                .map(|tier| {
                    tier.as_list()
                        .unwrap_or_default()
                        .iter()
                        .filter_map(Node::as_text)
                        .collect()
                })
                .collect()
        })
        .unwrap_or_default();

    let announce_list_overrides = tiers.iter().any(|tier| !tier.is_empty());
    let ordered: Vec<String> = if announce_list_overrides {
        tiers.into_iter().flatten().collect()
    } else {
        root.get(b"announce")
            .and_then(Node::as_text)
            .filter(|announce| !announce.is_empty())
            .into_iter()
            .collect()
    };

    let mut distinct = Vec::with_capacity(ordered.len());

    for tracker in ordered {
        if !distinct.contains(&tracker) {
            distinct.push(tracker);
        }
    }
    distinct
}

fn query_escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());

    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                escaped.push(char::from(byte));
            }
            b' ' => escaped.push('+'),
            other => escaped.push_str(&format!("%{other:02X}")),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use sha1::{Digest, Sha1};

    use super::{TorrentError, magnet_link, query_escape};

    fn text(value: &str) -> String {
        format!("{}:{value}", value.len())
    }

    fn single_file_torrent() -> (Vec<u8>, Vec<u8>) {
        let first = "udp://a.example:80";
        let second = "udp://b.example:80";

        let info = format!(
            "d{}i12e{}{}{}i16384e{}{}e",
            text("length"),
            text("name"),
            text("Show 01.mk"),
            text("piece length"),
            text("pieces"),
            text(&"a".repeat(20))
        );
        let torrent = format!(
            "d{}{}{}ll{}el{}{}ee{}{}e",
            text("announce"),
            text(first),
            text("announce-list"),
            text(first),
            text(second),
            text(first),
            text("info"),
            info
        );
        (torrent.into_bytes(), info.into_bytes())
    }

    #[test]
    fn magnet_matches_anacrolix_layout() {
        let (torrent, info) = single_file_torrent();
        let hash = hex::encode(Sha1::digest(&info));

        let magnet = magnet_link(&torrent).unwrap();

        assert_eq!(
            magnet,
            format!(
                "magnet:?xt=urn:btih:{hash}&dn=Show+01.mk&tr=udp%3A%2F%2Fa.example%3A80&tr=udp%3A%2F%2Fb.example%3A80"
            )
        );
    }

    #[test]
    fn garbage_is_rejected() {
        assert!(matches!(
            magnet_link(b"not a torrent"),
            Err(TorrentError::Bencode(_))
        ));
        assert_eq!(magnet_link(b"d3:fooi1ee"), Err(TorrentError::MissingInfo));
    }

    #[test]
    fn escaping_follows_go_query_escape() {
        assert_eq!(query_escape("a b/c?d=é"), "a+b%2Fc%3Fd%3D%C3%A9");
    }
}

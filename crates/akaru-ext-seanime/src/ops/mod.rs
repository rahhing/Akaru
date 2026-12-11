mod bencode;
mod torrent;

use std::{collections::BTreeMap, sync::Arc};

use akaru_ext_runtime::{JsonOp, JsonOpError, JsonOps};
use akaru_parse::{Namespace, call_js};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
pub use torrent::{TorrentError, magnet_link};

pub const SCANNER_UTILS_FUNCTIONS: [&str; 13] = [
    "normalizeTitle",
    "extractPartNumber",
    "extractSeasonNumber",
    "extractYear",
    "compareTitles",
    "findBestMatch",
    "getSignificantTokens",
    "buildSearchQuery",
    "buildAdvancedQuery",
    "sanitizeQuery",
    "buildSeasonQuery",
    "buildPartQuery",
    "buildSmartSearchTitles",
];

#[derive(Debug, thiserror::Error)]
enum OpInputError {
    #[error("torrent data must be passed as a base64 string")]
    TorrentDataNotText,
    #[error("torrent data is not valid base64")]
    TorrentDataNotBase64(#[source] base64::DecodeError),
}

pub fn seanime_ops() -> JsonOps {
    let mut ops: BTreeMap<String, JsonOp> = BTreeMap::new();

    ops.insert(
        "habari.parse".to_owned(),
        Arc::new(|args: &[Value]| {
            call_js(Namespace::Habari, "parse", args)
                .map_err(|error| Box::new(error) as JsonOpError)
        }),
    );

    for function in SCANNER_UTILS_FUNCTIONS {
        ops.insert(
            format!("scannerUtils.{function}"),
            Arc::new(move |args: &[Value]| {
                call_js(Namespace::ScannerUtils, function, args)
                    .map_err(|error| Box::new(error) as JsonOpError)
            }),
        );
    }

    ops.insert("torrent.magnet".to_owned(), Arc::new(torrent_magnet_op));

    JsonOps::new(ops)
}

fn torrent_magnet_op(args: &[Value]) -> Result<Value, JsonOpError> {
    let encoded = args
        .first()
        .and_then(Value::as_str)
        .ok_or(OpInputError::TorrentDataNotText)?;
    let data = STANDARD
        .decode(encoded)
        .map_err(OpInputError::TorrentDataNotBase64)?;

    Ok(Value::String(magnet_link(&data).unwrap_or_default()))
}

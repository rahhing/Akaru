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
    #[error("expected a relative asset path")]
    InvalidAssetPath,
    #[error("this extension has no bundled assets")]
    NoAssets,
    #[error("the asset is not UTF-8")]
    AssetEncoding(#[source] std::string::FromUtf8Error),
    #[error("torrent data must be passed as a base64 string")]
    TorrentDataNotText,
    #[error("torrent data is not valid base64")]
    TorrentDataNotBase64(#[source] base64::DecodeError),
}

pub trait AssetStore: std::fmt::Debug + Send + Sync {
    fn read(&self, path: &str) -> Result<Vec<u8>, JsonOpError>;
}

pub fn valid_asset_path(path: &str) -> bool {
    path.len() <= 1024
        && !path.contains([':', '\\'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

pub fn seanime_ops() -> JsonOps {
    provider_ops(None)
}

pub(crate) fn provider_ops(assets: Option<Arc<dyn AssetStore>>) -> JsonOps {
    let mut ops: BTreeMap<String, JsonOp> = BTreeMap::new();

    ops.insert(
        "assets.readText".to_owned(),
        Arc::new(move |args| {
            let path = args
                .first()
                .and_then(Value::as_str)
                .filter(|path| valid_asset_path(path))
                .ok_or(OpInputError::InvalidAssetPath)?;
            let bytes = assets.as_ref().ok_or(OpInputError::NoAssets)?.read(path)?;

            Ok(Value::String(
                String::from_utf8(bytes).map_err(OpInputError::AssetEncoding)?,
            ))
        }),
    );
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

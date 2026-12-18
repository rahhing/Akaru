mod analysis;
mod compat;
mod lenient;
mod manifest;
mod ops;
mod provider;
mod source;
pub mod types;

pub use analysis::{Analysis, AnalysisError, analyze};
pub use compat::{CompatLevel, Finding, classify};
pub use manifest::{
    ConfigField, ConfigFieldKind, ExtensionKind, Language, MarketplaceEntry, MarketplaceError,
    NovelKind, SeanimeManifest, UserConfig, parse_marketplace,
};
pub use ops::{
    AssetStore, SCANNER_UTILS_FUNCTIONS, TorrentError, magnet_link, seanime_ops, valid_asset_path,
};
pub use provider::{
    LoadError, ProviderError, ProviderProbe, SEANIME_COMPAT_VERSION, SEANIME_USER_AGENT,
    SeanimeProvider, SeanimeProviderSpec, seanime_network_profile,
};
pub use source::{SourceError, prepare_source, substitute_placeholders, transpile};

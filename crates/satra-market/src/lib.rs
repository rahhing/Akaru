mod document;
mod index;
mod manifest;
mod permissions;
mod signature;
mod version;

pub use document::{DocumentError, RepositoryDocument};
pub use index::{
    CompatSummary, ConfigEntry, ConfigKind, ConfigOption, INDEX_FORMAT, IndexEntry, IndexError,
    LiveCheck, LiveOutcome, LiveRequest, MarketIndex, Permissions, UpstreamReference,
    UpstreamStatus, Verification,
};
pub use manifest::{
    CompatProvenance, IntegrityPin, NetworkPermission, PermissionSet, SATRA_EXTENSION_API,
    SatraManifest, SeanimeProvenance, SeanimeProvenanceMode, satra_id_for_seanime,
};
pub use permissions::{
    ExtensionTrust, PayloadIntegrityError, PermissionDiff, sha256_hex, verify_payload,
};
pub use signature::{SignatureError, TrustedKey, verify_signed};
pub use version::{ExtensionVersion, VersionError, is_upgrade};

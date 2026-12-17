mod document;
mod index;
mod manifest;
mod permissions;
mod signature;
mod version;

pub use document::{DocumentError, MarketplacePointer, RepositoryDocument};
pub use index::{
    CompatSummary, ConfigEntry, ConfigKind, ConfigOption, INDEX_FORMAT, IndexEntry, IndexError,
    LiveCheck, LiveOutcome, LiveRequest, MarketIndex, Permissions, UpstreamReference,
    UpstreamStatus, Verification,
};
pub use manifest::{
    AKARU_EXTENSION_API, AkaruManifest, CompatProvenance, IntegrityPin, NetworkPermission,
    PermissionSet, SeanimeProvenance, SeanimeProvenanceMode, akaru_id_for_seanime,
};
pub use permissions::{
    ExtensionTrust, PayloadIntegrityError, PermissionDiff, sha256_hex, valid_payload_pin,
    verify_payload,
};
pub use signature::{SignatureError, TrustedKey, verify_signed};
pub use version::{ExtensionVersion, VersionError, is_upgrade};

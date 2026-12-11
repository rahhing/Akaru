mod import;
mod profile_settings;
mod schema;
mod settings;
mod validate;

pub use crate::{
    import::{
        Count, ImportError, ImportReport, Section, import, import_in, read_imported,
        read_imported_in,
    },
    profile_settings::{SettingsTransferError, export_profile_settings, import_profile_settings},
    schema::*,
    validate::download_tag,
};

impl Bundle {
    pub fn from_json(bytes: &[u8]) -> Result<Self, ImportError> {
        #[derive(serde::Deserialize)]
        struct Header {
            #[serde(rename = "formatVersion")]
            version: u16,
        }

        let header: Header = serde_json::from_slice(bytes).map_err(ImportError::Decode)?;

        if header.version != FORMAT_VERSION {
            return Err(ImportError::Version(header.version));
        }

        serde_json::from_slice(bytes).map_err(ImportError::Decode)
    }
}

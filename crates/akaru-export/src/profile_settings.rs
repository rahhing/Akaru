use serde::{Deserialize, Serialize, de::DeserializeOwned};

const FORMAT: &str = "akaru-profile-settings";
const VERSION: u16 = 1;

#[derive(Debug, thiserror::Error)]
pub enum SettingsTransferError {
    #[error("could not encode the profile settings")]
    Encode(#[source] serde_json::Error),
    #[error("could not read the profile settings")]
    Decode(#[source] serde_json::Error),
    #[error("this file is not a Akaru profile settings backup")]
    Format,
    #[error("profile settings backup version {0} is unsupported")]
    Version(u16),
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsDocument<T> {
    format: String,
    format_version: u16,
    settings: T,
}

pub fn export_profile_settings<T: Serialize>(
    settings: &T,
) -> Result<Vec<u8>, SettingsTransferError> {
    let document = SettingsDocument {
        format: FORMAT.into(),
        format_version: VERSION,
        settings,
    };

    serde_json::to_vec_pretty(&document).map_err(SettingsTransferError::Encode)
}

pub fn import_profile_settings<T: DeserializeOwned>(
    input: &[u8],
) -> Result<T, SettingsTransferError> {
    let document: SettingsDocument<serde_json::Value> =
        serde_json::from_slice(input).map_err(SettingsTransferError::Decode)?;

    if document.format != FORMAT {
        return Err(SettingsTransferError::Format);
    }

    if document.format_version != VERSION {
        return Err(SettingsTransferError::Version(document.format_version));
    }

    serde_json::from_value(document.settings).map_err(SettingsTransferError::Decode)
}

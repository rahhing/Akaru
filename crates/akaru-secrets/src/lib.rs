use std::{collections::HashMap, fmt};

#[cfg(any(target_os = "android", target_os = "ios"))]
use keyring_core as keyring;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

#[derive(Clone, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct SecretId(String);

impl SecretId {
    pub fn new(value: impl Into<String>) -> Result<Self, SecretError> {
        Self::try_from(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SecretId {
    type Error = SecretError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.trim().is_empty() || value.contains('\0') {
            return Err(SecretError::InvalidId);
        }

        Ok(Self(value))
    }
}

impl From<SecretId> for String {
    fn from(value: SecretId) -> Self {
        value.0
    }
}

#[derive(Clone)]
pub struct SecretValue(Zeroizing<Vec<u8>>);

impl SecretValue {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretValue([redacted])")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("secret ID is empty or contains a NUL")]
    InvalidId,
    #[error("your system’s password store isn’t available")]
    Unavailable,
    #[error("couldn’t read from your system’s password store")]
    PlatformRead,
    #[error("couldn’t save to your system’s password store")]
    PlatformWrite,
    #[error("couldn’t delete from your system’s password store")]
    PlatformDelete,
    #[cfg(any(
        target_os = "linux",
        target_os = "windows",
        target_os = "macos",
        target_os = "android",
        target_os = "ios"
    ))]
    #[error("couldn’t open your system’s password store")]
    KeyringEntry(#[source] keyring::Error),
    #[cfg(any(
        target_os = "linux",
        target_os = "windows",
        target_os = "macos",
        target_os = "android",
        target_os = "ios"
    ))]
    #[error("couldn’t read from your system’s password store")]
    KeyringRead(#[source] keyring::Error),
    #[cfg(any(
        target_os = "linux",
        target_os = "windows",
        target_os = "macos",
        target_os = "android",
        target_os = "ios"
    ))]
    #[error("couldn’t save to your system’s password store")]
    KeyringWrite(#[source] keyring::Error),
    #[cfg(any(
        target_os = "linux",
        target_os = "windows",
        target_os = "macos",
        target_os = "android",
        target_os = "ios"
    ))]
    #[error("couldn’t delete from your system’s password store")]
    KeyringDelete(#[source] keyring::Error),
}

pub trait SecretStore: Send + Sync {
    fn get(&self, id: &SecretId) -> Result<Option<SecretValue>, SecretError>;
    fn set(&self, id: &SecretId, value: &SecretValue) -> Result<(), SecretError>;
    fn delete(&self, id: &SecretId) -> Result<(), SecretError>;
}

#[derive(Default)]
pub struct MemorySecretStore(RwLock<HashMap<SecretId, SecretValue>>);

impl SecretStore for MemorySecretStore {
    fn get(&self, id: &SecretId) -> Result<Option<SecretValue>, SecretError> {
        Ok(self.0.read().get(id).cloned())
    }

    fn set(&self, id: &SecretId, value: &SecretValue) -> Result<(), SecretError> {
        self.0.write().insert(id.clone(), value.clone());

        Ok(())
    }

    fn delete(&self, id: &SecretId) -> Result<(), SecretError> {
        self.0.write().remove(id);

        Ok(())
    }
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
mod desktop {
    use keyring::{Entry, Error};

    use super::{SecretError, SecretId, SecretStore, SecretValue};

    #[derive(Default)]
    pub struct DesktopSecretStore;

    const SERVICE: &str = "Akaru";
    const PREVIOUS_SERVICE: &str = "Satra";

    impl DesktopSecretStore {
        fn entry(id: &SecretId) -> Result<Entry, SecretError> {
            Entry::new(SERVICE, id.as_str()).map_err(SecretError::KeyringEntry)
        }

        fn previous(id: &SecretId) -> Result<Entry, SecretError> {
            Entry::new(PREVIOUS_SERVICE, id.as_str()).map_err(SecretError::KeyringEntry)
        }

        fn adopt(&self, id: &SecretId) -> Result<Option<SecretValue>, SecretError> {
            let previous = Self::previous(id)?;

            let bytes = match previous.get_secret() {
                Ok(bytes) => bytes,
                Err(Error::NoEntry) => return Ok(None),
                Err(error) => return Err(SecretError::KeyringRead(error)),
            };
            let value = SecretValue::new(bytes);

            self.set(id, &value)?;

            let _ = previous.delete_credential();

            Ok(Some(value))
        }
    }

    impl SecretStore for DesktopSecretStore {
        fn get(&self, id: &SecretId) -> Result<Option<SecretValue>, SecretError> {
            match Self::entry(id)?.get_secret() {
                Ok(bytes) => Ok(Some(SecretValue::new(bytes))),
                Err(Error::NoEntry) => self.adopt(id),
                Err(error) => Err(SecretError::KeyringRead(error)),
            }
        }

        fn set(&self, id: &SecretId, value: &SecretValue) -> Result<(), SecretError> {
            Self::entry(id)?
                .set_secret(value.expose())
                .map_err(SecretError::KeyringWrite)
        }

        fn delete(&self, id: &SecretId) -> Result<(), SecretError> {
            let _ = Self::previous(id)?.delete_credential();

            match Self::entry(id)?.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(error) => Err(SecretError::KeyringDelete(error)),
            }
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub use desktop::DesktopSecretStore;

#[cfg(any(target_os = "android", target_os = "ios"))]
mod device {
    use std::{collections::HashMap, sync::Arc};

    #[cfg(target_os = "android")]
    use android_native_keyring_store::Store;
    #[cfg(target_os = "ios")]
    use apple_native_keyring_store::protected::Store;
    use keyring_core::{CredentialStore, Entry, Error};

    use super::{SecretError, SecretId, SecretStore, SecretValue};

    const SERVICE: &str = "Akaru";
    const READABLE_WHILE_LOCKED: &[(&str, &str)] = if cfg!(target_os = "ios") {
        &[("access-policy", "after-first-unlock")]
    } else {
        &[]
    };

    pub struct DeviceSecretStore(Arc<CredentialStore>);

    impl DeviceSecretStore {
        pub fn open() -> Result<Self, SecretError> {
            let store: Arc<CredentialStore> = Store::new().map_err(SecretError::KeyringEntry)?;

            Ok(Self(store))
        }

        fn entry(&self, id: &SecretId) -> Result<Entry, SecretError> {
            let rules: HashMap<_, _> = READABLE_WHILE_LOCKED.iter().copied().collect();

            Entry::new_in_store_with_modifiers(&self.0, SERVICE, id.as_str(), &rules)
                .map_err(SecretError::KeyringEntry)
        }
    }

    impl SecretStore for DeviceSecretStore {
        fn get(&self, id: &SecretId) -> Result<Option<SecretValue>, SecretError> {
            match self.entry(id)?.get_secret() {
                Ok(bytes) => Ok(Some(SecretValue::new(bytes))),
                Err(Error::NoEntry) => Ok(None),
                Err(error) => Err(SecretError::KeyringRead(error)),
            }
        }

        fn set(&self, id: &SecretId, value: &SecretValue) -> Result<(), SecretError> {
            self.entry(id)?
                .set_secret(value.expose())
                .map_err(SecretError::KeyringWrite)
        }

        fn delete(&self, id: &SecretId) -> Result<(), SecretError> {
            match self.entry(id)?.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(error) => Err(SecretError::KeyringDelete(error)),
            }
        }
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub use device::DeviceSecretStore;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_storage_replaces_values_and_deletes_idempotently() -> Result<(), SecretError> {
        let store = MemorySecretStore::default();
        let id = SecretId::new("profile-pin/fixture")?;

        assert!(store.get(&id)?.is_none());

        store.set(&id, &SecretValue::new(vec![1]))?;
        store.set(&id, &SecretValue::new(vec![0, 255]))?;

        let value = store.get(&id)?.unwrap();

        assert_eq!(value.expose(), &[0, 255]);
        assert_eq!(format!("{value:?}"), "SecretValue([redacted])");

        store.delete(&id)?;
        store.delete(&id)?;

        assert!(store.get(&id)?.is_none());
        assert!(matches!(SecretId::new(" "), Err(SecretError::InvalidId)));

        Ok(())
    }
}

use akaru_store::{Record, StoreError, TableSpec};

use crate::{App, ProfileError, ProfileId};

#[derive(Debug, thiserror::Error)]
pub enum ProfilePreferenceError {
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error("the active profile changed")]
    ProfileChanged(ProfileId),
    #[error("profile preferences could not be stored")]
    Store(#[from] StoreError),
    #[error("the profile preference worker failed")]
    Worker(#[from] tokio::task::JoinError),
}

impl App {
    pub(crate) fn read_profile_preference<T: Record + Default>(
        &self,
        table: &TableSpec<&'static str, T>,
    ) -> Result<T, ProfilePreferenceError> {
        let profile = self.active_profile().ok_or(ProfileError::NoActiveProfile)?;
        let read = self.scope.store().read()?;

        Ok(read
            .open_if_exists(table)?
            .map(|table| table.get(profile.id.as_str()))
            .transpose()?
            .flatten()
            .unwrap_or_default())
    }

    pub(crate) async fn write_profile_preference<T: Record + Send + 'static>(
        &self,
        expected: ProfileId,
        table: TableSpec<&'static str, T>,
        value: T,
    ) -> Result<(), ProfilePreferenceError> {
        let _switch = self.profile_switch.lock().await;
        let profile = self.active_profile().ok_or(ProfileError::NoActiveProfile)?;

        if profile.id != expected {
            return Err(ProfilePreferenceError::ProfileChanged(expected));
        }

        let store = self.scope.store();

        tokio::task::spawn_blocking(move || {
            let write = store.write()?;

            write.open(&table)?.insert(profile.id.as_str(), &value)?;
            write.commit()
        })
        .await??;

        Ok(())
    }
}

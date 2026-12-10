use std::{env, path::PathBuf};

#[derive(Clone, Copy, Debug, thiserror::Error)]
pub enum DataDirectoryError {
    #[error("neither XDG_DATA_HOME nor HOME identifies an absolute data directory")]
    Unavailable,
}

pub fn linux_data_directory() -> Result<PathBuf, DataDirectoryError> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let base = absolute("XDG_DATA_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/share")))
        .ok_or(DataDirectoryError::Unavailable)?;

    Ok(base.join("satra-next"))
}

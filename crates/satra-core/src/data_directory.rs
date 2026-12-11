use std::path::PathBuf;

#[derive(Clone, Copy, Debug, thiserror::Error)]
pub enum DataDirectoryError {
    #[error("the platform reports no data directory for this user")]
    Unavailable,
}

#[cfg(target_os = "linux")]
mod platform {
    use std::{env, path::PathBuf};

    fn absolute(name: &str) -> Option<PathBuf> {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    }

    fn xdg_data() -> Option<PathBuf> {
        absolute("XDG_DATA_HOME").or_else(|| absolute("HOME").map(|home| home.join(".local/share")))
    }

    pub fn data() -> Option<PathBuf> {
        xdg_data().map(|base| base.join("satra-next"))
    }

    pub fn cache() -> Option<PathBuf> {
        absolute("XDG_CACHE_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".cache")))
            .map(|base| base.join("satra-next"))
    }

    pub fn downloads() -> Option<PathBuf> {
        xdg_data().map(|base| base.join("satra").join("downloads"))
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use std::path::PathBuf;

    const APPLICATION: &str = "Satra";

    pub fn data() -> Option<PathBuf> {
        dirs::data_dir().map(|base| base.join(APPLICATION))
    }

    pub fn cache() -> Option<PathBuf> {
        dirs::cache_dir().map(|base| base.join(APPLICATION))
    }

    pub fn downloads() -> Option<PathBuf> {
        dirs::video_dir()
            .map(|videos| videos.join(APPLICATION))
            .or_else(|| data().map(|data| data.join("Downloads")))
    }
}

pub fn data_directory() -> Result<PathBuf, DataDirectoryError> {
    platform::data().ok_or(DataDirectoryError::Unavailable)
}

pub fn cache_directory() -> Result<PathBuf, DataDirectoryError> {
    platform::cache().ok_or(DataDirectoryError::Unavailable)
}

pub fn downloads_directory() -> Result<PathBuf, DataDirectoryError> {
    platform::downloads().ok_or(DataDirectoryError::Unavailable)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::path::Path;

    use super::{cache_directory, data_directory, downloads_directory};

    #[test]
    fn linux_keeps_the_xdg_locations_of_existing_installs() {
        let data = data_directory().unwrap();
        let cache = cache_directory().unwrap();
        let downloads = downloads_directory().unwrap();

        assert!(data.ends_with(Path::new("satra-next")));
        assert!(cache.ends_with(Path::new("satra-next")));
        assert!(downloads.ends_with(Path::new("satra/downloads")));
        assert!(data.is_absolute() && cache.is_absolute() && downloads.is_absolute());
    }
}

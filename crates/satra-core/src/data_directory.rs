use std::path::PathBuf;

#[derive(Clone, Copy, Debug, thiserror::Error)]
pub enum DataDirectoryError {
    #[error("the platform reports no directory for this user")]
    Unavailable,
}

#[cfg(any(test, target_os = "linux"))]
mod xdg {
    use std::{ffi::OsString, path::PathBuf};

    fn absolute(environment: &impl Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
        environment(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    }

    fn location(
        environment: &impl Fn(&str) -> Option<OsString>,
        variable: &str,
        home_relative: &str,
    ) -> Option<PathBuf> {
        absolute(environment, variable)
            .or_else(|| absolute(environment, "HOME").map(|home| home.join(home_relative)))
    }

    pub fn data(environment: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        location(environment, "XDG_DATA_HOME", ".local/share")
    }

    pub fn cache(environment: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        location(environment, "XDG_CACHE_HOME", ".cache")
    }

    pub fn runtime(
        environment: &impl Fn(&str) -> Option<OsString>,
        temporary: impl FnOnce() -> PathBuf,
    ) -> PathBuf {
        absolute(environment, "XDG_RUNTIME_DIR").unwrap_or_else(temporary)
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::{env, path::PathBuf};

    use super::xdg;

    pub fn data() -> Option<PathBuf> {
        xdg::data(&|name| env::var_os(name)).map(|base| base.join("satra-next"))
    }

    pub fn cache() -> Option<PathBuf> {
        xdg::cache(&|name| env::var_os(name)).map(|base| base.join("satra-next"))
    }

    pub fn downloads() -> Option<PathBuf> {
        xdg::data(&|name| env::var_os(name)).map(|base| base.join("satra").join("downloads"))
    }

    pub fn runtime() -> PathBuf {
        xdg::runtime(&|name| env::var_os(name), env::temp_dir)
    }
}

#[cfg(any(test, not(target_os = "linux")))]
mod known_folders {
    use std::path::PathBuf;

    pub fn application(base: Option<PathBuf>) -> Option<PathBuf> {
        base.map(|base| base.join("Satra"))
    }

    pub fn downloads(videos: Option<PathBuf>, data: Option<PathBuf>) -> Option<PathBuf> {
        application(videos).or_else(|| application(data).map(|path| path.join("Downloads")))
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use std::{env, path::PathBuf};

    use super::known_folders;

    pub fn data() -> Option<PathBuf> {
        known_folders::application(dirs::data_dir())
    }

    pub fn cache() -> Option<PathBuf> {
        known_folders::application(dirs::cache_dir())
    }

    pub fn downloads() -> Option<PathBuf> {
        known_folders::downloads(dirs::video_dir(), dirs::data_dir())
    }

    pub fn runtime() -> PathBuf {
        env::temp_dir()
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

pub fn runtime_directory() -> PathBuf {
    platform::runtime()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{known_folders, xdg};

    fn absolute(relative: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(r"C:\fixtures").join(relative)
        } else {
            PathBuf::from("/fixtures").join(relative)
        }
    }

    #[test]
    fn xdg_uses_absolute_overrides_and_ignores_relative_values() {
        let environment = |name: &str| match name {
            "HOME" => Some(absolute("home").into_os_string()),
            "XDG_DATA_HOME" => Some(absolute("data").into_os_string()),
            "XDG_CACHE_HOME" => Some("relative-cache".into()),
            _ => None,
        };

        assert_eq!(xdg::data(&environment), Some(absolute("data")));
        assert_eq!(
            xdg::cache(&environment),
            Some(absolute("home").join(".cache"))
        );
        assert_eq!(xdg::data(&|_| None), None);
    }

    #[test]
    fn runtime_directory_uses_the_system_temp_folder_when_the_xdg_path_is_relative() {
        let environment = |name: &str| (name == "XDG_RUNTIME_DIR").then(|| "relative".into());
        let temporary = || absolute("temporary");

        assert_eq!(xdg::runtime(&environment, temporary), absolute("temporary"));
        assert_eq!(
            xdg::runtime(&|_| Some(absolute("runtime").into_os_string()), temporary),
            absolute("runtime")
        );
    }

    #[test]
    fn known_folders_prefer_videos_and_fall_back_to_application_data() {
        let data = absolute("data");
        let videos = absolute("videos");

        assert_eq!(
            known_folders::application(Some(data.clone())),
            Some(data.join("Satra"))
        );
        assert_eq!(
            known_folders::downloads(Some(videos.clone()), Some(data.clone())),
            Some(videos.join("Satra"))
        );
        assert_eq!(
            known_folders::downloads(None, Some(data.clone())),
            Some(data.join("Satra").join("Downloads"))
        );
        assert_eq!(known_folders::downloads(None, None), None);
    }
}

use std::{fs, path::PathBuf};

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

    pub fn data() -> Option<(PathBuf, PathBuf)> {
        xdg::data(&|name| env::var_os(name))
            .map(|base| (base.join("akaru"), base.join("satra-next")))
    }

    pub fn cache() -> Option<(PathBuf, PathBuf)> {
        xdg::cache(&|name| env::var_os(name))
            .map(|base| (base.join("akaru"), base.join("satra-next")))
    }

    pub fn downloads() -> Option<(PathBuf, PathBuf)> {
        xdg::data(&|name| env::var_os(name)).map(|base| {
            (
                base.join("akaru").join("downloads"),
                base.join("satra").join("downloads"),
            )
        })
    }

    pub fn runtime() -> PathBuf {
        xdg::runtime(&|name| env::var_os(name), env::temp_dir)
    }
}

#[cfg(target_os = "android")]
mod platform {
    use std::{env, path::PathBuf, sync::OnceLock};

    static HOME: OnceLock<PathBuf> = OnceLock::new();

    pub fn keep_data_in(folder: PathBuf) {
        let _ = HOME.set(folder);
    }

    fn folder(name: &str) -> Option<(PathBuf, PathBuf)> {
        HOME.get()
            .map(|home| (home.join(name), home.join("previous").join(name)))
    }

    pub fn data() -> Option<(PathBuf, PathBuf)> {
        folder("data")
    }

    pub fn cache() -> Option<(PathBuf, PathBuf)> {
        HOME.get()
            .map(|home| (home.with_file_name("cache"), home.join("cache")))
    }

    pub fn downloads() -> Option<(PathBuf, PathBuf)> {
        folder("downloads")
    }

    pub fn runtime() -> PathBuf {
        env::temp_dir()
    }
}

#[cfg(target_os = "android")]
pub use platform::keep_data_in;

#[cfg(any(test, not(any(target_os = "linux", target_os = "android"))))]
mod known_folders {
    use std::path::PathBuf;

    pub fn application(base: Option<PathBuf>) -> Option<PathBuf> {
        base.map(|base| base.join("Akaru"))
    }

    pub fn previous(base: Option<PathBuf>) -> Option<PathBuf> {
        base.map(|base| base.join("Satra"))
    }

    pub fn downloads(videos: Option<PathBuf>, data: Option<PathBuf>) -> Option<PathBuf> {
        application(videos).or_else(|| application(data).map(|path| path.join("Downloads")))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
mod platform {
    use std::{env, path::PathBuf};

    use super::known_folders;

    pub fn data() -> Option<(PathBuf, PathBuf)> {
        known_folders::application(dirs::data_dir()).zip(known_folders::previous(dirs::data_dir()))
    }

    pub fn cache() -> Option<(PathBuf, PathBuf)> {
        known_folders::application(dirs::cache_dir())
            .zip(known_folders::previous(dirs::cache_dir()))
    }

    pub fn downloads() -> Option<(PathBuf, PathBuf)> {
        let videos = videos();
        let previous = known_folders::previous(videos.clone()).or_else(|| {
            known_folders::previous(dirs::data_dir()).map(|path| path.join("Downloads"))
        });

        known_folders::downloads(videos, dirs::data_dir()).zip(previous)
    }

    fn videos() -> Option<PathBuf> {
        if cfg!(target_os = "ios") {
            None
        } else {
            dirs::video_dir()
        }
    }

    pub fn runtime() -> PathBuf {
        env::temp_dir()
    }
}

fn adopted((current, previous): (PathBuf, PathBuf)) -> PathBuf {
    if !current.exists() && previous.is_dir() {
        if let Some(parent) = current.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let _ = fs::rename(&previous, &current);
    }

    current
}

pub fn data_directory() -> Result<PathBuf, DataDirectoryError> {
    platform::data()
        .map(adopted)
        .ok_or(DataDirectoryError::Unavailable)
}

pub fn cache_directory() -> Result<PathBuf, DataDirectoryError> {
    platform::cache()
        .map(adopted)
        .ok_or(DataDirectoryError::Unavailable)
}

pub fn downloads_directory() -> Result<PathBuf, DataDirectoryError> {
    platform::downloads()
        .map(adopted)
        .ok_or(DataDirectoryError::Unavailable)
}

pub fn runtime_directory() -> PathBuf {
    platform::runtime()
}

pub fn pictures_directory() -> Result<PathBuf, DataDirectoryError> {
    pictures(dirs::picture_dir(), dirs::home_dir()).ok_or(DataDirectoryError::Unavailable)
}

fn pictures(chosen: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    chosen
        .or_else(|| home.map(|home| home.join("Pictures")))
        .map(|folder| folder.join("Akaru"))
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use super::{adopted, known_folders, pictures, xdg};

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
            Some(data.join("Akaru"))
        );
        assert_eq!(
            known_folders::downloads(Some(videos.clone()), Some(data.clone())),
            Some(videos.join("Akaru"))
        );
        assert_eq!(
            known_folders::downloads(None, Some(data.clone())),
            Some(data.join("Akaru").join("Downloads"))
        );
        assert_eq!(known_folders::downloads(None, None), None);
        assert_eq!(
            known_folders::previous(Some(data.clone())),
            Some(data.join("Satra"))
        );
    }

    #[test]
    fn pictures_go_to_the_chosen_folder_or_to_pictures_at_home() {
        let chosen = absolute("Bilder");
        let home = absolute("home");

        assert_eq!(
            pictures(Some(chosen.clone()), Some(home.clone())),
            Some(chosen.join("Akaru"))
        );
        assert_eq!(
            pictures(None, Some(home.clone())),
            Some(home.join("Pictures").join("Akaru"))
        );
        assert_eq!(pictures(None, None), None);
    }

    #[test]
    fn a_previous_folder_is_moved_to_the_new_name_once() {
        let root = tempfile::tempdir().unwrap();
        let previous = root.path().join("satra-next");
        let current = root.path().join("akaru");

        fs::create_dir(&previous).unwrap();
        fs::write(previous.join("profiles.db"), b"kept").unwrap();

        let moved = adopted((current.clone(), previous.clone()));

        fs::create_dir(&previous).unwrap();

        let again = adopted((current.clone(), previous.clone()));

        assert_eq!(moved, current);
        assert_eq!(again, current);
        assert_eq!(fs::read(current.join("profiles.db")).unwrap(), b"kept");
        assert!(previous.is_dir());
    }
}

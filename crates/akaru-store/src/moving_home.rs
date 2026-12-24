use std::{
    env,
    path::{Path, PathBuf},
};

const HOME: &str = "~";

pub fn remembered_path(path: &Path) -> PathBuf {
    remembered(path, moving_home().as_deref())
}

pub fn present_path(path: &Path) -> PathBuf {
    present(path, moving_home().as_deref())
}

fn moving_home() -> Option<PathBuf> {
    cfg!(target_os = "ios").then(env::home_dir).flatten()
}

fn remembered(path: &Path, home: Option<&Path>) -> PathBuf {
    home.and_then(|home| path.strip_prefix(home).ok())
        .map_or_else(|| path.to_owned(), |inside| Path::new(HOME).join(inside))
}

fn present(path: &Path, home: Option<&Path>) -> PathBuf {
    home.zip(path.strip_prefix(HOME).ok())
        .map_or_else(|| path.to_owned(), |(home, inside)| home.join(inside))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOK: &str = "Documents/Novels/The long way.epub";

    #[test]
    fn a_file_is_found_again_after_its_home_has_moved() {
        let before = Path::new("/containers/one");
        let after = Path::new("/containers/two");

        let kept = remembered(&before.join(BOOK), Some(before));

        assert_eq!(kept, Path::new(HOME).join(BOOK));
        assert_eq!(remembered(&after.join(BOOK), Some(after)), kept);
        assert_eq!(present(&kept, Some(after)), after.join(BOOK));
    }

    #[test]
    fn a_path_is_kept_as_it_is_outside_of_a_home_that_moves() {
        let home = Path::new("/containers/one");
        let elsewhere = Path::new("/media/shows/Episode 1.mkv");

        assert_eq!(remembered(elsewhere, Some(home)), elsewhere);
        assert_eq!(remembered(elsewhere, None), elsewhere);
        assert_eq!(present(elsewhere, Some(home)), elsewhere);
        assert_eq!(remembered(&home.join(BOOK), None), home.join(BOOK));
    }
}

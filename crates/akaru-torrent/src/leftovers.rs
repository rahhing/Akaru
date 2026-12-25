use std::{
    cmp::Reverse,
    fs::{self, Metadata},
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

struct Leftover {
    path: PathBuf,
    space: u64,
    changed: SystemTime,
}

#[cfg(unix)]
fn space_of(metadata: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;

    metadata.blocks() * 512
}

#[cfg(not(unix))]
fn space_of(metadata: &Metadata) -> u64 {
    metadata.len()
}

fn folders_in(folder: &Path) -> io::Result<Vec<PathBuf>> {
    fs::read_dir(folder)?
        .filter_map(|entry| {
            entry
                .and_then(|entry| Ok(entry.file_type()?.is_dir().then(|| entry.path())))
                .transpose()
        })
        .collect()
}

fn collect(folder: &Path, found: &mut Vec<Leftover>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let metadata = entry.metadata()?;

        if metadata.is_dir() {
            collect(&entry.path(), found)?;
        } else {
            found.push(Leftover {
                path: entry.path(),
                space: space_of(&metadata),
                changed: metadata.modified()?,
            });
        }
    }

    Ok(())
}

fn remove_if_empty(folder: &Path) -> io::Result<()> {
    for inner in folders_in(folder)? {
        remove_if_empty(&inner)?;
    }
    if fs::read_dir(folder)?.next().is_none() {
        fs::remove_dir(folder)?;
    }

    Ok(())
}

pub fn keep_newest(folder: &Path, room: u64, age: Duration) -> io::Result<u64> {
    let torrents = folders_in(folder)?;
    let now = SystemTime::now();
    let mut files = Vec::new();
    let mut taken = 0;
    let mut freed = 0;

    for torrent in &torrents {
        collect(torrent, &mut files)?;
    }

    files.sort_unstable_by_key(|file| Reverse(file.changed));

    for (index, file) in files.iter().enumerate() {
        let is_old = now
            .duration_since(file.changed)
            .is_ok_and(|passed| passed > age);

        taken += file.space;

        if is_old || (index > 0 && taken > room) {
            fs::remove_file(&file.path)?;
            freed += file.space;
        }
    }
    for torrent in &torrents {
        remove_if_empty(torrent)?;
    }

    Ok(freed)
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use tempfile::tempdir;

    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);
    const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);
    const ROOM: u64 = 256 * 1024;

    fn leave(folder: &Path, name: &str, bytes: usize, days_ago: u32) -> PathBuf {
        let path = folder.join(name);

        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, vec![7; bytes]).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - DAY * days_ago)
            .unwrap();

        path
    }

    #[test]
    fn the_newest_files_stay_until_the_room_is_used_up() {
        let folder = tempdir().unwrap();
        let first = leave(folder.path(), "season/1.mkv", 128 * 1024, 3);
        let second = leave(folder.path(), "season/2.mkv", 128 * 1024, 2);
        let third = leave(folder.path(), "film/film.mkv", 100 * 1024, 1);

        let freed = keep_newest(folder.path(), ROOM, WEEK).unwrap();

        assert!(freed >= 128 * 1024);
        assert!(!first.exists());
        assert!(second.exists());
        assert!(third.exists());
    }

    #[test]
    fn the_last_film_stays_even_if_it_is_larger_than_the_room() {
        let folder = tempdir().unwrap();
        let older = leave(folder.path(), "series/1.mkv", 8 * 1024, 2);
        let last = leave(folder.path(), "film/film.mkv", 512 * 1024, 1);

        keep_newest(folder.path(), ROOM, WEEK).unwrap();

        assert!(last.exists());
        assert!(!older.exists());
        assert!(!folder.path().join("series").exists());
    }

    #[test]
    fn nothing_stays_longer_than_its_age() {
        let folder = tempdir().unwrap();
        let old = leave(folder.path(), "film/film.mkv", 1024, 8);

        keep_newest(folder.path(), ROOM, WEEK).unwrap();

        assert!(!old.exists());
        assert!(!folder.path().join("film").exists());
    }

    #[test]
    fn files_beside_the_torrents_are_left_alone() {
        let folder = tempdir().unwrap();
        let peers = leave(folder.path(), "peers.json", 1024, 30);

        assert_eq!(keep_newest(folder.path(), ROOM, WEEK).unwrap(), 0);
        assert!(peers.exists());
    }
}

use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

use zip::ZipArchive;

use super::{MangaPage, ReadingError};

const MAX_PAGE_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalReadingItem {
    pub path: PathBuf,
    pub title: String,
}

pub fn scan_manga(roots: Vec<PathBuf>) -> Vec<LocalReadingItem> {
    let mut found = Vec::new();
    let mut pending = roots;

    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        let mut images = false;

        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();

            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                images |= is_image(&path);

                if extension_is(&path, "cbz") {
                    found.push(item(path));
                }
            }
        }

        if images {
            found.push(item(directory));
        }
    }

    found.sort_by(|left, right| {
        natord::compare_ignore_case(&left.title, &right.title).then(left.path.cmp(&right.path))
    });
    found.dedup_by(|left, right| left.path == right.path);

    found
}

fn item(path: PathBuf) -> LocalReadingItem {
    let title = path
        .file_stem()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned();

    LocalReadingItem { path, title }
}

fn extension_is(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|value| value.eq_ignore_ascii_case(extension))
}

fn is_image(path: &Path) -> bool {
    let hidden = path
        .file_name()
        .is_none_or(|name| name.as_encoded_bytes().starts_with(b"."));

    !hidden
        && ["jpg", "jpeg", "png", "webp", "gif", "avif", "bmp"]
            .iter()
            .any(|extension| extension_is(path, extension))
}

pub fn local_pages(path: &Path) -> Result<Vec<MangaPage>, ReadingError> {
    let mut named = Vec::new();

    if path.is_dir() {
        for entry in fs::read_dir(path).map_err(|source| file_error(path, source))? {
            let entry = entry.map_err(|source| file_error(path, source))?;
            let entry_path = entry.path();

            if entry
                .file_type()
                .map_err(|source| file_error(&entry_path, source))?
                .is_file()
                && is_image(&entry_path)
            {
                named.push((
                    entry.file_name().to_string_lossy().into_owned(),
                    MangaPage::File(entry_path),
                ));
            }
        }
    } else {
        let mut archive = archive(path)?;

        for index in 0..archive.len() {
            let entry = archive.by_index(index)?;

            if entry.is_file()
                && entry
                    .enclosed_name()
                    .is_some_and(|name| !name.starts_with("__MACOSX") && is_image(&name))
            {
                named.push((
                    entry.name()?.into_owned(),
                    MangaPage::Archive {
                        path: path.to_owned(),
                        index,
                    },
                ));
            }
        }
    }

    named.sort_by(|(left, _), (right, _)| {
        natord::compare_ignore_case(left, right).then(left.cmp(right))
    });

    if named.is_empty() {
        return Err(ReadingError::NoPages);
    }

    Ok(named.into_iter().map(|(_, page)| page).collect())
}

pub(super) fn page_bytes(page: &MangaPage) -> Result<Vec<u8>, ReadingError> {
    match page {
        MangaPage::File(path) => bounded_read(
            path,
            File::open(path).map_err(|source| file_error(path, source))?,
        ),
        MangaPage::Archive { path, index } => bounded_read(path, archive(path)?.by_index(*index)?),
        MangaPage::Remote(_) => Err(ReadingError::ExpectedLocalPage),
    }
}

fn archive(path: &Path) -> Result<ZipArchive<File>, ReadingError> {
    Ok(ZipArchive::new(
        File::open(path).map_err(|source| file_error(path, source))?,
    )?)
}

fn bounded_read(path: &Path, reader: impl Read) -> Result<Vec<u8>, ReadingError> {
    let mut out = Vec::new();

    reader
        .take(MAX_PAGE_BYTES + 1)
        .read_to_end(&mut out)
        .map_err(|source| file_error(path, source))?;

    if out.len() as u64 > MAX_PAGE_BYTES {
        return Err(ReadingError::PageTooLarge);
    }

    Ok(out)
}

fn file_error(path: &Path, source: io::Error) -> ReadingError {
    ReadingError::File {
        path: path.to_owned(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, io::Write};

    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::{local_pages, page_bytes};

    #[test]
    fn folders_and_comic_archives_use_natural_page_order() {
        let directory = tempfile::tempdir().unwrap();
        let cbz = directory.path().join("chapter.cbz");
        let mut writer = ZipWriter::new(fs::File::create(&cbz).unwrap());

        for (name, data) in [
            ("10.png", b't'),
            ("2.jpg", b'b'),
            ("1.png", b'a'),
            ("credits.txt", b'x'),
        ] {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(&[data]).unwrap();
            fs::write(directory.path().join(name), [data]).unwrap();
        }

        writer.finish().unwrap();

        for path in [directory.path(), cbz.as_path()] {
            let pages = local_pages(path).unwrap();
            let bytes: Vec<_> = pages
                .iter()
                .flat_map(|page| page_bytes(page).unwrap())
                .collect();

            assert_eq!(bytes, b"abt");
        }
    }
}

use std::{
    collections::BTreeMap,
    fmt, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

use akaru_ext_seanime::{AssetStore, ExtensionKind, SeanimeManifest, valid_asset_path};
use akaru_store::{Store, TableSpec, WriteTransaction};
use url::Url;
use uuid::Uuid;

use super::{
    ExtensionConsent, ExtensionError, ExtensionRecord, ExtensionsProfile, LOCAL,
    repository::{Offer, seanime_offer},
};

const ASSETS: TableSpec<&str, ExtensionRecord> = TableSpec::new("marketplace-assets");
const SCRIPT_LIMIT: u64 = 8 * 1024 * 1024;
const ASSET_LIMIT: u64 = 64 * 1024 * 1024;
const STORE_LIMIT: u64 = 128 * 1024 * 1024;
const ENTRY_LIMIT: usize = 16384;

#[derive(Debug, thiserror::Error)]
pub enum PackageError {
    #[error("Could not read the extension folder")]
    Read(#[from] io::Error),
    #[error("The extension manifest is invalid")]
    Manifest(#[from] serde_json::Error),
    #[error("Choose a local package directory")]
    Directory,
    #[error("Package paths must be relative and cannot contain links or special files")]
    UnsafePath,
    #[error("The extension package exceeds the size or entry limit")]
    Limit,
    #[error("The requested extension asset does not exist")]
    Missing,
    #[error("Could not inspect the extension folder")]
    Worker(#[from] tokio::task::JoinError),
}

pub(super) type Assets = BTreeMap<String, ExtensionRecord>;

fn read_file(root: &Path, path: &str, limit: u64) -> Result<Vec<u8>, PackageError> {
    if !valid_asset_path(path) {
        return Err(PackageError::UnsafePath);
    }

    let mut file = root.to_path_buf();

    for part in path.split('/') {
        file.push(part);
        if file.symlink_metadata()?.is_symlink() {
            return Err(PackageError::UnsafePath);
        }
    }

    let metadata = file.metadata()?;

    if !metadata.is_file() || !file.canonicalize()?.starts_with(root) {
        return Err(PackageError::UnsafePath);
    }
    if metadata.len() > limit {
        return Err(PackageError::Limit);
    }

    let mut bytes = Vec::new();

    fs::File::open(file)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(PackageError::Limit);
    }

    Ok(bytes)
}

fn collect_assets(root: &Path) -> Result<Assets, PackageError> {
    let dir = root.join("assets");
    let mut assets = Assets::new();
    let mut remaining = STORE_LIMIT;
    let mut entries = 0;
    let mut folders = vec![String::new()];

    match dir.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(assets),
        Err(error) => return Err(error.into()),
        Ok(metadata) if !metadata.is_dir() => return Err(PackageError::UnsafePath),
        Ok(_) => {}
    }
    while let Some(prefix) = folders.pop() {
        let folder = dir.join(&prefix);

        if !folder.symlink_metadata()?.is_dir() || !folder.canonicalize()?.starts_with(&dir) {
            return Err(PackageError::UnsafePath);
        }
        for item in fs::read_dir(folder)? {
            entries += 1;
            if entries > ENTRY_LIMIT {
                return Err(PackageError::Limit);
            }

            let item = item?;
            let name = item
                .file_name()
                .into_string()
                .map_err(|_| PackageError::UnsafePath)?;
            let path = format!("{prefix}{name}");

            if !valid_asset_path(&path) || path.split('/').count() > 32 {
                return Err(PackageError::UnsafePath);
            }
            if item.file_type()?.is_dir() {
                folders.push(format!("{path}/"));
            } else {
                let bytes = read_file(&dir, &path, remaining.min(ASSET_LIMIT))?;

                remaining -= bytes.len() as u64;
                assets.insert(path, ExtensionRecord(bytes));
            }
        }
    }
    Ok(assets)
}

fn package(folder: PathBuf) -> Result<(Offer, Assets), ExtensionError> {
    let root = folder.canonicalize().map_err(PackageError::Read)?;
    let base = Url::from_directory_path(&root).map_err(|_| PackageError::Directory)?;
    let bytes = read_file(&root, "manifest.json", SCRIPT_LIMIT)?;
    let mut manifest: SeanimeManifest =
        serde_json::from_slice(&bytes).map_err(PackageError::Manifest)?;

    if manifest.id.trim().is_empty() || manifest.kind != ExtensionKind::NovelProvider {
        return Err(ExtensionError::ManifestIdentity);
    }
    if manifest.payload.is_empty() {
        let path = manifest
            .payload_uri
            .strip_prefix("./")
            .unwrap_or(&manifest.payload_uri);

        if path.is_empty() {
            return Err(ExtensionError::MissingPayload);
        }
        manifest.payload = String::from_utf8(read_file(&root, path, SCRIPT_LIMIT)?)
            .map_err(ExtensionError::PayloadEncoding)?;
    }
    if manifest.payload.trim().is_empty() {
        return Err(ExtensionError::MissingPayload);
    }
    manifest.payload_uri.clear();
    manifest.manifest_uri.clear();

    Ok((
        seanime_offer(manifest, LOCAL, &base, false, false),
        collect_assets(&root)?,
    ))
}

impl ExtensionsProfile {
    pub async fn prepare_folder(
        &self,
        folder: PathBuf,
    ) -> Result<ExtensionConsent, ExtensionError> {
        self.ensure_active()?;

        let (offer, assets) = tokio::task::spawn_blocking(move || package(folder))
            .await
            .map_err(PackageError::Worker)??;

        if self.read()?.installed.contains_key(&offer.entry.id) {
            return Err(ExtensionError::AlreadyInstalled);
        }

        let mut consent = self.prepare(offer, None).await?;

        consent.assets = assets;
        Ok(consent)
    }

    pub fn asset_image(&self, id: &str, source: &str) -> Result<Vec<u8>, ExtensionError> {
        let path = source
            .strip_prefix("asset:")
            .ok_or(PackageError::UnsafePath)?;
        let state = self.read()?;
        let store = state
            .installed
            .get(id)
            .filter(|item| item.enabled)
            .ok_or(ExtensionError::NotInstalled)?
            .assets
            .ok_or(PackageError::Missing)?;

        InstalledAssets::new(self.store.database.clone(), store).bytes(path)
    }
}

pub(super) fn save(
    write: &WriteTransaction,
    assets: Assets,
) -> Result<Option<Uuid>, ExtensionError> {
    if assets.is_empty() {
        return Ok(None);
    }

    let store = Uuid::new_v4();
    let mut table = write.open(&ASSETS)?;

    for (path, asset) in assets {
        table.insert(format!("{store}/{path}").as_str(), &asset)?;
    }
    Ok(Some(store))
}

pub(super) fn remove(write: &WriteTransaction, store: Uuid) -> Result<(), ExtensionError> {
    let mut table = write.open(&ASSETS)?;
    let start = format!("{store}/");
    let end = format!("{store}0");

    let keys = table
        .range(start.as_str()..end.as_str())?
        .map(|row| row.map(|(key, _)| key.value().to_owned()))
        .collect::<Result<Vec<_>, _>>()?;

    for key in keys {
        table.remove(key.as_str())?;
    }
    Ok(())
}

pub(super) struct InstalledAssets {
    database: Arc<Store>,
    store: Uuid,
}

impl InstalledAssets {
    pub(super) fn new(database: Arc<Store>, store: Uuid) -> Self {
        Self { database, store }
    }

    fn bytes(&self, path: &str) -> Result<Vec<u8>, ExtensionError> {
        if !valid_asset_path(path) {
            return Err(PackageError::UnsafePath.into());
        }

        let key = format!("{}/{path}", self.store);
        let read = self.database.read()?;

        let file = read
            .open(&ASSETS)?
            .get(key.as_str())?
            .ok_or(PackageError::Missing)?;

        Ok(file.0)
    }
}

impl fmt::Debug for InstalledAssets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("InstalledAssets").field(&self.store).finish()
    }
}

impl AssetStore for InstalledAssets {
    fn read(&self, path: &str) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(self.bytes(path)?)
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use akaru_ext_seanime::{NovelKind, valid_asset_path};
    use tempfile::tempdir;

    use super::{ASSET_LIMIT, PackageError, collect_assets, read_file};
    use crate::{App, novel_chapter_item};

    #[test]
    fn relative_asset_paths_have_no_escape_components() {
        for path in [
            "", ".", "..", "a/../b", "/a", "C:/a", "x\\y", "a//b", "a/./b", "a:\\", "a\0b",
        ] {
            assert!(!valid_asset_path(path));
        }

        assert!(valid_asset_path("books/volume one/cover.jpg"));
    }

    #[test]
    fn rejects_large_files_before_loading() {
        let folder = tempdir().unwrap();
        let file = fs::File::create(folder.path().join("large")).unwrap();

        file.set_len(ASSET_LIMIT + 1).unwrap();

        assert!(matches!(
            read_file(folder.path(), "large", ASSET_LIMIT),
            Err(PackageError::Limit)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_in_package_paths_are_rejected() {
        let folder = tempdir().unwrap();
        let root = folder.path();
        let assets = root.join("assets");

        fs::create_dir(&assets).unwrap();
        fs::write(root.join("outside"), "private").unwrap();
        std::os::unix::fs::symlink(root.join("outside"), assets.join("link")).unwrap();

        assert!(matches!(
            collect_assets(root),
            Err(PackageError::UnsafePath)
        ));
        assert!(matches!(
            read_file(root, "assets/link", 80),
            Err(PackageError::UnsafePath)
        ));
    }

    #[tokio::test]
    async fn local_novel_package_is_scoped_to_its_installation() {
        let app = App::synthetic().unwrap();
        let user = app.create_profile("Fixture".into(), None).await.unwrap();

        app.switch_profile(user.id, None).await.unwrap();

        let profile = app.extensions().unwrap();
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/extensions/novels");
        let folder = tempdir().unwrap();

        fs::create_dir(folder.path().join("assets")).unwrap();
        for path in [
            "manifest.json",
            "provider.js",
            "assets/catalog.json",
            "assets/chapter.html",
        ] {
            fs::copy(fixture.join(path), folder.path().join(path)).unwrap();
        }
        fs::write(folder.path().join("assets/0.png"), b"image bytes").unwrap();

        let consent = profile
            .prepare_folder(folder.path().to_owned())
            .await
            .unwrap();
        let id = consent.entry().id.clone();

        assert!(app.novel_providers().unwrap().is_empty());

        folder.close().unwrap();
        profile.approve(consent).unwrap();

        let listed = app.list_novels(&id).await.unwrap();
        let (novel, chapters) = app.novel(&id, &listed[0].id).await.unwrap();

        let book = app
            .open_book(&novel_chapter_item(&id, &novel, &chapters[0]))
            .await
            .unwrap();

        assert_eq!(app.novel_sources(NovelKind::WebNovel).unwrap()[0].id, id);
        assert!(app.novel_sources(NovelKind::LightNovel).unwrap().is_empty());
        assert_eq!(
            profile.asset_image(&id, &listed[0].cover).unwrap(),
            b"image bytes"
        );
        assert!(profile.asset_image(&id, "asset:../manifest.json").is_err());
        assert!(profile.asset_image("another", "asset:0.png").is_err());
        assert_eq!(novel.categories.len(), 3);
        assert_eq!(novel.categories[0].id, "port");
        assert_eq!(novel.categories[1].parent.as_deref(), Some("port"));
        assert_eq!(novel.categories[1].anilist_id, Some(42));
        assert_eq!(novel.categories[1].banner, "asset:storm.png");
        assert_eq!(chapters[12].category.as_deref(), Some("storm"));
        assert_eq!(chapters[12].number, Some(13));
        assert!(book.blocks().any(|block| block.text.contains("islands")));

        let mut changes = app.subscribe_extension_changes();

        assert!(!changes.has_changed().unwrap());

        profile.disable(&id).unwrap();

        assert!(changes.has_changed().unwrap());
        assert!(profile.asset_image(&id, "asset:0.png").is_err());

        changes.mark_unchanged();

        profile
            .approve(profile.prepare_enable(&id).unwrap())
            .unwrap();

        assert!(changes.has_changed().unwrap());

        changes.mark_unchanged();
        profile.uninstall(&id).unwrap();

        assert!(changes.has_changed().unwrap());
        assert!(profile.asset_image(&id, "asset:0.png").is_err());
        assert!(
            profile
                .store
                .database
                .read()
                .unwrap()
                .open(&super::ASSETS)
                .unwrap()
                .range(..)
                .unwrap()
                .next()
                .is_none()
        );
    }

    #[tokio::test]
    #[ignore = "needs a locally built package named by AKARU_NOVEL_PACKAGE"]
    async fn a_built_novel_package_lists_categories_and_opens_every_chapter() {
        let Some(package) = std::env::var_os("AKARU_NOVEL_PACKAGE").map(PathBuf::from) else {
            return;
        };
        let app = App::synthetic().unwrap();
        let user = app.create_profile("Package".into(), None).await.unwrap();

        app.switch_profile(user.id, None).await.unwrap();

        let profile = app.extensions().unwrap();
        let consent = profile.prepare_folder(package).await.unwrap();
        let id = consent.entry().id.clone();

        profile.approve(consent).unwrap();

        let listed = app.list_novels(&id).await.unwrap();
        let (novel, chapters) = app.novel(&id, &listed[0].id).await.unwrap();
        let known = |category: &Option<String>| {
            category
                .as_deref()
                .is_some_and(|id| novel.categories.iter().any(|known| known.id == id))
        };

        assert!(!novel.categories.is_empty());
        assert!(chapters.iter().all(|chapter| known(&chapter.category)));

        for chapter in &chapters {
            let book = app
                .open_book(&novel_chapter_item(&id, &novel, chapter))
                .await
                .unwrap();
            let words = book
                .blocks()
                .map(|block| block.text.split_whitespace().count())
                .sum::<usize>();

            assert!(words > 0, "{} has no text", chapter.title);
        }

        println!(
            "{}: {} categories, {} chapters",
            novel.title,
            novel.categories.len(),
            chapters.len()
        );
    }
}

use akaru_library::Assignment;
use akaru_servers::{InventoryAccumulator, LibraryInventory, MediaKind, ServerError};

use crate::{
    App, EpisodeRef, LibraryId, LocalLibraryError, MediaError, ServerId, ServerLibraryKind,
};

impl App {
    pub async fn server_library_inventory(
        &self,
        server: ServerId,
        library: LibraryId,
        kind: ServerLibraryKind,
    ) -> Result<LibraryInventory, MediaError> {
        let (_, profile) = self.media_profile()?;
        let session = profile.session(&server)?;
        let kind = match kind {
            ServerLibraryKind::Movies => MediaKind::Movie,
            ServerLibraryKind::Shows => MediaKind::Series,
            ServerLibraryKind::Mixed => MediaKind::Unknown,
        };
        profile
            .run(async move {
                let browse = session.source.browse().ok_or(ServerError::Unsupported {
                    feature: "library inventory",
                })?;
                let result = browse.library_inventory(&library, kind).await?;
                Ok(result)
            })
            .await
    }

    pub fn local_library_inventory(&self) -> Result<LibraryInventory, LocalLibraryError> {
        let mut totals = InventoryAccumulator::default();
        for file in self.local_profile()?.visible_files(None)? {
            let kind = match file.assignment {
                Assignment::Matched { episodes, .. }
                    if episodes.as_slice() == [EpisodeRef::Movie] =>
                {
                    MediaKind::Movie
                }
                Assignment::Matched { episodes, .. } if !episodes.as_slice().is_empty() => {
                    MediaKind::Episode
                }
                _ => MediaKind::Unknown,
            };
            let id = file.id.as_str().to_owned();
            let physical = file
                .fingerprint
                .identity
                .map_or_else(|| id.clone(), |key| format!("{}:{}", key.device, key.file));
            totals.add(id, kind, [(physical, file.fingerprint.size)]);
        }
        Ok(totals.totals)
    }
}

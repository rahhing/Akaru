use std::{collections::BTreeMap, sync::Arc};

use akaru_store::{Record, TableSpec};
use akaru_tts::Correction;
use serde::{Deserialize, Serialize};

use super::TtsServiceError;
use crate::{App, ProfileId};

const TTS_PRONUNCIATIONS: TableSpec<&str, TtsPronunciations> = TableSpec::new("tts_pronunciations");

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct TtsPronunciations {
    everywhere: Vec<Correction>,
    novels: BTreeMap<String, Vec<Correction>>,
}

impl Record for TtsPronunciations {}

impl TtsPronunciations {
    pub fn entries(&self, novel: Option<&str>) -> &[Correction] {
        match novel {
            Some(novel) => self.novels.get(novel).map_or(&[], Vec::as_slice),
            None => &self.everywhere,
        }
    }

    pub fn set(&mut self, novel: Option<&str>, written: &str, spoken: &str) {
        let (written, spoken) = (written.trim(), spoken.trim());

        if written.is_empty() {
            return;
        }

        let entries = match novel {
            Some(novel) => self.novels.entry(novel.to_owned()).or_default(),
            None => &mut self.everywhere,
        };

        entries.retain(|entry| entry.written.to_lowercase() != written.to_lowercase());
        if !spoken.is_empty() {
            entries.push(Correction {
                written: written.to_owned(),
                spoken: spoken.to_owned(),
            });
            entries.sort_by_key(|entry| entry.written.to_lowercase());
        }
        self.novels.retain(|_, entries| !entries.is_empty());
    }

    pub fn for_novel(&self, novel: Option<&str>) -> Arc<[Correction]> {
        let own = novel.map_or(&[][..], |novel| self.entries(Some(novel)));
        let shared = self.everywhere.iter().filter(|entry| {
            !own.iter()
                .any(|own| own.written.to_lowercase() == entry.written.to_lowercase())
        });

        own.iter().chain(shared).cloned().collect()
    }
}

impl App {
    pub fn tts_pronunciations(&self) -> Result<TtsPronunciations, TtsServiceError> {
        Ok(self.read_profile_preference(&TTS_PRONUNCIATIONS)?)
    }

    pub async fn set_tts_pronunciations(
        &self,
        profile: ProfileId,
        pronunciations: TtsPronunciations,
    ) -> Result<(), TtsServiceError> {
        Ok(self
            .write_profile_preference(profile, TTS_PRONUNCIATIONS, pronunciations)
            .await?)
    }
}

#[cfg(test)]
mod tests {
    use super::TtsPronunciations;
    use crate::App;

    #[test]
    fn a_novel_overrides_the_shared_list_and_an_empty_reading_removes_an_entry() {
        let mut list = TtsPronunciations::default();

        list.set(None, " Rem ", "Remm");
        list.set(None, "Vale", "Vahl");
        list.set(Some("one"), "rem", "Raym");
        list.set(Some("one"), "  ", "nothing");

        let spoken = |novel| {
            list.for_novel(novel)
                .iter()
                .map(|entry| entry.spoken.clone())
                .collect::<Vec<_>>()
        };

        assert_eq!(spoken(Some("one")), ["Raym", "Vahl"]);
        assert_eq!(spoken(Some("two")), ["Remm", "Vahl"]);
        assert_eq!(spoken(None), ["Remm", "Vahl"]);

        list.set(Some("one"), "Rem", "");
        list.set(None, "vale", "Vayl");

        assert!(list.entries(Some("one")).is_empty());
        assert_eq!(list.entries(None).len(), 2);
        assert_eq!(list.entries(None)[1].spoken, "Vayl");
    }

    #[tokio::test]
    async fn corrections_are_kept_with_the_profile() {
        let app = App::synthetic().unwrap();
        let profile = app.active_profile().unwrap();
        let mut list = TtsPronunciations::default();

        list.set(None, "Rem", "Remm");
        app.set_tts_pronunciations(profile.id, list.clone())
            .await
            .unwrap();

        assert_eq!(app.tts_pronunciations().unwrap(), list);

        app.shutdown().await;
    }
}

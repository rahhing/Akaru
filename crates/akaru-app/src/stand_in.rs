use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use akaru_anilist::AniList;
use akaru_net::{AddressPolicy, ClientProfile, FetchError, ScopedClient};
use akaru_servers::Endpoint;
use akaru_trackers::{ClientConfig, OAuthTokens, TrackerAccount, TrackerClient, TrackerService};
use akaru_tts::Synthesizer;
use parking_lot::Mutex;
use url::Url;

use crate::{
    App, SecretStore, StartConfig, StartError, TrackingError, TrackingProfile, TtsServiceError,
    extensions::ExtensionsProfile, media::MediaOptions, tracking::Client, tts,
};

static DEBRID: Mutex<Option<Url>> = Mutex::new(None);
static NEARBY_PAGES: AtomicBool = AtomicBool::new(false);
static SILENT: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_silent() -> bool {
    SILENT.load(Ordering::Relaxed)
}

pub(crate) fn pages_are_nearby() -> bool {
    NEARBY_PAGES.load(Ordering::Relaxed)
}

pub(crate) fn debrid() -> Option<(ScopedClient, Url)> {
    let base = DEBRID.lock().clone()?;

    Some((nearby().ok()?, base))
}

fn nearby() -> Result<ScopedClient, FetchError> {
    ScopedClient::new(ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        ..ClientProfile::default()
    })
}

impl App {
    pub async fn start_with_plex_at(
        config: StartConfig,
        secrets: Arc<dyn SecretStore>,
        account: Url,
        sign_in: Url,
    ) -> Result<Self, StartError> {
        let account = Endpoint::lan_http(account);
        let options = MediaOptions {
            plex: Some((account.clone(), account.clone(), sign_in)),
            plex_metadata: Some(account),
            ..MediaOptions::default()
        };

        Self::start_internal(config, secrets, options).await
    }

    pub fn keep_debrid_at(&self, base: Url) {
        *DEBRID.lock() = Some(base);
    }

    pub async fn read_pages_nearby(&self) -> Result<(), FetchError> {
        NEARBY_PAGES.store(true, Ordering::Relaxed);
        self.reading.fetch_with(nearby()?).await;

        Ok(())
    }

    pub fn speak_silently_with(&self, voice: Box<dyn Synthesizer>) -> Result<(), TtsServiceError> {
        SILENT.store(true, Ordering::Relaxed);

        *self.tts.engine.lock() = Some(tts::Engine::around(voice)?);

        Ok(())
    }
}

impl ExtensionsProfile {
    pub fn allow_nearby_repositories(&self) -> Result<(), FetchError> {
        self.fetch_with(nearby()?);

        Ok(())
    }
}

impl TrackingProfile {
    pub fn keep_anilist_at(&self, endpoint: String) -> Result<(), TrackingError> {
        let anilist = AniList::with_client(
            self.profile_id().clone(),
            self.store.clone(),
            self.secrets.clone(),
            endpoint,
            nearby()?,
        )?;

        *self.anilist.lock() = Some(Arc::new(anilist));

        Ok(())
    }

    pub fn keep_tracker_at(
        &self,
        service: TrackerService,
        base: &str,
    ) -> Result<(), TrackingError> {
        let mut all = self.settings()?;

        let slot = match service {
            TrackerService::Mal => &mut all.mal,
            TrackerService::Trakt => &mut all.trakt,
            TrackerService::Simkl => &mut all.simkl,
            TrackerService::Mdblist => &mut all.mdblist,
        };

        slot.client_id = "stand-in".to_owned();
        slot.simkl_v1_client_id = "stand-in".to_owned();
        slot.playback_enabled = true;

        let settings = slot.clone();

        self.set_settings(&all)?;

        let mut config = ClientConfig::new(service);

        config.api_base = base.to_owned();
        config.oauth_base = base.to_owned();
        config.client_id.clone_from(&settings.client_id);
        config
            .simkl_v1_client_id
            .clone_from(&settings.simkl_v1_client_id);

        let account = TrackerAccount::new(self.profile_id().clone(), "primary");
        let client = TrackerClient::new(config, account, nearby()?, self.secrets.clone())?;

        client.install_tokens(OAuthTokens::new("stand-in".into(), None, None)?)?;
        self.tracker_clients.lock()[service as usize] = Some(Client { settings, client });

        Ok(())
    }
}

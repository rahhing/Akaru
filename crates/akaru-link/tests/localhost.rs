use std::{
    error::Error,
    fs::{self, File},
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use akaru_link::{
    ByteRange, DeviceStore, LibraryError, LibraryPage, Link, LinkError, LinkOptions, PARTY_TICK,
    PairStatus, PairedDevice, Pairing, PlaybackSample, Refusal, RelayMode, RemoteCommand,
    SharedFile, SharedLibrary, correct_drift,
};
use akaru_secrets::{MemorySecretStore, SecretId};
use parking_lot::Mutex;

#[derive(Default)]
struct Devices(Mutex<Vec<PairedDevice>>);

impl DeviceStore for Devices {
    fn load(&self) -> Result<Vec<PairedDevice>, Box<dyn Error + Send + Sync>> {
        Ok(self.0.lock().clone())
    }

    fn save(&self, devices: &[PairedDevice]) -> Result<(), Box<dyn Error + Send + Sync>> {
        *self.0.lock() = devices.to_vec();

        Ok(())
    }
}

struct Library {
    path: PathBuf,
    file: SharedFile,
}

impl SharedLibrary for Library {
    fn list(&self, start: u32) -> Result<LibraryPage, LibraryError> {
        Ok(LibraryPage {
            name: Some("Fixture library".to_owned()),
            files: if start == 0 {
                vec![self.file.clone()]
            } else {
                Vec::new()
            },
            next: None,
        })
    }

    fn open(&self, id: &str) -> Result<Option<File>, LibraryError> {
        Ok((id == self.file.id)
            .then(|| File::open(&self.path))
            .transpose()?)
    }
}

struct Fixture {
    _directory: tempfile::TempDir,
    library: Arc<Library>,
    secrets: MemorySecretStore,
    host_devices: Arc<Devices>,
    guest_devices: Arc<Devices>,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("episode.mkv");

        fs::write(&path, b"fixture episode bytes").unwrap();

        Self {
            _directory: directory,
            library: Arc::new(Library {
                path,
                file: SharedFile {
                    id: "media-1".to_owned(),
                    name: "Episode 1".to_owned(),
                    size: 21,
                },
            }),
            secrets: MemorySecretStore::default(),
            host_devices: Arc::default(),
            guest_devices: Arc::default(),
        }
    }

    async fn start(&self, host: bool) -> Link {
        let name = if host { "Living room" } else { "Laptop" };
        let id = SecretId::new(name).unwrap();
        let devices = if host {
            &self.host_devices
        } else {
            &self.guest_devices
        };
        let options = LinkOptions {
            name: name.to_owned(),
            relay: RelayMode::Disabled,
            bind: Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
            discovery: false,
        };

        Link::start(
            options,
            &self.secrets,
            &id,
            devices.clone(),
            self.library.clone(),
        )
        .await
        .unwrap()
    }
}

async fn wait_for_prompt(pairing: &Pairing) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let status = pairing.status();

            match status {
                PairStatus::Confirm { .. } => break,
                PairStatus::Waiting => tokio::time::sleep(Duration::from_millis(5)).await,
                status => panic!("expected confirmation, got {status:?}"),
            }
        }
    })
    .await
    .unwrap();
}

async fn pair(host: &Link, guest: &Link, qr: bool) {
    let invite = host.invite().unwrap();
    let (progress, task) = if qr {
        let image = invite.qr().unwrap();

        assert_eq!(image.dark.len(), image.width * image.width);
        assert!(image.dark.iter().any(|dark| *dark));

        guest.join_invite(&invite.qr_payload, "").unwrap()
    } else {
        guest.join_invite(&invite.address, &invite.code).unwrap()
    };

    tokio::join!(wait_for_prompt(&progress), wait_for_prompt(&invite.pairing));

    progress.confirm(true).unwrap();

    assert!(host.devices().is_empty());
    assert!(guest.devices().is_empty());

    invite.pairing.confirm(true).unwrap();
    task.await.unwrap().unwrap();

    assert_eq!(host.devices()[0].id(), guest.address().id);
    assert_eq!(guest.devices()[0].id(), host.address().id);
}

#[tokio::test]
async fn code_pairing_persists_identity_and_gates_library_and_ranges() {
    let fixture = Fixture::new();
    let host = fixture.start(true).await;
    let guest = fixture.start(false).await;

    pair(&host, &guest, false).await;

    let host_id = host.address().id;
    let guest_id = guest.address().id;
    let peer = guest.peer(host_id).unwrap();
    let page = peer.library(0).await.unwrap();
    let id = &page.files[0].id;

    assert_eq!(page.files, vec![fixture.library.file.clone()]);
    assert_eq!(
        peer.read(
            id.clone(),
            ByteRange {
                offset: 8,
                length: 7
            }
        )
        .await
        .unwrap(),
        b"episode",
    );
    assert_eq!(
        peer.read(
            id.clone(),
            ByteRange {
                offset: 18,
                length: 99
            }
        )
        .await
        .unwrap(),
        b"tes",
    );
    assert!(matches!(
        peer.read(
            id.clone(),
            ByteRange {
                offset: 21,
                length: 1
            }
        )
        .await,
        Err(LinkError::Refused(Refusal::Range)),
    ));

    host.revoke(guest_id).unwrap();

    assert!(matches!(
        peer.library(0).await,
        Err(LinkError::Refused(Refusal::Unpaired))
    ));
    assert!(matches!(
        host.peer(guest_id),
        Err(LinkError::Refused(Refusal::Unpaired))
    ));

    host.close().await;

    let restarted = fixture.start(true).await;

    assert_eq!(restarted.address().id, host_id);
    assert!(restarted.devices().is_empty());

    restarted.close().await;
    guest.close().await;
}

#[tokio::test]
async fn wrong_code_and_decline_leave_both_devices_unpaired() {
    let fixture = Fixture::new();
    let host = fixture.start(true).await;
    let guest = fixture.start(false).await;
    let invite = host.invite().unwrap();
    let wrong = if invite.code.as_str() == "12345678" {
        "12345679"
    } else {
        "12345678"
    };

    let (_, failed) = guest.join_invite(&invite.address, wrong).unwrap();

    assert!(matches!(
        failed.await.unwrap(),
        Err(LinkError::PairingProof)
    ));
    assert!(host.devices().is_empty());
    assert!(guest.devices().is_empty());

    let invite = host.invite().unwrap();
    let (progress, task) = guest.join_invite(&invite.address, &invite.code).unwrap();

    tokio::join!(wait_for_prompt(&progress), wait_for_prompt(&invite.pairing));

    progress.confirm(false).unwrap();

    assert!(matches!(task.await.unwrap(), Err(LinkError::Declined)));
    assert!(host.devices().is_empty());
    assert!(guest.devices().is_empty());

    host.close().await;
    guest.close().await;
}

#[tokio::test]
async fn qr_pairing_allows_explicit_remote_commands_until_the_peer_dies() {
    let fixture = Fixture::new();
    let host = fixture.start(true).await;
    let guest = fixture.start(false).await;

    pair(&host, &guest, true).await;

    let peer = guest.peer(host.address().id).unwrap();

    assert!(!peer.ping().await.unwrap());
    assert!(matches!(
        peer.remote(RemoteCommand::Play).await,
        Err(LinkError::Refused(Refusal::RemoteDisabled))
    ));

    host.set_remote_enabled(true);

    assert!(matches!(
        peer.remote(RemoteCommand::Play).await,
        Err(LinkError::Refused(Refusal::RemotePermission))
    ));

    host.set_peer_remote(guest.address().id, true).unwrap();

    assert!(peer.ping().await.unwrap());

    for command in [RemoteCommand::Play, RemoteCommand::Pause] {
        let remote = peer.remote(command);
        let host_handling = async {
            loop {
                if let Some(request) = host.next_remote() {
                    assert_eq!(request.command, command);
                    assert_eq!(request.peer, guest.address().id);

                    request.complete(true);
                    break;
                }

                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };

        let (result, handled) = tokio::join!(
            remote,
            tokio::time::timeout(Duration::from_secs(2), host_handling)
        );

        handled.unwrap();

        result.unwrap();
    }

    host.close().await;

    assert!(peer.ping().await.is_err());

    guest.close().await;
}

#[tokio::test]
async fn watch_party_shares_state_and_chat_with_invited_peers() {
    let fixture = Fixture::new();
    let host = fixture.start(true).await;
    let guest = fixture.start(false).await;

    pair(&host, &guest, false).await;

    let peer = guest.peer(host.address().id).unwrap();
    let initial = host.host_party(fixture.library.file.clone()).unwrap();

    assert!(peer.party().await.unwrap().is_none());

    host.invite_to_party(guest.address().id).unwrap();

    let joined = peer.join_party().await.unwrap();
    let sample = PlaybackSample {
        position_ms: 10_000,
        playing: true,
    };

    host.party_sample(sample);
    peer.chat("Ready".to_owned()).await.unwrap();

    let update = peer.party().await.unwrap().unwrap();
    let local = PlaybackSample {
        position_ms: update.playback.position_ms - 700,
        playing: true,
    };

    let correction = correct_drift(local, update.playback);

    assert_eq!(PARTY_TICK, Duration::from_millis(500));
    assert_eq!(joined.id, initial.id);
    assert_eq!(update.participant_count, 2);
    assert_eq!(update.chat[0].text, "Ready");
    assert_eq!(correction.rate, 1.04);
    assert_eq!(correction.seek_ms, None);
    assert_eq!(
        correct_drift(sample, sample.advance(Duration::from_millis(350))).rate,
        1.0
    );
    assert_eq!(
        correct_drift(sample, sample.advance(Duration::from_millis(2_001))).seek_ms,
        Some(12_001)
    );
    assert_eq!(
        correct_drift(sample.advance(Duration::from_millis(500)), sample).rate,
        0.96
    );

    peer.leave_party().await.unwrap();
    host.end_party();

    assert!(peer.party().await.unwrap().is_none());

    host.close().await;
    guest.close().await;
}

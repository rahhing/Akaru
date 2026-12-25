use std::{
    error::Error,
    fs::{self, File},
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use akaru_link::{
    ByteRange, DeviceStore, LibraryError, LibraryPage, Link, LinkError, LinkOptions, MAX_LINE,
    OfferedModel, OfferedVoice, PARTY_TICK, PairStatus, PairedDevice, Pairing, PlaybackSample,
    Refusal, RelayMode, RemoteCommand, SharedFile, SharedLibrary, SharedVoices, Speaking,
    SpeechOrder, SpokenPart, SpokenWord, correct_drift,
};
use akaru_secrets::{MemorySecretStore, SecretId};
use iroh::{Endpoint, TransportAddr, endpoint::presets};
use parking_lot::Mutex;
use tokio::sync::mpsc::{self, UnboundedSender};

const RATE: u32 = 24_000;
const WITHOUT_END: &str = "This line never ends.";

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

#[derive(Default)]
struct Voices {
    off: AtomicBool,
    let_go: Arc<AtomicUsize>,
}

struct LetGo(Arc<AtomicUsize>);

impl Drop for LetGo {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn word(start: u32) -> SpokenWord {
    SpokenWord {
        start,
        end: start + 3,
        from_ms: start * 100,
        to_ms: start * 100 + 300,
    }
}

impl SharedVoices for Voices {
    fn offer(&self) -> Result<Vec<OfferedModel>, Refusal> {
        if self.off.load(Ordering::SeqCst) {
            return Err(Refusal::HostDisabled);
        }

        Ok(vec![OfferedModel {
            id: "small".to_owned(),
            voices: vec![OfferedVoice {
                id: "calm".to_owned(),
                name: "Calm".to_owned(),
                language: "English".to_owned(),
                accent: "American".to_owned(),
                gender: "Female".to_owned(),
            }],
        }])
    }

    fn speak(&self, order: SpeechOrder, parts: UnboundedSender<SpokenPart>) -> Speaking {
        let is_off = self.off.load(Ordering::SeqCst);
        let let_go = LetGo(self.let_go.clone());

        Box::pin(async move {
            let _let_go = let_go;

            if is_off {
                return Err(Refusal::HostDisabled);
            }

            if order.voice != "calm" {
                return Err(Refusal::VoiceUnavailable);
            }

            let _ = parts.send(SpokenPart {
                rate: RATE,
                sound: vec![7; 40_000],
                words: vec![word(0)],
            });

            if order.text == WITHOUT_END {
                std::future::pending::<()>().await;
            }

            let _ = parts.send(SpokenPart {
                rate: RATE,
                sound: vec![-9; 10],
                words: vec![word(0), word(4)],
            });

            Ok(())
        })
    }
}

fn order(text: &str) -> SpeechOrder {
    SpeechOrder {
        model: "small".to_owned(),
        voice: "calm".to_owned(),
        speed: 1.0,
        text: text.to_owned(),
        pronunciations: Vec::new(),
        early: true,
        unhurried: false,
    }
}

struct Fixture {
    _directory: tempfile::TempDir,
    library: Arc<Library>,
    voices: Arc<Voices>,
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
            voices: Arc::default(),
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
            self.voices.clone(),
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

#[tokio::test]
async fn a_line_arrives_in_pieces_with_its_words_and_only_for_paired_devices() {
    let fixture = Fixture::new();
    let host = fixture.start(true).await;
    let guest = fixture.start(false).await;

    pair(&host, &guest, false).await;

    let peer = guest.peer(host.address().id).unwrap();
    let offer = peer.voices().await.unwrap();
    let mut parts = Vec::new();

    peer.speak(order("One two."), |part| parts.push(part))
        .await
        .unwrap();

    let sound: Vec<_> = parts.iter().flat_map(|part| part.sound.clone()).collect();
    let words: Vec<_> = parts
        .iter()
        .filter(|part| !part.words.is_empty())
        .map(|part| part.words.clone())
        .collect();

    assert_eq!(offer.computer, "Living room");
    assert_eq!(offer.models[0].voices[0].name, "Calm");
    assert_eq!(sound, [vec![7; 40_000], vec![-9; 10]].concat());
    assert_eq!(words, [vec![word(0)], vec![word(0), word(4)]]);
    assert!(parts.iter().all(|part| part.sound.len() <= 32 * 1024));

    let refused = async |order| match peer.speak(order, |_| {}).await {
        Err(LinkError::Refused(refusal)) => refusal,
        answer => panic!("expected a refusal, got {answer:?}"),
    };
    let unknown = SpeechOrder {
        voice: "loud".to_owned(),
        ..order("One.")
    };
    let hasty = SpeechOrder {
        speed: 9.0,
        ..order("One.")
    };

    assert_eq!(refused(unknown).await, Refusal::VoiceUnavailable);
    assert_eq!(refused(hasty).await, Refusal::Line);
    assert_eq!(
        refused(order(&"a".repeat(MAX_LINE + 1))).await,
        Refusal::Line
    );

    fixture.voices.off.store(true, Ordering::SeqCst);

    assert_eq!(refused(order("One.")).await, Refusal::HostDisabled);
    assert!(matches!(
        peer.voices().await,
        Err(LinkError::Refused(Refusal::HostDisabled))
    ));

    fixture.voices.off.store(false, Ordering::SeqCst);
    host.revoke(guest.address().id).unwrap();

    assert_eq!(refused(order("One.")).await, Refusal::Unpaired);
    assert!(matches!(
        peer.voices().await,
        Err(LinkError::Refused(Refusal::Unpaired))
    ));

    host.close().await;
    guest.close().await;
}

#[tokio::test]
async fn whoever_stops_listening_frees_the_voice_and_no_more_than_four_lines_wait() {
    let fixture = Fixture::new();
    let host = fixture.start(true).await;
    let guest = fixture.start(false).await;

    pair(&host, &guest, false).await;

    let (begun, mut beginnings) = mpsc::unbounded_channel();
    let lines: Vec<_> = (0..4)
        .map(|_| {
            let peer = guest.peer(host.address().id).unwrap();
            let begun = begun.clone();

            tokio::spawn(async move {
                peer.speak(order(WITHOUT_END), |part| {
                    if !part.sound.is_empty() {
                        let _ = begun.send(());
                    }
                })
                .await
            })
        })
        .collect();

    for _ in 0..4 {
        beginnings.recv().await.unwrap();
    }

    let peer = guest.peer(host.address().id).unwrap();

    assert!(matches!(
        peer.speak(order("One."), |_| {}).await,
        Err(LinkError::Refused(Refusal::Busy))
    ));
    assert_eq!(fixture.voices.let_go.load(Ordering::SeqCst), 0);

    for line in &lines {
        line.abort();
    }

    tokio::time::timeout(Duration::from_secs(2), async {
        while fixture.voices.let_go.load(Ordering::SeqCst) < 4 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    peer.speak(order("One."), |_| {}).await.unwrap();

    host.close().await;
    guest.close().await;
}

#[tokio::test]
async fn a_computer_that_goes_away_ends_the_line_at_once() {
    let fixture = Fixture::new();
    let host = fixture.start(true).await;
    let guest = fixture.start(false).await;

    pair(&host, &guest, false).await;

    let peer = guest.peer(host.address().id).unwrap();
    let (begun, mut beginnings) = mpsc::unbounded_channel();

    let line = peer.speak(order(WITHOUT_END), |_| {
        let _ = begun.send(());
    });
    let leaves = async {
        beginnings.recv().await.unwrap();
        host.close().await;

        Instant::now()
    };

    let (spoken, left) = tokio::join!(line, leaves);

    assert!(spoken.is_err());
    assert!(left.elapsed() < Duration::from_secs(2));
    assert!(peer.speak(order("One."), |_| {}).await.is_err());

    guest.close().await;
}

#[tokio::test]
async fn stored_addresses_are_enough_after_a_restart_and_a_changed_one_is_learned() {
    let fixture = Fixture::new();
    let host = fixture.start(true).await;
    let guest = fixture.start(false).await;

    pair(&host, &guest, false).await;

    let address = host.address();
    let stale = SocketAddr::from((Ipv4Addr::LOCALHOST, 9));

    host.close().await;
    guest.close().await;
    drop((host, guest));
    fixture.guest_devices.0.lock()[0]
        .address
        .addrs
        .insert(TransportAddr::Ip(stale));

    let host = fixture.start(true).await;
    let guest = fixture.start(false).await;
    let peer = guest.peer(address.id).unwrap();

    assert_eq!(host.address(), address);
    assert_ne!(guest.devices()[0].address, address);

    peer.speak(order("One."), |_| {}).await.unwrap();
    peer.ping().await.unwrap();

    assert_eq!(guest.devices()[0].address, address);
    assert_eq!(fixture.guest_devices.0.lock()[0].address, address);

    host.close().await;
    guest.close().await;
}

#[tokio::test]
async fn an_older_akaru_is_named_instead_of_a_broken_message() {
    let fixture = Fixture::new();
    let old = Endpoint::builder(presets::Minimal)
        .alpns(vec![b"akaru/link/1".to_vec()])
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .bind()
        .await
        .unwrap();

    fixture.guest_devices.0.lock().push(PairedDevice {
        address: old.addr(),
        name: "Akaru on Windows".to_owned(),
        remote: false,
    });

    let guest = fixture.start(false).await;
    let peer = guest.peer(old.id()).unwrap();
    let serving = tokio::spawn({
        let old = old.clone();

        async move {
            let connection = old.accept().await.unwrap().await.unwrap();

            while let Ok((_send, mut recv)) = connection.accept_bi().await {
                let mut length = [0; 4];

                recv.read_exact(&mut length).await.unwrap();

                let mut request = vec![0; u32::from_be_bytes(length) as usize];

                recv.read_exact(&mut request).await.unwrap();
            }
        }
    });

    for error in [
        peer.voices().await.unwrap_err(),
        peer.speak(order("One."), |_| {}).await.unwrap_err(),
    ] {
        assert!(matches!(error, LinkError::TooOld { .. }), "{error:?}");
        assert_eq!(
            error.to_string(),
            "Akaru on Windows is too old for this. Update Akaru there"
        );
    }

    guest.close().await;
    serving.await.unwrap();
    old.close().await;
}

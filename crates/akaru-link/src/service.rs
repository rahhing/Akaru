use std::{
    collections::HashMap,
    error::Error,
    io::SeekFrom,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use akaru_secrets::{SecretId, SecretStore, SecretValue};
use iroh::{
    Endpoint, SecretKey,
    endpoint::{BindOpts, Connection, ReadExactError, RecvStream, SendStream, presets},
};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt},
    sync::{Semaphore, mpsc, oneshot},
    task::{JoinHandle, JoinSet},
    time::{interval, timeout},
};
use zeroize::Zeroizing;

use crate::{
    ByteRange, EndpointAddr, EndpointId, LibraryPage, LinkError, PairInvite, Pairing,
    PartySnapshot, PlaybackSample, Refusal, RelayMode, SharedFile, SharedLibrary, SharedVoices,
    SpeechOrder, SpokenPart, VoiceOffer,
    pairing::{self, IncomingPair, PendingInvite},
    party::Party,
    protocol::{self, ALPN, Request, Response},
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const PAIR_TIMEOUT: Duration = Duration::from_secs(120);
const FIRST_SOUND_TIMEOUT: Duration = Duration::from_secs(5);
const LONGEST_SPEECH: Duration = Duration::from_secs(120);
const SIGN_OF_LIFE: Duration = Duration::from_secs(2);
const MAX_CONNECTIONS: usize = 64;
const MAX_STREAMS: usize = 12;
const MAX_SPEECHES: usize = 4;
const MAX_SAMPLES: usize = 32 * 1024;
const MAX_ADDRESSES: usize = 64;
const FIRST_FREE_PORT: u16 = 49_152;
const FREE_PORTS: u16 = 16_384;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PairedDevice {
    pub address: EndpointAddr,
    pub name: String,
    pub remote: bool,
}

impl PairedDevice {
    pub fn id(&self) -> EndpointId {
        self.address.id
    }

    pub(crate) fn new(address: EndpointAddr, name: &str) -> Self {
        Self {
            address,
            name: device_name(name),
            remote: false,
        }
    }
}

type StoreError = Box<dyn Error + Send + Sync>;

pub trait DeviceStore: Send + Sync {
    fn load(&self) -> Result<Vec<PairedDevice>, StoreError>;
    fn save(&self, devices: &[PairedDevice]) -> Result<(), StoreError>;
}

pub struct LinkOptions {
    pub name: String,
    pub relay: RelayMode,
    pub bind: Option<SocketAddr>,
    pub discovery: bool,
}

impl LinkOptions {
    pub fn new(name: String) -> Self {
        Self {
            name,
            relay: RelayMode::Default,
            bind: None,
            discovery: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum RemoteCommand {
    Play,
    Pause,
}

pub struct RemoteRequest {
    pub peer: EndpointId,
    pub command: RemoteCommand,
    reply: oneshot::Sender<bool>,
}

impl RemoteRequest {
    pub fn pending(&self) -> bool {
        !self.reply.is_closed()
    }

    pub fn complete(self, applied: bool) {
        let _ = self.reply.send(applied);
    }
}

pub struct Link {
    state: Arc<State>,
    accept: JoinHandle<()>,
    incoming_remote: Mutex<mpsc::Receiver<RemoteRequest>>,
}

pub(crate) struct State {
    endpoint: Endpoint,
    pub name: String,
    pub invite: Mutex<Option<PendingInvite>>,
    devices: RwLock<Vec<PairedDevice>>,
    store: Arc<dyn DeviceStore>,
    library: Arc<dyn SharedLibrary>,
    voices: Arc<dyn SharedVoices>,
    speeches: Semaphore,
    party: Mutex<Option<Party>>,
    remote_enabled: AtomicBool,
    remote: mpsc::Sender<RemoteRequest>,
    connections: Mutex<HashMap<EndpointId, Connection>>,
}

impl Link {
    pub async fn start(
        options: LinkOptions,
        secrets: &dyn SecretStore,
        identity: &SecretId,
        store: Arc<dyn DeviceStore>,
        library: Arc<dyn SharedLibrary>,
        voices: Arc<dyn SharedVoices>,
    ) -> Result<Self, LinkError> {
        let key = load_identity(secrets, identity)?;
        let port = own_port(key.public());
        let devices = store.load().map_err(LinkError::DeviceStore)?;
        let mut builder = if options.discovery {
            Endpoint::builder(presets::N0)
        } else {
            Endpoint::builder(presets::Minimal)
        };

        builder = builder
            .secret_key(key)
            .alpns(vec![ALPN.to_vec()])
            .relay_mode(options.relay)
            .clear_ip_transports();

        for address in own_addresses(options.bind, port) {
            let opts = BindOpts::default().set_is_required(address.is_ipv4());

            builder = builder.bind_addr_with_opts(address, opts)?;
        }

        let endpoint = builder.bind().await?;
        let (remote, incoming_remote) = mpsc::channel(16);

        let state = Arc::new(State {
            endpoint,
            name: device_name(&options.name),
            invite: Mutex::new(None),
            devices: RwLock::new(devices),
            store,
            library,
            voices,
            speeches: Semaphore::new(MAX_SPEECHES),
            party: Mutex::new(None),
            remote_enabled: AtomicBool::new(false),
            remote,
            connections: Mutex::default(),
        });
        let accept = tokio::spawn(accept_connections(state.clone()));

        Ok(Self {
            state,
            accept,
            incoming_remote: Mutex::new(incoming_remote),
        })
    }

    pub fn address(&self) -> EndpointAddr {
        self.state.address()
    }

    pub fn invite(&self) -> Result<PairInvite, LinkError> {
        let (invite, pending) = pairing::invite(self.address())?;
        let id = pending.id;

        if let Some(previous) = self.state.invite.lock().replace(pending) {
            previous.cancel();
        }

        let state = Arc::downgrade(&self.state);

        tokio::spawn(async move {
            tokio::time::sleep(PAIR_TIMEOUT).await;

            if let Some(state) = state.upgrade() {
                let mut invite = state.invite.lock();

                if invite.as_ref().is_some_and(|invite| invite.id == id)
                    && let Some(expired) = invite.take()
                {
                    expired.expire();
                }
            }
        });

        Ok(invite)
    }

    pub fn cancel_invite(&self) {
        if let Some(invite) = self.state.invite.lock().take() {
            invite.cancel();
        }
    }

    pub fn join_invite(
        &self,
        invite: &str,
        code: &str,
    ) -> Result<(Pairing, JoinHandle<Result<PairedDevice, LinkError>>), LinkError> {
        let (token, password) = pairing::decode(invite, code)?;

        if token.address.id == self.address().id {
            return Err(LinkError::Invite);
        }

        let pairing = Pairing::new();
        let state = self.state.clone();
        let progress = pairing.clone();

        let task = tokio::spawn(async move {
            let result = timeout(PAIR_TIMEOUT, async {
                let connection = state.connect(token.address.clone()).await?;
                let streams = connection.open_bi().await?;

                pairing::join(&state, streams, token, password, &progress).await
            })
            .await
            .unwrap_or(Err(LinkError::Timeout));

            progress.finish(&result);

            result
        });

        Ok((pairing, task))
    }

    pub fn devices(&self) -> Vec<PairedDevice> {
        self.state.devices.read().clone()
    }

    pub fn peer(&self, id: EndpointId) -> Result<Peer, LinkError> {
        self.state.device(id).ok_or(Refusal::Unpaired)?;

        Ok(Peer {
            state: self.state.clone(),
            id,
        })
    }

    pub fn revoke(&self, id: EndpointId) -> Result<(), LinkError> {
        self.state
            .edit_devices(|devices| devices.retain(|device| device.id() != id))?;

        if let Some(connection) = self.state.connections.lock().remove(&id) {
            connection.close(0u32.into(), b"revoked");
        }

        if let Some(party) = self.state.party.lock().as_mut() {
            party.revoke(id);
        }

        Ok(())
    }

    pub fn set_peer_remote(&self, id: EndpointId, enabled: bool) -> Result<(), LinkError> {
        self.state.device(id).ok_or(Refusal::Unpaired)?;
        self.state.edit_devices(|devices| {
            if let Some(device) = devices.iter_mut().find(|device| device.id() == id) {
                device.remote = enabled;
            }
        })
    }

    pub fn set_remote_enabled(&self, enabled: bool) {
        self.state.remote_enabled.store(enabled, Ordering::Release);
    }

    pub fn next_remote(&self) -> Option<RemoteRequest> {
        let mut incoming = self.incoming_remote.lock();

        while let Ok(request) = incoming.try_recv() {
            if request.pending() && self.state.remote_allowed(request.peer).is_ok() {
                return Some(request);
            }

            request.complete(false);
        }

        None
    }

    pub fn host_party(&self, file: SharedFile) -> Result<PartySnapshot, LinkError> {
        let mut party = self.state.party.lock();
        let mut new = Party::new(pairing::random()?, file);

        let snapshot = new.snapshot(None).ok_or(Refusal::PartyUnavailable)?;

        *party = Some(new);

        Ok(snapshot)
    }

    pub fn invite_to_party(&self, peer: EndpointId) -> Result<(), LinkError> {
        self.state.device(peer).ok_or(Refusal::Unpaired)?;
        self.state
            .party
            .lock()
            .as_mut()
            .ok_or(Refusal::PartyUnavailable)?
            .invite(peer);

        Ok(())
    }

    pub fn end_party(&self) {
        self.state.party.lock().take();
    }

    pub fn party(&self) -> Option<PartySnapshot> {
        self.state.party.lock().as_mut()?.snapshot(None)
    }

    pub fn party_sample(&self, sample: PlaybackSample) {
        if let Some(party) = self.state.party.lock().as_mut() {
            party.sample(sample);
        }
    }

    pub fn party_chat(&self, text: &str) -> Result<(), LinkError> {
        self.state
            .party
            .lock()
            .as_mut()
            .ok_or(Refusal::PartyUnavailable)?
            .chat(None, self.state.name.clone(), text)?;

        Ok(())
    }

    pub async fn close(&self) {
        self.cancel_invite();
        self.end_party();
        self.set_remote_enabled(false);
        self.state.endpoint.close().await;
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.cancel_invite();
        self.accept.abort();
    }
}

impl State {
    pub(crate) fn address(&self) -> EndpointAddr {
        self.endpoint.addr()
    }

    fn device(&self, id: EndpointId) -> Option<PairedDevice> {
        self.devices
            .read()
            .iter()
            .find(|device| device.id() == id)
            .cloned()
    }

    fn edit_devices(&self, edit: impl FnOnce(&mut Vec<PairedDevice>)) -> Result<(), LinkError> {
        let mut stored = self.devices.write();

        let mut updated = stored.clone();

        edit(&mut updated);
        self.store.save(&updated).map_err(LinkError::DeviceStore)?;

        *stored = updated;

        Ok(())
    }

    pub(crate) fn save_device(
        &self,
        device: PairedDevice,
        invite: Option<[u8; 16]>,
    ) -> Result<(), LinkError> {
        let guard = invite.map(|_| self.invite.lock());

        if let Some(guard) = &guard
            && guard.as_ref().map(|pending| pending.id) != invite
        {
            return Err(LinkError::Expired);
        }

        self.edit_devices(move |devices| {
            if let Some(saved) = devices.iter_mut().find(|saved| saved.id() == device.id()) {
                let remote = saved.remote;

                *saved = PairedDevice { remote, ..device };
            } else {
                devices.push(device);
            }
        })
    }

    fn learn_address(&self, id: EndpointId, address: EndpointAddr) -> Result<(), LinkError> {
        let Some(known) = self.device(id).map(|device| device.address) else {
            return Ok(());
        };
        let loses_the_relay =
            known.relay_urls().next().is_some() && address.relay_urls().next().is_none();

        if address.id != id
            || address == known
            || loses_the_relay
            || !(1..=MAX_ADDRESSES).contains(&address.addrs.len())
        {
            return Ok(());
        }

        self.edit_devices(|devices| {
            if let Some(device) = devices.iter_mut().find(|device| device.id() == id) {
                device.address = address;
            }
        })
    }

    async fn connect(&self, address: EndpointAddr) -> Result<Connection, LinkError> {
        self.endpoint
            .connect(address, ALPN)
            .await
            .map_err(|error| Box::new(error).into())
    }

    async fn peer_connection(&self, id: EndpointId) -> Result<Connection, LinkError> {
        let device = self.device(id).ok_or(Refusal::Unpaired)?;

        if let Some(connection) = self
            .connections
            .lock()
            .get(&id)
            .filter(|conn| conn.close_reason().is_none())
        {
            return Ok(connection.clone());
        }

        let connection = self.connect(device.address).await?;

        self.connections.lock().insert(id, connection.clone());

        Ok(connection)
    }

    fn remote_allowed(&self, peer: EndpointId) -> Result<(), Refusal> {
        let peer = self.device(peer).ok_or(Refusal::Unpaired)?;

        if !self.remote_enabled.load(Ordering::Acquire) {
            return Err(Refusal::RemoteDisabled);
        }

        if !peer.remote {
            return Err(Refusal::RemotePermission);
        }

        Ok(())
    }
}

#[derive(Clone)]
pub struct Peer {
    state: Arc<State>,
    id: EndpointId,
}

impl Peer {
    pub fn id(&self) -> EndpointId {
        self.id
    }

    fn unanswered(&self, error: LinkError) -> LinkError {
        match error {
            LinkError::Read(ReadExactError::FinishedEarly(0)) => LinkError::TooOld {
                name: self
                    .state
                    .device(self.id)
                    .map_or_else(|| device_name(""), |device| device.name),
            },
            error => error,
        }
    }

    async fn ask(&self, request: Request) -> Result<(Response, RecvStream), LinkError> {
        let connection = self.state.peer_connection(self.id).await?;
        let (mut send, mut recv) = connection.open_bi().await?;

        protocol::write(&mut send, request).await?;
        protocol::finish(&mut send)?;

        let response = protocol::read(&mut recv)
            .await
            .map_err(|error| self.unanswered(error))?;

        Ok((protocol::response(response)?, recv))
    }

    async fn within<T>(
        &self,
        limit: Duration,
        work: impl Future<Output = Result<T, LinkError>>,
    ) -> Result<T, LinkError> {
        timeout(limit, work).await.unwrap_or_else(|_| {
            self.state.connections.lock().remove(&self.id);

            Err(LinkError::Timeout)
        })
    }

    async fn request(
        &self,
        request: Request,
        read_bytes: Option<u32>,
    ) -> Result<(Response, Vec<u8>), LinkError> {
        self.within(REQUEST_TIMEOUT, async {
            let (response, mut recv) = self.ask(request).await?;
            let mut bytes = Vec::new();

            if let (Response::Range(length), Some(maximum)) = (&response, read_bytes) {
                if *length == 0 || *length > maximum {
                    return Err(LinkError::Unexpected);
                }

                bytes.resize(*length as usize, 0);
                recv.read_exact(&mut bytes).await?;
            }

            Ok((response, bytes))
        })
        .await
    }

    pub async fn ping(&self) -> Result<bool, LinkError> {
        match self.request(Request::Ping, None).await?.0 {
            Response::Pong { remote, address } => {
                if let Some(address) = address {
                    self.state.learn_address(self.id, address)?;
                }

                Ok(remote)
            }

            _ => Err(LinkError::Unexpected),
        }
    }

    pub async fn voices(&self) -> Result<VoiceOffer, LinkError> {
        match self.request(Request::Voices, None).await?.0 {
            Response::Voices(offer) => Ok(offer),
            _ => Err(LinkError::Unexpected),
        }
    }

    pub async fn speak(
        &self,
        order: SpeechOrder,
        heard: impl FnMut(SpokenPart),
    ) -> Result<(), LinkError> {
        self.within(LONGEST_SPEECH, self.listen(order, heard)).await
    }

    async fn listen(
        &self,
        order: SpeechOrder,
        mut heard: impl FnMut(SpokenPart),
    ) -> Result<(), LinkError> {
        let (mut response, mut recv) = self
            .within(FIRST_SOUND_TIMEOUT, self.ask(Request::Speak(order)))
            .await?;

        loop {
            let Response::Speech {
                rate,
                samples,
                words,
                done,
            } = response
            else {
                return Err(LinkError::Unexpected);
            };

            if samples as usize > MAX_SAMPLES {
                return Err(LinkError::Unexpected);
            }

            let mut bytes = vec![0; samples as usize * size_of::<i16>()];

            self.within(REQUEST_TIMEOUT, async {
                Ok(recv.read_exact(&mut bytes).await?)
            })
            .await?;

            heard(SpokenPart {
                rate,
                sound: bytes
                    .as_chunks()
                    .0
                    .iter()
                    .map(|sample| i16::from_le_bytes(*sample))
                    .collect(),
                words,
            });

            if done {
                return Ok(());
            }

            response = self
                .within(REQUEST_TIMEOUT, async {
                    protocol::response(protocol::read(&mut recv).await?)
                })
                .await?;
        }
    }

    pub async fn library(&self, start: u32) -> Result<LibraryPage, LinkError> {
        match self.request(Request::List { start }, None).await?.0 {
            Response::Library(page) => Ok(page),
            _ => Err(LinkError::Unexpected),
        }
    }

    pub async fn read(&self, file: String, range: ByteRange) -> Result<Vec<u8>, LinkError> {
        if range.length == 0 || range.length > crate::MAX_RANGE {
            return Err(Refusal::Range.into());
        }

        match self
            .request(Request::Read { file, range }, Some(range.length))
            .await?
        {
            (Response::Range(_), bytes) => Ok(bytes),
            _ => Err(LinkError::Unexpected),
        }
    }

    pub async fn remote(&self, command: RemoteCommand) -> Result<(), LinkError> {
        self.ok(Request::Remote(command)).await
    }

    pub async fn party(&self) -> Result<Option<PartySnapshot>, LinkError> {
        self.party_request(Request::Party).await
    }

    pub async fn join_party(&self) -> Result<PartySnapshot, LinkError> {
        self.party_request(Request::JoinParty)
            .await?
            .ok_or(Refusal::PartyUnavailable.into())
    }

    pub async fn leave_party(&self) -> Result<(), LinkError> {
        self.ok(Request::LeaveParty).await
    }

    pub async fn chat(&self, text: String) -> Result<(), LinkError> {
        self.ok(Request::Chat(text)).await
    }

    async fn ok(&self, request: Request) -> Result<(), LinkError> {
        match self.request(request, None).await?.0 {
            Response::Ok => Ok(()),
            _ => Err(LinkError::Unexpected),
        }
    }

    async fn party_request(&self, request: Request) -> Result<Option<PartySnapshot>, LinkError> {
        match self.request(request, None).await?.0 {
            Response::Party(snapshot) => Ok(snapshot),
            _ => Err(LinkError::Unexpected),
        }
    }
}

async fn accept_connections(state: Arc<State>) {
    let mut connections = JoinSet::new();

    loop {
        tokio::select! {
            _ = connections.join_next(), if !connections.is_empty() => {}
            incoming = state.endpoint.accept() => {
                let Some(incoming) = incoming else { break; };

                if connections.len() >= MAX_CONNECTIONS {
                    incoming.refuse();
                    continue;
                }

                let state = state.clone();

                connections.spawn(async move {
                    if let Ok(Ok(connection)) = timeout(REQUEST_TIMEOUT, incoming).await {
                        serve_connection(state, connection).await;
                    }
                });
            }
        }
    }
}

async fn serve_connection(state: Arc<State>, connection: Connection) {
    let mut streams = JoinSet::new();
    let peer = connection.remote_id();

    loop {
        tokio::select! {
            _ = streams.join_next(), if !streams.is_empty() => {}
            stream = connection.accept_bi(), if streams.len() < MAX_STREAMS => {
                let Ok(stream) = stream else { break; };
                let state = state.clone();

                streams.spawn(serve_stream(state, peer, stream));
            }
        }
    }
}

async fn serve_stream(
    state: Arc<State>,
    peer: EndpointId,
    (mut send, mut recv): (SendStream, RecvStream),
) -> Result<(), LinkError> {
    let request = timeout(REQUEST_TIMEOUT, protocol::read(&mut recv))
        .await
        .map_err(|_| LinkError::Timeout)??;

    if let Request::Pair {
        invite,
        qr,
        device,
        name,
        exchange,
    } = request
    {
        return pairing::accept(
            &state,
            (send, recv),
            peer,
            IncomingPair {
                invite,
                qr,
                address: device,
                name,
                exchange,
            },
        )
        .await;
    }

    if let Request::Speak(order) = request {
        let told = tokio::select! {
            _ = send.stopped() => return Ok(()),
            told = timeout(LONGEST_SPEECH, speak(&state, peer, order, &mut send)) => {
                told.unwrap_or(Err(Refusal::Speech.into()))
            }
        };

        match told {
            Err(LinkError::Refused(refusal)) => {
                protocol::write(&mut send, Response::Refused(refusal)).await?;
            }

            told => told?,
        }

        return protocol::finish(&mut send);
    }

    timeout(REQUEST_TIMEOUT, async {
        let result = respond(&state, peer, request).await;
        let (response, bytes) = match result {
            Ok(result) => result,
            Err(LinkError::Refused(error)) => (Response::Refused(error), Vec::new()),
            Err(_) => (Response::Refused(Refusal::FileUnavailable), Vec::new()),
        };

        protocol::write(&mut send, response).await?;
        send.write_all(&bytes).await?;
        protocol::finish(&mut send)
    })
    .await
    .map_err(|_| LinkError::Timeout)?
}

async fn speak(
    state: &State,
    peer: EndpointId,
    order: SpeechOrder,
    send: &mut SendStream,
) -> Result<(), LinkError> {
    state.device(peer).ok_or(Refusal::Unpaired)?;
    order.validate()?;

    let _place = state.speeches.try_acquire().map_err(|_| Refusal::Busy)?;
    let (parts, mut ready) = mpsc::unbounded_channel();
    let mut speaking = state.voices.speak(order, parts);
    let mut sign_of_life = interval(SIGN_OF_LIFE);

    loop {
        tokio::select! {
            biased;
            Some(part) = ready.recv() => send_part(send, part).await?,
            spoken = &mut speaking => {
                spoken?;

                while let Ok(part) = ready.try_recv() {
                    send_part(send, part).await?;
                }

                return send_sound(send, &SpokenPart::default(), &[], true).await;
            }
            _ = sign_of_life.tick() => send_part(send, SpokenPart::default()).await?,
        }
    }
}

async fn send_part(send: &mut SendStream, part: SpokenPart) -> Result<(), LinkError> {
    let last = part.sound.len().saturating_sub(1) / MAX_SAMPLES * MAX_SAMPLES;
    let (before, rest) = part.sound.split_at(last);
    let without_words = SpokenPart {
        rate: part.rate,
        ..SpokenPart::default()
    };

    for sound in before.chunks(MAX_SAMPLES) {
        send_sound(send, &without_words, sound, false).await?;
    }

    send_sound(send, &part, rest, false).await
}

async fn send_sound(
    send: &mut SendStream,
    part: &SpokenPart,
    sound: &[i16],
    done: bool,
) -> Result<(), LinkError> {
    let bytes: Vec<u8> = sound
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let response = Response::Speech {
        rate: part.rate,
        samples: sound.len() as u32,
        words: part.words.clone(),
        done,
    };

    protocol::write(send, response).await?;
    send.write_all(&bytes).await?;

    Ok(())
}

async fn respond(
    state: &State,
    peer: EndpointId,
    request: Request,
) -> Result<(Response, Vec<u8>), LinkError> {
    let device = state.device(peer).ok_or(Refusal::Unpaired)?;
    let response = match request {
        Request::Pair { .. } | Request::Speak(_) => return Err(LinkError::Unexpected),
        Request::Ping => Response::Pong {
            remote: state.remote_allowed(peer).is_ok(),
            address: Some(state.address()),
        },

        Request::Voices => {
            let voices = state.voices.clone();
            let models = tokio::task::spawn_blocking(move || voices.offer()).await??;

            Response::Voices(VoiceOffer {
                computer: state.name.clone(),
                models,
            })
        }

        Request::List { start } => {
            let library = state.library.clone();
            let page = tokio::task::spawn_blocking(move || library.list(start))
                .await?
                .map_err(LinkError::Library)?;

            state.device(peer).ok_or(Refusal::Unpaired)?;

            Response::Library(page)
        }

        Request::Read { file, range } => {
            let bytes = read_range(state.library.clone(), file, range).await?;

            state.device(peer).ok_or(Refusal::Unpaired)?;

            return Ok((Response::Range(bytes.len() as u32), bytes));
        }

        Request::Remote(command) => {
            state.remote_allowed(peer)?;

            let (reply, result) = oneshot::channel();

            state
                .remote
                .try_send(RemoteRequest {
                    peer,
                    command,
                    reply,
                })
                .map_err(|_| Refusal::Busy)?;

            if result.await != Ok(true) {
                return Err(Refusal::RemoteUnavailable.into());
            }

            Response::Ok
        }

        Request::Party => Response::Party(
            state
                .party
                .lock()
                .as_mut()
                .and_then(|party| party.snapshot(Some(peer))),
        ),
        Request::JoinParty => Response::Party(Some(
            state
                .party
                .lock()
                .as_mut()
                .ok_or(Refusal::PartyUnavailable)?
                .join(peer)?,
        )),

        Request::LeaveParty => {
            if let Some(party) = state.party.lock().as_mut() {
                party.leave(peer);
            }

            Response::Ok
        }

        Request::Chat(text) => {
            state
                .party
                .lock()
                .as_mut()
                .ok_or(Refusal::PartyUnavailable)?
                .chat(Some(peer), device.name, &text)?;

            Response::Ok
        }
    };

    Ok((response, Vec::new()))
}

async fn read_range(
    library: Arc<dyn SharedLibrary>,
    file: String,
    range: ByteRange,
) -> Result<Vec<u8>, LinkError> {
    let file = tokio::task::spawn_blocking(move || library.open(&file))
        .await?
        .map_err(LinkError::Library)?
        .ok_or(Refusal::FileUnavailable)?;
    let mut file = tokio::fs::File::from_std(file);

    let len = range.validate(file.metadata().await.map_err(LinkError::File)?.len())?;
    let mut bytes = vec![0; len as usize];

    file.seek(SeekFrom::Start(range.offset))
        .await
        .map_err(LinkError::File)?;
    file.read_exact(&mut bytes).await.map_err(LinkError::File)?;

    Ok(bytes)
}

fn load_identity(secrets: &dyn SecretStore, id: &SecretId) -> Result<SecretKey, LinkError> {
    if let Some(value) = secrets.get(id)? {
        let key: &[u8; 32] = value
            .expose()
            .try_into()
            .map_err(|_| LinkError::IdentityLength)?;

        return Ok(SecretKey::from_bytes(key));
    }

    let bytes = Zeroizing::new(pairing::random()?);
    let key = SecretKey::from_bytes(&bytes);

    secrets.set(id, &SecretValue::new(bytes.to_vec()))?;

    Ok(key)
}

fn own_port(id: EndpointId) -> u16 {
    let [first, second, ..] = *id.as_bytes();

    FIRST_FREE_PORT + u16::from_be_bytes([first, second]) % FREE_PORTS
}

fn own_addresses(bind: Option<SocketAddr>, port: u16) -> Vec<SocketAddr> {
    let mut addresses = bind.map_or_else(
        || {
            vec![
                (Ipv4Addr::UNSPECIFIED, 0).into(),
                (Ipv6Addr::UNSPECIFIED, 0).into(),
            ]
        },
        |address| vec![address],
    );

    for address in &mut addresses {
        let steady = SocketAddr::new(address.ip(), port);

        if address.port() == 0 && UdpSocket::bind(steady).is_ok() {
            *address = steady;
        }
    }

    addresses
}

fn device_name(name: &str) -> String {
    let name: String = name
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(60)
        .collect();

    if name.is_empty() {
        "Akaru device".to_owned()
    } else {
        name
    }
}

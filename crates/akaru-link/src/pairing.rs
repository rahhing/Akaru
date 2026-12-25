use std::{
    fmt::{self, Debug, Formatter},
    sync::Arc,
    time::Duration,
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use iroh::endpoint::{RecvStream, SendStream};
use parking_lot::Mutex;
use qrcode::{Color, QrCode};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use spake2::{Ed25519Group, Identity, Password, Spake2};
use tokio::{sync::oneshot, time::Instant};
use zeroize::Zeroizing;

use crate::{
    EndpointAddr, EndpointId, LinkError, PairedDevice, Refusal,
    protocol::{self, PairMessage, Request, Response},
    service::State,
};

const EXPIRES: Duration = Duration::from_secs(120);
const MAX_ATTEMPTS: u8 = 5;
const INVITE_PREFIX: &str = "akaru-link:1:";
const MAX_INVITE: usize = 2048;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairStatus {
    Waiting,
    Confirm { peer: EndpointId, name: String },
    Confirmed,
    Paired(PairedDevice),
    Declined,
    Expired,
    Failed,
}

#[derive(Clone)]
pub struct Pairing(Arc<Mutex<Progress>>);

struct Progress {
    status: PairStatus,
    prompt: Option<oneshot::Sender<bool>>,
}

impl Pairing {
    pub(crate) fn new() -> Self {
        Self(Arc::new(Mutex::new(Progress {
            status: PairStatus::Waiting,
            prompt: None,
        })))
    }

    pub fn status(&self) -> PairStatus {
        self.0.lock().status.clone()
    }

    pub fn confirm(&self, accepted: bool) -> Result<(), LinkError> {
        let mut progress = self.0.lock();

        let reply = progress.prompt.take().ok_or(LinkError::Confirmation)?;

        progress.status = if accepted {
            PairStatus::Confirmed
        } else {
            PairStatus::Declined
        };
        reply.send(accepted).map_err(|_| LinkError::Confirmation)
    }

    fn set(&self, status: PairStatus) {
        let mut progress = self.0.lock();

        progress.prompt = None;
        progress.status = status;
    }

    fn prompt(&self, device: &PairedDevice) -> oneshot::Receiver<bool> {
        let (sender, receiver) = oneshot::channel();
        let mut progress = self.0.lock();

        progress.status = PairStatus::Confirm {
            peer: device.id(),
            name: device.name.clone(),
        };
        progress.prompt = Some(sender);

        receiver
    }

    pub(crate) fn finish(&self, result: &Result<PairedDevice, LinkError>) {
        self.set(match result {
            Ok(device) => PairStatus::Paired(device.clone()),
            Err(LinkError::Declined) => PairStatus::Declined,
            Err(LinkError::Expired | LinkError::Timeout) => PairStatus::Expired,
            Err(_) => PairStatus::Failed,
        });
    }
}

#[derive(Deserialize, Serialize)]
pub(crate) struct InviteToken {
    pub id: [u8; 16],
    pub address: EndpointAddr,
    qr: Option<[u8; 16]>,
}

pub struct PairInvite {
    pub address: String,
    pub code: Zeroizing<String>,
    pub qr_payload: Zeroizing<String>,
    pub pairing: Pairing,
}

#[derive(Clone, PartialEq, Eq)]
pub struct InviteText {
    text: Zeroizing<String>,
    needs_code: bool,
}

impl InviteText {
    pub fn parse(text: &str) -> Result<Self, LinkError> {
        let text = text.trim();
        let token = read(text)?;

        Ok(Self {
            text: Zeroizing::new(text.to_owned()),
            needs_code: token.qr.is_none(),
        })
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn needs_code(&self) -> bool {
        self.needs_code
    }
}

impl Debug for InviteText {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InviteText")
            .field("needs_code", &self.needs_code)
            .finish_non_exhaustive()
    }
}

pub struct PairQr {
    pub width: usize,
    pub dark: Vec<bool>,
}

impl PairInvite {
    pub fn qr(&self) -> Result<PairQr, LinkError> {
        PairQr::encode(&self.qr_payload)
    }
}

impl PairQr {
    pub fn encode(payload: &str) -> Result<Self, LinkError> {
        let code = QrCode::new(payload.as_bytes()).map_err(LinkError::Qr)?;

        Ok(Self {
            width: code.width(),
            dark: code
                .into_colors()
                .into_iter()
                .map(|color| color == Color::Dark)
                .collect(),
        })
    }
}

pub(crate) struct PendingInvite {
    pub id: [u8; 16],
    deadline: Instant,
    attempts: u8,
    busy: bool,
    code: Zeroizing<String>,
    qr: Zeroizing<[u8; 16]>,
    pairing: Pairing,
}

pub(crate) fn invite(address: EndpointAddr) -> Result<(PairInvite, PendingInvite), LinkError> {
    let code = Zeroizing::new(format!(
        "{:08}",
        u32::from_be_bytes(random()?) % 100_000_000
    ));
    let qr = Zeroizing::new(random()?);
    let id = random()?;
    let pairing = Pairing::new();
    let mut token = InviteToken {
        id,
        address,
        qr: None,
    };

    let address = encode(&token)?;

    token.qr = Some(*qr);

    let invite = PairInvite {
        address,
        code: code.clone(),
        qr_payload: Zeroizing::new(encode(&token)?),
        pairing: pairing.clone(),
    };
    let pending = PendingInvite {
        id,
        deadline: Instant::now() + EXPIRES,
        attempts: MAX_ATTEMPTS,
        busy: false,
        code,
        qr,
        pairing,
    };

    Ok((invite, pending))
}

impl PendingInvite {
    pub(crate) fn cancel(self) {
        if matches!(
            self.pairing.status(),
            PairStatus::Waiting | PairStatus::Confirm { .. } | PairStatus::Confirmed
        ) {
            self.pairing.set(PairStatus::Declined);
        }
    }

    pub(crate) fn expire(self) {
        if matches!(
            self.pairing.status(),
            PairStatus::Waiting | PairStatus::Confirm { .. } | PairStatus::Confirmed
        ) {
            self.pairing.set(PairStatus::Expired);
        }
    }

    fn attempt(&mut self, qr: bool) -> Result<Zeroizing<Vec<u8>>, Refusal> {
        if Instant::now() >= self.deadline || self.attempts == 0 || self.busy {
            return Err(Refusal::InviteUnavailable);
        }

        self.attempts -= 1;
        self.busy = true;

        Ok(Zeroizing::new(if qr {
            self.qr.to_vec()
        } else {
            self.code.as_bytes().to_vec()
        }))
    }
}

fn encode(token: &InviteToken) -> Result<String, LinkError> {
    let bytes = Zeroizing::new(serde_json::to_vec(token).map_err(LinkError::Encode)?);

    Ok(format!(
        "{INVITE_PREFIX}{}",
        URL_SAFE_NO_PAD.encode(&*bytes)
    ))
}

fn read(invite: &str) -> Result<InviteToken, LinkError> {
    let payload = invite
        .trim()
        .strip_prefix(INVITE_PREFIX)
        .ok_or(LinkError::Invite)?;

    if payload.len() > MAX_INVITE {
        return Err(LinkError::Invite);
    }

    let bytes = Zeroizing::new(
        URL_SAFE_NO_PAD
            .decode(payload)
            .map_err(|_| LinkError::Invite)?,
    );

    serde_json::from_slice(&bytes).map_err(|_| LinkError::Invite)
}

pub(crate) fn decode(
    invite: &str,
    code: &str,
) -> Result<(InviteToken, Zeroizing<Vec<u8>>), LinkError> {
    let token = read(invite)?;
    let password = match token.qr {
        Some(qr) => qr.to_vec(),
        None if code.len() == 8 && code.bytes().all(|byte| byte.is_ascii_digit()) => {
            code.as_bytes().to_vec()
        }
        None => return Err(LinkError::Code),
    };

    Ok((token, Zeroizing::new(password)))
}

pub(crate) fn random<const N: usize>() -> Result<[u8; N], LinkError> {
    let mut bytes = [0; N];

    getrandom::fill(&mut bytes).map_err(LinkError::Random)?;

    Ok(bytes)
}

fn pake(
    initiator: bool,
    password: &[u8],
    first: EndpointId,
    second: EndpointId,
    invite: [u8; 16],
) -> (Spake2<Ed25519Group>, Vec<u8>) {
    let first = Identity::new(&[first.as_bytes().as_slice(), &invite].concat());
    let second = Identity::new(&[second.as_bytes().as_slice(), &invite].concat());
    let password = Password::new(password);

    if initiator {
        Spake2::start_a(&password, &first, &second)
    } else {
        Spake2::start_b(&password, &first, &second)
    }
}

fn mac(key: &[u8], role: &[u8]) -> Hmac<Sha256> {
    let mut mac = Hmac::new_from_slice(key).expect("HMAC accepts any key length");

    mac.update(b"akaru/link/1/pair/proof/");
    mac.update(role);

    mac
}

pub(crate) async fn join(
    state: &State,
    streams: (SendStream, RecvStream),
    token: InviteToken,
    password: Zeroizing<Vec<u8>>,
    pairing: &Pairing,
) -> Result<PairedDevice, LinkError> {
    let (mut send, mut recv) = streams;
    let local_address = state.address();
    let (pake, exchange) = pake(
        true,
        &password,
        local_address.id,
        token.address.id,
        token.id,
    );

    protocol::write(
        &mut send,
        Request::Pair {
            invite: token.id,
            qr: token.qr.is_some(),
            device: local_address,
            name: state.name.clone(),
            exchange,
        },
    )
    .await?;

    let Response::Pair {
        name,
        exchange,
        proof,
    } = protocol::response(protocol::read(&mut recv).await?)?
    else {
        return Err(LinkError::Unexpected);
    };
    let key = Zeroizing::new(pake.finish(&exchange).map_err(LinkError::Pake)?);

    mac(&key, b"host")
        .verify_slice(&proof)
        .map_err(|_| LinkError::PairingProof)?;

    let third = mac(&key, b"guest").finalize().into_bytes().into();
    let device = PairedDevice::new(token.address, &name);

    protocol::write(&mut send, PairMessage::Proof(third)).await?;
    exchange_approval((&mut send, &mut recv), pairing, &device).await?;

    if !matches!(protocol::read(&mut recv).await?, PairMessage::Saved) {
        return Err(LinkError::Unexpected);
    }

    state.save_device(device.clone(), None)?;
    protocol::finish(&mut send)?;

    Ok(device)
}

pub(crate) struct IncomingPair {
    pub invite: [u8; 16],
    pub qr: bool,
    pub address: EndpointAddr,
    pub name: String,
    pub exchange: Vec<u8>,
}

pub(crate) async fn accept(
    state: &State,
    mut streams: (SendStream, RecvStream),
    remote: EndpointId,
    input: IncomingPair,
) -> Result<(), LinkError> {
    let attempt = {
        let mut invites = state.invite.lock();

        invites
            .as_mut()
            .filter(|invite| invite.id == input.invite && input.address.id == remote)
            .ok_or(Refusal::InviteUnavailable)
            .and_then(|invite| {
                Ok((
                    invite.attempt(input.qr)?,
                    invite.deadline,
                    invite.pairing.clone(),
                ))
            })
    };
    let (password, deadline, pairing) = match attempt {
        Ok(attempt) => attempt,
        Err(error) => {
            protocol::write(&mut streams.0, Response::Refused(error)).await?;
            protocol::finish(&mut streams.0)?;
            return Ok(());
        }
    };

    let result = tokio::time::timeout_at(
        deadline,
        accept_attempt(state, &mut streams, input, password, &pairing),
    )
    .await
    .unwrap_or(Err(LinkError::Expired));
    let mut invites = state.invite.lock();

    if let Some(invite) = invites
        .as_mut()
        .filter(|invite| Arc::ptr_eq(&invite.pairing.0, &pairing.0))
    {
        invite.busy = false;

        if result.is_ok()
            || invite.attempts == 0
            || !matches!(pairing.status(), PairStatus::Waiting)
        {
            pairing.finish(&result);

            *invites = None;
        }
    }

    result.map(|_| ())
}

async fn accept_attempt(
    state: &State,
    streams: &mut (SendStream, RecvStream),
    input: IncomingPair,
    password: Zeroizing<Vec<u8>>,
    pairing: &Pairing,
) -> Result<PairedDevice, LinkError> {
    let (send, recv) = streams;
    let (pake, exchange) = pake(
        false,
        &password,
        input.address.id,
        state.address().id,
        input.invite,
    );
    let key = Zeroizing::new(pake.finish(&input.exchange).map_err(LinkError::Pake)?);
    let proof = mac(&key, b"host").finalize().into_bytes().into();

    protocol::write(
        send,
        Response::Pair {
            name: state.name.clone(),
            exchange,
            proof,
        },
    )
    .await?;

    let PairMessage::Proof(proof) = protocol::read(recv).await? else {
        return Err(LinkError::Unexpected);
    };

    mac(&key, b"guest")
        .verify_slice(&proof)
        .map_err(|_| LinkError::PairingProof)?;

    let device = PairedDevice::new(input.address, &input.name);

    exchange_approval((send, recv), pairing, &device).await?;
    state.save_device(device.clone(), Some(input.invite))?;
    protocol::write(send, PairMessage::Saved).await?;
    protocol::finish(send)?;

    Ok(device)
}

async fn exchange_approval(
    streams: (&mut SendStream, &mut RecvStream),
    pairing: &Pairing,
    device: &PairedDevice,
) -> Result<(), LinkError> {
    let (send, recv) = streams;
    let local = async {
        let accepted = pairing
            .prompt(device)
            .await
            .map_err(|_| LinkError::Declined)?;

        protocol::write(send, PairMessage::Approval(accepted)).await?;

        if !accepted {
            protocol::finish(send)?;
            return Err(LinkError::Declined);
        }

        Ok(())
    };
    let remote = async {
        match protocol::read(recv).await? {
            PairMessage::Approval(true) => Ok(()),
            PairMessage::Approval(false) => Err(LinkError::Declined),
            _ => Err(LinkError::Unexpected),
        }
    };

    tokio::try_join!(local, remote)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;

    use super::{InviteText, MAX_INVITE, invite};
    use crate::{EndpointAddr, LinkError};

    #[test]
    fn an_invite_is_read_before_it_is_used() {
        let (invite, _) =
            invite(EndpointAddr::new(SecretKey::from_bytes(&[7; 32]).public())).unwrap();
        let typed = InviteText::parse(&format!(" {}\n", invite.address)).unwrap();
        let scanned = InviteText::parse(&invite.qr_payload).unwrap();

        assert_eq!(typed.as_str(), invite.address);
        assert!(typed.needs_code());
        assert!(!scanned.needs_code());
        assert!(!format!("{scanned:?}").contains(scanned.as_str()));
    }

    #[test]
    fn other_text_is_no_invite() {
        let long = format!("akaru-link:1:{}", "A".repeat(MAX_INVITE + 1));

        for text in [
            "",
            "akaru-link:1:",
            "akaru-link:2:e30",
            "akaru-link:1:e30",
            "/etc/hosts",
            &long,
        ] {
            assert!(
                matches!(InviteText::parse(text), Err(LinkError::Invite)),
                "{text}"
            );
        }
    }
}

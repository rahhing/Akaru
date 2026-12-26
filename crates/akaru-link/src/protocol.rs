use iroh::endpoint::{RecvStream, SendStream};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    EndpointAddr, LinkError, Refusal,
    library::{ByteRange, LibraryPage},
    party::PartySnapshot,
    service::RemoteCommand,
    voices::{SpeechOrder, SpokenWord, VoiceOffer},
};

pub(crate) const ALPN: &[u8] = b"akaru/link/1";
const VERSION: u16 = 1;
const MAX_FRAME: usize = 256 * 1024;

#[derive(Debug, Deserialize, Serialize)]
pub(crate) enum Request {
    Pair {
        invite: [u8; 16],
        qr: bool,
        device: EndpointAddr,
        name: String,
        exchange: Vec<u8>,
    },
    Ping,
    List {
        start: u32,
    },
    Read {
        file: String,
        range: ByteRange,
    },
    Remote(RemoteCommand),
    Party,
    JoinParty,
    LeaveParty,
    Chat(String),
    Voices,
    Speak(SpeechOrder),
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) enum Response {
    Refused(Refusal),
    Pair {
        name: String,
        exchange: Vec<u8>,
        proof: [u8; 32],
    },
    Pong {
        remote: bool,
        #[serde(default)]
        address: Option<EndpointAddr>,
    },
    Library(LibraryPage),
    Range(u32),
    Party(Option<PartySnapshot>),
    Voices(VoiceOffer),
    Speech {
        rate: u32,
        samples: u32,
        words: Vec<SpokenWord>,
        done: bool,
    },
    Ok,
}

#[derive(Deserialize, Serialize)]
pub(crate) enum PairMessage {
    Proof([u8; 32]),
    Approval(bool),
    Saved,
}

#[derive(Deserialize, Serialize)]
struct Frame<T> {
    version: u16,
    body: T,
}

pub(crate) async fn write<T: Serialize>(stream: &mut SendStream, body: T) -> Result<(), LinkError> {
    let bytes = serde_json::to_vec(&Frame {
        version: VERSION,
        body,
    })
    .map_err(LinkError::Encode)?;

    if bytes.len() > MAX_FRAME {
        return Err(LinkError::FrameTooLarge(bytes.len()));
    }

    stream
        .write_all(&(bytes.len() as u32).to_be_bytes())
        .await?;
    stream.write_all(&bytes).await?;

    Ok(())
}

pub(crate) async fn read<T: DeserializeOwned>(stream: &mut RecvStream) -> Result<T, LinkError> {
    let mut prefix = [0; 4];

    stream.read_exact(&mut prefix).await?;

    let len = u32::from_be_bytes(prefix) as usize;

    if len > MAX_FRAME {
        return Err(LinkError::FrameTooLarge(len));
    }

    let mut bytes = vec![0; len];

    stream.read_exact(&mut bytes).await?;

    let frame: Frame<T> = serde_json::from_slice(&bytes).map_err(LinkError::Decode)?;

    if frame.version != VERSION {
        return Err(LinkError::Version(frame.version));
    }

    Ok(frame.body)
}

pub(crate) fn finish(stream: &mut SendStream) -> Result<(), LinkError> {
    stream.finish().map_err(|_| LinkError::Finish)
}

pub(crate) fn response(response: Response) -> Result<Response, LinkError> {
    match response {
        Response::Refused(error) => Err(error.into()),
        response => Ok(response),
    }
}

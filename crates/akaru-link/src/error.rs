use std::io;

use akaru_secrets::SecretError;
use iroh::endpoint::{
    BindError, ConnectError, ConnectionError, InvalidSocketAddr, ReadExactError, WriteError,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error("the Link identity could not be accessed")]
    Secret(#[from] SecretError),
    #[error("the stored Link identity has an invalid length")]
    IdentityLength,
    #[error("the Link socket address is invalid")]
    BindAddress(#[from] InvalidSocketAddr),
    #[error("the Link endpoint could not start")]
    Bind(#[from] BindError),
    #[error("the Link peer could not be reached")]
    Connect(#[from] Box<ConnectError>),
    #[error("the Link stream could not be opened")]
    Stream(#[from] ConnectionError),
    #[error("the Link stream closed while reading")]
    Read(#[from] ReadExactError),
    #[error("the Link stream closed while writing")]
    Write(#[from] WriteError),
    #[error("the Link stream was already closed")]
    Finish,
    #[error("the Link peer stopped responding")]
    Timeout,
    #[error("the Link message exceeds {0} bytes")]
    FrameTooLarge(usize),
    #[error("the Link message could not be encoded")]
    Encode(#[source] serde_json::Error),
    #[error("the Link message could not be decoded")]
    Decode(#[source] serde_json::Error),
    #[error("Link protocol version {0} is unsupported")]
    Version(u16),
    #[error("the Link peer sent an unexpected message")]
    Unexpected,
    #[error("the Link peer refused the request")]
    Refused(#[from] Refusal),
    #[error("the pairing invite is invalid")]
    Invite,
    #[error("the pairing code must contain eight digits")]
    Code,
    #[error("the pairing invite expired")]
    Expired,
    #[error("confirm pairing on both devices")]
    Confirmation,
    #[error("the pairing code or QR payload did not match")]
    PairingProof,
    #[error("the peer sent an invalid SPAKE2 exchange")]
    Pake(#[source] spake2::Error),
    #[error("the pairing was declined")]
    Declined,
    #[error("the operating system could not supply randomness")]
    Random(#[source] getrandom::Error),
    #[error("the pairing QR code could not be encoded")]
    Qr(qrcode::types::QrError),
    #[error("the paired device store could not be updated")]
    DeviceStore(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("the shared library could not be read")]
    Library(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("the shared file could not be read")]
    File(#[source] io::Error),
    #[error("the Link background job could not finish")]
    Task(#[from] tokio::task::JoinError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
pub enum Refusal {
    #[error("pair this device first")]
    Unpaired,
    #[error("the pairing invite is unavailable")]
    InviteUnavailable,
    #[error("the shared file is unavailable")]
    FileUnavailable,
    #[error("the requested byte range is invalid")]
    Range,
    #[error("Companion Remote is disabled")]
    RemoteDisabled,
    #[error("Companion Remote has not been approved for this device")]
    RemotePermission,
    #[error("the remote player is unavailable")]
    RemoteUnavailable,
    #[error("the watch party is unavailable")]
    PartyUnavailable,
    #[error("send a message between 1 and 500 characters")]
    ChatLength,
    #[error("the Link service is busy")]
    Busy,
}

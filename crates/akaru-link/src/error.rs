use std::io;

use akaru_secrets::SecretError;
use iroh::endpoint::{
    BindError, ConnectError, ConnectionError, InvalidSocketAddr, ReadExactError, WriteError,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error(
        "couldn’t read this device’s identity. Unlock your system’s password store and try again"
    )]
    Secret(#[from] SecretError),
    #[error("the stored Link identity has an invalid length")]
    IdentityLength,
    #[error("the Link socket address is invalid")]
    BindAddress(#[from] InvalidSocketAddr),
    #[error("Akaru Link couldn’t start. Restart Akaru")]
    Bind(#[from] BindError),
    #[error("couldn’t reach the other device. Check that Akaru is open there")]
    Connect(#[from] Box<ConnectError>),
    #[error("the connection to the other device was lost")]
    Stream(#[from] ConnectionError),
    #[error("the connection to the other device was lost")]
    Read(#[from] ReadExactError),
    #[error("the connection to the other device was lost")]
    Write(#[from] WriteError),
    #[error("the connection to the other device was lost")]
    Finish,
    #[error("the other device stopped answering")]
    Timeout,
    #[error("the Link message exceeds {0} bytes")]
    FrameTooLarge(usize),
    #[error("the Link message could not be encoded")]
    Encode(#[source] serde_json::Error),
    #[error("the Link message could not be decoded")]
    Decode(#[source] serde_json::Error),
    #[error("both devices need the same version of Akaru")]
    Version(u16),
    #[error("the other device sent something Akaru doesn’t understand")]
    Unexpected,
    #[error("{name} is too old for this. Update Akaru there")]
    TooOld { name: String },
    #[error("the other device said no")]
    Refused(#[from] Refusal),
    #[error("this invite doesn’t work. Create a new one")]
    Invite,
    #[error("the code has eight digits")]
    Code,
    #[error("the invite has expired. Create a new one")]
    Expired,
    #[error("confirm on both devices")]
    Confirmation,
    #[error("wrong code. Check it, or create a new invite")]
    PairingProof,
    #[error("pairing failed. Create a new invite")]
    Pake(#[source] spake2::Error),
    #[error("the other device declined")]
    Declined,
    #[error("the operating system could not supply randomness")]
    Random(#[source] getrandom::Error),
    #[error("couldn’t create the QR code. Try again")]
    Qr(qrcode::types::QrError),
    #[error("couldn’t save your paired devices. Try again")]
    DeviceStore(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("couldn’t open the shared library")]
    Library(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("couldn’t open the shared file")]
    File(#[source] io::Error),
    #[error("something went wrong with Akaru Link. Try again")]
    Task(#[from] tokio::task::JoinError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
pub enum Refusal {
    #[error("pair this device first")]
    Unpaired,
    #[error("this invite is no longer available. Create a new one")]
    InviteUnavailable,
    #[error("the shared file is no longer available")]
    FileUnavailable,
    #[error("the requested byte range is invalid")]
    Range,
    #[error("remote control is off on the other device")]
    RemoteDisabled,
    #[error("this device isn’t allowed to control the other one")]
    RemotePermission,
    #[error("nothing is playing on the other device")]
    RemoteUnavailable,
    #[error("the watch party has ended")]
    PartyUnavailable,
    #[error("a message can have up to 500 characters")]
    ChatLength,
    #[error("the other device is busy. Try again")]
    Busy,
    #[error("Akaru Host is off on the other device")]
    HostDisabled,
    #[error("this voice isn’t on the other device")]
    VoiceUnavailable,
    #[error("the other device can’t read a line this long")]
    Line,
    #[error("the other device couldn’t read this line")]
    Speech,
}

mod error;
mod library;
mod pairing;
mod party;
mod protocol;
mod service;
mod voices;

pub use akaru_secrets::SecretStore;
pub use iroh::{EndpointAddr, EndpointId, RelayMode};

pub use crate::{
    error::{LinkError, Refusal},
    library::{
        ByteRange, LIBRARY_PAGE_SIZE, LibraryError, LibraryPage, MAX_RANGE, SharedFile,
        SharedLibrary, open_shared_file,
    },
    pairing::{InviteText, PairInvite, PairQr, PairStatus, Pairing},
    party::{
        ChatMessage, DriftCorrection, PARTY_TICK, PartySnapshot, PlaybackSample, correct_drift,
    },
    service::{DeviceStore, Link, LinkOptions, PairedDevice, Peer, RemoteCommand, RemoteRequest},
    voices::{
        MAX_LINE, OfferedModel, OfferedVoice, Pronunciation, SharedVoices, Speaking, SpeechOrder,
        SpokenPart, SpokenWord, VoiceOffer,
    },
};

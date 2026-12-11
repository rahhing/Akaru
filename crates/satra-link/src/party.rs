use std::{
    collections::{HashSet, VecDeque},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{EndpointId, Refusal, SharedFile};

pub const PARTY_TICK: Duration = Duration::from_millis(500);
const DEAD_BAND_MS: u64 = 350;
const SEEK_AFTER_MS: u64 = 2_000;
const RATE_NUDGE: f64 = 0.04;
const CHAT_HISTORY: usize = 100;
const PARTICIPANT_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlaybackSample {
    pub position_ms: u64,
    pub playing: bool,
}

impl PlaybackSample {
    pub fn advance(self, elapsed: Duration) -> Self {
        Self {
            position_ms: if self.playing {
                self.position_ms.saturating_add(elapsed.as_millis() as u64)
            } else {
                self.position_ms
            },
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DriftCorrection {
    pub playing: bool,
    pub rate: f64,
    pub seek_ms: Option<u64>,
}

pub fn correct_drift(local: PlaybackSample, host: PlaybackSample) -> DriftCorrection {
    let drift = host.position_ms.abs_diff(local.position_ms);
    let direction = if host.position_ms > local.position_ms {
        1.0
    } else {
        -1.0
    };
    let seek = drift > SEEK_AFTER_MS;

    let nudge = host.playing && drift > DEAD_BAND_MS && !seek;

    DriftCorrection {
        playing: host.playing,
        rate: if nudge {
            1.0 + direction * RATE_NUDGE
        } else {
            1.0
        },
        seek_ms: seek.then_some(host.position_ms),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ChatMessage {
    pub sender: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PartySnapshot {
    pub id: [u8; 16],
    pub file: SharedFile,
    pub participant_count: usize,
    pub joined: bool,
    pub playback: PlaybackSample,
    pub chat: Vec<ChatMessage>,
}

pub(crate) struct Party {
    id: [u8; 16],
    file: SharedFile,
    invited: HashSet<EndpointId>,
    joined: Vec<(EndpointId, Instant)>,
    sample: PlaybackSample,
    sampled_at: Instant,
    chat: VecDeque<ChatMessage>,
}

impl Party {
    pub(crate) fn new(id: [u8; 16], file: SharedFile) -> Self {
        Self {
            id,
            file,
            invited: HashSet::new(),
            joined: Vec::new(),
            sample: PlaybackSample {
                position_ms: 0,
                playing: false,
            },
            sampled_at: Instant::now(),
            chat: VecDeque::new(),
        }
    }

    pub(crate) fn invite(&mut self, peer: EndpointId) {
        self.invited.insert(peer);
    }

    pub(crate) fn revoke(&mut self, peer: EndpointId) {
        self.invited.remove(&peer);
        self.leave(peer);
    }

    pub(crate) fn join(&mut self, peer: EndpointId) -> Result<PartySnapshot, Refusal> {
        if !self.invited.contains(&peer) {
            return Err(Refusal::PartyUnavailable);
        }

        self.leave(peer);
        self.joined.push((peer, Instant::now()));

        self.snapshot(Some(peer)).ok_or(Refusal::PartyUnavailable)
    }

    pub(crate) fn leave(&mut self, peer: EndpointId) {
        self.joined.retain(|(id, _)| *id != peer);
    }

    pub(crate) fn sample(&mut self, sample: PlaybackSample) {
        self.sample = sample;
        self.sampled_at = Instant::now();
    }

    pub(crate) fn chat(
        &mut self,
        peer: Option<EndpointId>,
        sender: String,
        text: &str,
    ) -> Result<(), Refusal> {
        self.prune();

        if peer.is_some_and(|peer| !self.joined.iter().any(|(id, _)| *id == peer)) {
            return Err(Refusal::PartyUnavailable);
        }

        let text: String = text.trim().chars().filter(|ch| !ch.is_control()).collect();

        if text.is_empty() || text.chars().count() > 500 {
            return Err(Refusal::ChatLength);
        }
        if self.chat.len() == CHAT_HISTORY {
            self.chat.pop_front();
        }

        self.chat.push_back(ChatMessage { sender, text });

        Ok(())
    }

    pub(crate) fn snapshot(&mut self, peer: Option<EndpointId>) -> Option<PartySnapshot> {
        self.prune();

        if peer.is_some_and(|peer| !self.invited.contains(&peer)) {
            return None;
        }

        let joined = peer.is_none_or(|peer| {
            self.joined.iter_mut().any(|(id, seen)| {
                if *id != peer {
                    return false;
                }

                *seen = Instant::now();

                true
            })
        });

        Some(PartySnapshot {
            id: self.id,
            file: self.file.clone(),
            participant_count: self.joined.len() + 1,
            joined,
            playback: self
                .sample
                .advance(self.sampled_at.elapsed().min(PARTICIPANT_TIMEOUT)),
            chat: if joined {
                self.chat.iter().cloned().collect()
            } else {
                Vec::new()
            },
        })
    }

    fn prune(&mut self) {
        self.joined
            .retain(|(_, seen)| seen.elapsed() <= PARTICIPANT_TIMEOUT);
    }
}

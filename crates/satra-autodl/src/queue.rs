use std::path::PathBuf;

use satra_types::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{MatchHint, MatchedEpisodes, Target};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct QueueItem {
    pub id: u64,
    pub rule: u64,
    pub title: String,
    pub release: String,
    pub provider: String,
    pub resolution: Option<u16>,
    pub hint: MatchHint,
    pub score: i32,
    pub seeders: Option<u32>,
    pub ready_at: Timestamp,
    pub added_at: Timestamp,
    pub updated_at: Timestamp,
    pub source_secret: String,
    pub destination: Destination,
    pub state: QueueState,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Destination {
    pub target: Target,
    pub root: Option<PathBuf>,
    pub client_directory: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum QueueState {
    Queued,
    Preparing,
    Running(Ticket),
    Finished,
    Failed {
        reason: Failure,
        ticket: Option<Ticket>,
    },
}

impl QueueState {
    pub fn pending(&self) -> bool {
        matches!(self, Self::Queued | Self::Preparing | Self::Running(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Ticket {
    Downloads(Vec<String>),
    External {
        hash: String,
    },
    Debrid {
        account: satra_types::DebridProvider,
        torrent: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
pub enum Failure {
    #[error("Torrent source is unavailable")]
    Source,
    #[error("Could not read the torrent metadata")]
    Metadata,
    #[error("No video could be matched to the rule")]
    NoFiles,
    #[error("Configure the selected client or debrid account in Streaming settings")]
    ClientConfiguration,
    #[error("The torrent client could not be reached or rejected the request")]
    Client,
    #[error("The torrent client reported a failed transfer")]
    Transfer,
    #[error("The download in Satra failed or was removed")]
    Download,
    #[error("The completed files were unavailable in the selected library folder")]
    Library,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Transition {
    Prepare,
    Start(Ticket),
    Track(Ticket),
    Finish,
    Fail(Failure),
    Retry,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InvalidTransition {
    #[error("the action is unavailable for the current queue item state")]
    State {
        state: QueueState,
        action: Transition,
    },
}

impl QueueItem {
    pub fn same_episode(&self, hint: &MatchHint) -> bool {
        self.hint.title == hint.title
            && match (&self.hint.episodes, &hint.episodes) {
                (
                    MatchedEpisodes::Single { episode: left, .. },
                    MatchedEpisodes::Single { episode: right, .. },
                ) => left == right,
                (left, right) => left == right,
            }
    }

    pub fn transition(
        &mut self,
        action: Transition,
        now: Timestamp,
    ) -> Result<(), InvalidTransition> {
        self.state = match (&self.state, action) {
            (QueueState::Queued, Transition::Prepare) if now >= self.ready_at => {
                QueueState::Preparing
            }
            (QueueState::Preparing, Transition::Start(ticket)) => QueueState::Running(ticket),
            (QueueState::Running(_), Transition::Track(ticket)) => QueueState::Running(ticket),
            (QueueState::Running(_), Transition::Finish) => QueueState::Finished,
            (QueueState::Preparing, Transition::Fail(reason)) => QueueState::Failed {
                reason,
                ticket: None,
            },
            (QueueState::Running(ticket), Transition::Fail(reason)) => QueueState::Failed {
                reason,
                ticket: Some(ticket.clone()),
            },
            (
                QueueState::Failed {
                    ticket: Some(ticket),
                    ..
                },
                Transition::Retry,
            ) => QueueState::Running(ticket.clone()),
            (QueueState::Failed { ticket: None, .. }, Transition::Retry) => QueueState::Queued,
            (state, action) => {
                return Err(InvalidTransition::State {
                    state: state.clone(),
                    action,
                });
            }
        };
        self.updated_at = now;

        Ok(())
    }
}

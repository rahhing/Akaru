use akaru_servers::{
    LibraryChange, LibraryEvents, Message, ServerResult, SocketError, number, scalar,
};
use akaru_types::{LibraryId, ServerItemId};
use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::Value;
use tokio::sync::broadcast;

use crate::{PlexClient, rows};

impl PlexClient {
    pub fn receive_library_frame(&self, frame: &str) -> bool {
        let Ok(body) = serde_json::from_str::<Value>(frame) else {
            return false;
        };

        let container = &body["NotificationContainer"];

        if container["type"].as_str() != Some("timeline") {
            return false;
        }

        let mut change = LibraryChange {
            libraries: Vec::new(),
            added: Vec::new(),
            updated: Vec::new(),
            removed: Vec::new(),
        };
        let mut matched = false;

        for entry in rows(&container["TimelineEntry"]) {
            if entry["identifier"].as_str() != Some("com.plexapp.plugins.library")
                || number(&entry["state"]) != Some(5)
            {
                continue;
            }

            matched = true;

            if let Some(library) = scalar(&entry["sectionID"]) {
                change.libraries.push(LibraryId::new(library));
            }

            if let Some(id) = scalar(&entry["itemID"]) {
                let id = ServerItemId::new(id);

                if scalar(&entry["type"]).as_deref() == Some("-1") {
                    change.removed.push(id);
                } else {
                    change.added.push(id.clone());
                    change.updated.push(id);
                }
            }
        }

        if matched {
            self.connection.apply_library_change(change);
        }

        matched
    }
}

#[async_trait]
impl LibraryEvents for PlexClient {
    fn subscribe(&self) -> broadcast::Receiver<LibraryChange> {
        self.connection.subscribe()
    }

    async fn listen(&self) -> ServerResult<()> {
        let mut socket = self
            .connection
            .socket("/:/websockets/notifications", &[])
            .await?;

        while let Some(message) = socket.next().await {
            match message {
                Ok(Message::Text(frame)) => {
                    self.receive_library_frame(frame.as_ref());
                }
                Ok(Message::Close(_)) => break,
                Err(_) => return Err(SocketError::Disconnected.into()),
                Ok(_) => {}
            }
        }

        Ok(())
    }
}

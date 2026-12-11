use std::time::Duration;

use akaru_servers::{
    LibraryChange, LibraryEvents, MediaRequest, Message, ServerFeature, ServerResult, number,
    scalar,
};
use akaru_types::{LibraryId, ServerItemId};
use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{
    sync::broadcast,
    time::{Interval, interval},
};

use crate::{MediaBrowserClient, rows};

impl MediaBrowserClient {
    pub fn receive_library_frame(&self, frame: &str) -> bool {
        let Ok(body) = serde_json::from_str::<Value>(frame) else {
            return false;
        };

        if body["MessageType"] != "LibraryChanged" || !body["Data"].is_object() {
            return false;
        }

        let data = &body["Data"];
        let libraries = rows(&data["CollectionFolders"])
            .iter()
            .filter_map(scalar)
            .map(LibraryId::new)
            .collect();
        let added = changed_items(data, ["ItemsAdded", "FoldersAddedTo"]);
        let removed = changed_items(data, ["ItemsRemoved", "FoldersRemovedFrom"]);
        let updated = changed_items(data, ["ItemsUpdated"]);

        self.connection.apply_library_change(LibraryChange {
            libraries,
            added,
            updated,
            removed,
        });

        true
    }

    async fn register_events(&self) -> ServerResult<()> {
        if self
            .profile
            .supports(ServerFeature::DeviceRegistrationForEvents)
        {
            let request = MediaRequest::write("POST", "/Sessions/Capabilities/Full").body(json!({
                "PlayableMediaTypes": ["Video", "Audio"],
                "SupportedCommands": [],
                "SupportsMediaControl": false,
                "SupportsSync": false
            }));

            self.connection.request(request).await?;
        }

        Ok(())
    }
}

fn changed_items<const N: usize>(data: &Value, fields: [&str; N]) -> Vec<ServerItemId> {
    fields
        .into_iter()
        .flat_map(|key| rows(&data[key]))
        .filter_map(scalar)
        .map(ServerItemId::new)
        .collect()
}

#[async_trait]
impl LibraryEvents for MediaBrowserClient {
    fn subscribe(&self) -> broadcast::Receiver<LibraryChange> {
        self.connection.subscribe()
    }

    async fn listen(&self) -> ServerResult<()> {
        self.register_events().await?;

        let query = [
            (
                self.dialect.socket_token_param().to_owned(),
                self.token.reveal().to_owned(),
            ),
            ("deviceId".to_owned(), self.client.installation_id()),
        ];
        let mut socket = self
            .connection
            .socket(self.dialect.websocket_path(), &query)
            .await?;
        let mut keep_alive: Option<Interval> = None;

        loop {
            tokio::select! {
                frame = socket.next() => {
                    match frame {
                        Some(Ok(Message::Text(frame))) => {
                            if !self.receive_library_frame(frame.as_ref())
                                && let Ok(body) = serde_json::from_str::<Value>(frame.as_ref())
                                && body["MessageType"] == "ForceKeepAlive"
                            {
                                keep_alive = Some(interval(Duration::from_secs((number(&body["Data"]).unwrap_or(60) / 2).clamp(10, 300))));
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => return Ok(()),
                        Some(Err(_)) => return Err(akaru_servers::SocketError::Disconnected.into()),
                        Some(Ok(_)) => {}
                    }
                }
                () = async {
                    if let Some(interval) = &mut keep_alive {
                        interval.tick().await;
                    }
                }, if keep_alive.is_some() => {
                    socket.send(Message::Text(r#"{"MessageType":"KeepAlive"}"#.into())).await
                        .map_err(|_| akaru_servers::SocketError::Disconnected)?;
                }
            }
        }
    }
}

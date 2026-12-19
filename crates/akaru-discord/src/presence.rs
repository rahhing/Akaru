use std::{collections::HashMap, time::Duration};

use tokio::{runtime::Handle, sync::watch, task::JoinHandle, time};

use crate::{Activity, Connection, Endpoint, IpcError, ipc::EndpointId};

pub const CLIENT_ID: &str = "1583620186580189247";

const RETRY_AFTER: Duration = Duration::from_secs(20);

pub struct Presence {
    desired: watch::Sender<Option<Activity>>,
    task: JoinHandle<()>,
}

impl Presence {
    pub fn start(runtime: &Handle, client_id: &str, endpoints: Vec<Endpoint>) -> Self {
        let (desired, wanted) = watch::channel(None);
        let task = runtime.spawn(run(client_id.to_owned(), endpoints, wanted));

        Self { desired, task }
    }

    pub fn set(&self, activity: Option<Activity>) {
        self.desired.send_if_modified(|current| {
            if *current == activity {
                return false;
            }

            *current = activity;
            true
        });
    }

    pub async fn stop(self) {
        drop(self.desired);

        let _ = self.task.await;
    }
}

async fn run(
    client_id: String,
    endpoints: Vec<Endpoint>,
    mut wanted: watch::Receiver<Option<Activity>>,
) {
    let mut clients = HashMap::<EndpointId, JoinHandle<Result<(), IpcError>>>::new();

    loop {
        let active = wanted.borrow_and_update().is_some();

        if active {
            clients.retain(|_, task| !task.is_finished());

            for endpoint in &endpoints {
                if let Some(id) = endpoint.identity() {
                    clients.entry(id).or_insert_with(|| {
                        tokio::spawn(serve(endpoint.clone(), client_id.clone(), wanted.clone()))
                    });
                }
            }
        }

        tokio::select! {
            changed = wanted.changed() => {
                if changed.is_err() {
                    break;
                }
            }
            () = time::sleep(RETRY_AFTER), if active => {}
        }
    }

    for task in clients.into_values() {
        let _ = task.await;
    }
}

async fn serve(
    endpoint: Endpoint,
    client_id: String,
    mut wanted: watch::Receiver<Option<Activity>>,
) -> Result<(), IpcError> {
    let mut connection = Connection::open(&endpoint, &client_id).await?;
    let mut showing = false;

    loop {
        let activity = wanted.borrow_and_update().as_ref().map(Activity::payload);

        if wanted.has_changed().is_err() {
            break;
        }
        if activity.is_some() || showing {
            showing = activity.is_some();
            connection.set_activity(activity).await?;
        }

        loop {
            tokio::select! {
                _ = wanted.changed() => break,
                ready = connection.readable() => {
                    ready?;
                    connection.handle_event().await?;
                }
            }
        }
    }

    if showing {
        connection.set_activity(None).await?;
    }

    Ok(())
}

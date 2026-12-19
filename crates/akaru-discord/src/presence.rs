use std::{collections::HashMap, time::Duration};

use tokio::{runtime::Handle, sync::watch, task::JoinHandle, time};

use crate::{Activity, Connection, Endpoint, IpcError, ipc::EndpointId};

pub const CLIENT_ID: &str = "1583620186580189247";

const RETRY_AFTER: Duration = Duration::from_secs(20);
const UPDATE_GRACE: Duration = Duration::from_millis(150);
const CLEAR_TIMEOUT: Duration = Duration::from_millis(750);
const CLEAR_RETRY: Duration = Duration::from_millis(200);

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
    let mut clients = HashMap::<EndpointId, JoinHandle<()>>::new();

    loop {
        let active = wanted.borrow_and_update().is_some();

        if active {
            clients.retain(|_, task| !task.is_finished());

            for endpoint in &endpoints {
                if let Some(id) = endpoint.identity() {
                    clients.entry(id).or_insert_with_key(|id| {
                        tokio::spawn(serve(
                            endpoint.clone(),
                            id.clone(),
                            client_id.clone(),
                            wanted.clone(),
                        ))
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
    id: EndpointId,
    client_id: String,
    mut wanted: watch::Receiver<Option<Activity>>,
) {
    let mut needs_clear = false;
    let mut failures = 0;

    loop {
        let active = wanted.borrow_and_update().is_some() && wanted.has_changed().is_ok();

        if !active && !needs_clear {
            if wanted.changed().await.is_err() {
                return;
            }
            continue;
        }

        let connection = if active {
            if endpoint.identity().as_ref() != Some(&id) {
                return;
            }

            failures = 0;

            let mut interrupt = wanted.clone();

            tokio::select! {
                result = publish(&endpoint, &client_id, &mut wanted, &mut needs_clear) => result.ok(),
                () = async {
                    let _ = interrupt.wait_for(Option::is_none).await;
                    time::sleep(UPDATE_GRACE).await;
                } => continue,
            }
        } else {
            None
        };

        if wanted.has_changed().is_ok() && wanted.borrow().is_some() {
            tokio::select! {
                _ = wanted.changed() => {}
                () = time::sleep(RETRY_AFTER) => {}
            }
            continue;
        }

        if !needs_clear {
            continue;
        }

        let clearing = clear(&endpoint, &client_id, connection);

        if matches!(time::timeout(CLEAR_TIMEOUT, clearing).await, Ok(Ok(()))) {
            needs_clear = false;
            continue;
        }

        failures += 1;
        if wanted.has_changed().is_err() && failures >= 2 {
            return;
        }

        let delay = if failures == 1 {
            CLEAR_RETRY
        } else {
            RETRY_AFTER
        };

        tokio::select! {
            _ = wanted.changed() => {}
            () = time::sleep(delay) => {}
        }
    }
}

async fn publish(
    endpoint: &Endpoint,
    client_id: &str,
    wanted: &mut watch::Receiver<Option<Activity>>,
    needs_clear: &mut bool,
) -> Result<Connection, IpcError> {
    let mut connection = Connection::open(endpoint, client_id).await?;

    loop {
        let Some(activity) = wanted.borrow_and_update().as_ref().map(Activity::payload) else {
            return Ok(connection);
        };

        if wanted.has_changed().is_err() {
            return Ok(connection);
        }

        let mut interrupt = wanted.clone();

        *needs_clear = true;
        connection
            .set_activity_until(Some(activity), async {
                let _ = interrupt.wait_for(Option::is_none).await;
            })
            .await?;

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
}

async fn clear(
    endpoint: &Endpoint,
    client_id: &str,
    connection: Option<Connection>,
) -> Result<(), IpcError> {
    let mut connection = match connection {
        Some(connection) => connection,
        None => Connection::open(endpoint, client_id).await?,
    };

    connection.set_activity(None).await
}

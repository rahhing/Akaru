use std::time::Duration;

use tokio::{runtime::Handle, sync::watch, task::JoinHandle, time};

use crate::{Activity, Connection, Endpoint};

pub const CLIENT_ID: &str = "1453773470306402439";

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
    let mut connection: Option<Connection> = None;
    let mut shown: Option<Activity> = None;

    loop {
        let desired = wanted.borrow_and_update().clone();

        if desired != shown {
            if connection.is_none() && desired.is_some() {
                connection = Connection::open(&endpoints, &client_id).await.ok();
            }

            if let Some(open) = connection.as_mut() {
                match open
                    .set_activity(desired.as_ref().map(Activity::payload))
                    .await
                {
                    Ok(()) => shown = desired,
                    Err(_) => {
                        connection = None;
                        shown = None;
                    }
                }
            } else if desired.is_none() {
                shown = None;
            }
        }

        let settled = shown == *wanted.borrow();

        tokio::select! {
            changed = wanted.changed() => {
                if changed.is_err() {
                    break;
                }
            }
            () = time::sleep(RETRY_AFTER), if !settled => {}
        }
    }

    if let Some(mut open) = connection
        && shown.is_some()
    {
        let _ = open.set_activity(None).await;
    }
}

use std::time::Duration;

use ashpd::desktop::{
    Request,
    inhibit::{InhibitFlags, InhibitOptions, InhibitProxy},
};
use tokio::{runtime::Handle, sync::watch, time::timeout};

use super::Mode;

const PORTAL_WAIT: Duration = Duration::from_secs(3);

pub struct Inhibitor(watch::Sender<Option<Mode>>);

impl Inhibitor {
    pub fn new(runtime: &Handle) -> Self {
        let (sender, receiver) = watch::channel(None);

        runtime.spawn(run(receiver));
        Self(sender)
    }

    pub(super) fn set(&self, mode: Option<Mode>) {
        self.0.send_replace(mode);
    }
}

async fn run(mut requested: watch::Receiver<Option<Mode>>) {
    let mut previous: Option<Request<()>> = None;
    let mut connection = None;

    while requested.changed().await.is_ok() {
        let mode = *requested.borrow_and_update();
        let held = match mode {
            Some(mode) => {
                if connection.is_none() {
                    connection = timeout(PORTAL_WAIT, InhibitProxy::new())
                        .await
                        .ok()
                        .and_then(Result::ok);
                }

                match &connection {
                    Some(proxy) => acquire(proxy, mode).await,
                    None => None,
                }
            }
            None => None,
        };

        if let Some(request) = previous.take() {
            let _ = timeout(PORTAL_WAIT, request.close()).await;
        }

        previous = held;
    }

    if let Some(request) = previous {
        let _ = timeout(PORTAL_WAIT, request.close()).await;
    }
}

async fn acquire(proxy: &InhibitProxy, mode: Mode) -> Option<Request<()>> {
    let flags = match mode {
        Mode::Audio => InhibitFlags::SUSPEND,
        Mode::Video => InhibitFlags::SUSPEND | InhibitFlags::IDLE,
    };
    let options = InhibitOptions::default().set_reason("Akaru is playing media");

    timeout(PORTAL_WAIT, proxy.inhibit(None, flags, options))
        .await
        .ok()?
        .ok()
}

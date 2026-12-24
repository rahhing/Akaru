use std::{
    future::Future,
    sync::{Arc, Weak},
    time::Duration,
};

use tokio::select;

use super::{Media, MediaProfile};

const FIRST_DELAY: Duration = Duration::from_secs(10);
const LONGEST_DELAY: Duration = Duration::from_secs(5 * 60);

pub(super) fn keep_connected(
    media: &Arc<Media>,
    profile: &Arc<MediaProfile>,
) -> impl Future<Output = ()> + Send + 'static {
    let wake = profile.retry_servers.clone();
    let device = media.device().clone();
    let owners = Owners {
        media: Arc::downgrade(media),
        profile: Arc::downgrade(profile),
    };

    async move {
        owners.connect_first().await;

        let mut delay = FIRST_DELAY;

        while let Some(expects_a_server) = owners.expect_a_server() {
            let asked = if expects_a_server {
                select! {
                    () = wake.notified() => true,
                    () = device.until_back() => true,
                    () = device.pause_between_refreshes(delay) => false,
                }
            } else {
                wake.notified().await;
                true
            };

            delay = if asked {
                FIRST_DELAY
            } else {
                (delay * 2).min(LONGEST_DELAY)
            };
            owners.connect_missing().await;
        }
    }
}

struct Owners {
    media: Weak<Media>,
    profile: Weak<MediaProfile>,
}

impl Owners {
    fn upgrade(&self) -> Option<(Arc<Media>, Arc<MediaProfile>)> {
        self.media.upgrade().zip(self.profile.upgrade())
    }

    fn expect_a_server(&self) -> Option<bool> {
        self.upgrade()
            .map(|(media, profile)| profile.expects_a_server(&media))
    }

    async fn connect_first(&self) {
        if let Some((media, profile)) = self.upgrade() {
            let _ = profile.restore(&media).await;
        }
    }

    async fn connect_missing(&self) {
        if let Some((media, profile)) = self.upgrade()
            && profile.expects_a_server(&media)
        {
            let _ = profile.restore_saved(&media).await;
        }
    }
}

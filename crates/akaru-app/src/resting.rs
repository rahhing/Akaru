use std::{
    mem,
    sync::{Arc, Weak},
    time::Duration,
};

use akaru_core::ScopeClosed;
use akaru_device::{Condition, Device};
use akaru_downloads::{Coverage, Pace, Traffic};

use crate::App;

const ON_SHOW: Pace = Pace {
    tell: Duration::from_secs(1),
    keep: Duration::from_secs(5),
};
const OUT_OF_SIGHT: Pace = Pace {
    tell: Duration::from_secs(5),
    keep: Duration::from_secs(15),
};

impl App {
    pub fn spare_the_device(self: &Arc<Self>) -> Result<(), ScopeClosed> {
        self.spare(self.device.condition());
        self.downloads.set_coverage(Coverage::Patchy);

        let _sparing = self
            .scope
            .spawn(follow(Arc::downgrade(self), self.device.clone()))?;
        let _forgetting = self
            .scope
            .spawn(forget_pixels(Arc::downgrade(self), self.device.clone()))?;

        Ok(())
    }

    pub fn close_link(&self) {
        self.link.suspend(&self.scope.runtime());
    }

    fn spare(&self, condition: Condition) {
        self.downloads.share_torrents(condition.shares_torrents());
        self.downloads.set_traffic(traffic(condition));
        self.downloads.set_pace(if condition.shown {
            ON_SHOW
        } else {
            OUT_OF_SIGHT
        });
    }
}

async fn follow(app: Weak<App>, device: Device) {
    let mut conditions = device.watch();

    let mut last = *conditions.borrow();

    conditions.mark_changed();

    while conditions.changed().await.is_ok() {
        let condition = *conditions.borrow_and_update();
        let before = mem::replace(&mut last, condition);
        let Some(app) = app.upgrade() else {
            return;
        };

        app.spare(condition);
        app.streaming
            .torrents
            .share(condition.shares_torrents())
            .await;

        if let Ok(local) = app.local_profile() {
            if condition.away {
                local.rest();
            } else if before.away || condition.visit != before.visit {
                local.look_again();
            }
        }
    }
}

async fn forget_pixels(app: Weak<App>, device: Device) {
    let mut warnings = device.watch_memory();

    while warnings.changed().await.is_ok() {
        let Some(app) = app.upgrade() else {
            return;
        };

        if let Some(media) = &app.media {
            media.images.forget_pixels();
        }
    }
}

fn traffic(condition: Condition) -> Traffic {
    if condition.cut_off {
        Traffic::CutOff
    } else if condition.metered {
        Traffic::Metered
    } else if condition.low_data {
        Traffic::LowData
    } else {
        Traffic::Free
    }
}

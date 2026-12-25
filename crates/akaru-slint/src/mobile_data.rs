use std::rc::{Rc, Weak};

use akaru_app::{DownloadEvent, DownloadJob, DownloadState, MobileData, Traffic, WaitReason};
use akaru_focus::{Direction, Intent};
use slint::ComponentHandle;
use tokio::sync::broadcast::error::RecvError;

use crate::{AppWindow, MobileDataQuestion, focus, keys::Pressed, pages::Context};

fn waits_for_wifi(job: &DownloadJob) -> bool {
    job.state
        == DownloadState::Waiting {
            reason: WaitReason::NoWifi,
        }
}

fn has_to_ask(ctx: &Context) -> bool {
    let engine = ctx.app.downloads_engine();

    engine.traffic() == Traffic::Metered
        && engine.mobile_data() == MobileData::Unasked
        && ctx.app.device().condition().shown
        && ctx.app.downloads().is_ok_and(|jobs| {
            jobs.iter()
                .any(|job| waits_for_wifi(job) && !engine.is_automatic(&job.global_key))
        })
}

fn refresh(ctx: &Context) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let question = ui.global::<MobileDataQuestion>();
    let asks = has_to_ask(ctx);

    if asks && !question.get_asked() {
        question.set_agree_selected(false);
    }
    question.set_asked(asks);
}

pub(crate) fn bind(ctx: &Rc<Context>, ui: &AppWindow) {
    if !ctx.app.device().is_handheld() {
        return;
    }

    let weak = Rc::downgrade(ctx);

    ui.global::<MobileDataQuestion>().on_answer(move |agreed| {
        let Some(ctx) = weak.upgrade() else { return };
        let answer = if agreed {
            MobileData::Allowed
        } else {
            MobileData::OnlyWifi
        };

        if let Err(error) = ctx.app.set_mobile_data(answer) {
            ctx.toast(&crate::text::explain(&error));
        }
        refresh(&ctx);
    });

    ask_when_a_download_waits(ctx);
    ask_when_the_device_changes(ctx);
}

fn ask_when_a_download_waits(ctx: &Rc<Context>) {
    let weak = Rc::downgrade(ctx);
    let mut events = ctx.app.subscribe_downloads();

    let _listening = slint::spawn_local(async move {
        loop {
            let concerns = match events.recv().await {
                Ok(DownloadEvent::Updated(job)) => waits_for_wifi(&job),
                Ok(DownloadEvent::Removed { .. }) | Err(RecvError::Lagged(_)) => true,
                Ok(_) => false,
                Err(RecvError::Closed) => return,
            };

            if !concerns {
                continue;
            }
            if !ask(&weak) {
                return;
            }
        }
    });
}

fn ask_when_the_device_changes(ctx: &Rc<Context>) {
    let weak = Rc::downgrade(ctx);
    let mut conditions = ctx.app.device().watch();

    let _listening = slint::spawn_local(async move {
        while conditions.changed().await.is_ok() {
            if !ask(&weak) {
                return;
            }
        }
    });
}

fn ask(ctx: &Weak<Context>) -> bool {
    let Some(ctx) = ctx.upgrade() else {
        return false;
    };

    refresh(&ctx);
    true
}

pub(crate) fn key(ui: &AppWindow, pressed: &Pressed) -> bool {
    let question = ui.global::<MobileDataQuestion>();

    if !question.get_asked() {
        return false;
    }
    if !pressed.repeat {
        focus::show_after_a_touch(ui, pressed);

        match pressed.routed().intent {
            Some(Intent::Move(Direction::Left)) => question.set_agree_selected(false),
            Some(Intent::Move(Direction::Right)) => question.set_agree_selected(true),
            Some(Intent::Back | Intent::Dismiss) => question.invoke_answer(false),
            Some(Intent::Activate) => question.invoke_answer(question.get_agree_selected()),
            _ => {}
        }
    }
    true
}

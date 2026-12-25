use std::{error::Error, rc::Rc};

use akaru_app::{DownloadsTab, SettingsTab};
use akaru_focus::{Flow, Row};
use slint::ComponentHandle;

use super::{Context, Page};
use crate::{
    AppWindow, MyListsData, Notice, NoticeAct, NoticeKind, Notices,
    focus::{self, PageFocus},
    form,
};

pub(crate) const ROW: i32 = 2_000_000_000;

pub(crate) fn bind(ctx: &Rc<Context>, ui: &AppWindow) {
    let weak = Rc::downgrade(ctx);

    ui.global::<Notices>().on_act(move |act| {
        let Some(ctx) = weak.upgrade() else { return };

        match act {
            NoticeAct::None => {}
            NoticeAct::Retry => ctx.reload(),
            NoticeAct::Downloads if form::is_touched(&ctx.ui) => go_online(&ctx),
            NoticeAct::Downloads => ctx.open(Page::Downloads(DownloadsTab::Queue)),
            NoticeAct::Servers => ctx.open(Page::Settings(SettingsTab::MediaServers)),
            NoticeAct::Accounts => ctx.open(Page::Accounts),
            NoticeAct::Extensions => ctx.open(Page::Extensions(Default::default())),
            NoticeAct::Libraries => ctx.open(Page::Libraries),
            NoticeAct::Discover => ctx.open(Page::Discover),
            NoticeAct::Manga => ctx.open(Page::Manga),
            NoticeAct::Settings => ctx.open(Page::Settings(SettingsTab::App)),
            NoticeAct::Filters => {
                if let Some(ui) = ctx.ui.upgrade() {
                    ui.global::<MyListsData>().invoke_reset();
                }
            }
        }
    });
}

fn go_online(ctx: &Context) {
    match ctx.app.set_offline_mode(false) {
        Ok(()) => {
            ctx.toast("Offline mode is off");
            ctx.reload();
        }
        Err(error) => ctx.toast(&crate::text::explain(&error)),
    }
}

pub(crate) fn report(subject: &str, error: &(dyn Error + 'static)) {
    tracing::warn!(error, "{subject} couldn’t be loaded");
}

pub(crate) fn loading() -> Notice {
    Notice {
        kind: NoticeKind::Loading,
        ..Default::default()
    }
}

pub(crate) fn note(
    kind: NoticeKind,
    title: &str,
    help: &str,
    action: &str,
    act: NoticeAct,
) -> Notice {
    Notice {
        kind,
        title: title.into(),
        help: help.into(),
        action: action.into(),
        act,
    }
}

pub(crate) fn empty(title: &str, help: &str, action: &str, act: NoticeAct) -> Notice {
    note(NoticeKind::Empty, title, help, action, act)
}

pub(crate) fn failed(subject: &str) -> Notice {
    note(
        NoticeKind::Failed,
        &format!("{subject} couldn’t be loaded"),
        "Check your internet connection, then try again.",
        "Try again",
        NoticeAct::Retry,
    )
}

pub(crate) fn failure(subject: &str, error: &(dyn Error + 'static)) -> Notice {
    report(subject, error);
    failed(subject)
}

pub(crate) fn partly(title: &str, subject: &str, error: &(dyn Error + 'static)) -> Notice {
    Notice {
        title: title.into(),
        ..failure(subject, error)
    }
}

pub(crate) fn offline() -> Notice {
    note(
        NoticeKind::Offline,
        "Offline mode is on",
        "Turn it off in Downloads to load this page.",
        "Open Downloads",
        NoticeAct::Downloads,
    )
}

pub(crate) fn shown(notice: &Notice) -> bool {
    !matches!(notice.kind, NoticeKind::None | NoticeKind::Loading)
}

pub(crate) fn row(notice: &Notice) -> Option<Row> {
    (shown(notice) && notice.act != NoticeAct::None)
        .then(|| Row::new(focus::row(ROW), Flow::Horizontal, focus::indexed(1)))
}

pub(crate) fn offer(focus: &std::cell::RefCell<PageFocus>, ui: &AppWindow, notice: &Notice) {
    let mut focus = focus.borrow_mut();

    focus.set_notice(notice.clone());
    focus.sync(ui);
}

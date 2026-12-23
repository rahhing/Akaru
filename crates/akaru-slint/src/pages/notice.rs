use std::{error::Error, rc::Rc};

use akaru_app::{DownloadsTab, SettingsTab};
use akaru_focus::{Flow, Row};
use slint::ComponentHandle;

use super::{Context, Page};
use crate::{
    AppWindow, Notice, NoticeAct, NoticeKind, Notices,
    focus::{self, PageFocus},
};

pub(crate) const ROW: i32 = 2_000_000_000;

pub(crate) fn bind(ctx: &Rc<Context>, ui: &AppWindow) {
    let weak = Rc::downgrade(ctx);

    ui.global::<Notices>().on_act(move |act| {
        let Some(ctx) = weak.upgrade() else { return };

        match act {
            NoticeAct::None => {}
            NoticeAct::Retry => ctx.reload(),
            NoticeAct::Downloads => ctx.open(Page::Downloads(DownloadsTab::Queue)),
            NoticeAct::Servers => ctx.open(Page::Settings(SettingsTab::MediaServers)),
            NoticeAct::Accounts => ctx.open(Page::Accounts),
            NoticeAct::Extensions => ctx.open(Page::Extensions(Default::default())),
            NoticeAct::Libraries => ctx.open(Page::Libraries),
            NoticeAct::Discover => ctx.open(Page::Discover),
            NoticeAct::Settings => ctx.open(Page::Settings(SettingsTab::App)),
        }
    });
}

pub(crate) fn report(subject: &str, error: &(dyn Error + 'static)) {
    tracing::warn!(error, "{subject} could not be loaded");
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
        &format!("{subject} could not be loaded"),
        "Check your internet connection, then try again.",
        "Try again",
        NoticeAct::Retry,
    )
}

pub(crate) fn failure(subject: &str, error: &(dyn Error + 'static)) -> Notice {
    report(subject, error);
    failed(subject)
}

pub(crate) fn offline(subject: &str) -> Notice {
    note(
        NoticeKind::Offline,
        "Offline mode is on",
        &format!("{subject} needs the internet. You can turn off offline mode in Downloads."),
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

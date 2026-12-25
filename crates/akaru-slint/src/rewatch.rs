use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    sync::{Arc, Weak},
};

use akaru_app::{AniListScope, TrackingPlayback, TrackingProfile};
use akaru_focus::{Direction, Intent};
use slint::ComponentHandle;
use tokio::sync::oneshot;

use crate::{AppWindow, RewatchData, focus, keys::Pressed, pages::Context};

struct Prompt {
    ticket: i32,
    scope: AniListScope,
    owner: Weak<TrackingProfile>,
    run: Arc<TrackingPlayback>,
    label: String,
}

#[derive(Default)]
pub struct State {
    sequence: Cell<i32>,
    queue: RefCell<VecDeque<Prompt>>,
}

pub(crate) fn listen(
    ctx: &Rc<Context>,
    owner: &Arc<TrackingProfile>,
    run: Arc<TrackingPlayback>,
    label: String,
) -> oneshot::Sender<()> {
    let (send, receive) = oneshot::channel();
    let ctx = Rc::downgrade(ctx);
    let owner = Arc::downgrade(owner);

    let _task = slint::spawn_local(async move {
        if receive.await.is_err() {
            return;
        }

        let Some(ctx) = ctx.upgrade() else { return };
        let Some(scope) = run.pending_rewatch_scope() else {
            return;
        };
        let ticket = ctx.rewatch.sequence.get().checked_add(1).unwrap_or(1);

        ctx.rewatch.sequence.set(ticket);
        ctx.rewatch.queue.borrow_mut().push_back(Prompt {
            ticket,
            scope,
            owner,
            run,
            label,
        });
        refresh(&ctx);
    });
    send
}

fn refresh(ctx: &Context) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let mut queue = ctx.rewatch.queue.borrow_mut();
    let current = ctx.app.tracking().ok();

    queue.retain(|p| {
        current
            .as_ref()
            .is_some_and(|profile| p.owner.ptr_eq(&Arc::downgrade(profile)))
            && p.run.pending_rewatch_scope() == Some(p.scope)
    });

    let data = ui.global::<RewatchData>();
    let ticket = queue.front().map_or(0, |p| p.ticket);
    if data.get_ticket() != ticket {
        if let Some(prompt) = queue.front() {
            data.set_record_selected(false);
            data.set_online(prompt.scope == AniListScope::Account);
            data.set_label(prompt.label.as_str().into());
        }
        data.set_ticket(ticket);
    }
}

pub(crate) fn bind(ctx: &Rc<Context>, ui: &AppWindow) {
    let weak = Rc::downgrade(ctx);

    ui.global::<RewatchData>().on_scope_changed(move || {
        if let Some(ctx) = weak.upgrade() {
            refresh(&ctx);
        }
    });

    let weak = Rc::downgrade(ctx);

    ui.global::<RewatchData>().on_answer(move |ticket, record| {
        let Some(ctx) = weak.upgrade() else { return };

        refresh(&ctx);

        let mut queue = ctx.rewatch.queue.borrow_mut();

        let Some(prompt) = queue.front().filter(|p| p.ticket == ticket) else {
            return;
        };

        if prompt.run.resolve_rewatch(record).is_err() && prompt.run.rewatch_pending() && record {
            drop(queue);
            ctx.toast("Couldn’t save this rewatch. Try again or skip it.");
            return;
        }
        queue.pop_front();
        drop(queue);
        refresh(&ctx);
    });
}

pub(crate) fn key(ui: &AppWindow, pressed: &Pressed) -> bool {
    let data = ui.global::<RewatchData>();
    let ticket = data.get_ticket();

    if ticket == 0 {
        return false;
    }
    if !pressed.repeat {
        focus::show_after_a_touch(ui, pressed);

        match pressed.routed().intent {
            Some(Intent::Move(Direction::Left)) => data.set_record_selected(false),
            Some(Intent::Move(Direction::Right)) => data.set_record_selected(true),
            Some(Intent::Back | Intent::Dismiss) => data.invoke_answer(ticket, false),
            Some(Intent::Activate) => data.invoke_answer(ticket, data.get_record_selected()),
            _ => {}
        }
    }
    true
}

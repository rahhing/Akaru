mod describe;
mod places;

use std::{
    cell::{Cell, RefCell},
    pin::Pin,
    time::Duration,
};

use accesskit::{
    ActionHandler, ActionRequest, ActivationHandler, NodeId, TreeId, TreeInfo, TreeUpdate,
};
use accesskit_android::InjectingAdapter;
use i_slint_core::{
    accessibility::nearest_accessible_item,
    input::FocusReason,
    items::ItemRc,
    properties::{PropertyDirtyHandler, PropertyTracker},
    window::WindowInner,
};
use jni::{
    Env, JValue,
    errors::Error,
    jni_sig, jni_str,
    objects::{JClass, JObject},
};
use slint::{ComponentHandle, Timer, Weak, android::AndroidApp};

use self::{describe::Description, places::Places};
use super::{APP, WINDOW, java::with_akaru, with_activity};
use crate::AppWindow;

const SETTLING: Duration = Duration::from_millis(100);
const SERVICE: &str = "accessibility";

type Changes = PropertyTracker<true, Changed>;

thread_local! {
    static READER: RefCell<Option<ScreenReader>> = const { RefCell::new(None) };
    static IS_AWAITED: Cell<bool> = const { Cell::new(false) };
}

struct ScreenReader {
    app: AndroidApp,
    ui: Weak<AppWindow>,
    adapter: Option<InjectingAdapter>,
    places: Places,
    changes: Pin<Box<Changes>>,
}

struct Changed;

struct Asked(Weak<AppWindow>);

pub fn connect() -> Result<(), Error> {
    with_akaru(|env, activity| activity.connect_screen_reader(env))
}

pub fn heard_connection<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
) -> Result<(), Error> {
    let (Some(app), Some(ui)) = (APP.get(), WINDOW.get()) else {
        return Ok(());
    };

    let reader = ScreenReader {
        adapter: Some(adapter(app, ui)?),
        app: app.clone(),
        ui: ui.clone(),
        places: Places::default(),
        changes: Box::pin(PropertyTracker::new_with_dirty_handler(Changed)),
    };

    READER.set(Some(reader));

    Ok(())
}

fn adapter(app: &AndroidApp, ui: &Weak<AppWindow>) -> Result<InjectingAdapter, Error> {
    with_activity(app, |env, activity| {
        let window = env
            .call_method(
                activity,
                jni_str!("getWindow"),
                jni_sig!("()Landroid/view/Window;"),
                &[],
            )?
            .l()?;
        let view = env
            .call_method(
                &window,
                jni_str!("getDecorView"),
                jni_sig!("()Landroid/view/View;"),
                &[],
            )?
            .l()?;

        Ok(InjectingAdapter::new(
            env,
            &view,
            Asked(ui.clone()),
            Asked(ui.clone()),
        ))
    })
}

impl ActivationHandler for Asked {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let _unread = self.0.upgrade_in_event_loop(|_| read_out());

        None
    }
}

impl ActionHandler for Asked {
    fn do_action(&mut self, request: ActionRequest) {
        let _undone = self.0.upgrade_in_event_loop(move |ui| {
            if let Some(item) = asked_item(request.target_node) {
                act(&ui, &item, &request);
            }
        });
    }
}

impl PropertyDirtyHandler for Changed {
    fn notify(self: Pin<&Self>) {
        if !IS_AWAITED.replace(true) {
            Timer::single_shot(SETTLING, read_out);
        }
    }
}

fn asked_item(node: NodeId) -> Option<ItemRc> {
    READER.with_borrow(|reader| reader.as_ref()?.places.item(node))
}

fn act(ui: &AppWindow, item: &ItemRc, request: &ActionRequest) {
    if request.action == accesskit::Action::Focus {
        WindowInner::from_pub(ui.window()).set_focus_item(item, true, FocusReason::PointerClick);
        return;
    }
    if let Some(action) = describe::wanted(request) {
        item.accessible_action(&action);
    }
}

fn read_out() {
    IS_AWAITED.set(false);

    READER.with_borrow_mut(|reader| {
        if let Some(reader) = reader {
            reader.read_out();
        }
    });
}

impl ScreenReader {
    fn read_out(&mut self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };

        if !self.is_listened_to() {
            drop(self.adapter.take());
            self.adapter = adapter(&self.app, &self.ui).ok();
            return;
        }

        let Self {
            adapter,
            places,
            changes,
            ..
        } = self;

        if let Some(adapter) = adapter {
            adapter.update_if_active(|| {
                changes
                    .as_ref()
                    .evaluate_as_dependency_root(|| describe_window(&ui, places))
            });
        }
    }

    fn is_listened_to(&self) -> bool {
        with_activity(&self.app, is_listened_to).unwrap_or_default()
    }
}

fn is_listened_to(env: &mut Env<'_>, activity: &JObject<'_>) -> Result<bool, Error> {
    let name = env.new_string(SERVICE)?;
    let service = env
        .call_method(
            activity,
            jni_str!("getSystemService"),
            jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
            &[JValue::Object(&name)],
        )?
        .l()?;

    env.call_method(&service, jni_str!("isEnabled"), jni_sig!("()Z"), &[])?
        .z()
}

fn describe_window(ui: &AppWindow, places: &mut Places) -> TreeUpdate {
    let window = WindowInner::from_pub(ui.window());

    window.ensure_tree_instantiated();
    window.popups_generation();
    places.forget_the_gone();

    let Some(component) = window.try_component() else {
        return TreeUpdate {
            nodes: Vec::new(),
            tree: None,
            tree_id: TreeId::ROOT,
            focus: NodeId(0),
        };
    };
    let root = ItemRc::new_root(component);
    let mut description = Description::new(ui.window().scale_factor(), places);

    let top = description.window(&root, &window.active_popups());
    let written_in = description.written_in();
    let nodes = description.finish();

    let focus = written_in
        .or_else(|| {
            let item = window.focus_item.borrow().upgrade()?;

            Some(places.node(&nearest_accessible_item(item)))
        })
        .filter(|focus| nodes.iter().any(|(node, _)| node == focus))
        .unwrap_or(top);

    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(top)),
        tree_id: TreeId::ROOT,
        focus,
    }
}

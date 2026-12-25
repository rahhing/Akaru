use std::sync::OnceLock;

use objc2::{ClassType, MainThreadOnly, define_class, msg_send, rc::Retained};
use objc2_foundation::{NSObject, NSObjectProtocol, NSSet};
use objc2_ui_kit::{
    UIOpenURLContext, UIScene, UISceneConnectionOptions, UISceneDelegate, UISceneSession,
    UIWindowSceneDelegate,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

static LINKS: OnceLock<UnboundedSender<String>> = OnceLock::new();

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AkaruSceneDelegate"]
    struct Scene;

    unsafe impl NSObjectProtocol for Scene {}

    unsafe impl UISceneDelegate for Scene {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn connected(
            &self,
            _scene: &UIScene,
            _session: &UISceneSession,
            options: &UISceneConnectionOptions,
        ) {
            let opened: Option<Retained<NSSet<UIOpenURLContext>>> =
                unsafe { msg_send![options, URLContexts] };

            if let Some(opened) = opened {
                pass_on(&opened);
            }
        }

        #[unsafe(method(scene:openURLContexts:))]
        fn opened(&self, _scene: &UIScene, links: &NSSet<UIOpenURLContext>) {
            pass_on(links);
        }
    }

    unsafe impl UIWindowSceneDelegate for Scene {}
);

pub fn listen() {
    let _registered = Scene::class();
}

pub fn links() -> Option<UnboundedReceiver<String>> {
    let (arrive, links) = unbounded_channel();

    LINKS.set(arrive).ok()?;

    Some(links)
}

fn pass_on(opened: &NSSet<UIOpenURLContext>) {
    let Some(links) = LINKS.get() else {
        return;
    };

    for link in opened.iter().filter_map(|link| link.URL().absoluteString()) {
        let _heard = links.send(link.to_string());
    }
}

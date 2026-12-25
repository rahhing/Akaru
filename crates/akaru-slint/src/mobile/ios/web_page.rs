use objc2::{
    MainThreadMarker, MainThreadOnly, extern_class, extern_methods,
    rc::{Allocated, Retained},
};
use objc2_foundation::{NSDictionary, NSObject, NSString, NSURL};
use objc2_ui_kit::{UIApplication, UIResponder, UIViewController, UIWindowScene};
use slint::PlatformError;

use crate::mobile::on_main_thread;

#[link(name = "SafariServices", kind = "framework")]
unsafe extern "C" {}

extern_class!(
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SFSafariViewController"]
    struct WebPage;
);

impl WebPage {
    extern_methods!(
        #[unsafe(method(initWithURL:))]
        #[unsafe(method_family = init)]
        fn at(this: Allocated<Self>, place: &NSURL) -> Retained<Self>;
    );
}

pub fn open_link(address: &str) -> Result<(), PlatformError> {
    let address = address.to_owned();

    on_main_thread(move || leave_for(&address))
}

pub fn open_sign_in(address: &str) -> Result<(), PlatformError> {
    let address = address.to_owned();

    on_main_thread(move || {
        if show(&address).is_none() {
            leave_for(&address);
        }
    })
}

pub fn close_sign_in() -> Result<(), PlatformError> {
    on_main_thread(|| {
        let Some(root) = MainThreadMarker::new().and_then(root) else {
            return;
        };
        let covered = root
            .presentedViewController()
            .is_some_and(|page| page.downcast::<WebPage>().is_ok());

        if covered {
            root.dismissViewControllerAnimated_completion(true, None);
        }
    })
}

fn leave_for(address: &str) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let Some(place) = NSURL::URLWithString(&NSString::from_str(address)) else {
        eprintln!("akaru-slint: iOS can’t read an address it should open");
        return;
    };

    unsafe {
        UIApplication::sharedApplication(main).openURL_options_completionHandler(
            &place,
            &NSDictionary::new(),
            None,
        )
    };
}

fn show(address: &str) -> Option<()> {
    let main = MainThreadMarker::new()?;
    let root = root(main)?;
    let place = NSURL::URLWithString(&NSString::from_str(address))?;

    let page = WebPage::at(WebPage::alloc(main), &place);

    root.presentViewController_animated_completion(&page, true, None);

    Some(())
}

fn root(main: MainThreadMarker) -> Option<Retained<UIViewController>> {
    UIApplication::sharedApplication(main)
        .connectedScenes()
        .iter()
        .filter_map(|scene| scene.downcast::<UIWindowScene>().ok())
        .find_map(|scene| scene.keyWindow())?
        .rootViewController()
}

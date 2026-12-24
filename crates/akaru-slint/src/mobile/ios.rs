mod downloads;
mod motor;
mod reminders;
mod web_page;

use std::{
    cell::Cell,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use i_slint_core::{lengths::LogicalEdges, window::WindowInner};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, available, define_class, msg_send,
    rc::Retained, sel,
};
use objc2_foundation::{
    NSError, NSNotificationCenter, NSNumber, NSObject, NSURL, NSURLIsExcludedFromBackupKey,
};
use objc2_ui_kit::{
    UIAccessibilityIsReduceMotionEnabled, UIAccessibilityReduceMotionStatusDidChangeNotification,
    UIApplication, UIDevice, UIEdgeInsets, UIResponder, UIUserInterfaceIdiom, UIUserInterfaceStyle,
    UIView, UIViewAutoresizing, UIViewLayoutRegion, UIViewLayoutRegionAdaptivityAxis,
};
use slint::{
    ComponentHandle, PlatformError, Timer, Weak,
    winit_030::{
        WinitWindowAccessor,
        winit::{
            platform::ios::{ValidOrientations, WindowExtIOS},
            raw_window_handle::{HasWindowHandle, RawWindowHandle},
            window::Window,
        },
    },
};

pub use self::{
    downloads::{downloads_carried, keep_downloads_going, show_seen},
    motor::tap,
    reminders::reminders,
    web_page::{close_sign_in, open_link, open_sign_in},
};
use crate::{AppWindow, Form, Theme, VideoData};

const LOW: f64 = 500.0;
const FILES_AT_ONCE: u64 = 4096;

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("a folder that needs no backup could not be made")]
    Folder(#[from] io::Error),
    #[error("{0} is not a place a backup knows")]
    Place(PathBuf),
    #[error("a folder could not be kept out of backups")]
    Refused(#[source] Retained<NSError>),
}

struct Seen {
    ui: Weak<AppWindow>,
    settled: Cell<bool>,
}

define_class!(
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AkaruEdges"]
    #[ivars = Seen]
    struct Edges;

    impl Edges {
        #[unsafe(method(safeAreaInsetsDidChange))]
        fn moved(&self) {
            let _: () = unsafe { msg_send![super(self), safeAreaInsetsDidChange] };

            self.tell();
        }

        #[unsafe(method(layoutSubviews))]
        fn resized(&self) {
            let _: () = unsafe { msg_send![super(self), layoutSubviews] };

            self.tell();
        }

        #[unsafe(method(motionChanged))]
        fn calmed(&self) {
            if let Some(ui) = self.ivars().ui.upgrade() {
                ui.global::<Form>().invoke_changed_form();
            }
        }
    }
);

impl Edges {
    fn lie_over(view: &UIView, ui: &AppWindow, main: MainThreadMarker) {
        let edges = Self::alloc(main).set_ivars(Seen {
            ui: ui.as_weak(),
            settled: Cell::new(false),
        });
        let edges: Retained<Self> =
            unsafe { msg_send![super(edges), initWithFrame: view.bounds()] };

        edges.setAutoresizingMask(
            UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight,
        );
        edges.setUserInteractionEnabled(false);
        view.addSubview(&edges);
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &edges,
                sel!(motionChanged),
                Some(UIAccessibilityReduceMotionStatusDidChangeNotification),
                None,
            );
        }
        edges.tell();
    }

    fn tell(&self) {
        let Some(ui) = self.ivars().ui.upgrade() else {
            return;
        };
        let edges = self.insets();

        WindowInner::from_pub(ui.window()).set_window_item_safe_area(LogicalEdges::new(
            edges.top as f32,
            edges.bottom as f32,
            edges.left as f32,
            edges.right as f32,
        ));
        show_status(&ui);
        self.settle();
    }

    fn insets(&self) -> UIEdgeInsets {
        let pad =
            UIDevice::currentDevice(self.mtm()).userInterfaceIdiom() == UIUserInterfaceIdiom::Pad;

        if pad && available!(ios = 26.0) {
            self.edgeInsetsForLayoutRegion(
                &UIViewLayoutRegion::safeAreaLayoutRegionWithCornerAdaptation(
                    UIViewLayoutRegionAdaptivityAxis::Vertical,
                ),
            )
        } else {
            self.safeAreaInsets()
        }
    }

    fn settle(&self) {
        let Some(window) = self
            .window()
            .filter(|window| window.windowScene().is_some())
        else {
            return;
        };

        if !self.ivars().settled.replace(true) {
            Timer::single_shot(Duration::ZERO, move || {
                let root = window.rootViewController();

                window.setRootViewController(None);
                window.setRootViewController(root.as_deref());
            });
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn akaru_start() {
    let _finished = crate::main();
}

pub fn watch(ui: &AppWindow) {
    let weak = ui.as_weak();

    let _waiting = slint::spawn_local(async move {
        let (Some(ui), Some(main)) = (weak.upgrade(), MainThreadMarker::new()) else {
            return;
        };
        let Ok(window) = ui.window().winit_window().await else {
            return;
        };

        if let Some(view) = view(&window) {
            Edges::lie_over(view, &ui, main);
            motor::tie_to(view);
        }

        dress(&ui);
    });
}

fn view(window: &Window) -> Option<&UIView> {
    let RawWindowHandle::UiKit(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };

    Some(unsafe { handle.ui_view.cast::<UIView>().as_ref() })
}

fn show_status(ui: &AppWindow) {
    let filled = ui.global::<VideoData>().get_fullscreen();

    ui.window().with_winit_window(|window| {
        let low = window
            .outer_size()
            .to_logical::<f64>(window.scale_factor())
            .height
            < LOW;

        window.set_prefers_status_bar_hidden(filled || low);
    });
}

pub fn dress(ui: &AppWindow) {
    let ground = ui.global::<Theme>().get_background();
    let bright = [ground.red(), ground.green(), ground.blue()]
        .into_iter()
        .all(|part| part > 127);
    let style = if bright {
        UIUserInterfaceStyle::Light
    } else {
        UIUserInterfaceStyle::Dark
    };

    ui.window().with_winit_window(|window| {
        if let Some(window) = view(window).and_then(|view| view.window()) {
            window.setOverrideUserInterfaceStyle(style);
        }
    });
}

pub fn keep_out_of_backups(folder: &Path) -> Result<(), BackupError> {
    fs::create_dir_all(folder)?;

    let place =
        NSURL::from_directory_path(folder).ok_or_else(|| BackupError::Place(folder.to_owned()))?;
    let left_out = NSNumber::new_bool(true);

    unsafe { place.setResourceValue_forKey_error(Some(&left_out), NSURLIsExcludedFromBackupKey) }
        .map_err(BackupError::Refused)
}

pub fn allow_more_files() {
    if let Err(error) = rlimit::increase_nofile_limit(FILES_AT_ONCE) {
        eprintln!("akaru-slint: {error}");
    }
}

pub fn shared_folder() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join("Documents"))
}

pub fn select_backend() -> Result<(), PlatformError> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("skia".into())
        .select()
}

pub fn reduces_motion() -> bool {
    UIAccessibilityIsReduceMotionEnabled()
}

pub fn keep_screen_on(on: bool) {
    if let Some(main) = MainThreadMarker::new() {
        UIApplication::sharedApplication(main).setIdleTimerDisabled(on);
    }
}

pub fn lie_sideways(ui: &AppWindow, on: bool) {
    let orientations = if on {
        ValidOrientations::Landscape
    } else {
        ValidOrientations::LandscapeAndPortrait
    };

    ui.window().with_winit_window(|window| {
        window.set_valid_orientations(orientations);
        window.set_prefers_home_indicator_hidden(on);

        if let Some(root) = view(window)
            .and_then(|view| view.window())
            .and_then(|window| window.rootViewController())
        {
            root.setNeedsUpdateOfSupportedInterfaceOrientations();
        }
    });
    show_status(ui);
}

use std::{cell::RefCell, rc::Rc, sync::Arc};

use akaru_app::{
    AniListAuthState, AniListKind, RewatchMode, TrackerConnection, TrackerService, TrackingError,
    TrackingProfile,
};
use akaru_focus::Focus;
use slint::{ComponentHandle, ModelRc, SharedString};
use tokio::task::AbortHandle;
use zeroize::Zeroizing;

use crate::{
    AccountsData, AppWindow, TrackerCard, TrackerMark,
    anilist_login::{self, LoginError},
    browser::{self, Opened},
    focus::{self, Exit, PageFocus},
    navigation::Page,
    pages::{Context, Controller},
};

pub struct AccountsController {
    ctx: Rc<Context>,
    profile: Arc<TrackingProfile>,
    focus: RefCell<PageFocus>,
    login: RefCell<Option<AbortHandle>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flow {
    Idle,
    Browser,
    Token,
}

impl Flow {
    fn code(self) -> i32 {
        match self {
            Self::Idle => 0,
            Self::Browser => 1,
            Self::Token => 2,
        }
    }
}

impl AccountsController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow) -> Result<Rc<Self>, TrackingError> {
        let profile = ctx.app.tracking()?;
        let settings = profile.settings()?;
        let controller = Rc::new(Self {
            profile,
            ctx: ctx.clone(),
            focus: RefCell::new(PageFocus::with_chrome(ui, focus::section(16), Exit::ToRail)),
            login: RefCell::new(None),
        });
        let data = ui.global::<AccountsData>();

        data.set_automatic_rewatch(settings.anilist_rewatch == RewatchMode::Automatic);
        data.set_busy(false);
        data.set_flow(Flow::Idle.code());
        data.set_credential(SharedString::new());
        data.set_notice(SharedString::new());
        controller.refresh(ui);

        let weak = Rc::downgrade(&controller);

        data.on_save_settings(move || {
            if let Some(controller) = weak.upgrade()
                && let Err(error) = controller.save_settings()
            {
                controller.notice(&error.to_string());
            }
        });

        let weak = Rc::downgrade(&controller);

        data.on_log_in(move || {
            if let Some(controller) = weak.upgrade() {
                controller.log_in();
            }
        });

        let weak = Rc::downgrade(&controller);

        data.on_use_token(move || {
            if let Some(controller) = weak.upgrade() {
                controller.stop_login();
                controller.show(Flow::Token);
            }
        });

        let weak = Rc::downgrade(&controller);

        data.on_get_token(move || {
            if let Some(controller) = weak.upgrade() {
                controller.get_token();
            }
        });

        let weak = Rc::downgrade(&controller);

        data.on_cancel(move || {
            if let Some(controller) = weak.upgrade() {
                controller.stop_login();
                controller.show(Flow::Idle);
            }
        });

        let weak = Rc::downgrade(&controller);

        data.on_submit(move || {
            if let Some(controller) = weak.upgrade() {
                controller.submit();
            }
        });

        let weak = Rc::downgrade(&controller);

        data.on_sign_out(move || {
            if let Some(controller) = weak.upgrade() {
                let profile = controller.profile.clone();

                controller.run(async move { profile.anilist_sign_out().await });
            }
        });

        let weak = Rc::downgrade(&controller);

        data.on_push_local(move || {
            if let Some(controller) = weak.upgrade() {
                let result = controller
                    .profile
                    .anilist_push_local(AniListKind::Anime)
                    .and_then(|anime| {
                        controller
                            .profile
                            .anilist_push_local(AniListKind::Manga)
                            .map(|manga| anime.len() + manga.len())
                    });

                match result {
                    Ok(count) => {
                        controller.notice(&format!("{count} local entries queued for upload"))
                    }
                    Err(error) => controller.notice(&error.to_string()),
                }
            }
        });

        let weak = Rc::downgrade(&controller);

        data.on_open_servers(move || {
            if let Some(controller) = weak.upgrade() {
                controller
                    .ctx
                    .open(Page::Settings(akaru_app::SettingsTab::MediaServers));
            }
        });

        let weak = Rc::downgrade(&controller);

        data.on_open_lists(move || {
            if let Some(controller) = weak.upgrade() {
                controller.ctx.open(Page::MyLists(Default::default()));
            }
        });

        Ok(controller)
    }

    fn refresh(&self, ui: &AppWindow) {
        let data = ui.global::<AccountsData>();
        let (status, signed_in) = match self.profile.anilist_state() {
            Ok(AniListAuthState::Local) => ("Local lists active".into(), false),
            Ok(AniListAuthState::SignedIn { account, .. }) => {
                (format!("Connected as {}", account.name), true)
            }
            Ok(AniListAuthState::NeedsSignIn { account, .. }) => {
                (format!("Sign in again as {}", account.name), false)
            }
            Err(error) => (error.to_string(), false),
        };
        let trackers = [
            ("MyAnimeList", TrackerMark::Myanimelist, TrackerService::Mal),
            ("Trakt", TrackerMark::Trakt, TrackerService::Trakt),
            ("Simkl", TrackerMark::Simkl, TrackerService::Simkl),
            ("MDBList", TrackerMark::Mdblist, TrackerService::Mdblist),
        ]
        .map(|(title, mark, service)| {
            let (state, connected) = match self.profile.tracker_connection(service) {
                Ok(TrackerConnection::Connected) => ("Connected".to_owned(), true),
                Ok(TrackerConnection::Disconnected) => ("Disconnected".to_owned(), false),
                Ok(TrackerConnection::Unconfigured) => ("Not set up".to_owned(), false),
                Err(error) => (error.to_string(), false),
            };

            TrackerCard {
                mark,
                title: title.into(),
                state: state.into(),
                connected,
            }
        });

        data.set_account_state(status.into());
        data.set_signed_in(signed_in);
        data.set_trackers(ModelRc::from(trackers.as_slice()));
    }

    fn save_settings(&self) -> Result<(), TrackingError> {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return Ok(());
        };
        let data = ui.global::<AccountsData>();
        let mut settings = self.profile.settings()?;

        settings.anilist_rewatch = if data.get_automatic_rewatch() {
            RewatchMode::Automatic
        } else {
            RewatchMode::Ask
        };

        self.profile.set_settings(&settings)
    }

    fn show(&self, flow: Flow) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<AccountsData>();

            data.set_flow(flow.code());
            data.set_credential(SharedString::new());
            data.set_notice(SharedString::new());
        }
    }

    fn stop_login(&self) {
        if let Some(login) = self.login.borrow_mut().take() {
            login.abort();
        }
    }

    fn log_in(self: &Rc<Self>) {
        if self.ctx.offline.get() {
            self.notice("Sign-in is unavailable in offline mode.");
            return;
        }

        self.stop_login();
        self.show(Flow::Browser);

        let weak = Rc::downgrade(self);
        let ui = self.ctx.ui.clone();
        let copied = move || {
            let _ignored = ui.upgrade_in_event_loop(|ui| {
                if let Some(notice) = Opened::Copied.notice("AniList sign-in link") {
                    ui.global::<AccountsData>().set_notice(notice.into());
                }
            });
        };

        let login = self.ctx.spawn(
            anilist_login::sign_in(self.profile.clone(), copied),
            move |result| {
                if let Some(controller) = weak.upgrade() {
                    controller.login.borrow_mut().take();
                    controller.logged_in(result);
                }
            },
        );

        *self.login.borrow_mut() = Some(login);
    }

    fn logged_in(&self, result: Result<(), LoginError>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        match result {
            Ok(()) => {
                self.show(Flow::Idle);
                self.refresh(&ui);
            }
            Err(LoginError::Stopped) => {}
            Err(error @ (LoginError::Listen { .. } | LoginError::Browser(_))) => {
                self.show(Flow::Token);
                self.notice(&format!("{error}. Paste a token from AniList instead."));
            }
            Err(error) => {
                self.show(Flow::Idle);
                self.notice(&error.to_string());
            }
        }
    }

    fn get_token(self: &Rc<Self>) {
        if self.ctx.offline.get() {
            self.notice("Sign-in is unavailable in offline mode.");
            return;
        }

        let url = match self.profile.anilist_pin_url() {
            Ok(url) => url,
            Err(error) => {
                self.notice(&error.to_string());
                return;
            }
        };
        let weak = Rc::downgrade(self);

        drop(self.ctx.spawn(
            async move { tokio::task::spawn_blocking(move || browser::open(url.as_str())).await },
            move |result| {
                if let Some(controller) = weak.upgrade() {
                    match result {
                        Ok(Ok(opened)) => {
                            if let Some(notice) = opened.notice("AniList link") {
                                controller.notice(&notice);
                            }
                        }
                        Ok(Err(error)) => controller.notice(&error.to_string()),
                        Err(error) => controller.notice(&error.to_string()),
                    }
                }
            },
        ));
    }

    fn submit(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<AccountsData>();
        let credential = Zeroizing::new(data.get_credential().trim().to_owned());
        let profile = self.profile.clone();

        if self.ctx.offline.get() || data.get_busy() || credential.is_empty() {
            return;
        }

        data.set_credential(SharedString::new());
        self.run(async move { profile.anilist_sign_in_with_pin(&credential).await });
    }

    fn notice(&self, notice: &str) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<AccountsData>().set_notice(notice.into());
        }
    }

    fn run(
        self: &Rc<Self>,
        work: impl Future<Output = Result<(), TrackingError>> + Send + 'static,
    ) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<AccountsData>();

        data.set_busy(true);
        data.set_notice(SharedString::new());

        let weak = Rc::downgrade(self);

        drop(self.ctx.spawn(work, move |result| {
            if let Some(controller) = weak.upgrade()
                && let Some(ui) = controller.ctx.ui.upgrade()
            {
                let data = ui.global::<AccountsData>();

                data.set_busy(false);

                match result {
                    Ok(()) => {
                        data.set_flow(Flow::Idle.code());
                        controller.refresh(&ui);
                    }
                    Err(error) => controller.notice(&error.to_string()),
                }
            }
        }));
    }
}

impl Controller for AccountsController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, _focus: Focus) -> bool {
        false
    }

    fn leave(&self) {
        self.stop_login();
        self.show(Flow::Idle);
    }
}

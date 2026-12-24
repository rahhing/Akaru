use std::{cell::RefCell, path::PathBuf, rc::Rc};

use akaru_app::{AniListAuthState, ExtensionsTab, ProfileId, SettingsTab, TrackingProfile};
use akaru_focus::Focus;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use tokio::task::AbortHandle;

use super::{Context, Controller};
use crate::{
    AppWindow, Form, Ids, OnboardingData, SetupDestination,
    anilist_login::{self, LoginError},
    browser::Opened,
    focus::{self, PageFocus},
    navigation::Page,
    picker,
    profiles::{NEW_PROFILE, Profiles, initial, problem},
};

const WELCOME: i32 = 0;
const PROFILE: i32 = 1;
const STYLE: i32 = 2;
const DONE: i32 = 5;
const PLACEHOLDER_NAMES: [&str; 2] = [NEW_PROFILE, "Local"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum AniList {
    Disconnected = 0,
    Waiting = 1,
    Connected = 2,
}

pub struct OnboardingController {
    ctx: Rc<Context>,
    profiles: Rc<Profiles>,
    focus: RefCell<PageFocus>,
    login: RefCell<Option<AbortHandle>>,
}

thread_local! {
    static RESUME: RefCell<Option<(ProfileId, i32)>> = const { RefCell::new(None) };
}

impl OnboardingController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow, profiles: Rc<Profiles>) -> Rc<Self> {
        let ids = ui.global::<Ids>();
        let controller = Rc::new(Self {
            ctx: ctx.clone(),
            profiles,
            focus: RefCell::new(PageFocus::bare(focus::section(ids.get_onboarding()))),
            login: RefCell::new(None),
        });
        let data = ui.global::<OnboardingData>();
        let active = ctx.app.active_profile();

        let first_step = if controller
            .profiles
            .has_others(active.as_ref().map(|profile| &profile.id))
        {
            PROFILE
        } else {
            WELCOME
        };
        let resumed = RESUME.with_borrow(|resume| {
            resume
                .as_ref()
                .filter(|(id, _)| Some(id) == active.as_ref().map(|profile| &profile.id))
                .map(|(_, step)| *step)
        });
        let name = active
            .as_ref()
            .map(|profile| profile.display_name.as_str())
            .filter(|name| !PLACEHOLDER_NAMES.contains(name))
            .unwrap_or_default()
            .to_owned();

        data.set_first_step(first_step);
        data.set_guide(0);
        data.set_step(resumed.unwrap_or(first_step));
        data.set_name(name.into());
        data.set_notice(SharedString::new());
        data.set_busy(false);
        data.set_folder(SharedString::new());
        controller.connect(ui);
        controller.refresh();
        controller.profiles.refresh();
        controller
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<OnboardingData>();

        data.on_initial(|name| initial(&name).into());

        let weak = Rc::downgrade(self);

        data.on_next(move || {
            if let Some(controller) = weak.upgrade() {
                controller.next();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_back(move || {
            if let Some(controller) = weak.upgrade() {
                controller.back();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_choose_picture(move || {
            if let Some(controller) = weak.upgrade() {
                controller.profiles.choose_picture();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_remove_picture(move || {
            if let Some(controller) = weak.upgrade() {
                controller.profiles.remove_picture();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_log_in(move || {
            if let Some(controller) = weak.upgrade() {
                controller.log_in();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_cancel_login(move || {
            if let Some(controller) = weak.upgrade() {
                controller.stop_login();
                controller.show_anilist(AniList::Disconnected, "");
            }
        });

        let weak = Rc::downgrade(self);

        data.on_add_server(move || {
            if let Some(controller) = weak.upgrade() {
                controller.remember_step();
                controller.ctx.open(Page::SignIn);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_browse_folder(move || {
            if let Some(controller) = weak.upgrade() {
                controller.browse_folder();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_add_folder(move |path| {
            if let Some(controller) = weak.upgrade() {
                controller.add_folder(path.as_str());
            }
        });

        let weak = Rc::downgrade(self);

        data.on_finish(move |destination| {
            if let Some(controller) = weak.upgrade() {
                controller.finish(destination);
            }
        });
    }

    fn with_data(&self, apply: impl FnOnce(OnboardingData<'_>)) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            apply(ui.global::<OnboardingData>());
        }
    }

    fn step(&self) -> i32 {
        self.ctx
            .ui
            .upgrade()
            .map_or(WELCOME, |ui| ui.global::<OnboardingData>().get_step())
    }

    fn go(&self, step: i32) {
        self.with_data(|data| {
            data.set_notice(SharedString::new());
            data.set_step(step.clamp(WELCOME, DONE));
        });
        self.remember_step();
    }

    fn remember_step(&self) {
        let step = self.step();
        let active = self.ctx.app.active_profile().map(|profile| profile.id);

        RESUME.with_borrow_mut(|resume| *resume = active.map(|id| (id, step)));
    }

    fn next(self: &Rc<Self>) {
        let step = self.step();

        if step != PROFILE {
            self.go(step + 1);
            return;
        }

        let name = self
            .ctx
            .ui
            .upgrade()
            .map(|ui| ui.global::<OnboardingData>().get_name().trim().to_owned())
            .unwrap_or_default();

        if name.is_empty() {
            self.with_data(|data| data.set_notice("Enter a name first.".into()));
            return;
        }

        let weak = Rc::downgrade(self);

        self.profiles.rename_then(name, move || {
            if let Some(controller) = weak.upgrade() {
                controller.go(STYLE);
            }
        });
    }

    fn back(&self) {
        let first = self
            .ctx
            .ui
            .upgrade()
            .map_or(WELCOME, |ui| ui.global::<OnboardingData>().get_first_step());

        self.go((self.step() - 1).max(first));
    }

    fn tracking(&self) -> Option<std::sync::Arc<TrackingProfile>> {
        self.ctx.app.tracking().ok()
    }

    fn refresh(&self) {
        let (anilist, account) = match self.tracking().map(|tracking| tracking.anilist_state()) {
            Some(Ok(AniListAuthState::SignedIn { account, .. })) => {
                (AniList::Connected, account.name)
            }
            _ => (AniList::Disconnected, String::new()),
        };
        let servers: Vec<SharedString> = self
            .ctx
            .app
            .servers()
            .unwrap_or_default()
            .into_iter()
            .map(|server| server.name.into())
            .collect();
        let folders_are_chosen = self
            .ctx
            .ui
            .upgrade()
            .is_some_and(|ui| ui.global::<Form>().get_picks_files());
        let folders: Vec<SharedString> = self
            .ctx
            .app
            .library_roots()
            .unwrap_or_default()
            .into_iter()
            .filter(|_| folders_are_chosen)
            .map(|root| root.directory.display().to_string().into())
            .collect();

        if self.login.borrow().is_none() {
            self.show_anilist(anilist, &account);
        }

        self.with_data(|data| {
            data.set_servers(ModelRc::new(VecModel::from(servers)));
            data.set_folders(ModelRc::new(VecModel::from(folders)));
        });
    }

    fn show_anilist(&self, state: AniList, account: &str) {
        self.with_data(|data| {
            data.set_anilist(state as i32);
            data.set_anilist_account(account.into());
        });
    }

    fn stop_login(&self) {
        if let Some(login) = self.login.borrow_mut().take() {
            login.abort();
        }
    }

    fn log_in(self: &Rc<Self>) {
        let Some(tracking) = self.tracking() else {
            self.with_data(|data| data.set_notice("Choose a profile first.".into()));
            return;
        };

        self.stop_login();
        self.show_anilist(AniList::Waiting, "");
        self.with_data(|data| data.set_notice(SharedString::new()));

        let weak = Rc::downgrade(self);
        let ui = self.ctx.ui.clone();
        let copied = move || {
            let _ignored = ui.upgrade_in_event_loop(|ui| {
                if let Some(notice) = Opened::Copied.notice("AniList sign-in link") {
                    ui.global::<OnboardingData>().set_notice(notice.into());
                }
            });
        };

        let login = self
            .ctx
            .spawn(anilist_login::sign_in(tracking, copied), move |result| {
                if let Some(controller) = weak.upgrade() {
                    controller.login.borrow_mut().take();
                    controller.logged_in(result);
                }
            });

        *self.login.borrow_mut() = Some(login);
    }

    fn logged_in(&self, result: Result<(), LoginError>) {
        match result {
            Ok(()) => self.refresh(),
            Err(LoginError::Stopped) => {}
            Err(error) => {
                self.show_anilist(AniList::Disconnected, "");
                self.with_data(|data| {
                    data.set_notice(
                        format!(
                            "{} You can also connect AniList later in Settings.",
                            error.advice()
                        )
                        .into(),
                    );
                });
            }
        }
    }

    fn browse_folder(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);

        drop(self.ctx.spawn(picker::folder(), move |result| {
            if let Some(controller) = weak.upgrade() {
                match result {
                    Ok(Some(path)) => controller.add_folder(&path.display().to_string()),
                    Ok(None) => {}
                    Err(error) => controller.with_data(|data| {
                        data.set_notice(
                            format!(
                                "{} You can also type where the folder is.",
                                crate::text::explain(&error)
                            )
                            .into(),
                        );
                    }),
                }
            }
        }));
    }

    fn add_folder(self: &Rc<Self>, path: &str) {
        let path = path.trim();

        if path.is_empty() {
            return;
        }

        let app = self.ctx.app.clone();
        let directory = PathBuf::from(path);
        let weak = Rc::downgrade(self);

        self.with_data(|data| {
            data.set_busy(true);
            data.set_notice(SharedString::new());
        });
        drop(self.ctx.spawn(
            async move { app.add_library_root(directory).await },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                controller.with_data(|data| data.set_busy(false));

                match result {
                    Ok(_) => {
                        controller.with_data(|data| data.set_folder(SharedString::new()));
                        controller.refresh();
                    }
                    Err(_) => controller.with_data(|data| {
                        data.set_notice(
                            "That folder couldn’t be added. Check that it exists and that Akaru may open it."
                                .into(),
                        );
                    }),
                }
            },
        ));
    }

    fn finish(self: &Rc<Self>, destination: SetupDestination) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<OnboardingData>();

        if data.get_busy() || data.get_step() != DONE {
            return;
        }

        data.set_notice(SharedString::new());

        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.with_data(|data| data.set_busy(true));
        drop(self.ctx.spawn(
            async move { app.finish_profile_setup().await },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                controller.with_data(|data| data.set_busy(false));

                match result {
                    Ok(_) => {
                        RESUME.with_borrow_mut(|resume| *resume = None);
                        controller.profiles.refresh();
                        controller.ctx.reset(completion_page(destination));
                    }
                    Err(error) => {
                        controller.with_data(|data| data.set_notice(problem(&error).into()));
                    }
                }
            },
        ));
    }
}

fn completion_page(destination: SetupDestination) -> Page {
    match destination {
        SetupDestination::Home => Page::Home,
        SetupDestination::Discover => Page::Discover,
        SetupDestination::Extensions => Page::Extensions(ExtensionsTab::Marketplace),
        SetupDestination::Streaming => Page::Settings(SettingsTab::MediaSources),
    }
}

impl Controller for OnboardingController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, _focus: Focus) -> bool {
        false
    }

    fn back(&self) -> bool {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<OnboardingData>();
            if !data.get_busy() && data.get_step() > data.get_first_step() {
                self.back();
            }
        }
        true
    }

    fn leave(&self) {
        self.stop_login();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SettingsPanel, pages::settings};

    #[test]
    fn onboarding_shortcuts_land_on_setup_pages_not_playback() {
        assert_eq!(completion_page(SetupDestination::Home), Page::Home);
        assert_eq!(completion_page(SetupDestination::Discover), Page::Discover);
        assert_eq!(
            completion_page(SetupDestination::Extensions),
            Page::Extensions(ExtensionsTab::Marketplace)
        );

        let Page::Settings(tab) = completion_page(SetupDestination::Streaming) else {
            panic!("expected Streaming settings");
        };

        assert_eq!(settings::panel(tab), Some(SettingsPanel::Sources));
    }
}

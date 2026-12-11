use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use akaru_app::{App, MediaBrowserKind, MediaError, ServerSummary, SignInId, SignInState};
use akaru_focus::{Flow, Focus, ItemKey, Row, RowId, Target};
use slint::{ComponentHandle, SharedString, Timer, TimerMode};

use super::{Context, Controller, title::capitalized};
use crate::{
    AppWindow, Ids, SignInData, SignInStep, browser,
    focus::{self, PageFocus},
    navigation::Page,
};

const POLL_EVERY: Duration = Duration::from_secs(2);

#[derive(Debug, thiserror::Error)]
pub enum SignInError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error("enter the server address, starting with http:// or https://")]
    InvalidServerUrl,
    #[error("enter a username")]
    MissingUsername,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    Plex,
    MediaBrowser(MediaBrowserKind),
}

pub struct SignInController {
    ctx: Rc<Context>,
    focus: RefCell<PageFocus>,
    row: RowId,
    backend: Cell<Backend>,
    pending: RefCell<Option<SignInId>>,
    generation: Cell<u64>,
    poll: Timer,
}

pub fn validate_address(address: &str) -> Result<String, SignInError> {
    let address = address.trim().trim_end_matches('/');
    let valid = ["http://", "https://"]
        .iter()
        .any(|scheme| address.len() > scheme.len() && address.starts_with(scheme));

    if valid {
        Ok(address.to_owned())
    } else {
        Err(SignInError::InvalidServerUrl)
    }
}

impl SignInController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow) -> Rc<Self> {
        let ids = ui.global::<Ids>();
        let controller = Rc::new(Self {
            ctx: ctx.clone(),
            focus: RefCell::new(PageFocus::bare(focus::section(ids.get_sign_in()))),
            row: focus::row(ids.get_sign_in_form_row()),
            backend: Cell::new(Backend::Plex),
            pending: RefCell::new(None),
            generation: Cell::new(0),
            poll: Timer::default(),
        });
        let data = ui.global::<SignInData>();

        data.set_server_url(SharedString::new());
        data.set_username(SharedString::new());
        data.set_password(SharedString::new());
        controller.connect(ui);
        controller.show(SignInStep::Choose);
        controller
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<SignInData>();
        let weak = Rc::downgrade(self);

        data.on_choose(move |index| {
            if let Some(controller) = weak.upgrade() {
                controller.choose(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_activate(move |key| {
            if let Some(controller) = weak.upgrade() {
                controller.press(key);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_close(move || {
            if let Some(controller) = weak.upgrade() {
                controller.ctx.back();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_field_claimed(move |key| {
            if let Some(controller) = weak.upgrade() {
                controller.claim(key);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_submit(move || {
            if let Some(controller) = weak.upgrade() {
                controller.submit();
            }
        });
    }

    fn data<R>(&self, apply: impl FnOnce(SignInData<'_>) -> R) -> Option<R> {
        let ui = self.ctx.ui.upgrade()?;

        Some(apply(ui.global::<SignInData>()))
    }

    fn step(&self) -> SignInStep {
        self.data(|data| data.get_step())
            .unwrap_or(SignInStep::Choose)
    }

    fn keys(&self, step: SignInStep) -> Vec<i32> {
        match step {
            SignInStep::Choose => vec![0, 1, 2],
            SignInStep::Plex => vec![0, 2, 1],
            SignInStep::Server => {
                let offered = self
                    .data(|data| data.get_quick_connect_offered())
                    .unwrap_or(false);

                if offered {
                    vec![0, 1, 2, 3, 4, 5]
                } else {
                    vec![0, 1, 2, 3, 5]
                }
            }
            SignInStep::QuickConnect | SignInStep::Connected => vec![0],
        }
    }

    fn show(&self, step: SignInStep) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<SignInData>();

        data.set_step(step);
        data.set_error(SharedString::new());
        data.set_busy(false);
        data.set_quick_connect_offered(matches!(self.backend.get(), Backend::MediaBrowser(_)));

        let first = if step == SignInStep::Server {
            0
        } else {
            self.keys(step)[0]
        };
        let mut focus = self.focus.borrow_mut();

        let content = focus.content();

        focus.set_rows([Row::new(
            self.row,
            Flow::Vertical,
            focus::keyed(self.keys(step)),
        )]);
        focus.focus_on(Target::item(
            content,
            self.row,
            ItemKey(u64::from(first.unsigned_abs())),
        ));
        focus.sync(&ui);
        drop(focus);
        ui.invoke_reclaim_keys();
    }

    fn claim(&self, key: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let mut focus = self.focus.borrow_mut();

        let content = focus.content();

        focus.focus_on(Target::item(
            content,
            self.row,
            ItemKey(u64::from(key.unsigned_abs())),
        ));
        focus.sync(&ui);
    }

    fn choose(self: &Rc<Self>, index: i32) {
        let (backend, name) = match index {
            0 => (Backend::Plex, "Plex"),
            1 => (
                Backend::MediaBrowser(MediaBrowserKind::Jellyfin),
                "Jellyfin",
            ),
            _ => (Backend::MediaBrowser(MediaBrowserKind::Emby), "Emby"),
        };

        self.backend.set(backend);
        self.data(|data| data.set_backend(name.into()));

        match backend {
            Backend::Plex => {
                self.show(SignInStep::Plex);
                self.start_plex();
            }
            Backend::MediaBrowser(_) => self.show(SignInStep::Server),
        }
    }

    fn press(self: &Rc<Self>, key: i32) {
        match (self.step(), key) {
            (SignInStep::Choose, index) => self.choose(index),
            (SignInStep::Plex, 0) => self.open_plex(),
            (SignInStep::Plex, 2) => self.copy_plex_link(),
            (SignInStep::Server, 3) => self.submit(),
            (SignInStep::Server, 4) => self.start_quick_connect(),
            (SignInStep::QuickConnect, _) => {
                self.cancel();
                self.show(SignInStep::Server);
            }
            (SignInStep::Connected, _) => {
                self.ctx.offline.set(false);
                self.ctx.back_or(Page::Home);
            }
            (SignInStep::Plex | SignInStep::Server, _) => {
                self.cancel();
                self.show(SignInStep::Choose);
            }
        }
    }

    fn request<T: Send + 'static, F>(
        self: &Rc<Self>,
        work: impl FnOnce(Arc<App>) -> F + Send + 'static,
        then: impl FnOnce(&Rc<Self>, Result<T, SignInError>) + 'static,
    ) where
        F: Future<Output = Result<T, SignInError>> + Send + 'static,
    {
        let app = self.ctx.app.clone();
        let generation = self.generation.get() + 1;
        let weak = Rc::downgrade(self);

        self.generation.set(generation);
        self.data(|data| data.set_busy(true));
        self.ctx
            .spawn(async move { work(app).await }, move |outcome| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                if controller.generation.get() != generation {
                    return;
                }

                controller.data(|data| data.set_busy(false));

                then(&controller, outcome);
            });
    }

    fn open_plex(self: &Rc<Self>) {
        let link = self
            .data(|data| (!data.get_code().is_empty()).then(|| data.get_link().to_string()))
            .flatten();

        match link {
            Some(link) => self.open_link(link),
            None => self.start_plex(),
        }
    }

    fn copy_plex_link(&self) {
        self.data(|data| {
            if data.get_code().is_empty() {
                return;
            }

            data.set_copy_request(data.get_copy_request().wrapping_add(1));
            data.set_status("Link copied. Open it in any browser to continue.".into());
        });
    }

    fn open_link(self: &Rc<Self>, link: String) {
        let weak = Rc::downgrade(self);

        drop(self.ctx.spawn(
            async move { tokio::task::spawn_blocking(move || browser::open(&link)).await },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };
                let status = match result {
                    Ok(Ok(opened)) => opened.notice("sign-in link"),
                    _ => {
                        Some("Your browser didn't open. Use Copy link and open it yourself.".into())
                    }
                };

                if let Some(status) = status {
                    controller.data(|data| data.set_status(status.into()));
                }
            },
        ));
    }

    fn start_plex(self: &Rc<Self>) {
        self.cancel();
        self.data(|data| {
            data.set_code(SharedString::new());
            data.set_link(SharedString::new());
            data.set_error(SharedString::new());
            data.set_status("Getting a sign-in link from plex.tv…".into());
        });
        self.request(
            |app| async move { Ok(app.start_plex_sign_in().await?) },
            |controller, result| controller.state(result),
        );
    }

    fn submit(self: &Rc<Self>) {
        let Backend::MediaBrowser(kind) = self.backend.get() else {
            return;
        };
        let Some((address, username, password)) = self.data(|data| {
            (
                data.get_server_url().to_string(),
                data.get_username().to_string(),
                data.get_password().to_string(),
            )
        }) else {
            return;
        };
        let address = match validate_address(&address) {
            Ok(address) => address,
            Err(error) => return self.fail(&error),
        };

        if username.trim().is_empty() {
            return self.fail(&SignInError::MissingUsername);
        }

        let lan = address.starts_with("http://");

        self.request(
            move |app| async move {
                Ok(app
                    .sign_in_with_password(kind, vec![address], username, password, lan)
                    .await?)
            },
            |controller, result| match result {
                Ok(server) => controller.connected(&server),
                Err(error) => controller.fail(&error),
            },
        );
    }

    fn start_quick_connect(self: &Rc<Self>) {
        let address = self
            .data(|data| data.get_server_url().to_string())
            .unwrap_or_default();
        let address = match validate_address(&address) {
            Ok(address) => address,
            Err(error) => return self.fail(&error),
        };
        let lan = address.starts_with("http://");

        self.show(SignInStep::QuickConnect);
        self.data(|data| {
            data.set_code(SharedString::new());
            data.set_status("Requesting a code".into());
        });
        self.request(
            move |app| async move { Ok(app.start_quick_connect(vec![address], lan).await?) },
            |controller, result| controller.state(result),
        );
    }

    fn state(self: &Rc<Self>, result: Result<SignInState, SignInError>) {
        let state = match result {
            Ok(state) => state,
            Err(error) => return self.fail(&error),
        };

        match state {
            SignInState::PlexPin { id, code, url } => {
                self.data(|data| {
                    data.set_code(code.into());
                    data.set_link(url.as_str().into());
                    data.set_status("Waiting for you to allow Akaru on plex.tv".into());
                });
                self.open_link(url);
                self.watch(id);
            }
            SignInState::QuickConnectCode { id, code } => {
                self.data(|data| {
                    data.set_code(code.into());
                    data.set_status("Waiting for you to approve the code".into());
                });
                self.watch(id);
            }
            SignInState::Pending { id } => self.watch(id),
            SignInState::ChoosePlexServer { id, resources } => {
                let chosen = resources
                    .iter()
                    .find(|resource| resource.owned)
                    .or(resources.first())
                    .map(|resource| resource.id.clone());
                let Some(server) = chosen else {
                    self.data(|data| data.set_status("This account has no servers yet".into()));
                    return;
                };

                self.data(|data| data.set_status("Connecting to your server".into()));
                self.request(
                    move |app| async move { Ok(app.select_plex_server(id, server, false).await?) },
                    |controller, result| match result {
                        Ok(server) => controller.connected(&server),
                        Err(error) => controller.fail(&error),
                    },
                );
            }
            SignInState::Connected { server } => self.connected(&server),
            SignInState::Expired { .. } => {
                self.pending.borrow_mut().take();
                self.data(|data| {
                    data.set_code(SharedString::new());
                    data.set_link(SharedString::new());
                    data.set_status("The sign-in link expired. Try again to get a new one.".into());
                });
            }
        }
    }

    fn watch(self: &Rc<Self>, id: SignInId) {
        *self.pending.borrow_mut() = Some(id.clone());

        let weak = Rc::downgrade(self);

        self.poll.start(TimerMode::SingleShot, POLL_EVERY, move || {
            let Some(controller) = weak.upgrade() else {
                return;
            };

            if controller.pending.borrow().as_ref() != Some(&id) {
                return;
            }

            let id = id.clone();

            controller.request(
                move |app| async move { Ok(app.poll_sign_in(id).await?) },
                |controller, result| controller.state(result),
            );
        });
    }

    fn connected(&self, server: &ServerSummary) {
        self.pending.borrow_mut().take();
        self.show(SignInStep::Connected);
        self.data(|data| {
            data.set_status(format!("Connected to {}.", server.name).into());
        });
    }

    fn fail(&self, error: &SignInError) {
        let text = match error {
            SignInError::Media(MediaError::Server(akaru_app::ServerError::Status {
                code: 401,
            })) => "The server rejected the sign-in credentials.".into(),
            SignInError::Media(MediaError::Server(akaru_app::ServerError::Status {
                code: 403,
            })) => "The server denied access to this account.".into(),
            SignInError::Media(MediaError::Secret(_)) => {
                "The desktop keyring could not store or read the server credentials.".into()
            }
            _ => capitalized(&error.to_string()),
        };

        self.data(|data| {
            data.set_busy(false);

            if data.get_step() == SignInStep::Plex {
                data.set_code(SharedString::new());
                data.set_status(text.as_str().into());
            }

            data.set_error(text.as_str().into());
        });
    }

    fn cancel(&self) {
        self.poll.stop();
        self.generation.set(self.generation.get() + 1);

        let pending = self.pending.borrow_mut().take();
        let app = self.ctx.app.clone();

        if let Some(id) = pending {
            self.ctx
                .spawn(async move { app.cancel_sign_in(id).await }, |_| {});
        }
    }
}

impl Controller for SignInController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        let key = focus::item_value(focus);

        if self.field(focus) {
            return true;
        }

        match self.step() {
            SignInStep::Choose => ui.global::<SignInData>().invoke_choose(key),
            _ => ui.global::<SignInData>().invoke_activate(key),
        }

        true
    }

    fn field(&self, focus: Focus) -> bool {
        self.step() == SignInStep::Server && focus.item.0 <= 2
    }

    fn back(&self) -> bool {
        match self.step() {
            SignInStep::Choose => false,
            SignInStep::QuickConnect => {
                self.cancel();
                self.show(SignInStep::Server);
                true
            }
            _ => {
                self.cancel();
                self.show(SignInStep::Choose);
                true
            }
        }
    }

    fn leave(&self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_need_a_scheme_and_a_host() {
        assert_eq!(
            validate_address(" https://media.example/ ").ok(),
            Some("https://media.example".to_owned())
        );
        assert!(matches!(
            validate_address("media.example"),
            Err(SignInError::InvalidServerUrl)
        ));
        assert!(matches!(
            validate_address("http://"),
            Err(SignInError::InvalidServerUrl)
        ));
    }

    #[test]
    fn account_data_lives_under_the_interface_directory() {
        let application = if cfg!(target_os = "linux") {
            "akaru"
        } else {
            "Akaru"
        };

        assert!(
            crate::data_directory().ends_with(std::path::Path::new(application).join("interface"))
        );
    }
}

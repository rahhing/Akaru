use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use akaru_app::{
    App, MediaBrowserKind, MediaError, ServerError, ServerSummary, SignInId, SignInState,
};
use akaru_focus::{Flow, Focus, Row, RowId, Target};
use slint::{ComponentHandle, SharedString, Timer, TimerMode};

use super::{Context, Controller};
use crate::{
    AppWindow, Ids, SignInData, SignInStep, browser,
    focus::{self, PageFocus},
    navigation::Page,
};

const POLL_EVERY: Duration = Duration::from_secs(2);
const UNHEARD_ANSWERS: u32 = 5;
const NO_ANSWER: &str = if cfg!(target_os = "ios") {
    "The server didn’t answer. Check the address, that the server is running, and that this device’s Settings let Akaru use the local network."
} else {
    "The server didn’t answer. Check the address and that the server is running."
};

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
    unheard: Cell<u32>,
    poll: Timer,
}

pub fn validate_address(address: &str) -> Result<String, SignInError> {
    let address = address.trim().trim_end_matches('/');

    ["http://", "https://"]
        .into_iter()
        .find_map(|scheme| {
            let (start, server) = address.split_at_checked(scheme.len())?;

            (start.eq_ignore_ascii_case(scheme) && !server.is_empty())
                .then(|| format!("{scheme}{server}"))
        })
        .ok_or(SignInError::InvalidServerUrl)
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
            unheard: Cell::new(0),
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
            SignInStep::QuickConnect => {
                let failed = self
                    .data(|data| !data.get_error().is_empty())
                    .unwrap_or(false);

                if failed { vec![1, 0] } else { vec![0] }
            }
            SignInStep::Connected => vec![0],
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
        data.set_quick_connect_offered(
            self.backend.get() == Backend::MediaBrowser(MediaBrowserKind::Jellyfin),
        );

        self.place(&ui, self.keys(step));
        ui.invoke_reclaim_keys();
    }

    fn place(&self, ui: &AppWindow, keys: Vec<i32>) {
        let Some(first) = keys.first().copied() else {
            return;
        };

        let mut focus = self.focus.borrow_mut();

        let content = focus.content();

        focus.set_rows([Row::new(self.row, Flow::Vertical, focus::keyed(keys))]);
        focus.focus_on(Target::item(content, self.row, focus::key_of(first)));
        focus.sync(ui);
    }

    fn claim(&self, key: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let mut focus = self.focus.borrow_mut();

        let content = focus.content();

        focus.focus_on(Target::item(content, self.row, focus::key_of(key)));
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
            (SignInStep::QuickConnect, 1) => self.start_quick_connect(),
            (SignInStep::QuickConnect, _) => {
                self.cancel();
                self.show(SignInStep::Server);
            }
            (SignInStep::Connected, _) => {
                self.ctx.sample.set(false);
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
            async move { tokio::task::spawn_blocking(move || browser::open_sign_in(&link)).await },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };
                let status = match result {
                    Ok(Ok(opened)) => opened.notice("sign-in link"),
                    _ => Some(
                        "Your browser didn’t open. Choose Copy link and open it yourself.".into(),
                    ),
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
            data.set_status("Getting a sign-in link from Plex…".into());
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
            data.set_status("Asking the server for a code".into());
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
                    data.set_status("Waiting for you to allow Akaru on Plex".into());
                });
                self.open_link(url);
                self.watch(id);
            }
            SignInState::QuickConnectCode { id, code } => {
                self.data(|data| {
                    data.set_code(code.into());
                    data.set_status("Waiting for you to enter the code…".into());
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
                    return self
                        .stop("This Plex account has no servers. Try again with another account.");
                };

                self.data(|data| data.set_status("Connecting to your server…".into()));
                self.request(
                    move |app| async move { Ok(app.select_plex_server(id, server, false).await?) },
                    |controller, result| match result {
                        Ok(server) => controller.connected(&server),
                        Err(error) => controller.fail(&error),
                    },
                );
            }
            SignInState::Connected { server } => self.connected(&server),
            SignInState::Expired { .. } => self.stop(match self.step() {
                SignInStep::QuickConnect => "This code has expired. Get a new one to continue.",
                _ => "This sign-in link has expired. Try again to get a new one.",
            }),
        }
    }

    fn answered(self: &Rc<Self>, id: SignInId, result: Result<SignInState, SignInError>) {
        let unheard = self.unheard.get() + 1;
        let asks_again = result.as_ref().is_err_and(went_unheard) && unheard <= UNHEARD_ANSWERS;

        if asks_again {
            self.unheard.set(unheard);
            self.watch(id);
        } else {
            self.unheard.set(0);
            self.state(result);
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

            let asked = id.clone();
            let again = id.clone();

            controller.request(
                move |app| async move { Ok(app.poll_sign_in(asked).await?) },
                |controller, result| controller.answered(again, result),
            );
        });
    }

    fn connected(&self, server: &ServerSummary) {
        browser::close_sign_in();
        self.pending.borrow_mut().take();
        self.show(SignInStep::Connected);
        self.data(|data| {
            data.set_status(format!("Connected to {}.", server.name).into());
        });
    }

    fn fail(&self, error: &SignInError) {
        self.stop(problem(error));
    }

    fn stop(&self, reason: &str) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<SignInData>();
        let step = data.get_step();

        browser::close_sign_in();
        self.pending.borrow_mut().take();
        data.set_busy(false);
        data.set_error(reason.into());

        if matches!(step, SignInStep::Plex | SignInStep::QuickConnect) {
            data.set_code(SharedString::new());
            data.set_link(SharedString::new());
            self.place(&ui, self.keys(step));
        }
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

fn went_unheard(error: &SignInError) -> bool {
    matches!(
        error,
        SignInError::Media(MediaError::Server(
            ServerError::Timeout | ServerError::Connect | ServerError::Transport
        ))
    )
}

fn problem(error: &SignInError) -> &'static str {
    let server = match error {
        SignInError::InvalidServerUrl => {
            return "Enter the server address, starting with http:// or https://.";
        }
        SignInError::MissingUsername => return "Enter your username.",
        SignInError::Media(MediaError::Secret(_)) => {
            return "Your sign-in couldn’t be saved. Unlock your system’s password store and try again.";
        }
        SignInError::Media(MediaError::SignInExpired(_)) => {
            return "This sign-in has expired. Try again to start a new one.";
        }
        SignInError::Media(MediaError::Server(server)) => server,
        SignInError::Media(_) => return "Signing in didn’t work. Try again.",
    };

    match server {
        ServerError::Status { code: 401 } => {
            "That username or password isn’t right. Check both and try again."
        }
        ServerError::Status { code: 403 } => "This account isn’t allowed to use that server.",
        ServerError::Status { code: 404 } | ServerError::InvalidPayload { .. } => {
            "No media server answered at that address. Check it and try again."
        }
        ServerError::Status { .. } => "The server has a problem right now. Try again later.",
        ServerError::Endpoint(_)
        | ServerError::Timeout
        | ServerError::Connect
        | ServerError::Transport
        | ServerError::NoEndpoint
        | ServerError::MissingIdentity => NO_ANSWER,
        ServerError::Offline => {
            "Offline mode is on. Turn it off in Downloads to connect to a media server."
        }
        ServerError::InvalidCertificate => {
            "This server’s security certificate isn’t trusted, so Akaru didn’t connect."
        }
        ServerError::WrongDialect => {
            "That address belongs to another kind of server. Go back and choose its kind."
        }
        ServerError::Unsupported { .. } => {
            "This server doesn’t offer Quick Connect. Use your password instead."
        }
        _ => "Signing in didn’t work. Try again.",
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
        assert_eq!(
            validate_address("Http://Media.example").ok(),
            Some("http://Media.example".to_owned())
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
    fn sign_in_problems_say_what_to_do_in_plain_words() {
        let refused = SignInError::Media(MediaError::Server(ServerError::Status { code: 401 }));
        let silent = SignInError::Media(MediaError::Server(ServerError::Connect));

        assert!(problem(&refused).contains("username or password"));
        assert!(problem(&silent).contains("didn’t answer"));
        for error in [refused, silent, SignInError::MissingUsername] {
            assert!(problem(&error).ends_with('.'));
        }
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

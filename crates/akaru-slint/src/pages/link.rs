use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_app::{
    DomainEvent, ProfileId,
    link::{
        ChatMessage, EndpointId, InviteText, LibraryPage, Link, LinkAppError, LinkError,
        PARTY_TICK, PairQr, PairStatus, PairedDevice, Pairing, PartySnapshot, Peer, RemoteCommand,
        SharedFile, correct_drift,
    },
};
use slint::{
    ComponentHandle, Image, Model, ModelRc, Rgb8Pixel, SharedPixelBuffer, Timer, TimerMode,
    VecModel,
};
use tokio::{
    sync::broadcast::error::RecvError,
    task::{AbortHandle, JoinHandle, JoinSet},
};

use crate::{
    AppWindow, FieldFocus, LinkChatRow, LinkData, LinkDeviceRow, LinkFileRow, LinkPanel,
    diff_model::sync_rows,
    navigation::{Page, PlayRequest},
    pages::Context,
    resting::{self, Stay},
    router::Router,
};

const HEARTBEAT: Duration = Duration::from_secs(4);
const START_RETRY: Duration = Duration::from_secs(8);
const TURN_ON_FIRST: &str = "Turn on Akaru Link first, then use the invite again.";
const FINISH_FIRST: &str = "Finish or cancel this pairing first, then use the invite again.";

#[derive(Clone, Copy)]
struct Pace {
    look: Duration,
    ask_peers: Duration,
}

const QUICK: Pace = Pace {
    look: PARTY_TICK,
    ask_peers: HEARTBEAT,
};
const CALM: Pace = Pace {
    look: Duration::from_secs(4),
    ask_peers: Duration::from_secs(30),
};

pub struct LinkUi {
    ctx: Rc<Context>,
    router: Weak<Router>,
    me: Weak<Self>,
    timer: Timer,
    state: RefCell<State>,
    start_retry: Cell<Option<Instant>>,
    probes: RefCell<Option<AbortHandle>>,
    party_request: RefCell<Option<AbortHandle>>,
    library_request: RefCell<Option<AbortHandle>>,
}

#[derive(Default)]
struct State {
    profile: Option<ProfileId>,
    link: Option<Arc<Link>>,
    pairing: Option<Pairing>,
    joining: Option<JoinHandle<Result<PairedDevice, LinkError>>>,
    devices: Vec<PairedDevice>,
    listed: Vec<EndpointId>,
    presence: HashMap<EndpointId, Presence>,
    library_peer: Option<EndpointId>,
    files: Vec<SharedFile>,
    next: Option<u32>,
    party: Option<ActiveParty>,
    chat: Vec<ChatMessage>,
    last_probe: Option<Instant>,
}

struct Presence {
    remote: bool,
    party: Option<PartySnapshot>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ActiveParty {
    id: [u8; 16],
    host: Option<EndpointId>,
}

impl LinkUi {
    pub fn new(ctx: &Rc<Context>, ui: &AppWindow, router: Weak<Router>) -> Rc<Self> {
        let link = Rc::new_cyclic(|me| Self {
            ctx: ctx.clone(),
            router,
            me: me.clone(),
            timer: Timer::default(),
            state: RefCell::default(),
            start_retry: Cell::new(None),
            probes: RefCell::default(),
            party_request: RefCell::default(),
            library_request: RefCell::default(),
        });
        let weak = Rc::downgrade(&link);

        ui.global::<LinkData>().on_action(move |action, index| {
            if let Some(link) = weak.upgrade() {
                link.action(&action, index);
            }
        });

        let window = ui.as_weak();

        ui.global::<LinkData>().on_release_pair(move || {
            if let Some(ui) = window.upgrade()
                && !ui.global::<LinkData>().get_open()
            {
                clear_pair_fields(&ui);
                ui.global::<LinkData>().set_status("".into());
            }
        });

        let weak = Rc::downgrade(&link);
        let mut events = ctx.app.subscribe_events();

        let _listener = slint::spawn_local(async move {
            loop {
                match events.recv().await {
                    Ok(
                        DomainEvent::SettingsChanged { .. }
                        | DomainEvent::ProfileSwitched { .. }
                        | DomainEvent::ProfileDeleted { .. },
                    )
                    | Err(RecvError::Lagged(_)) => {}
                    Ok(_) => continue,
                    Err(RecvError::Closed) => break,
                }

                let Some(link) = weak.upgrade() else { break };

                link.sync();
            }
        });

        resting::follow(
            ctx.app.device(),
            Rc::downgrade(&link),
            |link, stay| match stay {
                Stay::Left if link.rests() => link.rest(),
                Stay::Left => {}
                Stay::Back => link.sync(),
            },
        );

        link.sync();

        link
    }

    fn is_needed(&self) -> bool {
        let state = self.state.borrow();

        state.party.is_some()
            || state.pairing.is_some()
            || state.joining.is_some()
            || state
                .link
                .as_ref()
                .is_some_and(|link| link.party().is_some())
    }

    fn rests(&self) -> bool {
        self.ctx.app.device().condition().away
            && !self.is_needed()
            && !self.plays_from_a_peer()
            && !super::read_aloud::listens_to_a_computer(&self.ctx)
    }

    fn plays_from_a_peer(&self) -> bool {
        self.router.upgrade().is_some_and(|router| {
            matches!(router.current(), Page::Player(PlayRequest::PeerFile { .. }))
        })
    }

    fn rest(&self) {
        self.timer.stop();
        self.abort_requests();
        self.start_retry.set(None);

        let mut state = self.state.borrow_mut();

        state.link = None;
        state.last_probe = None;
        drop(state);

        self.ctx.app.close_link();
    }

    fn pace(&self) -> Pace {
        let device = self.ctx.app.device();
        let looked_at = self
            .ctx
            .ui
            .upgrade()
            .is_some_and(|ui| ui.global::<LinkData>().get_open());
        let plays = self
            .router
            .upgrade()
            .is_some_and(|router| matches!(router.current(), Page::Player(_)));

        if !device.is_handheld() || looked_at || self.is_needed() || !self.connected() {
            return QUICK;
        }

        let condition = device.condition();

        Pace {
            look: if plays {
                QUICK.look
            } else {
                condition.pause_between_refreshes(CALM.look)
            },
            ask_peers: condition.pause_between_refreshes(CALM.ask_peers),
        }
    }

    fn watch(&self, enabled: bool) {
        if !enabled {
            self.timer.stop();
            self.ctx.power.host(false);
            return;
        }

        let interval = self.pace().look;

        if self.timer.running() {
            if self.timer.interval() != interval {
                self.timer.set_interval(interval);
            }
            return;
        }

        let weak = self.me.clone();

        self.timer.start(TimerMode::Repeated, interval, move || {
            if let Some(link) = weak.upgrade() {
                link.tick();
            }
        });
    }

    fn connected(&self) -> bool {
        let state = self.state.borrow();
        let active = self.ctx.app.active_link();

        state
            .link
            .as_ref()
            .zip(active.as_ref())
            .is_some_and(|(shown, active)| Arc::ptr_eq(shown, active))
    }

    pub fn sync(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let profile = self.ctx.app.active_profile().map(|profile| profile.id);
        let enabled = !self.ctx.is_offline()
            && self
                .ctx
                .app
                .link_preferences()
                .is_ok_and(|prefs| prefs.enabled);
        let active = self.ctx.app.active_link();

        if self.state.borrow().profile != profile
            || (!enabled && self.state.borrow().link.is_some())
        {
            self.reset(&ui);
            self.state.borrow_mut().profile = profile.clone();
        }

        ui.global::<LinkData>().set_enabled(enabled);

        let runs = enabled && !self.rests();

        self.watch(runs);

        if !runs {
            return;
        }
        if let Some(link) = active {
            self.state.borrow_mut().link = Some(link);
            return;
        }
        if self
            .start_retry
            .get()
            .is_some_and(|last| last.elapsed() < START_RETRY)
        {
            return;
        }

        self.start_retry.set(Some(Instant::now()));

        let app = self.ctx.app.clone();
        let weak = self.me.clone();

        self.ctx
            .spawn(async move { app.start_link().await }, move |result| {
                let Some(link) = weak
                    .upgrade()
                    .filter(|link| link.state.borrow().profile == profile)
                else {
                    return;
                };

                if link.rests() {
                    link.rest();
                    return;
                }
                if let Err(error) = result {
                    link.status(&crate::text::explain(&error));
                }
            });
    }

    pub fn open(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<LinkData>();

        self.sync();

        if !data.get_enabled() {
            self.ctx
                .open(Page::Settings(akaru_app::SettingsTab::AkaruLink));
            return;
        }

        if !data.get_open() {
            clear_pair_fields(&ui);
            data.set_status("".into());
        }
        data.set_open(true);
        self.watch(!self.rests());

        let link = self.state.borrow().link.clone();

        if let Some(link) = link {
            self.render_devices(&ui, &link);
        }
    }

    pub fn show_invite(&self, invite: &InviteText) {
        self.open();

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<LinkData>();

        if !data.get_open() {
            self.ctx
                .open(Page::Settings(akaru_app::SettingsTab::AkaruLink));
            self.ctx.toast(TURN_ON_FIRST);
            return;
        }
        if self.state.borrow().pairing.is_some() {
            self.status(FINISH_FIRST);
            return;
        }

        data.set_tab(0);
        data.set_panel(LinkPanel::Join);
        data.set_join_address(invite.as_str().into());
        data.set_join_code("".into());
        data.set_join_asks_code(invite.needs_code());
        data.set_status("".into());
    }

    pub fn is_written_to(&self, ui: &AppWindow) -> bool {
        ui.global::<LinkData>().get_chat_open() && ui.global::<FieldFocus>().get_editing()
    }

    pub fn close(&self) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let data = ui.global::<LinkData>();

        if !data.get_open() {
            return false;
        }

        self.stop_pairing();
        data.set_open(false);
        self.reclaim(&ui);

        true
    }

    pub fn route_failed(&self, page: &Page) {
        let active = self.state.borrow().party;

        if let Some(active) = active
            && party_on_page(page) == Some(active.id)
            && let Some(ui) = self.ctx.ui.upgrade()
        {
            self.leave_party(&ui);
        }
    }

    pub fn route_changed(&self, before: &Page, after: &Page) {
        let active = self.state.borrow().party;

        if let Some(active) = active
            && party_on_page(before) == Some(active.id)
            && party_on_page(after) != Some(active.id)
            && let Some(ui) = self.ctx.ui.upgrade()
        {
            self.leave_party(&ui);
        }
    }

    fn reset(&self, ui: &AppWindow) {
        self.close();
        self.clear_party(ui);

        self.abort_requests();

        *self.state.borrow_mut() = State::default();

        self.start_retry.set(None);

        let data = ui.global::<LinkData>();

        data.set_connected(0);
        data.set_devices(ModelRc::default());
        data.set_files(ModelRc::default());
        data.set_library("".into());
        data.set_tab(0);
    }

    fn abort_requests(&self) {
        for task in [&self.probes, &self.party_request, &self.library_request] {
            if let Some(task) = task.borrow_mut().take() {
                task.abort();
            }
        }
    }

    fn reclaim(&self, ui: &AppWindow) {
        ui.global::<FieldFocus>().set_editing(false);
        ui.invoke_reclaim_keys();
    }

    fn status(&self, message: &str) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<LinkData>().set_status(message.into());

            if !ui.global::<LinkData>().get_open() && !message.is_empty() {
                self.ctx.toast(message);
            }
        }
    }

    fn tick(&self) {
        if self.rests() {
            self.rest();
            return;
        }
        if !self.connected() {
            self.sync();
        }

        self.ctx.power.host(self.ctx.app.reads_for_a_device());

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let Some(link) = self.state.borrow().link.clone() else {
            return;
        };

        if let Some(router) = self.router.upgrade() {
            while let Some(request) = link.next_remote() {
                let completion = router
                    .host()
                    .and_then(|host| host.link_remote(request.command));

                if let Some(completion) = completion {
                    self.ctx.runtime.spawn(async move {
                        request.complete(completion.await.is_ok());
                    });
                } else {
                    request.complete(false);
                }
            }
        }

        self.render_pairing(&ui);
        self.poll_peers(&link);
        self.poll_party(&ui, &link);
        self.watch(true);
    }

    fn poll_peers(&self, link: &Arc<Link>) {
        let ask_again_after = self.pace().ask_peers;
        let mut state = self.state.borrow_mut();
        let devices = link.devices();

        let changed = state.devices != devices;
        let due = state
            .last_probe
            .is_none_or(|last| last.elapsed() >= ask_again_after);

        if !changed && !due {
            return;
        }

        state.devices = devices;
        state.last_probe = Some(Instant::now());

        let peers: Vec<_> = state
            .devices
            .iter()
            .filter_map(|device| link.peer(device.id()).ok())
            .collect();

        drop(state);

        if let Some(ui) = self.ctx.ui.upgrade() {
            self.render_devices(&ui, link);
        }

        let previous = self.probes.borrow_mut().take();

        if let Some(previous) = previous {
            if !changed && !previous.is_finished() {
                *self.probes.borrow_mut() = Some(previous);
                return;
            }

            previous.abort();
        }

        let weak = self.me.clone();
        let link = link.clone();

        let task = self.ctx.spawn(probe(peers), move |presence| {
            let Some(controller) = weak.upgrade() else {
                return;
            };
            let Some(ui) = controller.ctx.ui.upgrade() else {
                return;
            };

            if controller.is_current(&link) {
                controller.state.borrow_mut().presence = presence;
                controller.render_devices(&ui, &link);
            }
        });

        *self.probes.borrow_mut() = Some(task);
    }

    fn render_devices(&self, ui: &AppWindow, link: &Link) {
        let mut state = self.state.borrow_mut();
        let data = ui.global::<LinkData>();
        let listed: Vec<_> = state.devices.iter().map(PairedDevice::id).collect();

        let same_devices = state.listed == listed;
        let rows: Vec<_> = state
            .devices
            .iter()
            .enumerate()
            .map(|(index, device)| device_row(index, device, state.presence.get(&device.id())))
            .collect();
        let online = rows.iter().filter(|row| row.online).count() as i32;

        state.listed = listed;
        drop(state);

        data.set_connected(online);
        show_devices(&data, rows, same_devices);

        if link.party().is_none() && data.get_hosting() {
            data.set_hosting(false);
        }
    }

    fn is_current(&self, link: &Arc<Link>) -> bool {
        self.state
            .borrow()
            .link
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, link))
    }

    fn action(&self, action: &str, index: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<LinkData>();

        match action {
            "open" => {
                self.open();
                return;
            }
            "party-open" => {
                self.open();
                data.set_tab(2);
                return;
            }
            "close" => {
                self.close();
                return;
            }
            "settings" => {
                self.ctx
                    .open(Page::Settings(akaru_app::SettingsTab::AkaruLink));
                return;
            }
            "tab" => {
                if index == 1 && data.get_library().is_empty() {
                    self.load_library(&ui, None, false);
                }

                data.set_tab(index);
                return;
            }
            "show-join" => {
                data.set_panel(LinkPanel::Join);
                data.set_status("".into());
                return;
            }
            "cancel-pair" => {
                self.cancel_pair(&ui);
                return;
            }
            "chat-close" => {
                data.set_chat_open(false);
                self.reclaim(&ui);
                return;
            }
            "chat-open" => {
                self.close();
                data.set_chat_open(true);
                return;
            }
            _ => {}
        }

        let Some(link) = self.state.borrow().link.clone() else {
            self.status("Akaru Link is starting…");
            return;
        };
        let index = usize::try_from(index).unwrap_or(usize::MAX);
        let device = self.state.borrow().devices.get(index).cloned();

        match action {
            "invite" => self.invite(&ui, &link),
            "join" => self.join_invite(&ui, &link),
            "confirm" | "decline" => self.confirm_pair(action == "confirm"),
            "revoke" => self.edit_device(&link, device, |link, device| link.revoke(device.id())),
            "remote-permission" => self.edit_device(&link, device, |link, device| {
                link.set_peer_remote(device.id(), !device.remote)
            }),
            "local-library" => self.load_library(&ui, None, false),
            "peer-library" => {
                if let Some(device) = device {
                    self.load_library(&ui, Some(device.id()), false);
                }
            }
            "library-more" => {
                let peer = self.state.borrow().library_peer;

                self.load_library(&ui, peer, true);
            }
            "play-file" | "party-host" => self.play(&ui, &link, index, action == "party-host"),
            "party-invite" => self.edit_device(&link, device, |link, device| {
                link.invite_to_party(device.id())
            }),
            "party-join" => {
                if let Some(device) = device {
                    self.join_party(&link, device.id());
                }
            }
            "party-leave" => self.leave_party(&ui),
            "chat-send" => self.send_chat(&ui, &link),
            "remote-play" | "remote-pause" => {
                if let Some(device) = device {
                    let command = if action == "remote-play" {
                        RemoteCommand::Play
                    } else {
                        RemoteCommand::Pause
                    };

                    self.remote(&link, device.id(), command);
                }
            }
            _ => {}
        }
    }

    fn edit_device(
        &self,
        link: &Link,
        device: Option<PairedDevice>,
        edit: impl FnOnce(&Link, &PairedDevice) -> Result<(), LinkError>,
    ) {
        let Some(device) = device else {
            return;
        };

        match edit(link, &device) {
            Ok(()) => self.status(""),
            Err(error) => self.status(&crate::text::explain(&error)),
        }
    }

    fn invite(&self, ui: &AppWindow, link: &Link) {
        let _runtime = self.ctx.runtime.enter();
        let result = link.invite().and_then(|invite| Ok((invite.qr()?, invite)));

        match result {
            Ok((qr, invite)) => {
                let data = ui.global::<LinkData>();

                self.state.borrow_mut().pairing = Some(invite.pairing);
                data.set_invite_address(invite.address.into());
                data.set_invite_code(invite.code.as_str().into());
                data.set_invite_qr(qr_image(qr));
                data.set_panel(LinkPanel::Invite);
                data.set_status("".into());
            }
            Err(error) => self.status(&crate::text::explain(&error)),
        }
    }

    fn join_invite(&self, ui: &AppWindow, link: &Link) {
        let _runtime = self.ctx.runtime.enter();
        let data = ui.global::<LinkData>();

        match link.join_invite(&data.get_join_address(), &data.get_join_code()) {
            Ok((pairing, task)) => {
                let mut state = self.state.borrow_mut();

                state.pairing = Some(pairing);
                state.joining = Some(task);
                data.set_panel(LinkPanel::Waiting);
                data.set_join_code("".into());
                data.set_join_address("".into());
                data.set_status("".into());
            }
            Err(error) => {
                data.set_join_asks_code(true);
                self.status(&crate::text::explain(&error));
            }
        }
    }

    fn confirm_pair(&self, accept: bool) {
        let result = self
            .state
            .borrow()
            .pairing
            .as_ref()
            .map(|pairing| pairing.confirm(accept));

        if let Some(Err(error)) = result {
            self.status(&crate::text::explain(&error));
        }
    }

    fn stop_pairing(&self) {
        let mut state = self.state.borrow_mut();

        if let Some(task) = state.joining.take() {
            task.abort();
        }
        if let Some(link) = &state.link {
            link.cancel_invite();
        }

        state.pairing = None;
    }

    fn cancel_pair(&self, ui: &AppWindow) {
        self.stop_pairing();
        clear_pair_fields(ui);
        ui.global::<LinkData>().set_status("".into());
    }

    fn render_pairing(&self, ui: &AppWindow) {
        let status = self.state.borrow().pairing.as_ref().map(Pairing::status);
        let Some(status) = status else {
            return;
        };
        let data = ui.global::<LinkData>();

        let message = match status {
            PairStatus::Waiting => return,
            PairStatus::Confirm { peer, name } => {
                if data.get_panel() != LinkPanel::Confirm {
                    data.set_confirm_peer(format!("{name} · {}", key_tail(peer)).into());
                    data.set_panel(LinkPanel::Confirm);
                    data.set_status("".into());
                    self.reclaim(ui);
                }
                return;
            }
            PairStatus::Confirmed => {
                data.set_panel(LinkPanel::Waiting);
                data.set_status("".into());
                return;
            }
            PairStatus::Paired(device) => format!("Paired with {}.", device.name),
            PairStatus::Declined => "Pairing declined.".to_owned(),
            PairStatus::Expired => "The invite expired. Create a new one.".to_owned(),
            PairStatus::Failed => {
                "Pairing failed. Check the code, or create a new invite.".to_owned()
            }
        };

        self.cancel_pair(ui);
        data.set_status(message.into());
    }

    fn load_library(&self, ui: &AppWindow, id: Option<EndpointId>, more: bool) {
        if let Some(previous) = self.library_request.borrow_mut().take() {
            previous.abort();
        }

        let mut state = self.state.borrow_mut();

        let Some(link) = state.link.clone() else {
            return;
        };
        let start = if more {
            let Some(next) = state.next else {
                return;
            };

            next
        } else {
            state.files.clear();
            state.next = None;

            0
        };

        state.library_peer = id;
        drop(state);

        let app = self.ctx.app.clone();
        let weak = self.me.clone();
        let peer = id.map(|id| link.peer(id));
        let data = ui.global::<LinkData>();

        if !more {
            data.set_files(ModelRc::default());
            data.set_next_page(false);
            data.set_library("".into());
        }

        data.set_tab(1);
        data.set_local_library(id.is_none());
        data.set_status("Loading library…".into());

        let task = self.ctx.spawn(
            async move {
                if let Some(peer) = peer {
                    Ok(peer?.library(start).await?)
                } else {
                    app.link_local_library(start)
                }
            },
            move |result: Result<LibraryPage, LinkAppError>| {
                let Some(controller) = weak
                    .upgrade()
                    .filter(|controller| controller.is_current(&link))
                else {
                    return;
                };
                let Some(ui) = controller.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<LinkData>();

                match result {
                    Ok(page) => {
                        let mut state = controller.state.borrow_mut();

                        state.files.extend(page.files);
                        state.next = page.next;
                        data.set_library(page.name.unwrap_or_default().into());
                        data.set_next_page(state.next.is_some());
                        data.set_files(model(
                            state.files.iter().enumerate().map(file_row).collect(),
                        ));
                        data.set_status("".into());
                    }
                    Err(error) => controller.status(&crate::text::explain(&error)),
                }
            },
        );

        *self.library_request.borrow_mut() = Some(task);
    }

    fn play(&self, ui: &AppWindow, link: &Arc<Link>, index: usize, host: bool) {
        let state = self.state.borrow();
        let Some(file) = state.files.get(index).cloned() else {
            return;
        };
        let peer = state.library_peer;

        drop(state);

        if host && peer.is_none() {
            if let Err(error) = self.ctx.app.link_local_file(&file) {
                self.status(&crate::text::explain(&error));
                return;
            }

            self.leave_party(ui);

            match link.host_party(file.clone()) {
                Ok(snapshot) => {
                    self.close();
                    self.show_party(ui, None, &snapshot, true);
                    self.ctx.open(Page::Player(PlayRequest::PartyLocal {
                        file,
                        party: snapshot.id,
                    }));
                }
                Err(error) => self.status(&crate::text::explain(&error)),
            }
        } else {
            let request = if let Some(peer) = peer {
                PlayRequest::PeerFile {
                    peer,
                    file,
                    party: None,
                }
            } else {
                match self.ctx.app.link_local_file(&file) {
                    Ok(path) => PlayRequest::Local(path),
                    Err(error) => {
                        self.status(&crate::text::explain(&error));
                        return;
                    }
                }
            };

            self.close();
            self.ctx.open(Page::Player(request));
        }
    }

    fn join_party(&self, link: &Arc<Link>, id: EndpointId) {
        let Ok(peer) = link.peer(id) else {
            return;
        };
        let weak = self.me.clone();
        let link = link.clone();

        self.ctx
            .spawn(async move { peer.join_party().await }, move |result| {
                let Some(controller) = weak
                    .upgrade()
                    .filter(|controller| controller.is_current(&link))
                else {
                    return;
                };
                let Some(ui) = controller.ctx.ui.upgrade() else {
                    return;
                };

                match result {
                    Ok(snapshot) => {
                        controller.leave_party(&ui);
                        controller.close();
                        controller.show_party(&ui, Some(id), &snapshot, true);
                        controller.ctx.open(Page::Player(PlayRequest::PeerFile {
                            peer: id,
                            file: snapshot.file,
                            party: Some(snapshot.id),
                        }));
                    }
                    Err(error) => controller.status(&crate::text::explain(&error)),
                }
            });
    }

    fn show_party(
        &self,
        ui: &AppWindow,
        host: Option<EndpointId>,
        snapshot: &PartySnapshot,
        open: bool,
    ) {
        let data = ui.global::<LinkData>();
        let mut state = self.state.borrow_mut();
        let participants = snapshot.participant_count;
        let label = if participants == 1 {
            "1 person".to_owned()
        } else {
            format!("{participants} people")
        };

        state.party = Some(ActiveParty {
            id: snapshot.id,
            host,
        });
        data.set_party(snapshot.file.name.as_str().into());
        data.set_hosting(host.is_none());
        data.set_participant_label(label.into());

        if state.chat != snapshot.chat {
            state.chat = snapshot.chat.clone();
            data.set_chat(model(
                snapshot
                    .chat
                    .iter()
                    .map(|entry| LinkChatRow {
                        sender: entry.sender.as_str().into(),
                        message: entry.text.as_str().into(),
                    })
                    .collect(),
            ));
        }
        if open {
            data.set_chat_open(true);
        }
    }

    fn poll_party(&self, ui: &AppWindow, link: &Arc<Link>) {
        let Some(party) = self.state.borrow().party else {
            return;
        };
        let Some(router) = self.router.upgrade() else {
            return;
        };

        if party_on_page(&router.current()) != Some(party.id) {
            return;
        }
        if party.host.is_none() {
            if let Some(sample) = router.host().and_then(|host| host.link_sample()) {
                link.party_sample(sample);
            }
            if let Some(snapshot) = link.party() {
                self.show_party(ui, None, &snapshot, false);
            }

            return;
        }
        if self
            .party_request
            .borrow()
            .as_ref()
            .is_some_and(|task| !task.is_finished())
        {
            return;
        }

        let host_id = party.host.expect("guest party has a host");
        let Ok(peer) = link.peer(host_id) else {
            self.leave_party(ui);
            return;
        };
        let weak = self.me.clone();

        let task = self.ctx.spawn(
            async move {
                let sent = Instant::now();
                let response = peer.party().await;

                (response, sent.elapsed() / 2)
            },
            move |(result, one_way)| {
                let Some(controller) = weak
                    .upgrade()
                    .filter(|controller| controller.state.borrow().party == Some(party))
                else {
                    return;
                };
                let Some(ui) = controller.ctx.ui.upgrade() else {
                    return;
                };

                match result {
                    Ok(Some(snapshot)) if snapshot.joined && snapshot.id == party.id => {
                        if let Some(player) =
                            controller.router.upgrade().and_then(|router| router.host())
                            && let Some(sample) = player.link_sample()
                        {
                            player.correct_link(correct_drift(
                                sample,
                                snapshot.playback.advance(one_way),
                            ));
                        }

                        controller.show_party(&ui, Some(host_id), &snapshot, false);
                    }
                    _ => {
                        controller.leave_party(&ui);
                        controller.status("The watch party ended or the connection was lost.");
                    }
                }
            },
        );

        *self.party_request.borrow_mut() = Some(task);
    }

    fn leave_party(&self, ui: &AppWindow) {
        let state = self.state.borrow();
        let link = state.link.clone();
        let party = state.party;

        drop(state);

        if let (Some(link), Some(party)) = (link, party) {
            if let Some(host) = party.host {
                if let Ok(peer) = link.peer(host) {
                    self.ctx.runtime.spawn(async move {
                        let _ = peer.leave_party().await;
                    });
                }
                if let Some(player) = self.router.upgrade().and_then(|router| router.host()) {
                    player.reset_link_speed();
                }
            } else {
                link.end_party();
            }
        }

        self.clear_party(ui);
    }

    fn clear_party(&self, ui: &AppWindow) {
        if let Some(task) = self.party_request.borrow_mut().take() {
            task.abort();
        }

        let mut state = self.state.borrow_mut();
        let data = ui.global::<LinkData>();

        state.party = None;
        state.chat.clear();
        data.set_party("".into());
        data.set_hosting(false);
        data.set_chat_open(false);
        data.set_chat(ModelRc::default());
        data.set_chat_input("".into());
    }

    fn send_chat(&self, ui: &AppWindow, link: &Arc<Link>) {
        let data = ui.global::<LinkData>();
        let message = data.get_chat_input().to_string();
        let Some(party) = self.state.borrow().party else {
            return;
        };

        if let Some(id) = party.host {
            let Ok(peer) = link.peer(id) else {
                return;
            };
            let window = ui.as_weak();
            let weak = self.me.clone();

            self.ctx.spawn(
                async move { peer.chat(message.clone()).await.map(|()| message) },
                move |result| {
                    let Some(controller) = weak
                        .upgrade()
                        .filter(|controller| controller.state.borrow().party == Some(party))
                    else {
                        return;
                    };
                    let Some(ui) = window.upgrade() else {
                        return;
                    };

                    match result {
                        Ok(message) => {
                            let data = ui.global::<LinkData>();

                            if data.get_chat_input() == message {
                                data.set_chat_input("".into());
                            }
                        }
                        Err(error) => controller.status(&crate::text::explain(&error)),
                    }
                },
            );
        } else {
            match link.party_chat(&message) {
                Ok(()) => data.set_chat_input("".into()),
                Err(error) => self.status(&crate::text::explain(&error)),
            }
        }
    }

    fn remote(&self, link: &Arc<Link>, id: EndpointId, command: RemoteCommand) {
        let Ok(peer) = link.peer(id) else {
            return;
        };
        let weak = self.me.clone();

        self.ctx
            .spawn(async move { peer.remote(command).await }, move |result| {
                if let (Some(controller), Err(error)) = (weak.upgrade(), result) {
                    controller.status(&crate::text::explain(&error));
                }
            });
    }
}

async fn probe(peers: Vec<Peer>) -> HashMap<EndpointId, Presence> {
    let mut tasks = JoinSet::new();
    let mut presence = HashMap::new();

    for peer in peers {
        tasks.spawn(async move {
            let remote = peer.ping().await.ok()?;
            let party = peer.party().await.ok().flatten();

            Some((peer.id(), Presence { remote, party }))
        });
    }
    while let Some(Ok(result)) = tasks.join_next().await {
        if let Some((id, status)) = result {
            presence.insert(id, status);
        }
    }

    presence
}

fn party_on_page(page: &Page) -> Option<[u8; 16]> {
    match page {
        Page::Player(PlayRequest::PartyLocal { party, .. }) => Some(*party),
        Page::Player(PlayRequest::PeerFile { party, .. }) => *party,
        _ => None,
    }
}

fn clear_pair_fields(ui: &AppWindow) {
    let data = ui.global::<LinkData>();

    data.set_panel(LinkPanel::Overview);
    data.set_invite_address("".into());
    data.set_invite_code("".into());
    data.set_invite_qr(Image::default());
    data.set_join_address("".into());
    data.set_join_code("".into());
    data.set_join_asks_code(true);
    data.set_confirm_peer("".into());
}

fn key_tail(id: EndpointId) -> String {
    let key = id.to_string();

    key.chars()
        .rev()
        .take(6)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect()
}

pub(crate) fn show_devices(data: &LinkData<'_>, rows: Vec<LinkDeviceRow>, same_devices: bool) {
    let shown = data.get_devices();

    match shown.as_any().downcast_ref::<VecModel<LinkDeviceRow>>() {
        Some(shown) if same_devices => sync_rows(shown, &rows),
        _ => data.set_devices(model(rows)),
    }
}

fn device_row(index: usize, device: &PairedDevice, presence: Option<&Presence>) -> LinkDeviceRow {
    let connection = if presence.is_some() {
        "Connected"
    } else {
        "Offline"
    };

    LinkDeviceRow {
        index: index as i32,
        name: device.name.as_str().into(),
        detail: format!("{connection} · {}", key_tail(device.id())).into(),
        online: presence.is_some(),
        remote: presence.is_some_and(|presence| presence.remote),
        approved: device.remote,
        party: presence
            .and_then(|presence| presence.party.as_ref())
            .filter(|party| !party.joined)
            .map(|party| party.file.name.as_str())
            .unwrap_or_default()
            .into(),
    }
}

fn file_row((index, file): (usize, &SharedFile)) -> LinkFileRow {
    LinkFileRow {
        index: index as i32,
        name: file.name.as_str().into(),
        size: crate::text::size(file.size).into(),
    }
}

fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

pub(crate) fn qr_image(qr: PairQr) -> Image {
    let quiet_zone = 4;
    let scale = 4;

    let width = (qr.width + quiet_zone * 2) * scale;
    let mut pixels = SharedPixelBuffer::<Rgb8Pixel>::new(width as u32, width as u32);

    for (index, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
        let x = (index % width / scale).checked_sub(quiet_zone);
        let y = (index / width / scale).checked_sub(quiet_zone);
        let dark = x
            .zip(y)
            .is_some_and(|(x, y)| x < qr.width && y < qr.width && qr.dark[y * qr.width + x]);
        let shade = if dark { 0 } else { 255 };

        *pixel = Rgb8Pixel::new(shade, shade, shade);
    }

    Image::from_rgb8(pixels)
}

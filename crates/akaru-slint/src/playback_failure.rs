use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use akaru_app::{
    Availability, CatalogError, CopyRetry, MediaError, PlayLinkError, PlaybackSession, ServerError,
    TitleKey, VersionId,
    streaming::{StreamSelection, StreamingSource},
};
use akaru_player::PlayerSnapshot;
use slint::ComponentHandle;

use crate::{
    PlaybackFailure, motor,
    navigation::{Page, PlayRequest, StreamTarget},
    pages::Context,
    playback::{PlayError, Prepared},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Offline,
    Missing,
    Permission,
    Network,
    Busy,
    Version,
    SignIn,
    Changed,
    Stream,
    Unknown,
}

impl Cause {
    fn text(self) -> (&'static str, &'static str) {
        match self {
            Self::Offline => (
                "Offline mode is on",
                "Choose a saved copy or turn off offline mode to stream.",
            ),
            Self::Missing => (
                "File not found",
                "Reconnect the drive or rescan your library if the file moved.",
            ),
            Self::Permission => (
                "Akaru can’t read this file",
                "Check that Akaru is allowed to read it, then try again.",
            ),
            Self::Network => (
                "Can’t reach the server",
                "Check your network and that the media server is running.",
            ),
            Self::Busy => (
                "The server didn’t send the film",
                "It may be busy or restarting. Wait a moment, then try again.",
            ),
            Self::Version => (
                "This version won’t play",
                "The server didn’t send anything Akaru can play. Try another version.",
            ),
            Self::SignIn => (
                "The server refused access",
                "Check in Accounts that you are signed in and may use this library.",
            ),
            Self::Changed => (
                "The connection changed",
                "Open the title again to see what you can play.",
            ),
            Self::Stream => (
                "This stream won’t play",
                "Choose another source for this episode, or try again later.",
            ),
            Self::Unknown => (
                "Playback stopped",
                "Akaru couldn’t find out why. Check that the source is available, then try again.",
            ),
        }
    }
    pub fn of_stream(snapshot: &PlayerSnapshot) -> Self {
        match snapshot.http_error {
            None if snapshot.connection_lost => Self::Network,
            status => Self::from_http(status),
        }
    }

    fn from_http(status: Option<u16>) -> Self {
        match status {
            Some(401 | 403) => Self::SignIn,
            Some(404 | 410) => Self::Missing,
            Some(408 | 429 | 500..) => Self::Busy,
            _ => Self::Unknown,
        }
    }

    pub fn classify(error: &PlayError, offline: bool) -> Self {
        match error {
            PlayError::LocalFile(e)
            | PlayError::Catalog(CatalogError::OpenFile { error: e, .. }) => match e.kind() {
                std::io::ErrorKind::NotFound => Self::Missing,
                std::io::ErrorKind::PermissionDenied => Self::Permission,
                _ => Self::Unknown,
            },
            PlayError::NoParts => Self::Version,
            PlayError::Catalog(CatalogError::NoCopy) if offline => Self::Offline,
            PlayError::Link(PlayLinkError::Media(e))
            | PlayError::Catalog(CatalogError::Media(e)) => match e {
                MediaError::ConnectionChanged | MediaError::Closed(_) => Self::Changed,
                MediaError::MissingCredential(_)
                | MediaError::InvalidCredential(_)
                | MediaError::Server(ServerError::Status { code: 401 | 403 }) => Self::SignIn,
                MediaError::Server(ServerError::Status { code: 429 | 500.. }) => Self::Busy,
                MediaError::Server(ServerError::MissingVersion | ServerError::NoPlayableStream) => {
                    Self::Version
                }
                MediaError::Server(ServerError::Offline) => Self::Offline,
                MediaError::UnknownTitle(TitleKey::Server { .. }) if offline => Self::Offline,
                MediaError::Server(
                    ServerError::Connect
                    | ServerError::Timeout
                    | ServerError::Transport
                    | ServerError::NoEndpoint,
                ) => Self::Network,
                _ => Self::Unknown,
            },
            _ => Self::Unknown,
        }
    }
}

pub type Again = Box<dyn FnOnce()>;

#[derive(Default)]
pub struct State {
    ticket: Cell<u64>,
    offer: RefCell<Option<CopyRetry>>,
    stream: RefCell<Option<StreamTarget>>,
    again: RefCell<Option<Again>>,
    task: RefCell<Option<tokio::task::AbortHandle>>,
}

impl State {
    pub fn clear(&self, ctx: &Context) {
        if let Some(task) = self.task.borrow_mut().take() {
            task.abort();
        }
        self.ticket.set(self.ticket.get().wrapping_add(1));
        self.offer.borrow_mut().take();
        self.stream.borrow_mut().take();
        self.again.borrow_mut().take();
        if let Some(ui) = ctx.ui.upgrade() {
            let sheet = ui.global::<PlaybackFailure>();

            sheet.set_visible(false);
            sheet.set_choose_source(false);
            sheet.set_offline(false);
            sheet.set_can_try_again(false);
            sheet.set_alternative("".into());
        }
    }
    pub fn take_stream(&self) -> Option<StreamTarget> {
        self.stream.borrow_mut().take()
    }
    pub fn try_again(&self, ctx: &Context) {
        let again = self.again.borrow_mut().take();

        self.clear(ctx);
        if let Some(again) = again {
            again();
        }
    }
    pub fn take(&self, ctx: &Context) -> Option<CopyRetry> {
        self.offer
            .borrow_mut()
            .take()
            .filter(|retry| retry.is_current(&ctx.app))
    }
}

type FailedSource = (
    TitleKey,
    VersionId,
    Option<Duration>,
    Option<Arc<PlaybackSession>>,
);

fn show(ctx: &Rc<Context>, cause: Cause, source: Option<FailedSource>) {
    let Some(ui) = ctx.ui.upgrade() else { return };

    ctx.failure.clear(ctx);

    let sheet = ui.global::<PlaybackFailure>();
    let (reason, advice) = cause.text();

    tracing::warn!(?cause, "a title could not be played");

    sheet.set_reason(reason.into());
    sheet.set_advice(advice.into());
    sheet.set_offline(cause == Cause::Offline && ctx.app.is_offline_mode());
    sheet.set_visible(true);
    motor::fails(&ui);

    let Some((key, failed, start, current)) = source else {
        return;
    };

    if ctx.is_offline() {
        return;
    }

    let Ok(owner) = ctx.app.tracking() else {
        return;
    };
    let weak = Rc::downgrade(ctx);
    let ticket = ctx.failure.ticket.get();
    let app = ctx.app.clone();

    let task = ctx.spawn(
        async move {
            if !Arc::ptr_eq(&owner, &app.tracking().ok()?) {
                return None;
            }

            let retry = app
                .another_edition(&key, &failed, start, current.as_deref())
                .await?;
            Arc::ptr_eq(&owner, &app.tracking().ok()?).then_some(retry)
        },
        move |result| {
            let (Some(ctx), Some(retry)) = (weak.upgrade(), result) else {
                return;
            };

            if ctx.failure.ticket.get() != ticket || !retry.is_current(&ctx.app) {
                return;
            }

            let Some(ui) = ctx.ui.upgrade() else { return };
            let sheet = ui.global::<PlaybackFailure>();
            let quality = retry
                .height()
                .filter(|h| *h > 0)
                .map(|h| format!(" ({h}p)"))
                .unwrap_or_default();
            let text = if let Some(provider) = retry.other_provider() {
                format!("This movie is also on {provider}{quality}. It continues from that server’s progress.")
            } else {
                format!("Another version{quality} is available on the same server.")
            };

            ctx.failure.offer.replace(Some(retry));
            sheet.set_alternative(text.into());
        },
    );

    ctx.failure.task.replace(Some(task));
}

fn stream_failure(ctx: &Rc<Context>, target: Option<StreamTarget>) {
    if ctx.is_offline() {
        show(ctx, Cause::Offline, None);
        return;
    }
    show(ctx, Cause::Stream, None);
    if let Some(target) = target.filter(|target| target.available(&ctx.app))
        && let Some(ui) = ctx.ui.upgrade()
    {
        ctx.failure.stream.replace(Some(target));
        ui.global::<PlaybackFailure>().set_choose_source(true);
    }
}

fn offer_again(ctx: &Context, again: Again) {
    if let Some(ui) = ctx.ui.upgrade() {
        ctx.failure.again.replace(Some(again));
        ui.global::<PlaybackFailure>().set_can_try_again(true);
    }
}

pub fn preparation(ctx: &Rc<Context>, request: &PlayRequest, error: &PlayError) {
    if let PlayRequest::Streaming {
        episode, selection, ..
    } = request
    {
        let source = match selection.selection.as_ref() {
            StreamSelection::Online(_) => Some(StreamingSource::Online),
            StreamSelection::Torrent { .. } => Some(StreamingSource::Torrent),
            StreamSelection::Debrid { .. } => Some(StreamingSource::Debrid),
            StreamSelection::Automatic(source) => Some(*source),
            StreamSelection::Default => None,
        };
        let target = source.and_then(|source| StreamTarget::new(&ctx.app, episode, source));

        if let (Some(target), StreamSelection::Online(stream)) =
            (&target, selection.selection.as_ref())
        {
            target.forget_online(&ctx.app, &stream.provider, stream.dub);
        }
        stream_failure(ctx, target);
        return;
    }

    let cause = Cause::classify(error, ctx.app.is_offline_mode());
    let source = match request {
        PlayRequest::Catalog {
            chosen:
                Some(Availability::ServerItem {
                    server,
                    item,
                    version: Some(version),
                }),
            ..
        } if cause == Cause::Version => Some((
            TitleKey::Server {
                server: server.clone(),
                item: item.clone(),
            },
            version.clone(),
            None,
            None,
        )),
        _ => None,
    };

    show(ctx, cause, source);

    let weak = Rc::downgrade(ctx);
    let request = request.clone();

    offer_again(
        ctx,
        Box::new(move || {
            if let Some(ctx) = weak.upgrade() {
                ctx.open(Page::Player(request));
            }
        }),
    );
}

pub fn stopped(
    ctx: &Rc<Context>,
    playback: &Prepared,
    part: usize,
    position: Duration,
    cause: Cause,
    again: Again,
) {
    if let Some(stream) = &playback.streaming {
        stream.item.forget_failed_stream(&ctx.app);
        stream_failure(ctx, Some(stream.item.target.clone()));
        return;
    }

    let source = playback
        .remote
        .as_ref()
        .map(|remote| remote.session())
        .filter(|p| !p.is_audio() && !p.is_local_copy())
        .map(|p| {
            let part = &playback.parts[part];
            let time = if position.is_zero() {
                part.source.start.unwrap_or_default()
            } else {
                position
            };
            (
                p.key().clone(),
                p.source.version.clone(),
                Some(part.offset.saturating_add(time)),
                Some(p.clone()),
            )
        });

    show(ctx, cause, source);
    offer_again(ctx, again);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn playback_failures_only_explain_known_causes() {
        let offline = PlayError::Catalog(CatalogError::Media(MediaError::UnknownTitle(
            TitleKey::Server {
                server: akaru_app::ServerId::new("one"),
                item: akaru_app::ServerItemId::new("movie"),
            },
        )));

        assert_eq!(Cause::classify(&offline, true), Cause::Offline);
        assert_eq!(Cause::classify(&offline, false), Cause::Unknown);

        let no_copy = PlayError::Catalog(CatalogError::NoCopy);

        assert_eq!(Cause::classify(&no_copy, true), Cause::Offline);
        assert_eq!(Cause::classify(&no_copy, false), Cause::Unknown);

        assert_eq!(Cause::from_http(Some(503)), Cause::Busy);
        assert_eq!(Cause::from_http(Some(403)), Cause::SignIn);
        assert_eq!(Cause::from_http(Some(404)), Cause::Missing);
        assert_eq!(Cause::from_http(None), Cause::Unknown);

        let media = |e| PlayError::Link(PlayLinkError::Media(e));
        for (error, cause) in [
            (
                media(MediaError::Server(ServerError::Offline)),
                Cause::Offline,
            ),
            (
                PlayError::LocalFile(std::io::ErrorKind::NotFound.into()),
                Cause::Missing,
            ),
            (
                media(MediaError::Server(ServerError::Timeout)),
                Cause::Network,
            ),
            (
                media(MediaError::Server(ServerError::Transport)),
                Cause::Network,
            ),
            (
                media(MediaError::Server(ServerError::Status { code: 503 })),
                Cause::Busy,
            ),
            (
                media(MediaError::Server(ServerError::MissingVersion)),
                Cause::Version,
            ),
            (
                media(MediaError::Server(ServerError::Status { code: 403 })),
                Cause::SignIn,
            ),
            (
                PlayError::LocalFile(std::io::Error::other("https://private/?token=secret")),
                Cause::Unknown,
            ),
        ] {
            let got = Cause::classify(&error, false);

            assert_eq!(got, cause);
            assert!(!format!("{:?}", got.text()).contains("secret"));
        }
    }
}

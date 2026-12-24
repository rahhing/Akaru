use std::{rc::Rc, sync::Arc, time::Duration};

use slint::ComponentHandle;

use super::command_for;
use crate::{
    AppWindow, BookReaderData, TtsData,
    media_controls::{Command, Metadata, Properties, Service, Status},
    pages::Context,
};

pub(super) fn show(ctx: &Rc<Context>, ui: &AppWindow) {
    let properties = properties(ui);
    let mut shown = ctx.read_aloud.lock_screen.borrow_mut();

    if let Some(service) = shown.as_ref() {
        service.update(properties, Duration::ZERO, false);
        return;
    }

    let weak = Rc::downgrade(ctx);

    *shown = Some(Service::start(
        &ctx.ui,
        properties,
        Duration::ZERO,
        move |command| {
            if let Some(ctx) = weak.upgrade() {
                obey(&ctx, &command);
            }
        },
    ));
}

fn properties(ui: &AppWindow) -> Properties {
    let book = ui.global::<BookReaderData>();
    let mut metadata = Metadata::new(book.get_title().into());

    metadata.artist = Some(book.get_author().into()).filter(|author: &String| !author.is_empty());
    metadata.album = Some(book.get_chapter().into()).filter(|chapter: &String| !chapter.is_empty());

    Properties {
        metadata: Arc::new(metadata),
        status: if ui.global::<TtsData>().get_playing() {
            Status::Playing
        } else {
            Status::Paused
        },
        can_play: true,
        can_seek: false,
        can_next: true,
        can_previous: true,
        volume: 1.0,
        rate: 1.0,
        audio: true,
        #[cfg(target_os = "android")]
        speech: true,
    }
}

fn obey(ctx: &Rc<Context>, command: &Command) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let playing = ui.global::<TtsData>().get_playing();

    match command {
        Command::Play if !playing => command_for(ctx, &ui, "play", 0),
        Command::Pause if playing => command_for(ctx, &ui, "play", 0),
        Command::PlayPause => command_for(ctx, &ui, "play", 0),
        Command::Stop => command_for(ctx, &ui, "stop", 0),
        Command::Next => command_for(ctx, &ui, "skip", 1),
        Command::Previous => command_for(ctx, &ui, "skip", -1),
        Command::Play | Command::Pause | Command::Seek(_) | Command::SetPosition(..) => {}
    }
}

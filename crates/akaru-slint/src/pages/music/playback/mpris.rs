use std::{path::PathBuf, rc::Rc, sync::Arc, time::Duration};

#[cfg(target_os = "linux")]
use slint::{ComponentHandle, winit_030::WinitWindowAccessor};

use super::{Action, MusicPlayback, View};
use crate::media_controls::{Command, Metadata, Properties, Service, Status};

#[derive(Default)]
pub(super) struct NowPlaying {
    service: Option<Service>,
    metadata: Option<Arc<Metadata>>,
    token: u64,
    position: Duration,
}

impl NowPlaying {
    pub fn unpublish(&mut self) {
        self.service = None;
    }

    pub fn artwork(&mut self, token: u64, file: Option<PathBuf>) {
        if self.token == token
            && let Some(metadata) = &mut self.metadata
        {
            Arc::make_mut(metadata).artwork = file;
        }
    }
}

impl MusicPlayback {
    pub(super) fn publish(self: &Rc<Self>, view: &View) {
        let mut playing = self.mpris.borrow_mut();
        let Some(track) = &view.track else {
            playing.unpublish();
            return;
        };

        if view.token != playing.token || playing.metadata.is_none() {
            let mut metadata = Metadata::new(track.title.clone());

            metadata.artist.clone_from(&track.artist);
            metadata.album.clone_from(&track.album);
            playing.metadata = Some(Arc::new(metadata));
        }

        let Some(metadata) = &mut playing.metadata else {
            return;
        };

        if metadata.length != view.duration {
            Arc::make_mut(metadata).length = view.duration;
        }

        let metadata = metadata.clone();
        let jumped = playing.token == view.token
            && playing.position.abs_diff(view.position) > Duration::from_millis(450);

        playing.token = view.token;
        playing.position = view.position;

        if view.video {
            playing.unpublish();
            return;
        }

        #[cfg(all(test, target_os = "linux"))]
        let Some(address) = self.ctx.test_mpris_bus.borrow().clone() else {
            return;
        };

        let properties = Properties {
            metadata,
            status: if view.stopped {
                Status::Stopped
            } else if view.paused {
                Status::Paused
            } else {
                Status::Playing
            },
            can_play: true,
            can_seek: view.seekable,
            can_next: view.next,
            can_previous: true,
            volume: view.volume / 100.0,
            rate: 1.0,
            #[cfg(not(target_os = "linux"))]
            audio: true,
            #[cfg(target_os = "android")]
            speech: false,
        };

        if let Some(service) = &playing.service {
            service.update(properties, view.position, jumped);
            return;
        }

        let weak = Rc::downgrade(self);
        let apply = move |command| {
            if let Some(playback) = weak.upgrade() {
                playback.apply(command);
            }
        };

        #[cfg(all(not(test), target_os = "linux"))]
        let service = Service::start(&self.ctx.runtime, properties, view.position, apply);
        #[cfg(all(test, target_os = "linux"))]
        let service = Service::start_on(
            &self.ctx.runtime,
            zbus::connection::Builder::address(address),
            properties,
            view.position,
            apply,
        );

        #[cfg(not(target_os = "linux"))]
        let service = Service::start(&self.ctx.ui, properties, view.position, apply);

        playing.service = Some(service);
    }

    fn apply(&self, command: Command) {
        let action = match command {
            Command::Next => Action::Next,
            Command::Previous => Action::Previous,
            Command::Play => Action::Play,
            Command::Pause => Action::Pause,
            #[cfg(not(target_os = "windows"))]
            Command::PlayPause => Action::PlayPause,
            Command::Stop => Action::Stop,
            #[cfg(target_os = "linux")]
            Command::Volume(volume) => Action::Volume(volume * 100.0),
            Command::Seek(delta) => Action::SeekRelative(delta),
            Command::SetPosition(id, micros) => {
                if self
                    .mpris
                    .borrow()
                    .metadata
                    .as_ref()
                    .is_none_or(|metadata| id != metadata.id)
                {
                    return;
                }

                Action::Seek(Duration::from_micros(micros.max(0) as u64))
            }
            #[cfg(target_os = "linux")]
            Command::Raise => {
                if let Some(ui) = self.ctx.ui.upgrade() {
                    let _ = ui.show();

                    ui.window().set_minimized(false);
                    ui.window()
                        .with_winit_window(|window| window.focus_window());
                }
                return;
            }
            #[cfg(target_os = "linux")]
            Command::Rate(_) => return,
        };

        self.send(action);
    }
}

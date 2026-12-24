#[cfg(target_os = "ios")]
mod interruptions;
#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "apple.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod platform;
#[cfg(target_os = "android")]
#[path = "android.rs"]
mod platform;

use std::{sync::Arc, time::Duration};

use parking_lot::RwLock;
use tokio::sync::mpsc::{self, Sender};

#[cfg(target_os = "android")]
pub use self::platform::{heard_button, heard_focus, heard_place, heard_unplugging};
use crate::{
    AppWindow,
    media_controls::{Command, Properties, TrackId},
};

#[derive(Clone)]
struct Dispatch {
    commands: Sender<Command>,
    track: Arc<RwLock<TrackId>>,
}

impl Dispatch {
    fn send(&self, command: Command) -> bool {
        self.commands.try_send(command).is_ok()
    }

    fn seek_to(&self, position: i64) -> bool {
        self.send(Command::SetPosition(
            self.track.read().clone(),
            position.max(0),
        ))
    }
}

pub struct Service {
    backend: Option<platform::Controls>,
    track: Arc<RwLock<TrackId>>,
    task: Option<slint::JoinHandle<()>>,
}

impl Service {
    pub fn start(
        ui: &slint::Weak<AppWindow>,
        properties: Properties,
        position: Duration,
        apply: impl Fn(Command) + 'static,
    ) -> Self {
        let (commands, mut actions) = mpsc::channel(32);
        let track = Arc::new(RwLock::new(properties.metadata.id.clone()));
        let mut service = Self {
            backend: None,
            track: track.clone(),
            task: None,
        };

        if cfg!(test) {
            return service;
        }

        let dispatch = Dispatch { commands, track };

        match platform::Controls::new(ui, dispatch) {
            Ok(backend) => service.backend = Some(backend),
            Err(error) => {
                eprintln!("akaru-slint: {error}");
                return service;
            }
        }

        service.task = slint::spawn_local(async move {
            while let Some(action) = actions.recv().await {
                apply(action);
            }
        })
        .ok();

        service.update(properties, position, true);
        service
    }

    pub fn update(&self, properties: Properties, position: Duration, seeked: bool) {
        if let Some(backend) = &self.backend {
            self.track.write().clone_from(&properties.metadata.id);
            backend.update(properties, position, seeked);
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

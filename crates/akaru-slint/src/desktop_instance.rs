#[cfg(target_os = "macos")]
mod macos;

use std::{
    fs::{self, File, TryLockError},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use akaru_app::{DeepLink, Route};
use slint::{ComponentHandle, Timer, TimerMode, winit_030::WinitWindowAccessor};

use crate::{AppWindow, Session};

const MAX_REQUEST: u64 = 8192;
const OPEN_WINDOW: &[u8] = b"";

#[derive(Debug, thiserror::Error)]
pub enum InstanceError {
    #[error("could not create the desktop request directory")]
    CreateDirectory(#[source] io::Error),
    #[error("could not open Akaru's desktop lock")]
    OpenLock(#[source] io::Error),
    #[error("could not acquire Akaru's desktop lock")]
    Lock(#[source] io::Error),
    #[error("could not create a request for the running Akaru window")]
    CreateRequest(#[source] io::Error),
    #[error("could not write a request for the running Akaru window")]
    WriteRequest(#[source] io::Error),
    #[error("could not deliver a request to the running Akaru window")]
    DeliverRequest(#[source] io::Error),
    #[error("the Akaru link is too long")]
    LinkLength,
}

pub struct Instance {
    _lock: File,
    incoming: PathBuf,
}

impl Instance {
    pub fn acquire(
        directory: &Path,
        link: Option<&DeepLink>,
    ) -> Result<Option<Self>, InstanceError> {
        let incoming = directory.join("desktop-requests");

        fs::create_dir_all(&incoming).map_err(InstanceError::CreateDirectory)?;

        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join("desktop.lock"))
            .map_err(InstanceError::OpenLock)?;

        match lock.try_lock() {
            Ok(()) => Ok(Some(Self {
                _lock: lock,
                incoming,
            })),
            Err(TryLockError::WouldBlock) => {
                let uri = link.map(DeepLink::to_uri);

                enqueue(&incoming, uri.as_deref().map_or(OPEN_WINDOW, str::as_bytes))?;
                Ok(None)
            }
            Err(TryLockError::Error(error)) => Err(InstanceError::Lock(error)),
        }
    }

    pub fn listen(
        &self,
        session: &Session,
        ui: &AppWindow,
        initial: Option<&DeepLink>,
    ) -> DesktopRequests {
        let incoming = self.incoming.clone();
        let router = Rc::downgrade(&session.router);
        let ui = ui.as_weak();
        let timer = Timer::default();
        let deliver = Rc::new(move |link| {
            if let (Some(router), Some(ui)) = (router.upgrade(), ui.upgrade()) {
                let _ = ui.show();

                ui.window().set_minimized(false);
                ui.window()
                    .with_winit_window(|window| window.focus_window());

                if let Some(link) = link {
                    router.open_desktop_route(link);
                }
            }
        });

        if let Some(link) = initial.cloned() {
            let deliver = deliver.clone();

            Timer::single_shot(Duration::ZERO, move || deliver(Some(Route::from(link))));
        }

        #[cfg(target_os = "macos")]
        let events = {
            let deliver = deliver.clone();

            macos::UrlEvents::register(move |uri| {
                if uri.len() <= MAX_REQUEST as usize
                    && let Ok(link) = DeepLink::parse(uri)
                {
                    let deliver = deliver.clone();

                    Timer::single_shot(Duration::ZERO, move || deliver(Some(Route::from(link))));
                }
            })
        };

        timer.start(TimerMode::Repeated, Duration::from_millis(200), move || {
            for request in drain(&incoming) {
                deliver(request);
            }
        });

        DesktopRequests {
            _timer: timer,
            #[cfg(target_os = "macos")]
            _events: events,
        }
    }
}

pub struct DesktopRequests {
    _timer: Timer,
    #[cfg(target_os = "macos")]
    _events: Option<macos::UrlEvents>,
}

fn enqueue(directory: &Path, payload: &[u8]) -> Result<(), InstanceError> {
    if payload.len() as u64 > MAX_REQUEST {
        return Err(InstanceError::LinkLength);
    }

    let mut request = tempfile::Builder::new()
        .prefix(".request-")
        .tempfile_in(directory)
        .map_err(InstanceError::CreateRequest)?;

    let destination = request.path().with_extension("uri");

    request
        .write_all(payload)
        .map_err(InstanceError::WriteRequest)?;
    request
        .persist_noclobber(destination)
        .map_err(|error| InstanceError::DeliverRequest(error.error))?;

    Ok(())
}

fn drain(directory: &Path) -> Vec<Option<Route>> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut entries: Vec<_> = entries
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "uri"))
        .collect();

    entries.sort_by_cached_key(|entry| {
        entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
    });

    entries
        .into_iter()
        .filter_map(|entry| {
            let path = entry.path();
            let payload = if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                read_request(&path)
            } else {
                None
            };

            let _ = fs::remove_file(path);
            payload
        })
        .collect()
}

fn read_request(path: &Path) -> Option<Option<Route>> {
    let mut text = String::new();

    let size = File::open(path)
        .ok()?
        .take(MAX_REQUEST + 1)
        .read_to_string(&mut text)
        .ok()?;

    if size as u64 > MAX_REQUEST {
        return None;
    }
    if text.is_empty() {
        return Some(None);
    }

    DeepLink::parse(&text)
        .ok()
        .map(|link| Some(Route::from(link)))
}

#[cfg(test)]
mod tests {
    use akaru_app::{DeepLink, Route};

    use super::{Instance, MAX_REQUEST, drain, enqueue};

    #[test]
    fn only_the_first_process_owns_the_lock_and_the_link_is_delivered_once() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path();
        let primary = Instance::acquire(path, None).unwrap().unwrap();
        let link = DeepLink::parse("akaru://open?profile=Kids").unwrap();

        assert!(Instance::acquire(path, Some(&link)).unwrap().is_none());
        assert_eq!(drain(&primary.incoming), vec![Some(Route::from(link))]);
        assert!(drain(&primary.incoming).is_empty());

        drop(primary);

        assert!(Instance::acquire(path, None).unwrap().is_some());
    }

    #[test]
    fn malformed_and_oversized_requests_do_not_reach_the_router() {
        let directory = tempfile::tempdir().unwrap();

        enqueue(directory.path(), b"invalid").unwrap();
        enqueue(directory.path(), b"").unwrap();

        assert!(enqueue(directory.path(), &vec![0; MAX_REQUEST as usize + 1]).is_err());
        assert_eq!(drain(directory.path()), vec![None]);
    }
}

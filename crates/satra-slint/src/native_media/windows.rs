use std::{
    cell::{Cell, RefCell},
    os::windows::ffi::OsStrExt,
    path::Path,
    time::Duration,
};

use slint::{
    ComponentHandle,
    winit_030::{
        WinitWindowAccessor,
        winit::raw_window_handle::{HasWindowHandle, RawWindowHandle},
    },
};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsDisplayUpdater, SystemMediaTransportControlsTimelineProperties,
    },
    Storage::{StorageFile, Streams::RandomAccessStreamReference},
    Win32::{
        Foundation::HWND,
        System::WinRT::{
            ISystemMediaTransportControlsInterop, RO_INIT_SINGLETHREADED, RoInitialize,
            RoUninitialize,
        },
    },
    core::{Error as WindowsError, HSTRING, Ref, factory},
};

use crate::{
    AppWindow,
    media_controls::{Command, Properties, Status},
    native_media::Dispatch,
};

#[derive(Debug, thiserror::Error)]
pub enum ControlsError {
    #[error("the Satra window handle is unavailable for media controls")]
    Window,
    #[error("Windows Runtime could not initialize for media controls")]
    Initialize(#[source] WindowsError),
    #[error("Windows System Media Transport Controls are unavailable")]
    Open(#[source] WindowsError),
    #[error("could not create the Windows media timeline")]
    Timeline(#[source] WindowsError),
    #[error("could not subscribe to Windows media buttons")]
    Buttons(#[source] WindowsError),
    #[error("could not subscribe to Windows media seeks")]
    Seek(#[source] WindowsError),
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

pub struct Controls {
    controls: SystemMediaTransportControls,
    timeline: SystemMediaTransportControlsTimelineProperties,
    buttons: Option<i64>,
    seek: Option<i64>,
    published: RefCell<Option<(Properties, Duration)>>,
    reported_failure: Cell<bool>,
    _apartment: Apartment,
}

impl Controls {
    pub fn new(ui: &slint::Weak<AppWindow>, dispatch: Dispatch) -> Result<Self, ControlsError> {
        let handle = ui
            .upgrade()
            .and_then(|ui| {
                ui.window().with_winit_window(|window| {
                    let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw()
                    else {
                        return None;
                    };

                    Some(HWND(handle.hwnd.get() as _))
                })
            })
            .flatten()
            .ok_or(ControlsError::Window)?;

        unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.map_err(ControlsError::Initialize)?;

        let apartment = Apartment;
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()
                .map_err(ControlsError::Open)?;
        let controls = unsafe { interop.GetForWindow(handle) }.map_err(ControlsError::Open)?;

        let mut service = Self {
            controls,
            timeline: SystemMediaTransportControlsTimelineProperties::new()
                .map_err(ControlsError::Timeline)?,
            buttons: None,
            seek: None,
            published: RefCell::default(),
            reported_failure: Cell::new(false),
            _apartment: apartment,
        };

        let buttons = TypedEventHandler::new({
            let dispatch = dispatch.clone();

            move |_, args: Ref<'_, SystemMediaTransportControlsButtonPressedEventArgs>| {
                let button = args.ok()?.Button()?;
                let command = match button {
                    SystemMediaTransportControlsButton::Play => Command::Play,
                    SystemMediaTransportControlsButton::Pause => Command::Pause,
                    SystemMediaTransportControlsButton::Stop => Command::Stop,
                    SystemMediaTransportControlsButton::Next => Command::Next,
                    SystemMediaTransportControlsButton::Previous => Command::Previous,
                    SystemMediaTransportControlsButton::FastForward => Command::Seek(10_000_000),
                    SystemMediaTransportControlsButton::Rewind => Command::Seek(-10_000_000),
                    _ => return Ok(()),
                };

                dispatch.send(command);
                Ok(())
            }
        });
        let seek = TypedEventHandler::new(
            move |_, args: Ref<'_, PlaybackPositionChangeRequestedEventArgs>| {
                let position = args.ok()?.RequestedPlaybackPosition()?;

                dispatch.seek_to(position.duration / 10);
                Ok(())
            },
        );

        service.buttons = Some(
            service
                .controls
                .ButtonPressed(&buttons)
                .map_err(ControlsError::Buttons)?,
        );
        service.seek = Some(
            service
                .controls
                .PlaybackPositionChangeRequested(&seek)
                .map_err(ControlsError::Seek)?,
        );

        Ok(service)
    }

    pub fn update(&self, properties: Properties, position: Duration, seeked: bool) {
        let mut published = self.published.borrow_mut();

        let before = published.as_ref();

        if before.is_some_and(|(previous, previous_position)| {
            !seeked
                && previous == &properties
                && previous_position.abs_diff(position) < Duration::from_secs(1)
        }) {
            return;
        }

        let result = self.publish(
            &properties,
            position,
            before.map(|(properties, _)| properties),
        );

        match result {
            Ok(()) => {
                self.reported_failure.set(false);
                *published = Some((properties, position));
            }
            Err(error) if !self.reported_failure.replace(true) => {
                eprintln!(
                    "satra-slint: Windows media controls could not publish playback ({})",
                    error.code()
                );
            }
            Err(_) => {}
        }
    }

    fn publish(
        &self,
        properties: &Properties,
        position: Duration,
        before: Option<&Properties>,
    ) -> windows::core::Result<()> {
        if before.is_none_or(|before| {
            before.metadata != properties.metadata || before.audio != properties.audio
        }) {
            let updater = self.controls.DisplayUpdater()?;

            update_metadata(&updater, properties)?;
        }
        if before.is_none_or(|before| {
            (
                before.can_play,
                before.can_seek,
                before.can_next,
                before.can_previous,
            ) != (
                properties.can_play,
                properties.can_seek,
                properties.can_next,
                properties.can_previous,
            )
        }) {
            self.controls.SetIsPlayEnabled(properties.can_play)?;
            self.controls.SetIsPauseEnabled(properties.can_play)?;
            self.controls.SetIsStopEnabled(properties.can_play)?;
            self.controls.SetIsNextEnabled(properties.can_next)?;
            self.controls
                .SetIsPreviousEnabled(properties.can_previous)?;
            self.controls.SetIsFastForwardEnabled(properties.can_seek)?;
            self.controls.SetIsRewindEnabled(properties.can_seek)?;
        }
        if before.is_none_or(|before| before.status != properties.status) {
            self.controls.SetPlaybackStatus(match properties.status {
                Status::Playing => MediaPlaybackStatus::Playing,
                Status::Paused => MediaPlaybackStatus::Paused,
                Status::Stopped => MediaPlaybackStatus::Stopped,
            })?;
        }

        let position = timespan(position);
        let end = timespan(properties.metadata.length.unwrap_or_default());
        let seek_end = if properties.can_seek {
            end
        } else {
            TimeSpan::default()
        };

        self.timeline.SetStartTime(TimeSpan::default())?;
        self.timeline.SetEndTime(TimeSpan {
            duration: position.duration.max(end.duration),
        })?;
        self.timeline.SetMinSeekTime(TimeSpan::default())?;
        self.timeline.SetMaxSeekTime(seek_end)?;
        self.timeline.SetPosition(position)?;
        self.controls.UpdateTimelineProperties(&self.timeline)?;
        if before.is_none() {
            self.controls.SetIsEnabled(true)?;
        }

        Ok(())
    }
}

fn update_metadata(
    updater: &SystemMediaTransportControlsDisplayUpdater,
    properties: &Properties,
) -> windows::core::Result<()> {
    let metadata = &properties.metadata;
    let title = HSTRING::from(&metadata.title);

    updater.ClearAll()?;
    if properties.audio {
        updater.SetType(MediaPlaybackType::Music)?;

        let music = updater.MusicProperties()?;

        music.SetTitle(&title)?;
        music.SetArtist(&HSTRING::from(
            metadata.artist.as_deref().unwrap_or_default(),
        ))?;
        music.SetAlbumTitle(&HSTRING::from(
            metadata.album.as_deref().unwrap_or_default(),
        ))?;
    } else {
        updater.SetType(MediaPlaybackType::Video)?;
        updater.VideoProperties()?.SetTitle(&title)?;
    }

    if let Some(artwork) = metadata.artwork.as_deref().and_then(thumbnail) {
        updater.SetThumbnail(&artwork)?;
    }

    updater.Update()
}

fn timespan(duration: Duration) -> TimeSpan {
    TimeSpan {
        duration: i64::try_from(duration.as_nanos() / 100).unwrap_or(i64::MAX),
    }
}

fn thumbnail(path: &Path) -> Option<RandomAccessStreamReference> {
    let path: Vec<_> = path.as_os_str().encode_wide().collect();
    let request = StorageFile::GetFileFromPathAsync(&HSTRING::from_wide(&path)).ok()?;
    let file = request.join();

    let _ = request.Close();

    RandomAccessStreamReference::CreateFromFile(&file.ok()?).ok()
}

impl Drop for Controls {
    fn drop(&mut self) {
        let _ = self.controls.SetIsEnabled(false);
        let _ = self.controls.SetPlaybackStatus(MediaPlaybackStatus::Closed);

        if let Some(token) = self.buttons {
            let _ = self.controls.RemoveButtonPressed(token);
        }
        if let Some(token) = self.seek {
            let _ = self.controls.RemovePlaybackPositionChangeRequested(token);
        }
        if let Ok(updater) = self.controls.DisplayUpdater() {
            let _ = updater.ClearAll();
            let _ = updater.Update();
        }
    }
}

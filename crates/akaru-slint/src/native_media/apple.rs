use std::{cell::RefCell, path::Path, ptr::NonNull, time::Duration};

use block2::RcBlock;
#[cfg(target_os = "ios")]
use objc2::msg_send;
use objc2::{AnyThread, rc::Retained, runtime::AnyObject};
#[cfg(target_os = "macos")]
use objc2_app_kit::NSImage;
#[cfg(target_os = "ios")]
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSArray, NSMutableDictionary, NSNumber, NSString};
use objc2_media_player::{
    MPChangePlaybackPositionCommandEvent, MPMediaItemArtwork, MPMediaItemPropertyAlbumTitle,
    MPMediaItemPropertyArtist, MPMediaItemPropertyArtwork, MPMediaItemPropertyPlaybackDuration,
    MPMediaItemPropertyTitle, MPNowPlayingInfoCenter, MPNowPlayingInfoMediaType,
    MPNowPlayingInfoPropertyElapsedPlaybackTime, MPNowPlayingInfoPropertyMediaType,
    MPNowPlayingInfoPropertyPlaybackRate, MPNowPlayingPlaybackState, MPRemoteCommand,
    MPRemoteCommandCenter, MPRemoteCommandEvent, MPRemoteCommandHandlerStatus,
    MPSkipIntervalCommandEvent,
};
#[cfg(target_os = "ios")]
use objc2_ui_kit::UIImage;

#[cfg(target_os = "ios")]
use super::interruptions::Interruptions;
use crate::{
    AppWindow,
    media_controls::{Command, Properties, Status, micros},
    native_media::Dispatch,
};

#[derive(Debug, thiserror::Error)]
pub enum ControlsError {
    #[error("Now Playing requires the main thread")]
    MainThread,
}

struct Handler {
    command: Retained<MPRemoteCommand>,
    target: Retained<AnyObject>,
}

impl Handler {
    fn new(
        command: Retained<MPRemoteCommand>,
        callback: impl Fn(&MPRemoteCommandEvent) -> bool + 'static,
    ) -> Self {
        let block = RcBlock::new(move |event: NonNull<MPRemoteCommandEvent>| {
            if callback(unsafe { event.as_ref() }) {
                MPRemoteCommandHandlerStatus::Success
            } else {
                MPRemoteCommandHandlerStatus::CommandFailed
            }
        });
        let target = unsafe { command.addTargetWithHandler(&block) };

        Self { command, target }
    }
}

impl Drop for Handler {
    fn drop(&mut self) {
        unsafe {
            self.command.setEnabled(false);
            self.command.removeTarget(Some(&self.target));
        }
    }
}

pub struct Controls {
    center: Retained<MPNowPlayingInfoCenter>,
    playback: [Handler; 4],
    next: Handler,
    previous: Handler,
    seeks: [Handler; 3],
    #[cfg(target_os = "ios")]
    interruptions: Interruptions,
    published: RefCell<Option<(Properties, Duration)>>,
    artwork: RefCell<Option<Retained<MPMediaItemArtwork>>>,
}

impl Controls {
    pub fn new(_ui: &slint::Weak<AppWindow>, dispatch: Dispatch) -> Result<Self, ControlsError> {
        objc2::MainThreadMarker::new().ok_or(ControlsError::MainThread)?;

        #[cfg(target_os = "ios")]
        let interruptions = Interruptions::watch(&dispatch);
        let commands = unsafe { MPRemoteCommandCenter::sharedCommandCenter() };
        let center = unsafe { MPNowPlayingInfoCenter::defaultCenter() };
        let fixed = |control, command: Command| {
            let dispatch = dispatch.clone();

            Handler::new(control, move |_| dispatch.send(command.clone()))
        };
        let (play, pause, toggle, stop, next, previous, seek, forward, backward) = unsafe {
            (
                commands.playCommand(),
                commands.pauseCommand(),
                commands.togglePlayPauseCommand(),
                commands.stopCommand(),
                commands.nextTrackCommand(),
                commands.previousTrackCommand(),
                commands.changePlaybackPositionCommand(),
                commands.skipForwardCommand(),
                commands.skipBackwardCommand(),
            )
        };
        let intervals = NSArray::from_retained_slice(&[NSNumber::new_f64(10.0)]);

        unsafe {
            forward.setPreferredIntervals(&intervals);
            backward.setPreferredIntervals(&intervals);
        }

        let playback = [
            fixed(play, Command::Play),
            fixed(pause, Command::Pause),
            fixed(toggle, Command::PlayPause),
            fixed(stop, Command::Stop),
        ];
        let next = fixed(next, Command::Next);
        let previous = fixed(previous, Command::Previous);
        let seeks = [
            Handler::new(seek.into_super(), {
                let dispatch = dispatch.clone();

                move |event| {
                    event
                        .downcast_ref::<MPChangePlaybackPositionCommandEvent>()
                        .and_then(|event| {
                            Duration::try_from_secs_f64(unsafe { event.positionTime() }).ok()
                        })
                        .is_some_and(|position| dispatch.seek_to(micros(position)))
                }
            }),
            Handler::new(forward.into_super(), relative(dispatch.clone(), 1)),
            Handler::new(backward.into_super(), relative(dispatch, -1)),
        ];

        Ok(Self {
            center,
            playback,
            next,
            previous,
            seeks,
            #[cfg(target_os = "ios")]
            interruptions,
            published: RefCell::default(),
            artwork: RefCell::default(),
        })
    }

    pub fn update(&self, properties: Properties, position: Duration, seeked: bool) {
        #[cfg(target_os = "ios")]
        self.interruptions
            .set_playing(properties.status == Status::Playing);

        let mut published = self.published.borrow_mut();

        let before = published.as_ref();

        if before.is_some_and(|(previous, previous_position)| {
            !seeked
                && previous == &properties
                && previous_position.abs_diff(position) < Duration::from_secs(1)
        }) {
            return;
        }

        if before.is_none_or(|(before, _)| before.metadata.artwork != properties.metadata.artwork) {
            *self.artwork.borrow_mut() = properties.metadata.artwork.as_deref().and_then(artwork);
        }

        let metadata = &properties.metadata;
        let info = NSMutableDictionary::<NSString, AnyObject>::new();
        let (status, rate) = match properties.status {
            Status::Playing => (MPNowPlayingPlaybackState::Playing, properties.rate),
            Status::Paused => (MPNowPlayingPlaybackState::Paused, 0.0),
            Status::Stopped => (MPNowPlayingPlaybackState::Stopped, 0.0),
        };
        let goes_by_songs = cfg!(target_os = "ios")
            && properties.audio
            && (properties.can_next || properties.can_previous);
        let [place, jumps @ ..] = &self.seeks;
        let media_type = if properties.audio {
            MPNowPlayingInfoMediaType::Audio
        } else {
            MPNowPlayingInfoMediaType::Video
        };

        unsafe {
            info.insert(
                MPMediaItemPropertyTitle,
                &NSString::from_str(&metadata.title),
            );
            if let Some(artist) = &metadata.artist {
                info.insert(MPMediaItemPropertyArtist, &NSString::from_str(artist));
            }
            if let Some(album) = &metadata.album {
                info.insert(MPMediaItemPropertyAlbumTitle, &NSString::from_str(album));
            }
            if let Some(length) = metadata.length {
                info.insert(
                    MPMediaItemPropertyPlaybackDuration,
                    &NSNumber::new_f64(length.as_secs_f64()),
                );
            }
            if let Some(artwork) = self.artwork.borrow().as_ref() {
                info.insert(MPMediaItemPropertyArtwork, artwork);
            }

            info.insert(
                MPNowPlayingInfoPropertyElapsedPlaybackTime,
                &NSNumber::new_f64(position.as_secs_f64()),
            );
            info.insert(
                MPNowPlayingInfoPropertyPlaybackRate,
                &NSNumber::new_f64(rate),
            );
            info.insert(
                MPNowPlayingInfoPropertyMediaType,
                &NSNumber::new_usize(media_type.0),
            );

            self.center.setNowPlayingInfo(Some(&info));
            if before.is_none_or(|(before, _)| before.status != properties.status) {
                self.center.setPlaybackState(status);
            }
            for handler in &self.playback {
                handler.command.setEnabled(properties.can_play);
            }
            self.next.command.setEnabled(properties.can_next);
            self.previous.command.setEnabled(properties.can_previous);
            place.command.setEnabled(properties.can_seek);
            for jump in jumps {
                jump.command
                    .setEnabled(properties.can_seek && !goes_by_songs);
            }
        }

        *published = Some((properties, position));
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        unsafe {
            self.center
                .setPlaybackState(MPNowPlayingPlaybackState::Stopped);
            self.center.setNowPlayingInfo(None);
        }
    }
}

fn relative(dispatch: Dispatch, direction: i64) -> impl Fn(&MPRemoteCommandEvent) -> bool {
    move |event| {
        event
            .downcast_ref::<MPSkipIntervalCommandEvent>()
            .and_then(|event| Duration::try_from_secs_f64(unsafe { event.interval() }).ok())
            .is_some_and(|interval| dispatch.send(Command::Seek(direction * micros(interval))))
    }
}

#[cfg(target_os = "macos")]
fn artwork(path: &Path) -> Option<Retained<MPMediaItemArtwork>> {
    let path = NSString::from_str(path.to_str()?);
    let image = NSImage::initWithContentsOfFile(NSImage::alloc(), &path)?;
    let size = image.size();
    let handler = RcBlock::new(move |_| NonNull::from(&*image));

    Some(unsafe {
        MPMediaItemArtwork::initWithBoundsSize_requestHandler(
            MPMediaItemArtwork::alloc(),
            size,
            &handler,
        )
    })
}

#[cfg(target_os = "ios")]
fn artwork(path: &Path) -> Option<Retained<MPMediaItemArtwork>> {
    let path = NSString::from_str(path.to_str()?);
    let image = UIImage::initWithContentsOfFile(UIImage::alloc(), &path)?;
    let size = unsafe { image.size() };
    let handler = RcBlock::new(move |_: CGSize| NonNull::from(&*image));

    unsafe {
        msg_send![
            MPMediaItemArtwork::alloc(),
            initWithBoundsSize: size,
            requestHandler: &*handler,
        ]
    }
}

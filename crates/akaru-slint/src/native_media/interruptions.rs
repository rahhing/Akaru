use std::{
    ptr::NonNull,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use block2::RcBlock;
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionInterruptionNotification, AVAudioSessionInterruptionOptionKey,
    AVAudioSessionInterruptionOptions, AVAudioSessionInterruptionType,
    AVAudioSessionInterruptionTypeKey, AVAudioSessionRouteChangeNotification,
    AVAudioSessionRouteChangeReason, AVAudioSessionRouteChangeReasonKey,
};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSNumber, NSObjectProtocol, NSString,
};

use super::Dispatch;
use crate::media_controls::Command;

type Observer = Retained<ProtocolObject<dyn NSObjectProtocol>>;

pub struct Interruptions {
    playing: Arc<AtomicBool>,
    observers: [Observer; 2],
}

impl Interruptions {
    pub fn watch(dispatch: &Dispatch) -> Self {
        let playing = Arc::new(AtomicBool::new(false));

        let calls = pause_during_calls(dispatch.clone(), playing.clone());
        let outputs = pause_without_headphones(dispatch.clone(), playing.clone());

        let observers = [
            observe(unsafe { AVAudioSessionInterruptionNotification }, calls),
            observe(unsafe { AVAudioSessionRouteChangeNotification }, outputs),
        ];

        Self { playing, observers }
    }

    pub fn set_playing(&self, playing: bool) {
        self.playing.store(playing, Ordering::Relaxed);
    }
}

impl Drop for Interruptions {
    fn drop(&mut self) {
        let center = NSNotificationCenter::defaultCenter();

        for observer in &self.observers {
            unsafe { center.removeObserver((**observer).as_ref()) };
        }
    }
}

fn pause_during_calls(
    dispatch: Dispatch,
    playing: Arc<AtomicBool>,
) -> impl Fn(&NSNotification) + 'static {
    let paused = AtomicBool::new(false);

    move |notice| {
        let kind = number(notice, unsafe { AVAudioSessionInterruptionTypeKey })
            .map(AVAudioSessionInterruptionType);

        if kind == Some(AVAudioSessionInterruptionType::Began) && playing.load(Ordering::Relaxed) {
            paused.store(dispatch.send(Command::Pause), Ordering::Relaxed);
        } else if kind == Some(AVAudioSessionInterruptionType::Ended)
            && paused.swap(false, Ordering::Relaxed)
            && sound_returns()
            && resumes(notice)
        {
            dispatch.send(Command::Play);
        }
    }
}

fn pause_without_headphones(
    dispatch: Dispatch,
    playing: Arc<AtomicBool>,
) -> impl Fn(&NSNotification) + 'static {
    move |notice| {
        let reason = number(notice, unsafe { AVAudioSessionRouteChangeReasonKey })
            .map(AVAudioSessionRouteChangeReason);

        if reason == Some(AVAudioSessionRouteChangeReason::OldDeviceUnavailable)
            && playing.load(Ordering::Relaxed)
        {
            dispatch.send(Command::Pause);
        }
    }
}

fn sound_returns() -> bool {
    unsafe { AVAudioSession::sharedInstance().setActive_error(true) }.is_ok()
}

fn resumes(notice: &NSNotification) -> bool {
    number(notice, unsafe { AVAudioSessionInterruptionOptionKey })
        .map(AVAudioSessionInterruptionOptions)
        .is_some_and(|options| options.contains(AVAudioSessionInterruptionOptions::ShouldResume))
}

fn number(notice: &NSNotification, key: Option<&NSString>) -> Option<usize> {
    let value = notice.userInfo()?.objectForKey(key?)?;

    value.downcast_ref::<NSNumber>().map(NSNumber::as_usize)
}

fn observe(name: Option<&NSString>, heard: impl Fn(&NSNotification) + 'static) -> Observer {
    let block =
        RcBlock::new(move |notice: NonNull<NSNotification>| heard(unsafe { notice.as_ref() }));

    unsafe {
        NSNotificationCenter::defaultCenter()
            .addObserverForName_object_queue_usingBlock(name, None, None, &block)
    }
}

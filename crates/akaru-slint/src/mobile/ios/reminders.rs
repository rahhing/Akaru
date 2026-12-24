use std::{cell::RefCell, collections::HashSet, ptr::NonNull};

use akaru_app::{Reminder, Timestamp};
use block2::{DynBlock, RcBlock};
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSArray, NSError, NSObject, NSString};
use objc2_ui_kit::UIApplicationOpenNotificationSettingsURLString;
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNNotificationSettings, UNNotificationSound, UNTimeIntervalNotificationTrigger,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use parking_lot::Mutex;
use tokio::sync::{
    mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    oneshot,
};

use super::open_link;
use crate::reminders::{Permission, System};

const SOONEST: f64 = 1.0;

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "AkaruReminders"]
    #[ivars = UnboundedSender<String>]
    struct Listener;

    unsafe impl NSObjectProtocol for Listener {}

    unsafe impl UNUserNotificationCenterDelegate for Listener {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn arrived(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            show: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            show.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn tapped(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            let link = response
                .notification()
                .request()
                .content()
                .threadIdentifier();
            let _heard = self.ivars().send(link.to_string());

            done.call(());
        }
    }
);

impl Listener {
    fn telling(taps: UnboundedSender<String>) -> Retained<Self> {
        let listener = Self::alloc().set_ivars(taps);

        unsafe { msg_send![super(listener), init] }
    }
}

pub struct Center {
    _listener: Retained<Listener>,
    taps: RefCell<Option<UnboundedReceiver<String>>>,
}

pub fn reminders() -> Option<Box<dyn System>> {
    let (tap, taps) = unbounded_channel();
    let listener = Listener::telling(tap);

    UNUserNotificationCenter::currentNotificationCenter()
        .setDelegate(Some(ProtocolObject::from_ref(&*listener)));

    Some(Box::new(Center {
        _listener: listener,
        taps: RefCell::new(Some(taps)),
    }))
}

impl System for Center {
    fn permission(&self) -> oneshot::Receiver<Permission> {
        let (answer, answered) = answer_once();
        let read = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
            let status = unsafe { settings.as_ref() }.authorizationStatus();

            answer(match status {
                UNAuthorizationStatus::NotDetermined => Permission::Unasked,
                UNAuthorizationStatus::Denied => Permission::Refused,
                _ => Permission::Granted,
            });
        });

        UNUserNotificationCenter::currentNotificationCenter()
            .getNotificationSettingsWithCompletionHandler(&read);

        answered
    }

    fn ask(&self) -> oneshot::Receiver<Permission> {
        let (answer, answered) = answer_once();
        let heard = RcBlock::new(move |granted: Bool, _error: *mut NSError| {
            answer(if granted.as_bool() {
                Permission::Granted
            } else {
                Permission::Refused
            });
        });

        UNUserNotificationCenter::currentNotificationCenter()
            .requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
                &heard,
            );

        answered
    }

    fn replace_all(&self, reminders: &[Reminder]) {
        let wanted = reminders.to_vec();
        let replace = RcBlock::new(move |planned: NonNull<NSArray<UNNotificationRequest>>| {
            let center = UNUserNotificationCenter::currentNotificationCenter();
            let names: HashSet<&str> = wanted
                .iter()
                .map(|reminder| reminder.name.as_str())
                .collect();
            let outdated: Vec<_> = unsafe { planned.as_ref() }
                .iter()
                .map(|request| request.identifier())
                .filter(|name| !names.contains(name.to_string().as_str()))
                .collect();

            center.removePendingNotificationRequestsWithIdentifiers(&NSArray::from_retained_slice(
                &outdated,
            ));
            for reminder in &wanted {
                center.addNotificationRequest_withCompletionHandler(&request(reminder), None);
            }
        });

        UNUserNotificationCenter::currentNotificationCenter()
            .getPendingNotificationRequestsWithCompletionHandler(&replace);
    }

    fn opened(&self) -> Option<UnboundedReceiver<String>> {
        self.taps.borrow_mut().take()
    }

    fn open_settings(&self) {
        let place = unsafe { UIApplicationOpenNotificationSettingsURLString };

        if let Err(error) = open_link(&place.to_string()) {
            eprintln!("akaru-slint: {error}");
        }
    }
}

fn answer_once() -> (impl Fn(Permission) + 'static, oneshot::Receiver<Permission>) {
    let (answer, answered) = oneshot::channel();
    let answer = Mutex::new(Some(answer));

    let tell = move |permission| {
        if let Some(answer) = answer.lock().take() {
            let _heard = answer.send(permission);
        }
    };

    (tell, answered)
}

fn request(reminder: &Reminder) -> Retained<UNNotificationRequest> {
    let content = UNMutableNotificationContent::new();
    let wait = reminder.at.unix_millis() - Timestamp::now().unix_millis();
    let trigger = UNTimeIntervalNotificationTrigger::triggerWithTimeInterval_repeats(
        (wait as f64 / 1000.0).max(SOONEST),
        false,
    );

    content.setTitle(&NSString::from_str(&reminder.heading));
    content.setBody(&NSString::from_str(&reminder.text));
    content.setThreadIdentifier(&NSString::from_str(&reminder.link));
    content.setSound(Some(&UNNotificationSound::defaultSound()));

    UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&reminder.name),
        &content,
        Some(&trigger),
    )
}

use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, sel,
};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSObject};

const URL_EVENT: u32 = u32::from_be_bytes(*b"GURL");
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

type OpenUrl = Box<dyn Fn(&str)>;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = OpenUrl]
    struct UrlHandler;

    impl UrlHandler {
        #[unsafe(method(openUrl:reply:))]
        fn open_url(&self, event: &NSAppleEventDescriptor, _reply: Option<&NSAppleEventDescriptor>) {
            if let Some(uri) = event
                .paramDescriptorForKeyword(DIRECT_OBJECT)
                .and_then(|descriptor| descriptor.stringValue())
            {
                (self.ivars())(&uri.to_string());
            }
        }
    }
);

pub struct UrlEvents {
    manager: Retained<NSAppleEventManager>,
    _handler: Retained<UrlHandler>,
}

impl UrlEvents {
    pub fn register(deliver: impl Fn(&str) + 'static) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let manager = NSAppleEventManager::sharedAppleEventManager();
        let handler = UrlHandler::alloc(main).set_ivars(Box::new(deliver));
        let handler: Retained<UrlHandler> = unsafe { msg_send![super(handler), init] };

        unsafe {
            manager.setEventHandler_andSelector_forEventClass_andEventID(
                &handler,
                sel!(openUrl:reply:),
                URL_EVENT,
                URL_EVENT,
            );
        }

        Some(Self {
            manager,
            _handler: handler,
        })
    }
}

impl Drop for UrlEvents {
    fn drop(&mut self) {
        self.manager
            .removeEventHandlerForEventClass_andEventID(URL_EVENT, URL_EVENT);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Haste {
    SomebodyWaits,
    EnoughIsReady,
}

impl Haste {
    pub fn of(unhurried: bool) -> Self {
        if unhurried {
            Self::EnoughIsReady
        } else {
            Self::SomebodyWaits
        }
    }

    #[cfg(target_os = "ios")]
    pub fn take_up(self) {
        let class = match self {
            Self::SomebodyWaits => libc::qos_class_t::QOS_CLASS_USER_INITIATED,
            Self::EnoughIsReady => libc::qos_class_t::QOS_CLASS_UTILITY,
        };

        unsafe { libc::pthread_set_qos_class_self_np(class, 0) };
    }

    #[cfg(target_os = "android")]
    pub fn take_up(self) {
        const THIS_THREAD: libc::id_t = 0;

        let nice = match self {
            Self::SomebodyWaits => 0,
            Self::EnoughIsReady => 10,
        };

        unsafe { libc::setpriority(libc::PRIO_PROCESS, THIS_THREAD, nice) };
    }

    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    pub fn take_up(self) {}
}

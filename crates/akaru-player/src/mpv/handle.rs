use std::{
    collections::HashMap,
    ffi::{CString, c_char, c_int, c_void},
    io, mem,
    ptr::{self, NonNull},
    sync::Once,
    thread,
    time::Duration,
};

use parking_lot::Mutex;

use crate::{
    error::{MpvErrorCode, PlayerError},
    mpv::{
        event::{MpvEvent, convert_event},
        node::{NodeValue, convert_node},
        stream::{self, ProtocolStream, StreamRegistration},
        sys,
    },
    profile::{NOT_IN_EVERY_MPV, StartupProfile},
};

pub(crate) const NOBODY_WAITS: u64 = 0;
const SEEK_TO_THE_SAME_PLACE: [&str; 3] = ["seek", "0", "relative+exact"];

#[cfg(any(target_os = "linux", target_os = "android"))]
const LC_NUMERIC: c_int = 1;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const LC_NUMERIC: c_int = 4;

unsafe extern "C" {
    fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
}

fn ensure_c_numeric_locale() {
    static ONCE: Once = Once::new();

    ONCE.call_once(|| {
        unsafe { setlocale(LC_NUMERIC, c"C".as_ptr()) };
    });
}

#[derive(Clone, Debug, PartialEq)]
pub enum PropertyValue {
    Flag(bool),
    Int(i64),
    Double(f64),
    String(String),
    StringList(Vec<String>),
}

pub(crate) fn c_string(value: &str, field: &'static str) -> Result<CString, PlayerError> {
    CString::new(value).map_err(|_| PlayerError::InteriorNul { field })
}

pub(crate) struct MpvHandle {
    raw: NonNull<sys::mpv_handle>,
    streams: Mutex<HashMap<String, Box<StreamRegistration>>>,
}

unsafe impl Send for MpvHandle {}
unsafe impl Sync for MpvHandle {}

impl MpvHandle {
    pub(crate) fn create() -> Result<Self, PlayerError> {
        ensure_c_numeric_locale();

        let raw = unsafe { sys::mpv_create() };
        NonNull::new(raw)
            .map(|raw| Self {
                raw,
                streams: Mutex::default(),
            })
            .ok_or(PlayerError::CreateFailed)
    }

    pub(crate) fn as_ptr(&self) -> *mut sys::mpv_handle {
        self.raw.as_ptr()
    }

    pub(crate) fn register_stream_protocol(
        &self,
        scheme: &str,
        opener: impl Fn(&str) -> io::Result<ProtocolStream> + Send + Sync + 'static,
    ) -> Result<(), PlayerError> {
        let name = c_string(scheme, "stream scheme")?;
        let mut streams = self.streams.lock();
        let data = Box::new(StreamRegistration::new(opener));

        let status = unsafe {
            sys::mpv_stream_cb_add_ro(
                self.as_ptr(),
                name.as_ptr(),
                ptr::from_ref(data.as_ref()).cast_mut().cast(),
                Some(stream::open),
            )
        };

        MpvErrorCode::check(status).map_err(|code| PlayerError::StreamProtocolRejected {
            scheme: scheme.to_owned(),
            code,
        })?;
        streams.insert(scheme.to_owned(), data);

        Ok(())
    }

    pub(crate) fn set_options(&self, profile: &StartupProfile) -> Result<(), PlayerError> {
        for (name, value) in profile.options() {
            match self.set_option(&name, &value) {
                Err(PlayerError::OptionRejected {
                    code: MpvErrorCode::OPTION_NOT_FOUND,
                    ..
                }) if NOT_IN_EVERY_MPV.contains(&name.as_str()) => {}
                result => result?,
            }
        }

        Ok(())
    }

    pub(crate) fn set_option(&self, name: &str, value: &str) -> Result<(), PlayerError> {
        let c_name = c_string(name, "option name")?;
        let c_value = c_string(value, "option value")?;

        let status =
            unsafe { sys::mpv_set_option_string(self.as_ptr(), c_name.as_ptr(), c_value.as_ptr()) };
        MpvErrorCode::check(status).map_err(|code| PlayerError::OptionRejected {
            name: name.to_owned(),
            code,
        })
    }

    pub(crate) fn initialize(&self) -> Result<(), PlayerError> {
        MpvErrorCode::check(unsafe { sys::mpv_initialize(self.as_ptr()) })
            .map_err(PlayerError::InitializeFailed)
    }

    pub(crate) fn request_log_messages(&self, level: &str) -> Result<(), PlayerError> {
        let c_level = c_string(level, "log level")?;
        MpvErrorCode::check(unsafe {
            sys::mpv_request_log_messages(self.as_ptr(), c_level.as_ptr())
        })
        .map_err(|code| PlayerError::OptionRejected {
            name: "msg-level".into(),
            code,
        })
    }

    pub(crate) fn observe(&self, userdata: u64, name: &'static str) -> Result<(), PlayerError> {
        let c_name = c_string(name, "property name")?;
        let status = unsafe {
            sys::mpv_observe_property(
                self.as_ptr(),
                userdata,
                c_name.as_ptr(),
                sys::mpv_format_MPV_FORMAT_NODE,
            )
        };
        MpvErrorCode::check(status).map_err(|code| PlayerError::ObserveFailed { name, code })
    }

    pub(crate) fn stop_before_playing(&self) -> Result<(), PlayerError> {
        let status = unsafe { sys::mpv_hook_add(self.as_ptr(), 0, c"on_preloaded".as_ptr(), 0) };

        MpvErrorCode::check(status).map_err(PlayerError::HookRefused)
    }

    pub(crate) fn go_on_playing(&self, hook: u64) {
        if let Err(code) =
            MpvErrorCode::check(unsafe { sys::mpv_hook_continue(self.as_ptr(), hook) })
        {
            tracing::warn!(?code, "mpv did not go on with a file");
        }
    }

    pub(crate) fn command_async(&self, userdata: u64, args: &[String]) -> Result<(), MpvErrorCode> {
        let owned: Vec<CString> = args
            .iter()
            .map(|arg| {
                CString::new(arg.as_str())
                    .map_err(|_| MpvErrorCode(sys::mpv_error_MPV_ERROR_INVALID_PARAMETER))
            })
            .collect::<Result<_, _>>()?;
        let mut pointers: Vec<*const c_char> = owned.iter().map(|arg| arg.as_ptr()).collect();

        pointers.push(ptr::null());
        MpvErrorCode::check(unsafe {
            sys::mpv_command_async(self.as_ptr(), userdata, pointers.as_mut_ptr())
        })
    }

    pub(crate) fn seek_to_the_same_place(&self) -> Result<(), PlayerError> {
        self.command_async(NOBODY_WAITS, &SEEK_TO_THE_SAME_PLACE.map(str::to_owned))
            .map_err(|code| PlayerError::CommandFailed {
                command: SEEK_TO_THE_SAME_PLACE.join(" "),
                code,
            })
    }

    pub(crate) fn set_property_async(
        &self,
        userdata: u64,
        name: &str,
        value: &PropertyValue,
    ) -> Result<(), MpvErrorCode> {
        let invalid = MpvErrorCode(sys::mpv_error_MPV_ERROR_INVALID_PARAMETER);
        let c_name = CString::new(name).map_err(|_| invalid)?;

        let status = match value {
            PropertyValue::Flag(flag) => {
                let mut data: c_int = c_int::from(*flag);
                unsafe {
                    sys::mpv_set_property_async(
                        self.as_ptr(),
                        userdata,
                        c_name.as_ptr(),
                        sys::mpv_format_MPV_FORMAT_FLAG,
                        ptr::from_mut(&mut data).cast::<c_void>(),
                    )
                }
            }
            PropertyValue::Int(number) => {
                let mut data = *number;
                unsafe {
                    sys::mpv_set_property_async(
                        self.as_ptr(),
                        userdata,
                        c_name.as_ptr(),
                        sys::mpv_format_MPV_FORMAT_INT64,
                        ptr::from_mut(&mut data).cast::<c_void>(),
                    )
                }
            }
            PropertyValue::Double(number) => {
                let mut data = *number;
                unsafe {
                    sys::mpv_set_property_async(
                        self.as_ptr(),
                        userdata,
                        c_name.as_ptr(),
                        sys::mpv_format_MPV_FORMAT_DOUBLE,
                        ptr::from_mut(&mut data).cast::<c_void>(),
                    )
                }
            }
            PropertyValue::String(text) => {
                let c_text = CString::new(text.as_str()).map_err(|_| invalid)?;
                let mut data = c_text.as_ptr().cast_mut();
                unsafe {
                    sys::mpv_set_property_async(
                        self.as_ptr(),
                        userdata,
                        c_name.as_ptr(),
                        sys::mpv_format_MPV_FORMAT_STRING,
                        ptr::from_mut(&mut data).cast::<c_void>(),
                    )
                }
            }
            PropertyValue::StringList(strings) => {
                let strings = strings
                    .iter()
                    .map(|text| CString::new(text.as_str()).map_err(|_| invalid))
                    .collect::<Result<Vec<_>, _>>()?;
                let mut values = strings
                    .iter()
                    .map(|text| sys::mpv_node {
                        u: sys::mpv_node__bindgen_ty_1 {
                            string: text.as_ptr().cast_mut(),
                        },
                        format: sys::mpv_format_MPV_FORMAT_STRING,
                    })
                    .collect::<Vec<_>>();

                let mut list = sys::mpv_node_list {
                    num: c_int::try_from(values.len()).map_err(|_| invalid)?,
                    values: values.as_mut_ptr(),
                    keys: ptr::null_mut(),
                };

                let mut node = sys::mpv_node {
                    u: sys::mpv_node__bindgen_ty_1 { list: &mut list },
                    format: sys::mpv_format_MPV_FORMAT_NODE_ARRAY,
                };

                unsafe {
                    sys::mpv_set_property_async(
                        self.as_ptr(),
                        userdata,
                        c_name.as_ptr(),
                        sys::mpv_format_MPV_FORMAT_NODE,
                        ptr::from_mut(&mut node).cast::<c_void>(),
                    )
                }
            }
        };
        MpvErrorCode::check(status)
    }

    #[cfg(any(target_os = "android", test))]
    pub(crate) fn set_property(&self, name: &str, value: &str) -> Result<(), PlayerError> {
        let c_name = c_string(name, "property name")?;
        let c_value = c_string(value, "property value")?;

        let status = unsafe {
            sys::mpv_set_property_string(self.as_ptr(), c_name.as_ptr(), c_value.as_ptr())
        };

        MpvErrorCode::check(status).map_err(|code| PlayerError::PropertyWriteFailed {
            name: name.to_owned(),
            code,
        })
    }

    pub(crate) fn get_property_node(&self, name: &str) -> Result<NodeValue, MpvErrorCode> {
        let c_name = CString::new(name)
            .map_err(|_| MpvErrorCode(sys::mpv_error_MPV_ERROR_INVALID_PARAMETER))?;
        let mut node = sys::mpv_node {
            u: sys::mpv_node__bindgen_ty_1 { int64: 0 },
            format: sys::mpv_format_MPV_FORMAT_NONE,
        };

        let status = unsafe {
            sys::mpv_get_property(
                self.as_ptr(),
                c_name.as_ptr(),
                sys::mpv_format_MPV_FORMAT_NODE,
                ptr::from_mut(&mut node).cast::<c_void>(),
            )
        };

        MpvErrorCode::check(status)?;

        let value = convert_node(&node);

        unsafe { sys::mpv_free_node_contents(&mut node) };
        Ok(value)
    }

    pub(crate) fn wait_event(&self, timeout: Option<Duration>) -> MpvEvent {
        let seconds = timeout.map_or(-1.0, |timeout| timeout.as_secs_f64());
        let event = unsafe { sys::mpv_wait_event(self.as_ptr(), seconds) };
        convert_event(event)
    }

    pub(crate) fn wakeup(&self) {
        unsafe { sys::mpv_wakeup(self.as_ptr()) };
    }
}

impl Drop for MpvHandle {
    fn drop(&mut self) {
        let ending = Ending {
            raw: self.raw,
            _streams: mem::take(self.streams.get_mut()),
        };

        if cfg!(target_os = "ios") {
            thread::spawn(move || drop(ending));
        } else {
            drop(ending);
        }
    }
}

struct Ending {
    raw: NonNull<sys::mpv_handle>,
    _streams: HashMap<String, Box<StreamRegistration>>,
}

unsafe impl Send for Ending {}

impl Drop for Ending {
    fn drop(&mut self) {
        unsafe { sys::mpv_terminate_destroy(self.raw.as_ptr()) };
    }
}

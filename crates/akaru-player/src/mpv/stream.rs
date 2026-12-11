use std::{
    ffi::{CStr, c_char, c_int, c_void},
    io::{self, Read, Seek, SeekFrom},
    panic::{AssertUnwindSafe, catch_unwind},
    slice,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use libmpv2_sys as sys;
use parking_lot::Mutex;

pub trait ReadSeek: Read + Seek + Send {}

impl<T: Read + Seek + Send> ReadSeek for T {}

pub struct ProtocolStream {
    reader: Mutex<Box<dyn ReadSeek>>,
    size: i64,
    cancel: Option<Box<dyn Fn() + Send + Sync>>,
    failures: Option<Arc<AtomicU64>>,
}

impl ProtocolStream {
    pub fn new(reader: impl ReadSeek + 'static, size: i64) -> Self {
        Self {
            reader: Mutex::new(Box::new(reader)),
            size,
            cancel: None,
            failures: None,
        }
    }

    pub fn with_cancel(mut self, cancel: impl Fn() + Send + Sync + 'static) -> Self {
        self.cancel = Some(Box::new(cancel));
        self
    }

    pub(crate) fn counting_failures(mut self, failures: Arc<AtomicU64>) -> Self {
        self.failures = Some(failures);
        self
    }

    fn note_failure(&self) {
        if let Some(failures) = &self.failures {
            failures.fetch_add(1, Ordering::AcqRel);
        }
    }
}

type OpenStream = dyn Fn(&str) -> io::Result<ProtocolStream> + Send + Sync;

pub(crate) struct StreamRegistration {
    opener: Box<OpenStream>,
    supports_cancellation: bool,
}

impl StreamRegistration {
    pub(crate) fn new(
        opener: impl Fn(&str) -> io::Result<ProtocolStream> + Send + Sync + 'static,
    ) -> Self {
        const CANCEL_CALLBACK_API: u64 = (1 << 16) | 106;

        Self {
            opener: Box::new(opener),
            supports_cancellation: (unsafe { sys::mpv_client_api_version() } as u64)
                >= CANCEL_CALLBACK_API,
        }
    }
}

fn callback_result(operation: impl FnOnce() -> io::Result<i64>) -> i64 {
    match catch_unwind(AssertUnwindSafe(operation)) {
        Ok(Ok(value)) => value,
        _ => -1,
    }
}

pub(crate) unsafe extern "C" fn open(
    userdata: *mut c_void,
    uri: *mut c_char,
    info: *mut sys::mpv_stream_cb_info,
) -> c_int {
    let open = || {
        let registration = unsafe { &*userdata.cast::<StreamRegistration>() };
        let uri = unsafe { CStr::from_ptr(uri) }
            .to_str()
            .map_err(io::Error::other)?;

        let stream = (registration.opener)(uri)?;
        let cookie = Box::into_raw(Box::new(stream)).cast::<c_void>();

        unsafe {
            (*info).cookie = cookie;
            (*info).read_fn = Some(read);
            (*info).seek_fn = Some(seek);
            (*info).size_fn = Some(size);
            (*info).close_fn = Some(close);
            if registration.supports_cancellation {
                (*info).cancel_fn = Some(cancel);
            }
        }

        Ok(0)
    };

    if callback_result(open) == 0 {
        0
    } else {
        sys::mpv_error_MPV_ERROR_LOADING_FAILED
    }
}

unsafe extern "C" fn read(cookie: *mut c_void, buf: *mut c_char, nbytes: u64) -> i64 {
    callback_result(|| {
        let len = nbytes.min(isize::MAX as u64) as usize;

        if len == 0 {
            return Ok(0);
        }

        let stream = unsafe { &*cookie.cast::<ProtocolStream>() };
        let buf = buf.cast::<u8>();

        unsafe { buf.write_bytes(0, len) };

        let buffer = unsafe { slice::from_raw_parts_mut(buf, len) };
        let bytes = stream
            .reader
            .lock()
            .read(buffer)
            .inspect_err(|_| stream.note_failure())?;

        if bytes > len {
            return Err(io::ErrorKind::InvalidData.into());
        }

        Ok(bytes as i64)
    })
}

unsafe extern "C" fn seek(cookie: *mut c_void, offset: i64) -> i64 {
    callback_result(|| {
        let stream = unsafe { &*cookie.cast::<ProtocolStream>() };
        let offset = u64::try_from(offset).map_err(io::Error::other)?;

        let pos = stream.reader.lock().seek(SeekFrom::Start(offset))?;

        i64::try_from(pos).map_err(io::Error::other)
    })
}

unsafe extern "C" fn size(cookie: *mut c_void) -> i64 {
    unsafe { (*cookie.cast::<ProtocolStream>()).size }
}

unsafe extern "C" fn close(cookie: *mut c_void) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        drop(unsafe { Box::from_raw(cookie.cast::<ProtocolStream>()) });
    }));
}

unsafe extern "C" fn cancel(cookie: *mut c_void) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let stream = unsafe { &*cookie.cast::<ProtocolStream>() };

        if let Some(cancel) = &stream.cancel {
            cancel();
        }
    }));
}

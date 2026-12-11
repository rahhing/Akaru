use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_int, c_void},
    marker::PhantomData,
    ptr::{self, NonNull},
    sync::Arc,
};

use libmpv2_sys as sys;

use crate::{
    error::{MpvErrorCode, PlayerError},
    mpv::MpvHandle,
};

pub type ProcAddressLoader = dyn Fn(&CStr) -> *const c_void;
type UpdateCallback = Box<dyn Fn() + Send + Sync>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderUpdate {
    pub new_frame: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlTarget {
    pub framebuffer: i32,
    pub width: i32,
    pub height: i32,
    pub flip_y: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NextFrame {
    pub target_time_us: i64,
    pub redraw: bool,
    pub repeat: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlRenderOptions {
    pub block_for_target_time: bool,
    pub wayland_display: Option<NonNull<c_void>>,
}

struct RawRenderContext {
    raw: NonNull<sys::mpv_render_context>,
    update: Option<Box<UpdateCallback>>,
    _core: Arc<MpvHandle>,
}

impl RawRenderContext {
    fn create(
        core: Arc<MpvHandle>,
        params: &mut [sys::mpv_render_param],
    ) -> Result<Self, PlayerError> {
        let mut raw = ptr::null_mut();

        let status =
            unsafe { sys::mpv_render_context_create(&mut raw, core.as_ptr(), params.as_mut_ptr()) };

        MpvErrorCode::check(status).map_err(PlayerError::RenderContextCreate)?;

        let raw =
            NonNull::new(raw).ok_or(PlayerError::RenderContextCreate(MpvErrorCode(status)))?;
        Ok(Self {
            raw,
            update: None,
            _core: core,
        })
    }

    fn set_update_callback(&mut self, callback: UpdateCallback) {
        unsafe extern "C" fn trampoline(context: *mut c_void) {
            let callback = unsafe { &*context.cast::<UpdateCallback>() };

            callback();
        }

        unsafe {
            sys::mpv_render_context_set_update_callback(self.raw.as_ptr(), None, ptr::null_mut())
        };

        let boxed = Box::new(callback);
        let context = ptr::from_ref::<UpdateCallback>(&boxed)
            .cast_mut()
            .cast::<c_void>();

        unsafe {
            sys::mpv_render_context_set_update_callback(
                self.raw.as_ptr(),
                Some(trampoline),
                context,
            )
        };
        self.update = Some(boxed);
    }

    fn update(&self) -> RenderUpdate {
        let flags = unsafe { sys::mpv_render_context_update(self.raw.as_ptr()) };
        RenderUpdate {
            new_frame: flags & u64::from(sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME) != 0,
        }
    }

    fn render(&self, params: &mut [sys::mpv_render_param]) -> Result<(), PlayerError> {
        let status =
            unsafe { sys::mpv_render_context_render(self.raw.as_ptr(), params.as_mut_ptr()) };
        MpvErrorCode::check(status).map_err(PlayerError::RenderFailed)
    }
}

impl Drop for RawRenderContext {
    fn drop(&mut self) {
        unsafe {
            sys::mpv_render_context_set_update_callback(self.raw.as_ptr(), None, ptr::null_mut());
            sys::mpv_render_context_free(self.raw.as_ptr());
        }
    }
}

fn param(kind: sys::mpv_render_param_type, data: *mut c_void) -> sys::mpv_render_param {
    sys::mpv_render_param { type_: kind, data }
}

fn end_param() -> sys::mpv_render_param {
    param(
        sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
        ptr::null_mut(),
    )
}

struct ProcTable {
    live: Cell<Option<&'static ProcAddressLoader>>,
    resolved: RefCell<HashMap<CString, usize>>,
}

impl ProcTable {
    fn resolve(&self, name: &CStr) -> *const c_void {
        if let Some(loader) = self.live.get() {
            let address = loader(name);

            self.resolved
                .borrow_mut()
                .insert(name.to_owned(), address as usize);
            return address;
        }
        self.resolved
            .borrow()
            .get(name)
            .map_or(ptr::null(), |address| *address as *const c_void)
    }
}

pub struct GlRenderContext {
    inner: RawRenderContext,
    block_for_target_time: bool,
    _procs: Box<ProcTable>,
    _thread_bound: PhantomData<*const ()>,
}

impl GlRenderContext {
    pub(crate) fn create(
        core: Arc<MpvHandle>,
        loader: &dyn Fn(&CStr) -> *const c_void,
        options: GlRenderOptions,
    ) -> Result<Self, PlayerError> {
        unsafe extern "C" fn get_proc_address(
            context: *mut c_void,
            name: *const c_char,
        ) -> *mut c_void {
            let table = unsafe { &*context.cast::<ProcTable>() };
            let name = unsafe { CStr::from_ptr(name) };
            table.resolve(name).cast_mut()
        }

        let live = unsafe {
            std::mem::transmute::<&dyn Fn(&CStr) -> *const c_void, &'static ProcAddressLoader>(
                loader,
            )
        };
        let procs = Box::new(ProcTable {
            live: Cell::new(Some(live)),
            resolved: RefCell::new(HashMap::new()),
        });
        let mut init = sys::mpv_opengl_init_params {
            get_proc_address: Some(get_proc_address),
            get_proc_address_ctx: ptr::from_ref::<ProcTable>(&procs)
                .cast_mut()
                .cast::<c_void>(),
        };
        let mut api = *sys::MPV_RENDER_API_TYPE_OPENGL;

        let mut params = vec![
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                api.as_mut_ptr().cast::<c_void>(),
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                ptr::from_mut(&mut init).cast::<c_void>(),
            ),
        ];

        if let Some(display) = options.wayland_display {
            params.push(param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_WL_DISPLAY,
                display.as_ptr(),
            ));
        }
        params.push(end_param());

        let created = RawRenderContext::create(core, &mut params);

        procs.live.set(None);
        Ok(Self {
            inner: created?,
            block_for_target_time: options.block_for_target_time,
            _procs: procs,
            _thread_bound: PhantomData,
        })
    }

    pub fn set_update_callback(&mut self, callback: impl Fn() + Send + Sync + 'static) {
        self.inner.set_update_callback(Box::new(callback));
    }

    pub fn update(&self) -> RenderUpdate {
        self.inner.update()
    }

    pub fn next_frame(&self) -> Option<NextFrame> {
        let mut info = sys::mpv_render_frame_info {
            flags: 0,
            target_time: 0,
        };

        let query = param(
            sys::mpv_render_param_type_MPV_RENDER_PARAM_NEXT_FRAME_INFO,
            ptr::from_mut(&mut info).cast::<c_void>(),
        );
        let status = unsafe { sys::mpv_render_context_get_info(self.inner.raw.as_ptr(), query) };
        let present = u64::from(sys::mpv_render_frame_info_flag_MPV_RENDER_FRAME_INFO_PRESENT);

        if status < 0 || info.flags & present == 0 {
            return None;
        }
        Some(NextFrame {
            target_time_us: info.target_time,
            redraw: info.flags
                & u64::from(sys::mpv_render_frame_info_flag_MPV_RENDER_FRAME_INFO_REDRAW)
                != 0,
            repeat: info.flags
                & u64::from(sys::mpv_render_frame_info_flag_MPV_RENDER_FRAME_INFO_REPEAT)
                != 0,
        })
    }

    pub fn render(&self, target: GlTarget) -> Result<(), PlayerError> {
        self.render_with_format(target, 0)
    }

    pub fn render_with_format(
        &self,
        target: GlTarget,
        internal_format: i32,
    ) -> Result<(), PlayerError> {
        let mut fbo = sys::mpv_opengl_fbo {
            fbo: target.framebuffer,
            w: target.width,
            h: target.height,
            internal_format,
        };
        let mut flip: c_int = c_int::from(target.flip_y);
        let mut block: c_int = c_int::from(self.block_for_target_time);

        let mut params = [
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_FBO,
                ptr::from_mut(&mut fbo).cast::<c_void>(),
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_FLIP_Y,
                ptr::from_mut(&mut flip).cast::<c_void>(),
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                ptr::from_mut(&mut block).cast::<c_void>(),
            ),
            end_param(),
        ];
        self.inner.render(&mut params)
    }

    pub fn report_swap(&self) {
        unsafe { sys::mpv_render_context_report_swap(self.inner.raw.as_ptr()) };
    }

    pub fn skip_frame(&self) -> Result<(), PlayerError> {
        let mut skip: c_int = 1;
        let mut block: c_int = 0;

        let mut params = [
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SKIP_RENDERING,
                ptr::from_mut(&mut skip).cast::<c_void>(),
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                ptr::from_mut(&mut block).cast::<c_void>(),
            ),
            end_param(),
        ];
        self.inner.render(&mut params)
    }
}

pub struct SwRenderContext {
    inner: RawRenderContext,
}

unsafe impl Send for SwRenderContext {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaFrame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Byte order of a software-rendered pixel, in increasing address order.
/// The fourth byte is padding that mpv leaves undefined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwFormat {
    Rgb0,
    Bgr0,
}

impl SwFormat {
    fn name(self) -> &'static [u8; 5] {
        match self {
            Self::Rgb0 => b"rgb0\0",
            Self::Bgr0 => b"bgr0\0",
        }
    }
}

/// Checks that `pixels` can hold a `width`×`height` frame of four-byte
/// pixels with `stride` bytes per row, aligned as mpv requires.
pub fn check_sw_target(
    width: u32,
    height: u32,
    stride: usize,
    pixels: &[u8],
) -> Result<(), PlayerError> {
    let row = width as usize * 4;
    let fits = width > 0
        && height > 0
        && c_int::try_from(width).is_ok()
        && c_int::try_from(height).is_ok()
        && stride >= row
        && stride.is_multiple_of(4)
        && pixels.as_ptr().addr().is_multiple_of(4)
        && stride
            .checked_mul(height as usize - 1)
            .and_then(|start| start.checked_add(row))
            .is_some_and(|needed| needed <= pixels.len());

    if fits {
        Ok(())
    } else {
        Err(PlayerError::ThumbnailSize { width, height })
    }
}

impl SwRenderContext {
    pub(crate) fn create(core: Arc<MpvHandle>) -> Result<Self, PlayerError> {
        let mut api = *sys::MPV_RENDER_API_TYPE_SW;

        let mut params = [
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                api.as_mut_ptr().cast::<c_void>(),
            ),
            end_param(),
        ];
        Ok(Self {
            inner: RawRenderContext::create(core, &mut params)?,
        })
    }

    pub fn set_update_callback(&mut self, callback: impl Fn() + Send + Sync + 'static) {
        self.inner.set_update_callback(Box::new(callback));
    }

    pub fn update(&self) -> RenderUpdate {
        self.inner.update()
    }

    /// Renders the current frame into caller-owned memory, such as a
    /// reusable buffer or a locked `CVPixelBuffer`, without allocating.
    pub fn render_into(
        &self,
        width: u32,
        height: u32,
        format: SwFormat,
        stride: usize,
        pixels: &mut [u8],
    ) -> Result<(), PlayerError> {
        check_sw_target(width, height, stride, pixels)?;

        let mut size = [width as c_int, height as c_int];
        let mut stride = stride;
        let mut format = *format.name();

        let mut params = [
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
                size.as_mut_ptr().cast::<c_void>(),
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
                format.as_mut_ptr().cast::<c_void>(),
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
                ptr::from_mut(&mut stride).cast::<c_void>(),
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
                pixels.as_mut_ptr().cast::<c_void>(),
            ),
            end_param(),
        ];

        self.inner.render(&mut params)
    }

    pub fn render_rgba(&self, width: u32, height: u32) -> Result<RgbaFrame, PlayerError> {
        let (Ok(width_c), Ok(height_c)) = (c_int::try_from(width), c_int::try_from(height)) else {
            return Err(PlayerError::ThumbnailSize { width, height });
        };

        if width == 0 || height == 0 {
            return Err(PlayerError::ThumbnailSize { width, height });
        }

        let pixel_count = width as usize * height as usize;
        let mut words = vec![0u32; pixel_count];
        let mut size = [width_c, height_c];
        let mut stride: usize = width as usize * 4;
        let mut format = *b"rgb0\0";

        let mut params = [
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
                size.as_mut_ptr().cast::<c_void>(),
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
                format.as_mut_ptr().cast::<c_void>(),
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
                ptr::from_mut(&mut stride).cast::<c_void>(),
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
                words.as_mut_ptr().cast::<c_void>(),
            ),
            end_param(),
        ];

        self.inner.render(&mut params)?;

        let mut pixels: Vec<u8> = words.into_iter().flat_map(u32::to_ne_bytes).collect();

        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel[3] = u8::MAX;
        }
        Ok(RgbaFrame {
            width,
            height,
            pixels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::check_sw_target;

    #[test]
    fn software_targets_must_hold_every_row_at_the_given_stride() {
        let pixels = vec![0u32; 64 * 4];
        let bytes = unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), 64 * 16) };

        assert!(check_sw_target(16, 4, 64, bytes).is_ok());
        assert!(check_sw_target(16, 16, 64, bytes).is_ok());
        assert!(check_sw_target(16, 17, 64, bytes).is_err());
        assert!(check_sw_target(16, 4, 60, bytes).is_err());
        assert!(check_sw_target(16, 4, 66, bytes).is_err());
        assert!(check_sw_target(0, 4, 64, bytes).is_err());
        assert!(check_sw_target(4, 4, 16, &bytes[1..]).is_err());
    }
}

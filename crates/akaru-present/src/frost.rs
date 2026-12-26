use std::rc::Rc;

use akaru_player::GlTarget;
use glow::HasContext;

const FINE_DOWNSAMPLE: i32 = 4;
const COARSE_DOWNSAMPLE: i32 = 8;
const COARSE_FROM_SCALE: f32 = 1.5;
const BLUR_SIGMA: f32 = 18.0;
const PASS_SIGMA: f32 = 1.9;
const FEWEST_PASSES: u32 = 2;
const MOST_PASSES: u32 = 8;
const REACH_IN_SIGMAS: f32 = 3.0;
const TARGET_STEP: i32 = 64;
const SURROUND_DOWNSAMPLE: i32 = 8;
const SURROUND_PASSES: u32 = 5;
const SURROUND_LIGHT: f32 = 0.34;

const VERTEX: &str = r#"
void main() {
    vec2 corner = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}
"#;

const FRAGMENT: &str = r#"
uniform sampler2D source;
uniform sampler2D original;
uniform int stage;
uniform vec4 extent;
uniform vec4 original_extent;
uniform vec2 origin;
uniform vec2 pixel_scale;
uniform vec2 axis;
uniform vec4 panel;
uniform float radius;
uniform float strength;
uniform vec4 picture;

out vec4 color;

vec4 sample_at(sampler2D image, vec2 pixel, vec4 dimensions) {
    return texture(image, clamp(pixel, vec2(0.5), dimensions.xy - 0.5) * dimensions.zw);
}

vec4 tap(vec2 pixel) {
    return sample_at(source, pixel, extent);
}

float inside_panel() {
    vec2 center = (panel.xy + panel.zw) * 0.5;
    vec2 half_size = (panel.zw - panel.xy) * 0.5;
    vec2 edge = abs(gl_FragCoord.xy - center) - half_size + radius;
    return clamp(0.5 + radius - length(max(edge, 0.0)) - min(max(edge.x, edge.y), 0.0), 0.0, 1.0);
}

float grain() {
    return (fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - 0.5) / 255.0;
}

void main() {
    vec2 pixel = (gl_FragCoord.xy - origin) * pixel_scale;
    if (stage == 0) {
        vec4 sum = vec4(0.0);
        for (int row = 0; row < 4; row++) {
            for (int column = 0; column < 4; column++) {
                vec2 offset = (vec2(float(column), float(row)) - 1.5) * 0.25;
                sum += tap(pixel + offset * pixel_scale);
            }
        }
        color = sum * 0.0625;
    } else if (stage == 1) {
        vec2 near_tap = axis * 1.384615;
        vec2 far_tap = axis * 3.230769;
        color = tap(pixel) * 0.227027
              + (tap(pixel + near_tap) + tap(pixel - near_tap)) * 0.316216
              + (tap(pixel + far_tap) + tap(pixel - far_tap)) * 0.070270;
    } else if (stage == 3) {
        vec2 spot = picture.xy + (gl_FragCoord.xy - panel.xy) * picture.zw;
        vec3 surround = clamp(tap(pixel).rgb * strength + grain(), 0.0, 1.0);
        color = mix(vec4(surround, 1.0), sample_at(original, spot, original_extent), inside_panel());
    } else {
        float coverage = inside_panel() * strength;
        if (coverage <= 0.0) {
            discard;
        }
        color = tap(pixel);
        float luma = dot(color.rgb, vec3(0.2126, 0.7152, 0.0722));
        color.rgb = clamp(mix(vec3(luma), color.rgb, 1.25) + grain(), 0.0, 1.0);
        if (coverage < 1.0) {
            vec4 unblurred = sample_at(original, gl_FragCoord.xy - origin, original_extent);
            color = mix(unblurred, color, coverage);
        }
    }
}
"#;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrostRegion {
    pub piece: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub scale: f32,
    pub strength: f32,
    pub liquid: bool,
    pub tint: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoFrame {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct FrostFrame {
    pub(crate) framebuffer: Option<glow::NativeFramebuffer>,
    pub(crate) size: [i32; 2],
    pub(crate) origin: [f32; 2],
    pub(crate) format: u32,
}

impl FrostFrame {
    fn target(self) -> GlTarget {
        gl_target(self.framebuffer, self.size)
    }
}

fn gl_target(framebuffer: Option<glow::NativeFramebuffer>, [width, height]: [i32; 2]) -> GlTarget {
    GlTarget {
        framebuffer: framebuffer.map_or(0, |framebuffer| framebuffer.0.get() as i32),
        width,
        height,
        flip_y: true,
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Effects<'a> {
    pub(crate) placed: Option<VideoFrame>,
    pub(crate) regions: &'a [FrostRegion],
}

impl Effects<'_> {
    fn is_empty(self) -> bool {
        self.placed.is_none() && self.regions.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    left: i32,
    bottom: i32,
    right: i32,
    top: i32,
}

impl Rect {
    fn size(self) -> [i32; 2] {
        [self.right - self.left, self.top - self.bottom]
    }
}

struct Sample {
    panel: [f32; 4],
    radius: f32,
    strength: f32,
    downsample: i32,
    passes: u32,
    bounds: Rect,
    crop: Rect,
}

fn blur_shape(scale: f32) -> (i32, u32, i32) {
    let downsample = if scale >= COARSE_FROM_SCALE {
        COARSE_DOWNSAMPLE
    } else {
        FINE_DOWNSAMPLE
    };
    let sigma = BLUR_SIGMA * scale.max(1.0);
    let per_pass = PASS_SIGMA * downsample as f32;

    let passes = ((sigma / per_pass).powi(2).ceil() as u32).clamp(FEWEST_PASSES, MOST_PASSES);
    let reach = (sigma * REACH_IN_SIGMAS).ceil() as i32;

    (downsample, passes, reach)
}

impl Sample {
    fn new(region: FrostRegion, frame: FrostFrame) -> Option<Self> {
        let [width, height] = frame.size;
        let left = region.x - frame.origin[0];
        let top = height as f32 - (region.y - frame.origin[1]);
        let right = left + region.width;
        let bottom = top - region.height;
        let (downsample, passes, padding) = blur_shape(region.scale);

        let bounds = Rect {
            left: (left.floor() as i32).clamp(0, width),
            bottom: (bottom.floor() as i32).clamp(0, height),
            right: (right.ceil() as i32).clamp(0, width),
            top: (top.ceil() as i32).clamp(0, height),
        };

        if bounds.right <= bounds.left || bounds.top <= bounds.bottom || region.strength <= 0.0 {
            return None;
        }

        Some(Self {
            panel: [left, bottom, right, top],
            radius: region.radius.min(region.width.min(region.height) * 0.5),
            strength: region.strength.min(1.0),
            downsample,
            passes,
            bounds,
            crop: Rect {
                left: (bounds.left - padding).max(0),
                bottom: (bounds.bottom - padding).max(0),
                right: (bounds.right + padding).min(width),
                top: (bounds.top + padding).min(height),
            },
        })
    }

    fn reduced_size(&self) -> [i32; 2] {
        self.crop
            .size()
            .map(|edge| (edge + self.downsample - 1) / self.downsample)
    }
}

#[derive(Debug, PartialEq)]
struct Placement {
    panel: [f32; 4],
    radius: f32,
    source: [f32; 2],
    source_per_pixel: f32,
}

impl Placement {
    fn new(video: VideoFrame, frame: FrostFrame) -> Option<Self> {
        if video.width < 1.0 || video.height < 1.0 {
            return None;
        }

        let [width, height] = frame.size.map(|edge| edge as f32);

        let source_per_pixel = (width / video.width).min(height / video.height);
        let left = video.x - frame.origin[0];
        let top = height - (video.y - frame.origin[1]);

        Some(Self {
            panel: [left, top - video.height, left + video.width, top],
            radius: video.radius.min(video.width.min(video.height) * 0.5),
            source: [
                (width - video.width * source_per_pixel) * 0.5,
                (height - video.height * source_per_pixel) * 0.5,
            ],
            source_per_pixel,
        })
    }

    fn surround(&self, frame: FrostFrame) -> Sample {
        let [right, top] = frame.size;

        let whole = Rect {
            left: 0,
            bottom: 0,
            right,
            top,
        };

        Sample {
            panel: self.panel,
            radius: self.radius,
            strength: SURROUND_LIGHT,
            downsample: SURROUND_DOWNSAMPLE,
            passes: SURROUND_PASSES,
            bounds: whole,
            crop: whole,
        }
    }

    fn stretch(&self) -> [f32; 2] {
        let [left, bottom, right, top] = self.panel;

        [right - left, top - bottom].map(|edge| edge * self.source_per_pixel)
    }
}

#[derive(Debug, thiserror::Error)]
enum FrostError {
    #[error("the video context lacks framebuffer blits or vertex arrays")]
    UnsupportedContext,
    #[error("creating a video blur program failed: {0}")]
    CreateProgram(String),
    #[error("creating a video blur shader of type {kind:#x} failed: {error}")]
    CreateShader { kind: u32, error: String },
    #[error("compiling a video blur shader of type {kind:#x} failed: {log}")]
    CompileShader { kind: u32, log: String },
    #[error("linking the video blur program failed: {0}")]
    LinkProgram(String),
    #[error("creating the video blur vertex array failed: {0}")]
    CreateVertexArray(String),
    #[error("creating the video blur texture failed: {0}")]
    CreateTexture(String),
    #[error("creating the video blur framebuffer failed: {0}")]
    CreateFramebuffer(String),
    #[error("the video blur framebuffer is incomplete: {0:#x}")]
    IncompleteFramebuffer(u32),
    #[error("copying the video to a blur texture failed: {0:#x}")]
    CopyFrame(u32),
}

struct Target {
    gl: Rc<glow::Context>,
    framebuffer: glow::NativeFramebuffer,
    texture: glow::NativeTexture,
    size: [i32; 2],
    format: u32,
}

impl Target {
    fn new(gl: &Rc<glow::Context>) -> Result<Self, FrostError> {
        let texture = unsafe { gl.create_texture() }.map_err(FrostError::CreateTexture)?;
        let framebuffer = unsafe { gl.create_framebuffer() }.map_err(|error| {
            unsafe { gl.delete_texture(texture) };

            FrostError::CreateFramebuffer(error)
        })?;

        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            for parameter in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::LINEAR as i32);
            }
            for parameter in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::CLAMP_TO_EDGE as i32);
            }
        }

        Ok(Self {
            gl: Rc::clone(gl),
            framebuffer,
            texture,
            size: [0; 2],
            format: 0,
        })
    }

    fn reserve(&mut self, [width, height]: [i32; 2], format: u32) -> Result<(), FrostError> {
        let [old_width, old_height] = self.size;

        if width <= old_width && height <= old_height && format == self.format {
            return Ok(());
        }

        let [width, height] = [width.max(old_width), height.max(old_height)]
            .map(|edge| ((edge + TARGET_STEP - 1) / TARGET_STEP) * TARGET_STEP);
        let pixel_type = if format == glow::RGB10_A2 {
            glow::UNSIGNED_INT_2_10_10_10_REV
        } else {
            glow::UNSIGNED_BYTE
        };
        let gl = &self.gl;

        let status = unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                format as i32,
                width,
                height,
                0,
                glow::RGBA,
                pixel_type,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.framebuffer));
            gl.framebuffer_texture_2d(
                glow::DRAW_FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(self.texture),
                0,
            );
            gl.check_framebuffer_status(glow::DRAW_FRAMEBUFFER)
        };

        if status != glow::FRAMEBUFFER_COMPLETE {
            return Err(FrostError::IncompleteFramebuffer(status));
        }

        self.size = [width, height];
        self.format = format;
        Ok(())
    }

    fn extent(&self, size: [i32; 2]) -> [f32; 4] {
        [
            size[0] as f32,
            size[1] as f32,
            1.0 / self.size[0] as f32,
            1.0 / self.size[1] as f32,
        ]
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        unsafe {
            self.gl.delete_framebuffer(self.framebuffer);
            self.gl.delete_texture(self.texture);
        }
    }
}

struct Pipeline {
    gl: Rc<glow::Context>,
    program: glow::NativeProgram,
    vertices: glow::NativeVertexArray,
    stage: Option<glow::NativeUniformLocation>,
    extent: Option<glow::NativeUniformLocation>,
    original_extent: Option<glow::NativeUniformLocation>,
    origin: Option<glow::NativeUniformLocation>,
    pixel_scale: Option<glow::NativeUniformLocation>,
    axis: Option<glow::NativeUniformLocation>,
    panel: Option<glow::NativeUniformLocation>,
    radius: Option<glow::NativeUniformLocation>,
    strength: Option<glow::NativeUniformLocation>,
    picture: Option<glow::NativeUniformLocation>,
}

impl Pipeline {
    fn new(gl: &Rc<glow::Context>) -> Result<Self, FrostError> {
        let version = gl.version();

        if version.major < 3 || (!version.is_embedded && (version.major, version.minor) < (3, 3)) {
            return Err(FrostError::UnsupportedContext);
        }

        let header = if version.is_embedded {
            "#version 300 es\nprecision highp float;\n"
        } else {
            "#version 330 core\n"
        };
        let program = unsafe { gl.create_program() }.map_err(FrostError::CreateProgram)?;

        if let Err(error) = Self::link(gl, program, header) {
            unsafe { gl.delete_program(program) };

            return Err(error);
        }

        let vertices = unsafe { gl.create_vertex_array() }.map_err(|error| {
            unsafe { gl.delete_program(program) };

            FrostError::CreateVertexArray(error)
        })?;
        let location = |name| unsafe { gl.get_uniform_location(program, name) };

        unsafe {
            gl.use_program(Some(program));
            gl.uniform_1_i32(location("original").as_ref(), 1);
            gl.use_program(None);
        }

        Ok(Self {
            gl: Rc::clone(gl),
            program,
            vertices,
            stage: location("stage"),
            extent: location("extent"),
            original_extent: location("original_extent"),
            origin: location("origin"),
            pixel_scale: location("pixel_scale"),
            axis: location("axis"),
            panel: location("panel"),
            radius: location("radius"),
            strength: location("strength"),
            picture: location("picture"),
        })
    }

    fn link(
        gl: &glow::Context,
        program: glow::NativeProgram,
        header: &str,
    ) -> Result<(), FrostError> {
        unsafe {
            for (kind, body) in [
                (glow::VERTEX_SHADER, VERTEX),
                (glow::FRAGMENT_SHADER, FRAGMENT),
            ] {
                let shader = gl
                    .create_shader(kind)
                    .map_err(|error| FrostError::CreateShader { kind, error })?;

                gl.shader_source(shader, &format!("{header}{body}"));
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    let log = gl.get_shader_info_log(shader);

                    gl.delete_shader(shader);
                    return Err(FrostError::CompileShader { kind, log });
                }

                gl.attach_shader(program, shader);
                gl.delete_shader(shader);
            }
            gl.link_program(program);

            if !gl.get_program_link_status(program) {
                return Err(FrostError::LinkProgram(gl.get_program_info_log(program)));
            }
        }

        Ok(())
    }

    fn filter(&self, capture: &Target, reduced: &Target, scratch: &Target, sample: &Sample) {
        let gl = &self.gl;
        let [width, height] = sample.reduced_size();
        let [crop_width, crop_height] = sample.crop.size();

        unsafe {
            gl.viewport(0, 0, width, height);
            gl.uniform_2_f32(self.origin.as_ref(), 0.0, 0.0);
            gl.uniform_2_f32(
                self.pixel_scale.as_ref(),
                crop_width as f32 / width as f32,
                crop_height as f32 / height as f32,
            );
            gl.uniform_1_i32(self.stage.as_ref(), 0);
            gl.uniform_4_f32_slice(self.extent.as_ref(), &capture.extent(sample.crop.size()));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(reduced.framebuffer));
            gl.bind_texture(glow::TEXTURE_2D, Some(capture.texture));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.uniform_1_i32(self.stage.as_ref(), 1);
            gl.uniform_2_f32(self.pixel_scale.as_ref(), 1.0, 1.0);

            for _ in 0..sample.passes {
                gl.uniform_4_f32_slice(self.extent.as_ref(), &reduced.extent([width, height]));
                gl.uniform_2_f32(self.axis.as_ref(), 1.0, 0.0);
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(scratch.framebuffer));
                gl.bind_texture(glow::TEXTURE_2D, Some(reduced.texture));
                gl.draw_arrays(glow::TRIANGLES, 0, 3);

                gl.uniform_4_f32_slice(self.extent.as_ref(), &scratch.extent([width, height]));
                gl.uniform_2_f32(self.axis.as_ref(), 0.0, 1.0);
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(reduced.framebuffer));
                gl.bind_texture(glow::TEXTURE_2D, Some(scratch.texture));
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }
        }
    }

    fn composite(&self, capture: &Target, reduced: &Target, sample: &Sample, frame: FrostFrame) {
        let gl = &self.gl;
        let [width, height] = sample.reduced_size();
        let [crop_width, crop_height] = sample.crop.size();
        let [panel_width, panel_height] = sample.bounds.size();

        unsafe {
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, frame.framebuffer);
            gl.viewport(
                sample.bounds.left,
                sample.bounds.bottom,
                panel_width,
                panel_height,
            );
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(capture.texture));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(reduced.texture));
            gl.uniform_1_i32(self.stage.as_ref(), 2);
            gl.uniform_4_f32_slice(self.extent.as_ref(), &reduced.extent([width, height]));
            gl.uniform_4_f32_slice(
                self.original_extent.as_ref(),
                &capture.extent(sample.crop.size()),
            );
            gl.uniform_4_f32_slice(self.panel.as_ref(), &sample.panel);
            gl.uniform_1_f32(self.radius.as_ref(), sample.radius);
            gl.uniform_1_f32(self.strength.as_ref(), sample.strength);
            gl.uniform_2_f32(
                self.origin.as_ref(),
                sample.crop.left as f32,
                sample.crop.bottom as f32,
            );
            gl.uniform_2_f32(
                self.pixel_scale.as_ref(),
                width as f32 / crop_width as f32,
                height as f32 / crop_height as f32,
            );
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }

    fn place(
        &self,
        capture: &Target,
        reduced: &Target,
        placement: &Placement,
        surround: &Sample,
        frame: FrostFrame,
    ) {
        let gl = &self.gl;
        let [width, height] = frame.size;
        let [reduced_width, reduced_height] = surround.reduced_size();
        let [stretch_x, stretch_y] = placement.stretch();
        let [source_x, source_y] = placement.source;

        let source_per_window = [stretch_x / width as f32, stretch_y / height as f32];

        unsafe {
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, frame.framebuffer);
            gl.viewport(0, 0, width, height);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(capture.texture));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(reduced.texture));
            gl.uniform_1_i32(self.stage.as_ref(), 3);
            gl.uniform_4_f32_slice(
                self.extent.as_ref(),
                &reduced.extent([reduced_width, reduced_height]),
            );
            gl.uniform_4_f32_slice(self.original_extent.as_ref(), &capture.extent(frame.size));
            gl.uniform_4_f32_slice(self.panel.as_ref(), &placement.panel);
            gl.uniform_1_f32(self.radius.as_ref(), placement.radius);
            gl.uniform_1_f32(self.strength.as_ref(), surround.strength);
            gl.uniform_4_f32(
                self.picture.as_ref(),
                source_x,
                source_y,
                placement.source_per_pixel,
                placement.source_per_pixel,
            );
            gl.uniform_2_f32(
                self.origin.as_ref(),
                -source_x / source_per_window[0],
                -source_y / source_per_window[1],
            );
            gl.uniform_2_f32(
                self.pixel_scale.as_ref(),
                source_per_window[0] * reduced_width as f32 / width as f32,
                source_per_window[1] * reduced_height as f32 / height as f32,
            );
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        unsafe {
            self.gl.delete_vertex_array(self.vertices);
            self.gl.delete_program(self.program);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct FilmShape {
    size: [i32; 2],
    format: u32,
}

impl From<FrostFrame> for FilmShape {
    fn from(frame: FrostFrame) -> Self {
        Self {
            size: frame.size,
            format: frame.format,
        }
    }
}

struct Film {
    target: Target,
    surround: Target,
    drawn: Option<FilmShape>,
    surround_drawn: bool,
}

impl Film {
    fn new(gl: &Rc<glow::Context>) -> Result<Self, FrostError> {
        Ok(Self {
            target: Target::new(gl)?,
            surround: Target::new(gl)?,
            drawn: None,
            surround_drawn: false,
        })
    }

    fn holds(&self, frame: FrostFrame) -> bool {
        self.drawn == Some(frame.into())
    }
}

struct VideoFrost {
    pipeline: Pipeline,
    film: Film,
    captures: Vec<Target>,
    reduced: Target,
    scratch: Target,
    samples: Vec<Sample>,
    checked_source: Option<FrostFrame>,
}

impl VideoFrost {
    fn new(gl: &Rc<glow::Context>) -> Result<Self, FrostError> {
        Ok(Self {
            pipeline: Pipeline::new(gl)?,
            film: Film::new(gl)?,
            captures: Vec::new(),
            reduced: Target::new(gl)?,
            scratch: Target::new(gl)?,
            samples: Vec::new(),
            checked_source: None,
        })
    }

    fn begin(&self, frame: FrostFrame) {
        let gl = &self.pipeline.gl;

        unsafe {
            for capability in [
                glow::BLEND,
                glow::SCISSOR_TEST,
                glow::STENCIL_TEST,
                glow::DEPTH_TEST,
                glow::CULL_FACE,
            ] {
                gl.disable(capability);
            }
            gl.active_texture(glow::TEXTURE0);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, frame.framebuffer);
        }
    }

    fn copy(&mut self, index: usize, crop: Rect, frame: FrostFrame) -> Result<(), FrostError> {
        let gl = &self.pipeline.gl;

        if index == self.captures.len() {
            self.captures.push(Target::new(gl)?);
        }

        let capture = &mut self.captures[index];
        let [width, height] = crop.size();

        capture.reserve([width, height], frame.format)?;

        unsafe {
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(capture.framebuffer));
            gl.blit_framebuffer(
                crop.left,
                crop.bottom,
                crop.right,
                crop.top,
                0,
                0,
                width,
                height,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
        }

        Ok(())
    }

    fn check_copy(&mut self, frame: FrostFrame) -> Result<(), FrostError> {
        if self.checked_source == Some(frame) {
            return Ok(());
        }

        let error = unsafe { self.pipeline.gl.get_error() };

        if error != glow::NO_ERROR {
            return Err(FrostError::CopyFrame(error));
        }

        self.checked_source = Some(frame);
        Ok(())
    }

    fn reserve_blur(&mut self, sample: &Sample, format: u32) -> Result<(), FrostError> {
        self.reduced.reserve(sample.reduced_size(), format)?;
        self.scratch.reserve(sample.reduced_size(), format)
    }

    fn film_target(&mut self, frame: FrostFrame) -> Result<GlTarget, FrostError> {
        self.film.drawn = None;
        self.film.surround_drawn = false;
        self.film.target.reserve(frame.size, frame.format)?;

        Ok(gl_target(Some(self.film.target.framebuffer), frame.size))
    }

    fn copy_film(&self, frame: FrostFrame) {
        let gl = &self.pipeline.gl;
        let [width, height] = frame.size;

        unsafe {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.film.target.framebuffer));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, frame.framebuffer);
            gl.blit_framebuffer(
                0,
                0,
                width,
                height,
                0,
                0,
                width,
                height,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
        }
    }

    fn compose(&mut self, frame: FrostFrame, effects: Effects<'_>) -> Result<(), FrostError> {
        self.begin(frame);

        match effects
            .placed
            .and_then(|video| Placement::new(video, frame))
        {
            Some(placement) => self.place(frame, &placement)?,
            None => self.copy_film(frame),
        }

        self.check_copy(frame)?;
        self.draw(frame, effects.regions)
    }

    fn use_program(&self) {
        let gl = &self.pipeline.gl;

        unsafe {
            gl.use_program(Some(self.pipeline.program));
            gl.bind_vertex_array(Some(self.pipeline.vertices));
        }
    }

    fn place(&mut self, frame: FrostFrame, placement: &Placement) -> Result<(), FrostError> {
        let surround = placement.surround(frame);

        if !self.film.surround_drawn {
            self.film
                .surround
                .reserve(surround.reduced_size(), frame.format)?;
            self.scratch
                .reserve(surround.reduced_size(), frame.format)?;
        }

        self.use_program();

        if !self.film.surround_drawn {
            self.pipeline.filter(
                &self.film.target,
                &self.film.surround,
                &self.scratch,
                &surround,
            );
            self.film.surround_drawn = true;
        }

        self.pipeline.place(
            &self.film.target,
            &self.film.surround,
            placement,
            &surround,
            frame,
        );
        Ok(())
    }

    fn draw(&mut self, frame: FrostFrame, regions: &[FrostRegion]) -> Result<(), FrostError> {
        let mut samples = std::mem::take(&mut self.samples);

        samples.clear();
        samples.extend(
            regions
                .iter()
                .filter_map(|&region| Sample::new(region, frame)),
        );

        let drawn = self.frost(frame, &samples);

        self.samples = samples;
        drawn
    }

    fn frost(&mut self, frame: FrostFrame, samples: &[Sample]) -> Result<(), FrostError> {
        if samples.is_empty() {
            return Ok(());
        }

        self.begin(frame);

        for (index, sample) in samples.iter().enumerate() {
            self.reserve_blur(sample, frame.format)?;
            self.copy(index, sample.crop, frame)?;
        }

        self.check_copy(frame)?;
        self.use_program();

        for (sample, capture) in samples.iter().zip(&self.captures) {
            self.pipeline
                .filter(capture, &self.reduced, &self.scratch, sample);
            self.pipeline
                .composite(capture, &self.reduced, sample, frame);
        }

        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct FrostPass {
    blur: Option<Result<VideoFrost, FrostError>>,
}

impl FrostPass {
    pub(crate) fn failed(&self) -> bool {
        self.blur.as_ref().is_some_and(Result::is_err)
    }

    pub(crate) fn draw<E>(
        &mut self,
        gl: &Rc<glow::Context>,
        frame: FrostFrame,
        effects: Effects<'_>,
        film_changed: bool,
        draw_film: impl Fn(GlTarget) -> Result<(), E>,
    ) -> Result<(), E> {
        if effects.is_empty() || frame.size.iter().any(|&edge| edge <= 0) {
            self.forget_film();
            return draw_film(frame.target());
        }

        unsafe { gl.active_texture(glow::TEXTURE0) };

        let Ok(blur) = self.blur.get_or_insert_with(|| VideoFrost::new(gl)) else {
            return draw_film(frame.target());
        };

        if film_changed || !blur.film.holds(frame) {
            match blur.film_target(frame) {
                Ok(target) => {
                    draw_film(target)?;
                    blur.film.drawn = Some(frame.into());
                }
                Err(error) => {
                    self.blur = Some(Err(error));
                    return draw_film(frame.target());
                }
            }
        }

        let composed = blur.compose(frame, effects);

        unsafe {
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, frame.framebuffer);
            gl.viewport(0, 0, frame.size[0], frame.size[1]);
        }

        if let Err(error) = composed {
            self.blur = Some(Err(error));
            return draw_film(frame.target());
        }

        Ok(())
    }

    pub(crate) fn forget_film(&mut self) {
        if let Some(Ok(blur)) = &mut self.blur {
            blur.film.drawn = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FrostFrame, FrostRegion, Placement, Sample, VideoFrame};

    const WINDOW: FrostFrame = FrostFrame {
        framebuffer: None,
        size: [1440, 900],
        origin: [0.0; 2],
        format: glow::RGBA8,
    };

    fn video(x: f32, y: f32, width: f32, height: f32) -> VideoFrame {
        VideoFrame {
            x,
            y,
            width,
            height,
            radius: 18.0,
        }
    }

    fn region(strength: f32) -> FrostRegion {
        FrostRegion {
            x: 100.0,
            y: 700.0,
            width: 400.0,
            height: 80.0,
            radius: 20.0,
            scale: 1.0,
            strength,
            ..FrostRegion::default()
        }
    }

    #[test]
    fn a_wide_frame_leaves_out_the_black_bars_of_a_taller_window() {
        let placement = Placement::new(video(40.0, 200.0, 960.0, 540.0), WINDOW).unwrap();

        assert_eq!(placement.panel, [40.0, 160.0, 1000.0, 700.0]);
        assert_eq!(placement.source_per_pixel, 1.5);
        assert_eq!(placement.source, [0.0, 45.0]);
        assert_eq!(placement.stretch(), [1440.0, 810.0]);
    }

    #[test]
    fn the_whole_window_is_drawn_where_it_was() {
        let placement = Placement::new(video(0.0, 0.0, 1440.0, 900.0), WINDOW).unwrap();

        assert_eq!(placement.panel, [0.0, 0.0, 1440.0, 900.0]);
        assert_eq!(placement.source, [0.0, 0.0]);
        assert_eq!(placement.source_per_pixel, 1.0);
    }

    #[test]
    fn a_frame_without_a_size_is_not_placed() {
        assert_eq!(Placement::new(video(0.0, 0.0, 0.0, 540.0), WINDOW), None);
        assert_eq!(Placement::new(video(0.0, 0.0, 960.0, 0.0), WINDOW), None);
    }

    #[test]
    fn a_fading_piece_carries_its_strength_and_an_invisible_one_costs_nothing() {
        let half = Sample::new(region(0.5), WINDOW).unwrap();

        assert_eq!(half.strength, 0.5);
        assert!(Sample::new(region(0.0), WINDOW).is_none());
        assert_eq!(Sample::new(region(1.4), WINDOW).unwrap().strength, 1.0);
    }

    #[cfg(target_os = "linux")]
    mod drawing {
        use std::{cell::RefCell, convert::Infallible, ffi::c_void, num::NonZeroU32, rc::Rc};

        use akaru_player::GlTarget;
        use glow::HasContext;
        use khronos_egl as egl;

        use super::super::{Effects, FrostFrame, FrostPass, FrostRegion, Target, VideoFrame};

        const PLATFORM_SURFACELESS: egl::Enum = 0x31dd;
        const SIZE: [i32; 2] = [640, 360];
        const FILM: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
        const FILM_PIXEL: [u8; 4] = [0, 255, 0, 255];

        struct Stage {
            gl: Rc<glow::Context>,
            window: Target,
            frost: FrostPass,
            drawn: RefCell<Vec<GlTarget>>,
            api: egl::DynamicInstance<egl::EGL1_5>,
            display: egl::Display,
            context: egl::Context,
        }

        impl Stage {
            fn open() -> Option<Self> {
                let api = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required() }.ok()?;
                let display = unsafe {
                    api.get_platform_display(
                        PLATFORM_SURFACELESS,
                        egl::DEFAULT_DISPLAY,
                        &[egl::ATTRIB_NONE],
                    )
                }
                .ok()?;

                api.initialize(display).unwrap();
                api.bind_api(egl::OPENGL_API).unwrap();

                let config = api
                    .choose_first_config(
                        display,
                        &[
                            egl::SURFACE_TYPE,
                            egl::PBUFFER_BIT,
                            egl::RENDERABLE_TYPE,
                            egl::OPENGL_BIT,
                            egl::NONE,
                        ],
                    )
                    .unwrap()
                    .unwrap();
                let context = api
                    .create_context(
                        display,
                        config,
                        None,
                        &[
                            egl::CONTEXT_MAJOR_VERSION,
                            3,
                            egl::CONTEXT_MINOR_VERSION,
                            3,
                            egl::NONE,
                        ],
                    )
                    .unwrap();

                api.make_current(display, None, None, Some(context))
                    .unwrap();

                let gl = Rc::new(unsafe {
                    glow::Context::from_loader_function(|name| {
                        api.get_proc_address(name)
                            .map_or(std::ptr::null(), |function| function as *const c_void)
                    })
                });
                let mut window = Target::new(&gl).unwrap();

                window.reserve(SIZE, glow::RGBA8).unwrap();

                Some(Self {
                    gl,
                    window,
                    frost: FrostPass::default(),
                    drawn: RefCell::default(),
                    api,
                    display,
                    context,
                })
            }

            fn draw(&mut self, size: [i32; 2], effects: Effects<'_>, film_changed: bool) {
                let frame = FrostFrame {
                    framebuffer: Some(self.window.framebuffer),
                    size,
                    origin: [0.0; 2],
                    format: glow::RGBA8,
                };
                let (gl, drawn) = (&self.gl, &self.drawn);

                let done = self.frost.draw(gl, frame, effects, film_changed, |target| {
                    drawn.borrow_mut().push(target);
                    unsafe {
                        gl.bind_framebuffer(
                            glow::FRAMEBUFFER,
                            NonZeroU32::new(target.framebuffer as u32).map(glow::NativeFramebuffer),
                        );
                        gl.clear_color(FILM[0], FILM[1], FILM[2], FILM[3]);
                        gl.clear(glow::COLOR_BUFFER_BIT);
                    }
                    Ok::<_, Infallible>(())
                });

                assert!(done.is_ok());
                assert!(!self.frost.failed());
            }

            fn pixel(&self, x: i32, y: i32) -> [u8; 4] {
                let mut pixel = [0; 4];

                unsafe {
                    self.gl
                        .bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.window.framebuffer));
                    self.gl.read_pixels(
                        x,
                        y,
                        1,
                        1,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelPackData::Slice(Some(&mut pixel)),
                    );
                }

                pixel
            }

            fn films(&self) -> usize {
                self.drawn.borrow().len()
            }
        }

        impl Drop for Stage {
            fn drop(&mut self) {
                self.frost = FrostPass::default();

                let _ = self.api.destroy_context(self.display, self.context);
            }
        }

        fn moved(shrink: f32) -> Effects<'static> {
            Effects {
                placed: Some(VideoFrame {
                    x: 60.0 * shrink,
                    y: 40.0 * shrink,
                    width: 640.0 - 240.0 * shrink,
                    height: 360.0 - 135.0 * shrink,
                    radius: 18.0 * shrink,
                }),
                regions: &[],
            }
        }

        #[test]
        fn moving_the_film_draws_it_once() {
            let Some(mut stage) = Stage::open() else {
                return;
            };

            for step in 0..12 {
                stage.draw(SIZE, moved(step as f32 / 11.0), false);
            }

            assert_eq!(stage.films(), 1);
            assert_eq!(stage.pixel(200, 200), FILM_PIXEL);
            assert!(stage.pixel(620, 20)[1] < 120);
        }

        #[test]
        fn a_new_picture_or_a_new_size_draws_the_film_again() {
            let Some(mut stage) = Stage::open() else {
                return;
            };

            stage.draw(SIZE, moved(0.5), false);
            stage.draw(SIZE, moved(0.6), true);

            assert_eq!(stage.films(), 2);

            stage.draw([320, 180], moved(0.6), false);
            stage.draw([320, 180], moved(0.7), false);

            assert_eq!(stage.films(), 3);

            let last = *stage.drawn.borrow().last().unwrap();

            assert_eq!((last.width, last.height), (320, 180));
        }

        #[test]
        fn a_film_without_effects_goes_straight_to_the_window() {
            let Some(mut stage) = Stage::open() else {
                return;
            };
            let window = stage.window.framebuffer.0.get() as i32;

            stage.draw(SIZE, moved(0.5), false);
            stage.draw(SIZE, Effects::default(), false);

            assert_eq!(stage.drawn.borrow()[1].framebuffer, window);
            assert_eq!(stage.pixel(620, 20), FILM_PIXEL);

            stage.draw(SIZE, moved(0.5), false);

            assert_eq!(stage.films(), 3);
            assert_ne!(stage.drawn.borrow()[2].framebuffer, window);
        }

        #[test]
        fn a_glass_panel_over_a_resting_film_keeps_the_film_around_it() {
            let Some(mut stage) = Stage::open() else {
                return;
            };
            let regions = [FrostRegion {
                x: 400.0,
                y: 40.0,
                width: 200.0,
                height: 200.0,
                radius: 20.0,
                scale: 1.0,
                strength: 1.0,
                ..FrostRegion::default()
            }];
            let effects = Effects {
                placed: None,
                regions: &regions,
            };

            stage.draw(SIZE, effects, false);
            stage.draw(SIZE, effects, false);

            assert_eq!(stage.films(), 1);
            assert_eq!(stage.pixel(20, 20), FILM_PIXEL);
            assert!(stage.pixel(500, 220)[1] > 200);
        }
    }
}

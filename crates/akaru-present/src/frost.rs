use std::rc::Rc;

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

out vec4 color;

vec4 sample_at(sampler2D image, vec2 pixel, vec4 dimensions) {
    return texture(image, clamp(pixel, vec2(0.5), dimensions.xy - 0.5) * dimensions.zw);
}

vec4 tap(vec2 pixel) {
    return sample_at(source, pixel, extent);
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
    } else {
        vec2 center = (panel.xy + panel.zw) * 0.5;
        vec2 half_size = (panel.zw - panel.xy) * 0.5;
        vec2 edge = abs(gl_FragCoord.xy - center) - half_size + radius;
        float coverage = clamp(0.5 + radius - length(max(edge, 0.0))
                               - min(max(edge.x, edge.y), 0.0), 0.0, 1.0);
        if (coverage <= 0.0) {
            discard;
        }
        color = tap(pixel);
        float luma = dot(color.rgb, vec3(0.2126, 0.7152, 0.0722));
        float grain = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - 0.5;
        color.rgb = clamp(mix(vec3(luma), color.rgb, 1.25) + grain / 255.0, 0.0, 1.0);
        coverage *= strength;
        if (coverage < 1.0) {
            vec4 unblurred = sample_at(original, gl_FragCoord.xy - origin, original_extent);
            color = mix(unblurred, color, coverage);
        }
    }
}
"#;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrostRegion {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub scale: f32,
    pub strength: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct FrostFrame {
    pub(crate) framebuffer: Option<glow::NativeFramebuffer>,
    pub(crate) size: [i32; 2],
    pub(crate) origin: [f32; 2],
    pub(crate) format: u32,
}

#[derive(Clone, Copy)]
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

        if bounds.right <= bounds.left || bounds.top <= bounds.bottom {
            return None;
        }

        Some(Self {
            panel: [left, bottom, right, top],
            radius: region.radius.min(region.width.min(region.height) * 0.5),
            strength: region.strength.clamp(0.0, 1.0),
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
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        unsafe {
            self.gl.delete_vertex_array(self.vertices);
            self.gl.delete_program(self.program);
        }
    }
}

struct VideoFrost {
    pipeline: Pipeline,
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
            captures: Vec::new(),
            reduced: Target::new(gl)?,
            scratch: Target::new(gl)?,
            samples: Vec::new(),
            checked_source: None,
        })
    }

    fn draw(&mut self, frame: FrostFrame, regions: &[FrostRegion]) -> Result<(), FrostError> {
        self.samples.clear();
        self.samples.extend(
            regions
                .iter()
                .filter_map(|&region| Sample::new(region, frame)),
        );

        let gl = &self.pipeline.gl;
        let check_copy = self.checked_source != Some(frame);

        if self.samples.is_empty() {
            return Ok(());
        }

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

        for (index, sample) in self.samples.iter().enumerate() {
            if index == self.captures.len() {
                self.captures.push(Target::new(gl)?);
            }

            let capture = &mut self.captures[index];
            let [width, height] = sample.crop.size();

            capture.reserve([width, height], frame.format)?;
            self.reduced.reserve(sample.reduced_size(), frame.format)?;
            self.scratch.reserve(sample.reduced_size(), frame.format)?;

            unsafe {
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(capture.framebuffer));
                gl.blit_framebuffer(
                    sample.crop.left,
                    sample.crop.bottom,
                    sample.crop.right,
                    sample.crop.top,
                    0,
                    0,
                    width,
                    height,
                    glow::COLOR_BUFFER_BIT,
                    glow::NEAREST,
                );
            }
        }
        if check_copy {
            let error = unsafe { gl.get_error() };

            if error != glow::NO_ERROR {
                return Err(FrostError::CopyFrame(error));
            }

            self.checked_source = Some(frame);
        }

        unsafe {
            gl.use_program(Some(self.pipeline.program));
            gl.bind_vertex_array(Some(self.pipeline.vertices));
        }

        for (sample, capture) in self.samples.iter().zip(&self.captures) {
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
    pub(crate) fn draw(
        &mut self,
        gl: &Rc<glow::Context>,
        frame: FrostFrame,
        regions: &[FrostRegion],
    ) {
        if regions.is_empty()
            || frame.size.iter().any(|&edge| edge <= 0)
            || self.blur.as_ref().is_some_and(Result::is_err)
        {
            return;
        }

        unsafe { gl.active_texture(glow::TEXTURE0) };

        let result = match self.blur.get_or_insert_with(|| VideoFrost::new(gl)) {
            Ok(blur) => blur.draw(frame, regions),
            Err(FrostError::UnsupportedContext) => return,
            Err(_) => Ok(()),
        };

        if let Err(error) = result {
            self.blur = Some(Err(error));
        }

        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, frame.framebuffer);
            gl.viewport(0, 0, frame.size[0], frame.size[1]);
        }
    }
}

//! The renderer: a list of quads, drawn in order with one pipeline and one set of textures.
//!
//! A frame is a handful of draw calls. Level scenery never changes, so it is uploaded once and only
//! the visible stretch of it is drawn; everything else is rebuilt each frame.

use super::art::{Art, LAYER, MASK_SIZE};
use super::canvas::Area;
use super::made::{Fresh, SIDE};
use super::text::{GLYPHS, Type};
use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::sync::Arc;
use winit::window::Window;

/// The screen is always this big; it is scaled to fit the window, with bars if the shape differs.
pub const SCREEN: (f32, f32) = (1920.0, 1080.0);

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Quad {
    pub centre: [f32; 2],
    /// Half the width and half the height, as directions, so a quad can be turned or mirrored.
    pub right: [f32; 2],
    pub down: [f32; 2],
    pub uv: [u16; 4],
    pub colour: [u8; 4],
    pub kind: u32,
}

pub const SOLID: u32 = 0;
pub const SPRITE: u32 = 1;
pub const MASK: u32 = 2;
pub const GLYPH: u32 = 3;
pub const WHITE: u32 = 4;
pub const RING: u32 = 5;
pub const DISC: u32 = 6;
pub const FRAME: u32 = 7;
pub const STROKE: u32 = 8;
pub const RAINBOW: u32 = 9;
/// Water. Its highest twelve bits are a clock: see [`super::canvas::Canvas::water`].
pub const WATER: u32 = 10;
/// A toxic pool, with a clock like that of water.
pub const GOO: u32 = 11;
/// Set on quads placed in the world, which move with the camera.
pub const IN_WORLD: u32 = 1 << 16;
/// Set on quads placed on the screen that are still part of the world, such as the sky.
pub const GRADED: u32 = 1 << 17;
/// Set on what keeps its colours when the world turns into a photograph.
pub const VIVID: u32 = 1 << 18;
/// A picture that has one pixel where the others have two by two, so it is small sooner when seen from afar.
pub const FINE: u32 = 1 << 19;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VSync {
    /// Wait for the screen. No tearing, no wasted frames, the most delay.
    On,
    /// Draw as fast as possible and show the newest whole frame. No tearing.
    Fast,
    /// Show each frame at once, even part way through a refresh. The least delay.
    Off,
}

/// Where the world is seen from: its point in the screen's top left corner, and how much bigger or
/// smaller than life it is shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
    /// How far the world has turned into an old photograph, from 0 to 1.
    pub sepia: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { x: 0.0, y: 0.0, zoom: 1.0, sepia: 0.0 }
    }
}

/// One piece of a frame: quads built this frame, or quads uploaded beforehand.
#[derive(Debug, Clone)]
pub enum Step {
    Fresh(Range<u32>),
    Fixed(Range<u32>),
    /// Nothing that follows shows outside this part of the screen, or it may show anywhere again.
    Within(Option<Area>),
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct View {
    half_size: [f32; 2],
    camera: [f32; 2],
    zoom: f32,
    sepia: f32,
}

enum Output {
    Window { window: Arc<Window>, surface: wgpu::Surface<'static>, config: wgpu::SurfaceConfiguration, modes: Vec<wgpu::PresentMode> },
    Picture(wgpu::Texture),
}

pub struct Renderer {
    instance: wgpu::Instance,
    device: wgpu::Device,
    queue: wgpu::Queue,
    output: Output,
    size: (u32, u32),
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    view: wgpu::Buffer,
    sprites: wgpu::Texture,
    glyphs: wgpu::Texture,
    fresh: wgpu::Buffer,
    fixed: wgpu::Buffer,
    pub adapter: String,
}

/// A place to draw the next frame, ready and waiting.
pub struct Target {
    surface: Option<wgpu::SurfaceTexture>,
    view: wgpu::TextureView,
}

/// Physical pixels per virtual pixel, in a window this big.
pub fn scale_in(size: (u32, u32)) -> f32 {
    (size.0 as f32 / SCREEN.0).min(size.1 as f32 / SCREEN.1)
}

/// Where the virtual screen sits in a window this big: x, y, width, height.
pub fn area_in(size: (u32, u32)) -> (f32, f32, f32, f32) {
    let s = scale_in(size);
    // Whole pixels, or the last row is half covered and shows as a line.
    let (w, h) = ((SCREEN.0 * s).floor().max(1.0), (SCREEN.1 * s).floor().max(1.0));
    (((size.0 as f32 - w) * 0.5).floor(), ((size.1 as f32 - h) * 0.5).floor(), w, h)
}

fn present_mode(vsync: VSync, modes: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    use wgpu::PresentMode as P;
    let wanted: &[P] = match vsync {
        VSync::On => &[],
        VSync::Fast => &[P::Mailbox],
        VSync::Off => &[P::Immediate, P::Mailbox],
    };
    wanted.iter().copied().find(|m| modes.contains(m)).unwrap_or(P::Fifo)
}

impl Renderer {
    /// Asks for the pictures only once it has somewhere to put them, so they can be got ready meanwhile.
    pub fn for_window(window: Arc<Window>, vsync: VSync, art: impl FnOnce() -> Result<Art, String>) -> Result<(Self, Art), String> {
        let size = window.inner_size();
        let size = (size.width.max(1), size.height.max(1));
        let Drawable { instance, adapter, device, queue, surface, config, modes } = connect(ways(true), |way, last| Drawable::new(way, last, &window, vsync, size))?;
        let format = config.format;
        let output = Output::Window { window, surface, config, modes };
        let art = art()?;
        Ok((Self::build(instance, &adapter, device, queue, output, size, format, &art), art))
    }

    /// Draws to a picture instead of a window.
    pub fn offscreen(size: (u32, u32), art: &Art) -> Result<Self, String> {
        let (instance, adapter, device, queue) = connect(ways(false), |way, last| {
            let instance = wgpu::Instance::new(way);
            let adapter = find_adapter(&instance, None, last)?;
            let (device, queue) = open(&adapter)?;
            Ok((instance, adapter, device, queue))
        })?;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let picture = texture(&device, "picture", (size.0, size.1, 1), format, usage);
        Ok(Self::build(instance, &adapter, device, queue, Output::Picture(picture), size, format, art))
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        instance: wgpu::Instance,
        adapter: &wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        output: Output,
        size: (u32, u32),
        format: wgpu::TextureFormat,
        art: &Art,
    ) -> Self {
        let info = adapter.get_info();
        let read = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let sprites = texture(&device, "sprites", (LAYER, LAYER, art.layers()), wgpu::TextureFormat::Rgba8Unorm, read);
        for (i, sheet) in art.sheets.iter().enumerate() {
            fill(&queue, &sprites, (0, 0, i as u32), (LAYER, LAYER), 4, sheet);
        }
        let masks = texture(&device, "masks", (MASK_SIZE.0, MASK_SIZE.1, art.masks.len() as u32), wgpu::TextureFormat::R8Unorm, read);
        for (i, mask) in art.masks.iter().enumerate() {
            fill(&queue, &masks, (0, 0, i as u32), MASK_SIZE, 1, mask);
        }
        let glyphs = texture(&device, "glyphs", (GLYPHS, GLYPHS, 1), wgpu::TextureFormat::R8Unorm, read);
        let view = buffer(&device, "view", size_of::<View>() as u64, wgpu::BufferUsages::UNIFORM);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let picture = |binding, dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: dimension,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                picture(2, wgpu::TextureViewDimension::D2Array),
                picture(3, wgpu::TextureViewDimension::D2Array),
                picture(4, wgpu::TextureViewDimension::D2),
            ],
        });
        let whole = |t: &wgpu::Texture, dimension| t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(dimension), ..Default::default() });
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[
                entry(0, view.as_entire_binding()),
                entry(1, wgpu::BindingResource::Sampler(&sampler)),
                entry(2, wgpu::BindingResource::TextureView(&whole(&sprites, wgpu::TextureViewDimension::D2Array))),
                entry(3, wgpu::BindingResource::TextureView(&whole(&masks, wgpu::TextureViewDimension::D2Array))),
                entry(4, wgpu::BindingResource::TextureView(&whole(&glyphs, wgpu::TextureViewDimension::D2))),
            ],
        });
        let pipeline = pipeline(&device, &layout, format);
        let quads = |label, n: u64| buffer(&device, label, n * size_of::<Quad>() as u64, wgpu::BufferUsages::VERTEX);
        Self {
            instance,
            output,
            size,
            pipeline,
            bind_group,
            view,
            sprites,
            glyphs,
            fresh: quads("fresh quads", 4096),
            fixed: quads("fixed quads", 1024),
            adapter: format!("{} ({:?})", info.name, info.backend),
            device,
            queue,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Physical pixels per virtual pixel.
    pub fn scale(&self) -> f32 {
        scale_in(self.size)
    }

    /// Where the virtual screen sits in the window: x, y, width, height.
    pub fn area(&self) -> (f32, f32, f32, f32) {
        area_in(self.size)
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if let Output::Window { surface, config, .. } = &mut self.output
            && w > 0
            && h > 0
            && (w, h) != self.size
        {
            self.size = (w, h);
            (config.width, config.height) = (w, h);
            surface.configure(&self.device, config);
        }
    }

    pub fn set_vsync(&mut self, vsync: VSync) {
        if let Output::Window { surface, config, modes, .. } = &mut self.output {
            let mode = present_mode(vsync, modes);
            if config.present_mode != mode {
                config.present_mode = mode;
                surface.configure(&self.device, config);
            }
        }
    }

    pub fn present_mode(&self) -> &'static str {
        match &self.output {
            Output::Window { config, .. } => match config.present_mode {
                wgpu::PresentMode::Fifo => "vsync",
                wgpu::PresentMode::Mailbox => "newest frame",
                wgpu::PresentMode::Immediate => "immediate",
                _ => "other",
            },
            Output::Picture(_) => "picture",
        }
    }

    /// Replaces the scenery.
    pub fn set_fixed(&mut self, quads: &[Quad]) {
        write(&self.device, &self.queue, &mut self.fixed, "fixed quads", quads);
    }

    /// Waits until there is somewhere to draw. Input should be read after this, not before, or it
    /// ages while waiting. `None` means skip this frame.
    pub fn begin(&mut self) -> Option<Target> {
        let surface = match &self.output {
            Output::Picture(t) => return Some(Target { surface: None, view: t.create_view(&Default::default()) }),
            Output::Window { surface, config, window, .. } => {
                use wgpu::CurrentSurfaceTexture as C;
                match surface.get_current_texture() {
                    C::Success(t) | C::Suboptimal(t) => t,
                    C::Outdated => {
                        surface.configure(&self.device, config);
                        return None;
                    }
                    C::Lost => {
                        log::warn!("the window's surface was lost; making another");
                        if let Ok(s) = self.instance.create_surface(window.clone()) {
                            s.configure(&self.device, config);
                            if let Output::Window { surface, .. } = &mut self.output {
                                *surface = s;
                            }
                        }
                        return None;
                    }
                    _ => return None,
                }
            }
        };
        let view = surface.texture.create_view(&Default::default());
        Some(Target { surface: Some(surface), view })
    }

    pub fn finish(&mut self, target: Target, quads: &[Quad], steps: &[Step], camera: Camera, art: &Art, text: &mut Type) {
        for ((x, y, w, h), pixels) in text.take_new() {
            fill(&self.queue, &self.glyphs, (x, y, 0), (w, h), 1, &pixels);
        }
        for Fresh { sprite, pixels } in art.take_new() {
            let corner = (sprite.uv[0] as u32, sprite.uv[1] as u32, sprite.kind >> 8 & 0xff);
            fill(&self.queue, &self.sprites, corner, (SIDE as u32, SIDE as u32), 4, bytemuck::cast_slice(&pixels[..]));
        }
        let half_size = [SCREEN.0 * 0.5, SCREEN.1 * 0.5];
        let view = View { half_size, camera: [camera.x, camera.y], zoom: camera.zoom, sepia: camera.sepia };
        self.queue.write_buffer(&self.view, 0, bytemuck::bytes_of(&view));
        write(&self.device, &self.queue, &mut self.fresh, "fresh quads", quads);

        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            let (x, y, w, h) = self.area();
            pass.set_viewport(x, y, w, h, 0.0, 1.0);
            pass.set_scissor_rect(x as u32, y as u32, w as u32, h as u32);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            for step in steps {
                let (buffer, range) = match step {
                    Step::Fresh(r) => (&self.fresh, r),
                    Step::Fixed(r) => (&self.fixed, r),
                    Step::Within(part) => {
                        let part = part.unwrap_or(Area::new(0.0, 0.0, SCREEN.0, SCREEN.1));
                        // Whole pixels, and never outside the picture, which would be an error.
                        let across = |v: f32| (x + (v * w / SCREEN.0).round().clamp(0.0, w)) as u32;
                        let down = |v: f32| (y + (v * h / SCREEN.1).round().clamp(0.0, h)) as u32;
                        let (left, top) = (across(part.x), down(part.y));
                        pass.set_scissor_rect(left, top, across(part.x + part.w) - left, down(part.y + part.h) - top);
                        continue;
                    }
                };
                if !range.is_empty() {
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..4, range.clone());
                }
            }
        }
        self.queue.submit([enc.finish()]);
        if let Some(s) = target.surface {
            self.queue.present(s);
        }
    }

    /// Waits until the graphics card has done everything asked of it so far.
    pub fn wait_until_drawn(&self) {
        if let Err(e) = self.device.poll(wgpu::PollType::wait_indefinitely()) {
            log::warn!("waiting for the graphics card: {e}");
        }
    }

    /// The picture drawn last, as RGBA rows.
    pub fn read_picture(&self) -> Result<Vec<u8>, String> {
        let Output::Picture(t) = &self.output else { return Err("only pictures can be read back".into()) };
        let (w, h) = self.size;
        let stride = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let copy = buffer(&self.device, "copy", (stride * h) as u64, wgpu::BufferUsages::MAP_READ);
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            t.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &copy,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: None },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        copy.map_async(wgpu::MapMode::Read, .., |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        let data = copy.get_mapped_range(..).map_err(|e| e.to_string())?;
        Ok(data.chunks(stride as usize).flat_map(|row| row[..(w * 4) as usize].iter().copied()).collect())
    }
}

/// A graphics card, and a window it can draw to.
struct Drawable {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    modes: Vec<wgpu::PresentMode>,
}

impl Drawable {
    fn new(way: wgpu::InstanceDescriptor, last: bool, window: &Arc<Window>, vsync: VSync, size: (u32, u32)) -> Result<Self, String> {
        let instance = wgpu::Instance::new(way);
        let surface = instance.create_surface(window.clone()).map_err(|e| format!("could not draw to the window: {e}"))?;
        let adapter = find_adapter(&instance, Some(&surface), last)?;
        let caps = surface.get_capabilities(&adapter);
        // Colours are blended as stored, so the surface must not convert them.
        let format = caps.formats.iter().copied().find(|f| !f.has_srgb_suffix()).or(caps.formats.first().copied());
        let mut config = surface.get_default_config(&adapter, size.0, size.1).ok_or("the GPU cannot draw to this window")?;
        config.format = format.ok_or("the window supports no colour formats")?;
        config.present_mode = present_mode(vsync, &caps.present_modes);
        // Never queue frames up: each one waiting is a frame of delay.
        config.desired_maximum_frame_latency = 1;
        let (device, queue) = open(&adapter)?;
        let trouble = device.push_error_scope(wgpu::ErrorFilter::Validation);
        surface.configure(&device, &config);
        match pollster::block_on(trouble.pop()) {
            Some(e) => Err(format!("could not get ready to draw to the window: {e}")),
            None => Ok(Self { instance, adapter, device, queue, surface, config, modes: caps.present_modes }),
        }
    }
}

/// The ways to get at the graphics card, best first.
///
/// Vulkan comes first and by itself: it is what nearly every machine ends up with, and starting the others only to turn
/// them down takes longer than all the rest of getting ready. For a window on Windows it hands its pictures to the
/// system's own queue. Left to itself, NVIDIA's driver shows them two refreshes later than that, whatever `VSync` says,
/// and keeps a core busy while it waits. Old cards cannot do it, and go on to the next way. `WGPU_BACKEND` and
/// `WGPU_VULKAN_SWAPCHAIN_KIND` still have the last word.
fn ways(to_window: bool) -> Vec<wgpu::InstanceDescriptor> {
    let wanted = wgpu::InstanceDescriptor::new_without_display_handle_from_env;
    let vulkan = || wgpu::InstanceDescriptor { backends: wgpu::Backends::VULKAN, ..wanted() };
    let mut ways = Vec::new();
    if wanted().backends.contains(wgpu::Backends::VULKAN) {
        if cfg!(windows) && to_window && wgpu::VulkanSwapchainKind::from_env().is_none() {
            let mut straight = vulkan();
            straight.backend_options.vulkan.swapchain_kind = wgpu::VulkanSwapchainKind::DxgiFromHwnd;
            ways.push(straight);
        }
        ways.push(vulkan());
    }
    ways.push(wanted());
    ways
}

/// Tries each way until one works, telling it whether it is the last.
fn connect<T>(ways: Vec<wgpu::InstanceDescriptor>, attempt: impl Fn(wgpu::InstanceDescriptor, bool) -> Result<T, String>) -> Result<T, String> {
    let (mut left, mut trouble) = (ways.len(), String::new());
    for way in ways {
        left -= 1;
        match attempt(way, left == 0) {
            Ok(done) => return Ok(done),
            Err(e) => {
                log::info!("{e}");
                trouble = e;
            }
        }
    }
    Err(trouble)
}

/// The best graphics card there is. A processor pretending to be one will only do if there is nothing else to try.
fn find_adapter(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'static>>, last: bool) -> Result<wgpu::Adapter, String> {
    let ask = |fallback| {
        let found = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: fallback,
            compatible_surface: surface,
            ..Default::default()
        }));
        found.map_err(|e| format!("no graphics card that can run this: {e}"))
    };
    match ask(false) {
        Ok(a) if last || a.get_info().device_type != wgpu::DeviceType::Cpu => Ok(a),
        Err(_) if last => ask(true),
        Ok(a) => Err(format!("{} is not a graphics card", a.get_info().name)),
        Err(e) => Err(e),
    }
}

fn open(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), String> {
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("unicorn"),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        // A few big pictures are all there is, and it would otherwise set aside several times the room they need.
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        ..Default::default()
    }))
    .map_err(|e| format!("could not open the graphics card: {e}"))
}

fn texture(device: &wgpu::Device, label: &str, size: (u32, u32, u32), format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: size.2 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

/// Puts a picture into a texture, with its corner so far across and down a layer.
fn fill(queue: &wgpu::Queue, t: &wgpu::Texture, (x, y, z): (u32, u32, u32), size: (u32, u32), bytes: u32, pixels: &[u8]) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { origin: wgpu::Origin3d { x, y, z }, ..t.as_image_copy() },
        pixels,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size.0 * bytes), rows_per_image: None },
        wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
    );
}

fn buffer(device: &wgpu::Device, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn write(device: &wgpu::Device, queue: &wgpu::Queue, b: &mut wgpu::Buffer, label: &str, quads: &[Quad]) {
    let bytes: &[u8] = bytemuck::cast_slice(quads);
    if bytes.len() as u64 > b.size() {
        *b = buffer(device, label, (bytes.len() as u64).next_power_of_two(), wgpu::BufferUsages::VERTEX);
    }
    if !bytes.is_empty() {
        queue.write_buffer(b, 0, bytes);
    }
}

fn pipeline(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("quad"),
        source: wgpu::ShaderSource::Wgsl(include_str!("quad.wgsl").into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[Some(layout)],
        ..Default::default()
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("quad"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Quad>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Uint16x4, 4 => Unorm8x4, 5 => Uint32
                ],
            })],
        },
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

pub fn save_png(path: &std::path::Path, size: (u32, u32), rgba: &[u8]) -> Result<(), String> {
    let e = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let file = std::fs::File::create(path).map_err(|x| e(&x))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), size.0, size.1);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().and_then(|mut w| w.write_image_data(rgba)).map_err(|x| e(&x))
}

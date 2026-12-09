//! `wgpu` headless/windowed HDR renderer and deterministic software reference (`NFR-005`,
//! `FR-032`, `FR-033`, `US-S7-01`..`US-S7-04`).
//!
//! Provides:
//! - [`GpuContext`] abstracting `wgpu` instance/adapter/device/queue creation for both
//!   offscreen headless rendering (`Rgba16Float` HDR + `Depth32Float` + `Rgba8Unorm` output)
//!   and windowed swapchains.
//! - [`StarfieldRenderer`] compiling `psf_star.wgsl`, `psf_glow.wgsl`, and `post_srgb.wgsl`
//!   into real `wgpu::RenderPipeline`s and executing depth-partitioned multi-interval passes.
//! - [`SoftwareStarfieldRenderer`] evaluating the exact same PSF + HDR tone-mapping pipeline
//!   on the CPU for deterministic golden-image regression tests on driverless CI hosts.

use std::error::Error;
use std::fmt;

use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::color_space::{HdrOutputConfig, post_process_pixel};
use crate::dso_render::{GalaxyBlobInstance, GlobularStarInstance};
use crate::guides::GuideVertex;
use crate::mesh_and_effects::{CmodGpuVertex, CometTailVertex, TidalVertex};
use crate::overlay::OverlayQuadVertex;
use crate::planet::PlanetVertex;
use crate::projection::WarpMeshVertex;
use crate::psf::{
    PsfFrameParams, PsfStarBatch, PsfStarInstance, psf_glow_effective_radius, psf_glow_eval,
    psf_point_eval,
};
use crate::queue::FrameRenderPlan;
use crate::rings::RingVertex;
use crate::shaders::{
    ATMOSPHERE_WGSL, CMOD_WGSL, COMET_WGSL, GALAXY_WGSL, GLOBULAR_WGSL, GUIDE_LINE_WGSL,
    OVERLAY_UI_WGSL, PLANET_WGSL, POST_SRGB_WGSL, POST_WARPMESH_WGSL, PSF_GLOW_WGSL, PSF_STAR_WGSL,
    RING_WGSL, TEXT_WGSL, TIDAL_WGSL,
};

/// Texture format used for the linear-light HDR scene framebuffer (`FR-032`).
pub const HDR_COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Texture format used for per-interval depth testing.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Texture format used for headless post-processed 8-bit sRGB readback output.
pub const OFFSCREEN_OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Errors returned while initializing `wgpu` or reading back an offscreen frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GpuError {
    /// No compatible `wgpu` adapter (hardware or software Lavapipe/WARP) was found.
    NoAdapter(String),
    /// Device/queue creation failed.
    DeviceRequest(String),
    /// Offscreen target dimensions were invalid (`width == 0 || height == 0`).
    InvalidDimensions {
        /// Requested width in pixels.
        width: u32,
        /// Requested height in pixels.
        height: u32,
    },
    /// GPU readback mapping or device polling failed.
    Readback(String),
}

impl fmt::Display for GpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAdapter(msg) => write!(f, "no compatible wgpu adapter available: {msg}"),
            Self::DeviceRequest(msg) => write!(f, "wgpu device request failed: {msg}"),
            Self::InvalidDimensions { width, height } => {
                write!(f, "invalid render target dimensions: {width}x{height}")
            }
            Self::Readback(msg) => write!(f, "GPU readback failed: {msg}"),
        }
    }
}

impl Error for GpuError {}

/// Dimensions and color-management descriptor for an offscreen HDR render target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderTargetDesc {
    /// Framebuffer width in physical pixels (`>= 1`).
    pub width: u32,
    /// Framebuffer height in physical pixels (`>= 1`).
    pub height: u32,
    /// Linear HDR / sRGB tone-mapping output configuration.
    pub output: HdrOutputConfig,
}

impl RenderTargetDesc {
    /// Construct a descriptor with default linear HDR + manual exponential tone mapping.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            output: HdrOutputConfig::default(),
        }
    }
}

/// Frame camera uniform payload matching `FrameUniforms` in `psf_star.wgsl` and `psf_glow.wgsl`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameUniforms {
    /// Combined view-projection matrix (`proj * view`).
    pub view_proj: Mat4,
    /// Reciprocal viewport dimensions `(1 / width, 1 / height)`.
    pub viewport_rcp: Vec2,
}

impl FrameUniforms {
    /// Byte size of the uniform block (`80` bytes = `20 x f32`).
    pub const BYTE_SIZE: usize = 80;

    /// Serialize into 80 little-endian bytes for `wgpu::Queue::write_buffer`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTE_SIZE] {
        let mut out = [0_u8; Self::BYTE_SIZE];
        let cols = self.view_proj.to_cols_array();
        for (idx, val) in cols.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        out[64..68].copy_from_slice(&self.viewport_rcp.x.to_le_bytes());
        out[68..72].copy_from_slice(&self.viewport_rcp.y.to_le_bytes());
        out
    }
}

/// Post-process uniform payload matching `PostProcessUniforms` in `post_srgb.wgsl`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PostProcessUniforms {
    /// Linear exposure multiplier.
    pub exposure: f32,
    /// Discriminant matching [`crate::color_space::ToneMappingMode::as_u32`].
    pub tone_map_mode: u32,
    /// `1` to apply IEC 61966-2-1 sRGB encoding, `0` for legacy clamp.
    pub convert_to_srgb: u32,
}

impl PostProcessUniforms {
    /// Byte size of the uniform block (`16` bytes = `4 x 32-bit`).
    pub const BYTE_SIZE: usize = 16;

    /// Construct from [`HdrOutputConfig`].
    #[must_use]
    pub fn from_config(config: &HdrOutputConfig) -> Self {
        let s = config.sanitized();
        Self {
            exposure: s.exposure,
            tone_map_mode: s.tone_mapping.as_u32(),
            convert_to_srgb: u32::from(s.srgb_rendering),
        }
    }

    /// Serialize into 16 little-endian bytes for `wgpu::Queue::write_buffer`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTE_SIZE] {
        let mut out = [0_u8; Self::BYTE_SIZE];
        out[0..4].copy_from_slice(&self.exposure.to_le_bytes());
        out[4..8].copy_from_slice(&self.tone_map_mode.to_le_bytes());
        out[8..12].copy_from_slice(&self.convert_to_srgb.to_le_bytes());
        out
    }
}

/// Owned `wgpu` instance, adapter, logical device, and command queue (`US-S7-01`).
pub struct GpuContext {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl fmt::Debug for GpuContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GpuContext")
            .field("adapter_info", &self.adapter.get_info())
            .finish_non_exhaustive()
    }
}

impl GpuContext {
    /// Request a headless `wgpu` context asynchronously (native + `wasm32`).
    ///
    /// First attempts a standard adapter with `power_preference`, then falls back
    /// to a software fallback adapter (such as Mesa Lavapipe or Microsoft WARP)
    /// when `allow_fallback_adapter` is `true`.
    ///
    /// # Errors
    /// Returns [`GpuError::NoAdapter`] or [`GpuError::DeviceRequest`] if initialization fails.
    pub async fn request_headless_async(
        power_preference: wgpu::PowerPreference,
        allow_fallback_adapter: bool,
    ) -> Result<Self, GpuError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        Self::from_instance_async(instance, None, power_preference, allow_fallback_adapter).await
    }

    /// Request a `wgpu` context compatible with a window `surface` asynchronously.
    ///
    /// # Errors
    /// Returns [`GpuError::NoAdapter`] or [`GpuError::DeviceRequest`] if initialization fails.
    pub async fn request_for_surface_async(
        instance: wgpu::Instance,
        surface: &wgpu::Surface<'_>,
        power_preference: wgpu::PowerPreference,
    ) -> Result<Self, GpuError> {
        Self::from_instance_async(instance, Some(surface), power_preference, true).await
    }

    async fn from_instance_async(
        instance: wgpu::Instance,
        compatible_surface: Option<&wgpu::Surface<'_>>,
        power_preference: wgpu::PowerPreference,
        allow_fallback_adapter: bool,
    ) -> Result<Self, GpuError> {
        let primary = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference,
                compatible_surface,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await;

        let adapter = match primary {
            Ok(adapter) => adapter,
            Err(primary_err) if allow_fallback_adapter => instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface,
                    force_fallback_adapter: true,
                    apply_limit_buckets: false,
                })
                .await
                .map_err(|fallback_err| {
                    GpuError::NoAdapter(format!("primary={primary_err}; fallback={fallback_err}"))
                })?,
            Err(primary_err) => return Err(GpuError::NoAdapter(primary_err.to_string())),
        };

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("alestia-render-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                ..wgpu::DeviceDescriptor::default()
            })
            .await
            .map_err(|err| GpuError::DeviceRequest(err.to_string()))?;

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
        })
    }

    /// Synchronously request a headless `wgpu` context on native platforms.
    ///
    /// # Errors
    /// Returns [`GpuError`] if no hardware or software adapter (Lavapipe/WARP) is available.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn request_headless() -> Result<Self, GpuError> {
        pollster::block_on(Self::request_headless_async(
            wgpu::PowerPreference::HighPerformance,
            true,
        ))
    }

    /// Create a headless `wgpu` context backed by `wgpu`'s `NOOP` backend for CI pipeline tests.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) fn request_noop_for_testing() -> Result<Self, GpuError> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::NOOP;
        desc.backend_options.noop.enable = true;
        let instance = wgpu::Instance::new(desc);
        pollster::block_on(Self::from_instance_async(
            instance,
            None,
            wgpu::PowerPreference::LowPower,
            true,
        ))
    }

    /// Borrow the underlying [`wgpu::Instance`].
    #[must_use]
    pub const fn instance(&self) -> &wgpu::Instance {
        &self.instance
    }

    /// Borrow the selected [`wgpu::Adapter`].
    #[must_use]
    pub const fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    /// Borrow the logical [`wgpu::Device`].
    #[must_use]
    pub const fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// Borrow the submission [`wgpu::Queue`].
    #[must_use]
    pub const fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Return metadata describing the active GPU adapter (name, backend, driver).
    #[must_use]
    pub fn adapter_info(&self) -> wgpu::AdapterInfo {
        self.adapter.get_info()
    }
}

/// Align a byte row stride up to `wgpu::COPY_BYTES_PER_ROW_ALIGNMENT` (`256`).
#[must_use]
pub const fn aligned_bytes_per_row(width: u32, bytes_per_pixel: u32) -> u32 {
    let unaligned = width.saturating_mul(bytes_per_pixel);
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let rem = unaligned % align;
    if rem == 0 {
        unaligned
    } else {
        unaligned.saturating_add(align - rem)
    }
}

/// Offscreen `Rgba16Float` HDR color + `Depth32Float` depth + `Rgba8Unorm` resolved target.
pub struct OffscreenHdrTarget {
    width: u32,
    height: u32,
    hdr_texture: wgpu::Texture,
    hdr_view: wgpu::TextureView,
    depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
    output_texture: wgpu::Texture,
    output_view: wgpu::TextureView,
    readback_buffer: wgpu::Buffer,
    padded_bytes_per_row: u32,
}

impl fmt::Debug for OffscreenHdrTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OffscreenHdrTarget")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("padded_bytes_per_row", &self.padded_bytes_per_row)
            .finish_non_exhaustive()
    }
}

impl OffscreenHdrTarget {
    /// Allocate offscreen `Rgba16Float` HDR, `Depth32Float` depth, and `Rgba8Unorm` output targets.
    ///
    /// # Errors
    /// Returns [`GpuError::InvalidDimensions`] if `width == 0` or `height == 0`.
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Result<Self, GpuError> {
        if width == 0 || height == 0 {
            return Err(GpuError::InvalidDimensions { width, height });
        }

        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };

        let hdr_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("alestia-hdr-color"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_COLOR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let hdr_view = hdr_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("alestia-hdr-depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let output_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("alestia-srgb-output"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OFFSCREEN_OUTPUT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let output_view = output_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let padded_bytes_per_row = aligned_bytes_per_row(width, 4);
        let readback_size = u64::from(padded_bytes_per_row) * u64::from(height);
        let readback_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("alestia-srgb-readback"),
            size: readback_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        Ok(Self {
            width,
            height,
            hdr_texture,
            hdr_view,
            depth_texture,
            depth_view,
            output_texture,
            output_view,
            readback_buffer,
            padded_bytes_per_row,
        })
    }

    /// Target width in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Target height in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Borrow the `Rgba16Float` HDR texture.
    #[must_use]
    pub const fn hdr_texture(&self) -> &wgpu::Texture {
        &self.hdr_texture
    }

    /// Borrow the `Rgba16Float` HDR texture view.
    #[must_use]
    pub const fn hdr_view(&self) -> &wgpu::TextureView {
        &self.hdr_view
    }

    /// Borrow the `Depth32Float` depth texture.
    #[must_use]
    pub const fn depth_texture(&self) -> &wgpu::Texture {
        &self.depth_texture
    }

    /// Borrow the `Depth32Float` depth texture view.
    #[must_use]
    pub const fn depth_view(&self) -> &wgpu::TextureView {
        &self.depth_view
    }

    /// Borrow the post-processed `Rgba8Unorm` output texture view.
    #[must_use]
    pub const fn output_view(&self) -> &wgpu::TextureView {
        &self.output_view
    }

    /// Encode a copy from the resolved `Rgba8Unorm` texture into the staging readback buffer.
    pub fn encode_copy_to_readback(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.output_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_bytes_per_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Synchronously map the readback buffer and strip row padding into tightly packed RGBA8 bytes.
    ///
    /// # Errors
    /// Returns [`GpuError::Readback`] if buffer mapping or device polling fails.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn readback_rgba8(&self, device: &wgpu::Device) -> Result<Vec<u8>, GpuError> {
        let slice = self.readback_buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|err| GpuError::Readback(err.to_string()))?;
        rx.recv()
            .map_err(|err| GpuError::Readback(err.to_string()))?
            .map_err(|err| GpuError::Readback(err.to_string()))?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|err| GpuError::Readback(err.to_string()))?;
        let row_bytes = (self.width as usize) * 4;
        let stride = self.padded_bytes_per_row as usize;
        let mut pixels = Vec::with_capacity(row_bytes * (self.height as usize));
        for row in 0..(self.height as usize) {
            let start = row * stride;
            let end = start + row_bytes;
            pixels.extend_from_slice(&mapped[start..end]);
        }
        drop(mapped);
        self.readback_buffer.unmap();
        Ok(pixels)
    }
}

/// Complete `wgpu` linear-HDR starfield & sRGB post-process renderer (`US-S7-02`..`US-S7-04`).
pub struct StarfieldRenderer {
    psf_star_pipeline: wgpu::RenderPipeline,
    psf_glow_pipeline: wgpu::RenderPipeline,
    post_srgb_pipeline: wgpu::RenderPipeline,
    star_bind_group_layout: wgpu::BindGroupLayout,
    post_bind_group_layout: wgpu::BindGroupLayout,
    frame_uniform_buf: wgpu::Buffer,
    psf_uniform_buf: wgpu::Buffer,
    post_uniform_buf: wgpu::Buffer,
    hdr_sampler: wgpu::Sampler,
}

impl fmt::Debug for StarfieldRenderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StarfieldRenderer").finish_non_exhaustive()
    }
}

impl StarfieldRenderer {
    /// Compile WGSL shaders (`psf_star.wgsl`, `psf_glow.wgsl`, `post_srgb.wgsl`) and create
    /// all `wgpu` pipelines for linear `Rgba16Float` HDR rendering and `output_format` presentation.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "sequential wgpu bind-group and render-pipeline descriptor construction"
    )]
    pub fn new(device: &wgpu::Device, output_format: wgpu::TextureFormat) -> Self {
        let star_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("alestia-psf-star-bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        let post_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("alestia-post-srgb-bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        let star_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("alestia-psf-star-layout"),
            bind_group_layouts: &[Some(&star_bind_group_layout)],
            immediate_size: 0,
        });
        let post_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("alestia-post-srgb-layout"),
            bind_group_layouts: &[Some(&post_bind_group_layout)],
            immediate_size: 0,
        });

        let psf_star_pipeline =
            Self::create_psf_pipeline(device, &star_pipeline_layout, "psf-star", PSF_STAR_WGSL);
        let psf_glow_pipeline =
            Self::create_psf_pipeline(device, &star_pipeline_layout, "psf-glow", PSF_GLOW_WGSL);

        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("alestia-post-srgb-shader"),
            source: wgpu::ShaderSource::Wgsl(POST_SRGB_WGSL.into()),
        });
        let post_srgb_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("alestia-post-srgb-pipeline"),
            layout: Some(&post_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &post_shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &post_shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: output_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let frame_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("alestia-frame-uniforms"),
            size: FrameUniforms::BYTE_SIZE as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let psf_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("alestia-psf-uniforms"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let post_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("alestia-post-uniforms"),
            size: PostProcessUniforms::BYTE_SIZE as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let hdr_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("alestia-hdr-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });

        Self {
            psf_star_pipeline,
            psf_glow_pipeline,
            post_srgb_pipeline,
            star_bind_group_layout,
            post_bind_group_layout,
            frame_uniform_buf,
            psf_uniform_buf,
            post_uniform_buf,
            hdr_sampler,
        }
    }

    fn create_psf_pipeline(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        label: &str,
        source: &str,
    ) -> wgpu::RenderPipeline {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 12,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 16,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 28,
                shader_location: 3,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 32,
                shader_location: 4,
            },
        ];
        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: PsfStarInstance::BYTE_STRIDE as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &attrs,
        };
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };

        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(instance_layout)],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_COLOR_FORMAT,
                    blend: Some(additive),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// Encode the depth-partitioned HDR starfield passes and the final sRGB post-process pass.
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "GPU draw encoding passes all explicit render targets, plan, and star batches; dimensions/counts fit f32/u32"
    )]
    pub fn encode_frame(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &OffscreenHdrTarget,
        view_matrix: Mat4,
        plan: &FrameRenderPlan,
        batch: &PsfStarBatch,
        psf_params: &PsfFrameParams,
        output_cfg: &HdrOutputConfig,
    ) {
        queue.write_buffer(&self.psf_uniform_buf, 0, &psf_params.to_uniform_bytes());
        let post_uniforms = PostProcessUniforms::from_config(output_cfg);
        queue.write_buffer(&self.post_uniform_buf, 0, &post_uniforms.to_bytes());

        let star_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("alestia-psf-star-bg"),
            layout: &self.star_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.frame_uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.psf_uniform_buf.as_entire_binding(),
                },
            ],
        });

        let point_buf = Self::upload_instances(device, queue, "psf-points", &batch.point_stars);
        let mut all_glows = batch.glow_stars.clone();
        all_glows.extend_from_slice(&batch.large_glow_stars);
        let glow_buf = Self::upload_instances(device, queue, "psf-glows", &all_glows);

        let viewport_rcp = Vec2::new(
            1.0 / (target.width() as f32).max(1.0),
            1.0 / (target.height() as f32).max(1.0),
        );

        let fallback_proj = crate::queue::perspective_wgpu(
            45.0_f32.to_radians(),
            (target.width() as f32) / (target.height() as f32).max(1.0),
            0.1,
            1.0e6,
        );

        // Execute back-to-front depth intervals (at least one background pass for stars).
        let pass_count = plan.len().max(1);
        for pass_idx in 0..pass_count {
            let (proj, clear_color) = plan
                .passes()
                .get(pass_idx)
                .map_or((fallback_proj, true), |p| (p.projection, p.clear_color));
            let frame_uniforms = FrameUniforms {
                view_proj: proj * view_matrix,
                viewport_rcp,
            };
            queue.write_buffer(&self.frame_uniform_buf, 0, &frame_uniforms.to_bytes());

            let color_load = if clear_color {
                wgpu::LoadOp::Clear(wgpu::Color::BLACK)
            } else {
                wgpu::LoadOp::Load
            };

            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("alestia-hdr-interval-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target.hdr_view(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: color_load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: target.depth_view(),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // Draw background stars on the farthest interval pass (`pass_idx == 0`).
            if pass_idx == 0 {
                if let Some((ref buf, count)) = point_buf {
                    pass.set_pipeline(&self.psf_star_pipeline);
                    pass.set_bind_group(0, &star_bg, &[]);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..4, 0..(count as u32));
                }
                if let Some((ref buf, count)) = glow_buf {
                    pass.set_pipeline(&self.psf_glow_pipeline);
                    pass.set_bind_group(0, &star_bg, &[]);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..4, 0..(count as u32));
                }
            }
        }

        // Final linear HDR -> tone-mapping -> sRGB post-process pass.
        let post_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("alestia-post-srgb-bg"),
            layout: &self.post_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(target.hdr_view()),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.hdr_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.post_uniform_buf.as_entire_binding(),
                },
            ],
        });

        let mut post_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("alestia-post-srgb-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.output_view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        post_pass.set_pipeline(&self.post_srgb_pipeline);
        post_pass.set_bind_group(0, &post_bg, &[]);
        post_pass.draw(0..3, 0..1);
    }

    fn upload_instances(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        instances: &[PsfStarInstance],
    ) -> Option<(wgpu::Buffer, usize)> {
        if instances.is_empty() {
            return None;
        }
        let bytes = PsfStarBatch::pack_instances(instances);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, &bytes);
        Some((buffer, instances.len()))
    }
}

/// Compiled `wgpu::RenderPipeline` bundle for planetary surfaces, rings, atmospheres,
/// CMOD/3DS meshes, comet tails, and tidal distortion plumes (`FR-034`..`FR-036`).
pub struct SolarSystemPipelines {
    /// Opaque `LodSphereMesh` planet pipeline (`planet.wgsl`).
    pub planet: wgpu::RenderPipeline,
    /// Alpha-blended planetary ring pipeline (`ring.wgsl`).
    pub ring: wgpu::RenderPipeline,
    /// Additive/alpha Rayleigh-Mie atmosphere limb pipeline (`atmosphere.wgsl`).
    pub atmosphere: wgpu::RenderPipeline,
    /// CMOD/3DS spacecraft & asteroid mesh pipeline (`cmod.wgsl`).
    pub cmod: wgpu::RenderPipeline,
    /// Additive parabolic comet tail pipeline (`comet.wgsl`).
    pub comet: wgpu::RenderPipeline,
    /// Additive tidal distortion / Roche-lobe pipeline (`tidal.wgsl`).
    pub tidal: wgpu::RenderPipeline,
}

impl fmt::Debug for SolarSystemPipelines {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SolarSystemPipelines")
            .finish_non_exhaustive()
    }
}

impl SolarSystemPipelines {
    /// Compile all 6 Sprint 8 WGSL shaders into linear `Rgba16Float` HDR render pipelines.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "sequential wgpu pipeline creation for all solar-system shaders"
    )]
    pub fn new(device: &wgpu::Device) -> Self {
        let planet = Self::build_pipeline(
            device,
            "alestia-planet-pipeline",
            PLANET_WGSL,
            PlanetVertex::BYTE_STRIDE as u64,
            &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 12,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 24,
                    shader_location: 2,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 40,
                    shader_location: 3,
                },
            ],
            wgpu::BlendState::REPLACE,
            true,
            Some(wgpu::Face::Back),
        );

        let ring = Self::build_pipeline(
            device,
            "alestia-ring-pipeline",
            RING_WGSL,
            RingVertex::BYTE_STRIDE as u64,
            &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 12,
                    shader_location: 1,
                },
            ],
            wgpu::BlendState::ALPHA_BLENDING,
            false,
            None,
        );

        let atmosphere = Self::build_pipeline(
            device,
            "alestia-atmosphere-pipeline",
            ATMOSPHERE_WGSL,
            12,
            &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            }],
            wgpu::BlendState::ALPHA_BLENDING,
            false,
            Some(wgpu::Face::Front),
        );

        let cmod = Self::build_pipeline(
            device,
            "alestia-cmod-pipeline",
            CMOD_WGSL,
            CmodGpuVertex::BYTE_STRIDE as u64,
            &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 12,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 24,
                    shader_location: 2,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 32,
                    shader_location: 3,
                },
            ],
            wgpu::BlendState::ALPHA_BLENDING,
            true,
            Some(wgpu::Face::Back),
        );

        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };

        let comet = Self::build_pipeline(
            device,
            "alestia-comet-pipeline",
            COMET_WGSL,
            CometTailVertex::BYTE_STRIDE as u64,
            &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 12,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 24,
                    shader_location: 2,
                },
            ],
            additive,
            false,
            None,
        );

        let tidal = Self::build_pipeline(
            device,
            "alestia-tidal-pipeline",
            TIDAL_WGSL,
            TidalVertex::BYTE_STRIDE as u64,
            &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 12,
                    shader_location: 1,
                },
            ],
            additive,
            false,
            None,
        );

        Self {
            planet,
            ring,
            atmosphere,
            cmod,
            comet,
            tidal,
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared pipeline builder parameterizes shader, vertex layout, blend, depth write, and culling"
    )]
    fn build_pipeline(
        device: &wgpu::Device,
        label: &str,
        source: &str,
        stride: u64,
        attributes: &[wgpu::VertexAttribute],
        blend: wgpu::BlendState,
        depth_write: bool,
        cull_mode: Option<wgpu::Face>,
    ) -> wgpu::RenderPipeline {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let layout = wgpu::VertexBufferLayout {
            array_stride: stride,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes,
        };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(layout)],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(depth_write),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_COLOR_FORMAT,
                    blend: Some(blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

/// Compiled `wgpu::RenderPipeline` bundle for Sprint 9 DSOs, astronomical guides,
/// planetarium `WarpMesh`, and 2D HUD text/overlays (`FR-032`, `FR-037`, `FR-038`).
pub struct DeepSkyAndOverlayPipelines {
    /// Instanced galaxy sprite-blob pipeline (`galaxy.wgsl`).
    pub galaxy: wgpu::RenderPipeline,
    /// Instanced King-profile globular cluster pipeline (`globular.wgsl`).
    pub globular: wgpu::RenderPipeline,
    /// 3D line-list pipeline for sky grids, asterisms, boundaries, and marks (`guide_line.wgsl`).
    pub guide_line: wgpu::RenderPipeline,
    /// Paul Bourke `.map` `WarpMesh` post-process pipeline (`post_warpmesh.wgsl`).
    pub warpmesh: wgpu::RenderPipeline,
    /// 2D R8 glyph-atlas text pipeline (`text.wgsl`).
    pub text: wgpu::RenderPipeline,
    /// 2D crosshair, selection pointer, and image overlay pipeline (`overlay_ui.wgsl`).
    pub overlay_ui: wgpu::RenderPipeline,
}

impl fmt::Debug for DeepSkyAndOverlayPipelines {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeepSkyAndOverlayPipelines")
            .finish_non_exhaustive()
    }
}

impl DeepSkyAndOverlayPipelines {
    /// Compile all 6 Sprint 9 WGSL shaders into `wgpu` pipelines targeting linear HDR (`Rgba16Float`)
    /// for 3D DSOs/guides and `output_format` for `WarpMesh` & 2D HUD overlays.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "sequential wgpu pipeline creation for DSO, guide, warpmesh, and overlay shaders"
    )]
    pub fn new(device: &wgpu::Device, output_format: wgpu::TextureFormat) -> Self {
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };

        let dso_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 12,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 16,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 20,
                shader_location: 3,
            },
        ];

        let galaxy = Self::build_pipeline(
            device,
            "alestia-galaxy-pipeline",
            GALAXY_WGSL,
            GalaxyBlobInstance::BYTE_STRIDE as u64,
            wgpu::VertexStepMode::Instance,
            &dso_attrs,
            wgpu::PrimitiveTopology::TriangleStrip,
            HDR_COLOR_FORMAT,
            Some(DEPTH_FORMAT),
            additive,
        );
        let globular = Self::build_pipeline(
            device,
            "alestia-globular-pipeline",
            GLOBULAR_WGSL,
            GlobularStarInstance::BYTE_STRIDE as u64,
            wgpu::VertexStepMode::Instance,
            &dso_attrs,
            wgpu::PrimitiveTopology::TriangleStrip,
            HDR_COLOR_FORMAT,
            Some(DEPTH_FORMAT),
            additive,
        );

        let guide_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 12,
                shader_location: 1,
            },
        ];
        let guide_line = Self::build_pipeline(
            device,
            "alestia-guide-line-pipeline",
            GUIDE_LINE_WGSL,
            GuideVertex::BYTE_STRIDE as u64,
            wgpu::VertexStepMode::Vertex,
            &guide_attrs,
            wgpu::PrimitiveTopology::LineList,
            HDR_COLOR_FORMAT,
            Some(DEPTH_FORMAT),
            wgpu::BlendState::ALPHA_BLENDING,
        );

        let warp_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 8,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 16,
                shader_location: 2,
            },
        ];
        let warpmesh = Self::build_pipeline(
            device,
            "alestia-warpmesh-pipeline",
            POST_WARPMESH_WGSL,
            WarpMeshVertex::BYTE_STRIDE as u64,
            wgpu::VertexStepMode::Vertex,
            &warp_attrs,
            wgpu::PrimitiveTopology::TriangleList,
            output_format,
            None,
            wgpu::BlendState::REPLACE,
        );

        let overlay_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 8,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 16,
                shader_location: 2,
            },
        ];
        let text = Self::build_pipeline(
            device,
            "alestia-text-pipeline",
            TEXT_WGSL,
            OverlayQuadVertex::BYTE_STRIDE as u64,
            wgpu::VertexStepMode::Vertex,
            &overlay_attrs,
            wgpu::PrimitiveTopology::TriangleList,
            output_format,
            None,
            wgpu::BlendState::ALPHA_BLENDING,
        );
        let overlay_ui = Self::build_pipeline(
            device,
            "alestia-overlay-ui-pipeline",
            OVERLAY_UI_WGSL,
            OverlayQuadVertex::BYTE_STRIDE as u64,
            wgpu::VertexStepMode::Vertex,
            &overlay_attrs,
            wgpu::PrimitiveTopology::TriangleList,
            output_format,
            None,
            wgpu::BlendState::ALPHA_BLENDING,
        );

        Self {
            galaxy,
            globular,
            guide_line,
            warpmesh,
            text,
            overlay_ui,
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared builder parameterizes shader, vertex/instance layout, topology, target format, depth, and blend"
    )]
    fn build_pipeline(
        device: &wgpu::Device,
        label: &str,
        source: &str,
        stride: u64,
        step_mode: wgpu::VertexStepMode,
        attributes: &[wgpu::VertexAttribute],
        topology: wgpu::PrimitiveTopology,
        target_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
        blend: wgpu::BlendState,
    ) -> wgpu::RenderPipeline {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let layout = wgpu::VertexBufferLayout {
            array_stride: stride,
            step_mode,
            attributes,
        };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(layout)],
            },
            primitive: wgpu::PrimitiveState {
                topology,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: depth_format.map(|format| wgpu::DepthStencilState {
                format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

/// Deterministic pure-Rust software starfield renderer matching `psf_star.wgsl`,
/// `psf_glow.wgsl`, and `post_srgb.wgsl` pixel-for-pixel for headless regression testing.
#[derive(Clone, Debug)]
pub struct SoftwareStarfieldRenderer {
    width: u32,
    height: u32,
    hdr_buffer: Vec<Vec4>,
}

impl SoftwareStarfieldRenderer {
    /// Allocate a software linear HDR framebuffer of `width x height` pixels.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        let len = (width as usize).saturating_mul(height as usize);
        Self {
            width,
            height,
            hdr_buffer: vec![Vec4::new(0.0, 0.0, 0.0, 1.0); len],
        }
    }

    /// Clear the linear HDR framebuffer to black `(0, 0, 0, 1)`.
    pub fn clear(&mut self) {
        self.hdr_buffer.fill(Vec4::new(0.0, 0.0, 0.0, 1.0));
    }

    /// Borrow the raw linear HDR pixel buffer (row-major, top-to-bottom).
    #[must_use]
    pub fn hdr_pixels(&self) -> &[Vec4] {
        &self.hdr_buffer
    }

    /// Rasterize a [`PsfStarBatch`] additively into the linear HDR buffer and return
    /// post-processed `Rgba8Unorm` pixels using `output_cfg`.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "pixel coordinate bounds are explicitly clamped into [0, width/height)"
    )]
    pub fn render_to_rgba8(
        &mut self,
        view_proj: Mat4,
        batch: &PsfStarBatch,
        params: &PsfFrameParams,
        output_cfg: &HdrOutputConfig,
    ) -> Vec<u8> {
        self.clear();
        let w = self.width as f32;
        let h = self.height as f32;

        // 1. Point (cone) pass — additive linear RGB.
        let cone_radius_px = params.point_radius * params.point_scale;
        for star in &batch.point_stars {
            let Some((cx, cy)) = project_to_pixel(view_proj, star.position, w, h) else {
                continue;
            };
            let x0 = (cx - cone_radius_px).floor().max(0.0) as u32;
            let x1 = (cx + cone_radius_px).ceil().min(w - 1.0) as u32;
            let y0 = (cy - cone_radius_px).floor().max(0.0) as u32;
            let y1 = (cy + cone_radius_px).ceil().min(h - 1.0) as u32;
            for py in y0..=y1 {
                for px in x0..=x1 {
                    let dx = (px as f32 + 0.5) - cx;
                    let dy = (py as f32 + 0.5) - cy;
                    let dist = dx.hypot(dy);
                    let rgb = psf_point_eval(
                        dist,
                        params.point_radius,
                        params.point_scale,
                        star.peak_radiance,
                        star.color,
                    );
                    let idx = (py as usize) * (self.width as usize) + (px as usize);
                    self.hdr_buffer[idx] += Vec4::new(rgb.x, rgb.y, rgb.z, 0.0);
                }
            }
        }

        // 2. Glow (Spencer 1995 eye-PSF) pass — additive linear RGB.
        for star in batch.glow_stars.iter().chain(batch.large_glow_stars.iter()) {
            let Some((cx, cy)) = project_to_pixel(view_proj, star.position, w, h) else {
                continue;
            };
            let r_eff = psf_glow_effective_radius(
                star.peak_radiance,
                star.alpha,
                params.psf_a,
                params.psf_b,
                params.min_vis_rad,
            );
            let r_phys = r_eff * params.point_scale;
            if r_phys <= 0.0 {
                continue;
            }
            let x0 = (cx - r_phys).floor().max(0.0) as u32;
            let x1 = (cx + r_phys).ceil().min(w - 1.0) as u32;
            let y0 = (cy - r_phys).floor().max(0.0) as u32;
            let y1 = (cy + r_phys).ceil().min(h - 1.0) as u32;
            for py in y0..=y1 {
                for px in x0..=x1 {
                    let dx = (px as f32 + 0.5) - cx;
                    let dy = (py as f32 + 0.5) - cy;
                    let unscaled_px = dx.hypot(dy) / params.point_scale;
                    let rgb = psf_glow_eval(
                        unscaled_px,
                        star.peak_radiance,
                        star.alpha,
                        star.limb_radius,
                        params.psf_a,
                        params.psf_b,
                        params.min_vis_rad,
                        star.color,
                    );
                    let idx = (py as usize) * (self.width as usize) + (px as usize);
                    self.hdr_buffer[idx] += Vec4::new(rgb.x, rgb.y, rgb.z, 0.0);
                }
            }
        }

        // 3. Linear HDR -> tone-mapping -> sRGB post-process.
        let mut out = Vec::with_capacity(self.hdr_buffer.len() * 4);
        for &hdr in &self.hdr_buffer {
            out.extend_from_slice(&post_process_pixel(hdr, output_cfg));
        }
        out
    }
}

fn project_to_pixel(
    view_proj: Mat4,
    world_pos: Vec3,
    width: f32,
    height: f32,
) -> Option<(f32, f32)> {
    let clip = view_proj * Vec4::new(world_pos.x, world_pos.y, world_pos.z, 1.0);
    if clip.w <= 0.0 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    if !(0.0..=1.0).contains(&ndc.z) {
        return None;
    }
    let px = (ndc.x * 0.5 + 0.5) * width;
    let py = (0.5 - ndc.y * 0.5) * height;
    Some((px, py))
}

#[cfg(test)]
mod tests {
    use alestia_engine::{RenderListEntry, RenderableType};

    use crate::color_space::ToneMappingMode;
    use crate::psf::{PsfConfig, spectral_class_linear_color};
    use crate::queue::{CameraProjection, perspective_wgpu};

    use super::*;

    #[test]
    fn aligned_bytes_per_row_rounds_up_to_256_byte_boundary() {
        assert_eq!(aligned_bytes_per_row(64, 4), 256);
        assert_eq!(aligned_bytes_per_row(65, 4), 512);
        assert_eq!(aligned_bytes_per_row(128, 4), 512);
    }

    #[test]
    fn wgpu_noop_backend_builds_hdr_targets_pipelines_and_encodes_multi_interval_frame()
    -> Result<(), GpuError> {
        let gpu = GpuContext::request_noop_for_testing()?;
        let target = OffscreenHdrTarget::new(gpu.device(), 64, 64)?;
        let renderer = StarfieldRenderer::new(gpu.device(), OFFSCREEN_OUTPUT_FORMAT);

        let psf_cfg = PsfConfig::default();
        let params = PsfFrameParams::from_config(&psf_cfg, 1.0);
        let mut batch = PsfStarBatch::default();
        batch.push_star(Vec3::new(0.0, 0.0, -50.0), Vec3::ONE, 2.5, 0.0, &params);
        batch.push_star(
            Vec3::new(5.0, 3.0, -80.0),
            spectral_class_linear_color(alestia_engine::SpectralClass::K),
            0.25,
            0.0,
            &params,
        );

        let entries = [
            RenderListEntry::from_distances(RenderableType::Body, 10.0, 20.0, 50.0),
            RenderListEntry::from_distances(RenderableType::Body, 1000.0, 2000.0, 50.0),
        ];
        let plan = FrameRenderPlan::build(
            &entries,
            &CameraProjection {
                fovy_rad: 45.0_f32.to_radians(),
                aspect: 1.0,
                min_near_z: None,
                max_far_z: None,
            },
        );
        assert!(plan.len() >= 2);

        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("test-starfield-encoder"),
            });
        renderer.encode_frame(
            gpu.device(),
            gpu.queue(),
            &mut encoder,
            &target,
            Mat4::IDENTITY,
            &plan,
            &batch,
            &params,
            &HdrOutputConfig::default(),
        );
        target.encode_copy_to_readback(&mut encoder);
        gpu.queue().submit(std::iter::once(encoder.finish()));

        let pixels = target.readback_rgba8(gpu.device())?;
        assert_eq!(pixels.len(), 64 * 64 * 4);
        assert!(OffscreenHdrTarget::new(gpu.device(), 0, 64).is_err());

        // Verify all 6 Sprint 8 solar-system pipelines and 6 Sprint 9 DSO/overlay pipelines compile.
        let solar = SolarSystemPipelines::new(gpu.device());
        let dso_overlay = DeepSkyAndOverlayPipelines::new(gpu.device(), OFFSCREEN_OUTPUT_FORMAT);
        let _ = format!("{solar:?} {dso_overlay:?}");
        Ok(())
    }

    #[test]
    fn software_starfield_renders_psf_bloom_and_responds_to_exposure() {
        let mut sw = SoftwareStarfieldRenderer::new(64, 64);
        let proj = perspective_wgpu(45.0_f32.to_radians(), 1.0, 0.1, 1000.0);

        let psf_cfg = PsfConfig::default();
        let params = PsfFrameParams::from_config(&psf_cfg, 1.0);
        let mut batch = PsfStarBatch::default();
        // Centered bright star (Vega-like) + dimmer off-center orange star.
        batch.push_star(Vec3::new(0.0, 0.0, -50.0), Vec3::ONE, 2.0, 0.0, &params);
        batch.push_star(
            Vec3::new(8.0, 0.0, -50.0),
            Vec3::new(1.0, 0.7, 0.4),
            0.05,
            0.0,
            &params,
        );

        let low_exp = HdrOutputConfig {
            srgb_rendering: true,
            tone_mapping: ToneMappingMode::Manual,
            exposure: 0.25,
            scene_aa_samples: 1,
            present_aa_samples: 1,
        };
        let high_exp = HdrOutputConfig {
            exposure: 4.0,
            ..low_exp
        };

        let img_low = sw.render_to_rgba8(proj, &batch, &params, &low_exp);
        let img_high = sw.render_to_rgba8(proj, &batch, &params, &high_exp);
        assert_eq!(img_low.len(), 64 * 64 * 4);
        assert_eq!(img_high.len(), 64 * 64 * 4);

        // Center pixel (32, 32) is brightly lit and increases monotonically with exposure.
        let center_idx = (32 * 64 + 32) * 4;
        assert!(img_low[center_idx] > 100);
        assert!(img_high[center_idx] >= img_low[center_idx]);

        // Halo pixel 3 pixels from center receives non-zero Spencer PSF glow and brightens with exposure.
        let halo_idx = (32 * 64 + 35) * 4;
        assert!(img_high[halo_idx] > img_low[halo_idx]);

        // Corner pixel (0, 0) remains dark space.
        assert_eq!(img_low[0], 0);
        assert_eq!(img_low[1], 0);
        assert_eq!(img_low[2], 0);
        assert_eq!(img_low[3], 255);
    }
}

//! GPU zoom transform: crop rect + bilinear scale as a wgpu render pass.
//!
//! M0 path: CPU BGRA frame → upload buffer → source texture → render pass
//! (fullscreen triangle sampling the normalized crop rect) → output texture
//! → readback buffer → CPU BGRA frame. The zero-copy GPU→encoder path is the
//! M1 optimization target (plan §3.2 rule 1); this version proves the
//! transform while keeping interop risk low.

use anyhow::{Context, Result};
use kelios_capture::CursorKind;
use kelios_focus::CropRect;

/// WGSL shader: fullscreen triangle over a normalized crop rect.
const SHADER: &str = r#"
struct Crop {
    offset: vec2<f32>,
    size: vec2<f32>,
};
@group(0) @binding(0) var<uniform> crop: Crop;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VsOut {
    var p = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(p[vi], 0.0, 1.0);
    out.uv = (p[vi] + vec2<f32>(1.0, 1.0)) * 0.5;
    return out;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    // Framebuffer row 0 is the top of the output; source v=0 is the top of
    // the screen (WGC frames are top-down). Flip v so the video is upright.
    let u = crop.offset.x + in.uv.x * crop.size.x;
    let v = crop.offset.y + (1.0 - in.uv.y) * crop.size.y;
    return textureSample(tex, samp, vec2<f32>(u, v));
}
"#;

/// GPU transformer for a fixed source size (the video output size).
pub struct WgpuTransformer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    source_tex: wgpu::Texture,
    out_tex: wgpu::Texture,
    upload_buf: wgpu::Buffer,
    readback_buf: wgpu::Buffer,
    uniform_buf: wgpu::Buffer,
    width: u32,
    height: u32,
    /// Row stride in the upload/readback buffers (256-byte aligned).
    pitch: u32,
}

impl WgpuTransformer {
    pub fn new(width: u32, height: u32) -> Result<Self> {
        pollster::block_on(Self::new_async(width, height))
    }

    async fn new_async(width: u32, height: u32) -> Result<Self> {
        #[cfg(target_os = "windows")]
        let backends = wgpu::Backends::DX12;
        #[cfg(target_os = "macos")]
        let backends = wgpu::Backends::METAL;
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .context("no suitable GPU adapter for the zoom transform")?;
        let info = adapter.get_info();
        tracing::info!("transform adapter: {} ({:?})", info.name, info.backend);

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("kelios-transform"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
            })
            .await
            .context("failed to create transform device")?;

        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kelios-zoom-shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kelios-bind-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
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
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("kelios-pipeline-layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("kelios-zoom-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let source_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kelios-source"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage,
            view_formats: &[],
        });
        let out_usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let out_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kelios-out"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: out_usage,
            view_formats: &[],
        });

        let pitch = align256(width * 4);
        let upload_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kelios-upload"),
            size: (pitch * height) as u64,
            usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kelios-readback"),
            size: (pitch * height) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kelios-crop-uniform"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let view = source_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("kelios-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("kelios-bind-group"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        });

        Ok(Self {
            device,
            queue,
            pipeline,
            bind_group,
            source_tex,
            out_tex,
            upload_buf,
            readback_buf,
            uniform_buf,
            width,
            height,
            pitch,
        })
    }

    pub fn output_size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Renders `bgra` (full source frame) through the crop rect and returns
    /// the transformed frame as contiguous BGRA bytes.
    pub fn process(&mut self, bgra: &[u8], crop: CropRect) -> Result<Vec<u8>> {
        let w = self.width;
        let h = self.height;
        let expected = (w * h * 4) as usize;
        if bgra.len() != expected {
            anyhow::bail!(
                "transform input size mismatch: {} != {expected}",
                bgra.len()
            );
        }

        // 1. Upload source frame (rows padded to the aligned pitch).
        // wgpu requires an explicit map before get_mapped_range_mut.
        {
            let (wtx, wrx) = std::sync::mpsc::channel::<Result<(), wgpu::BufferAsyncError>>();
            self.upload_buf
                .slice(..)
                .map_async(wgpu::MapMode::Write, move |result| {
                    let _ = wtx.send(result);
                });
            let _ = self.device.poll(wgpu::PollType::Wait);
            wrx.recv()
                .map_err(|e| anyhow::anyhow!("upload map signal lost: {e}"))?
                .map_err(|e| anyhow::anyhow!("upload map failed: {e}"))?;

            let mut slice = self.upload_buf.slice(..).get_mapped_range_mut();
            let src = slice.as_mut();
            for row in 0..h as usize {
                let from = row * w as usize * 4;
                let to = row * self.pitch as usize;
                src[to..to + w as usize * 4].copy_from_slice(&bgra[from..from + w as usize * 4]);
            }
            drop(slice);
            self.upload_buf.unmap();
        }
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kelios-frame"),
            });
        encoder.copy_buffer_to_texture(
            wgpu::TexelCopyBufferInfo {
                buffer: &self.upload_buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.pitch),
                    rows_per_image: None,
                },
            },
            wgpu::TexelCopyTextureInfo {
                texture: &self.source_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );

        // 2. Crop uniform (normalized).
        let mut uniform = [0u8; 16];
        uniform[0..4].copy_from_slice(&(crop.x / w as f32).to_le_bytes());
        uniform[4..8].copy_from_slice(&(crop.y / h as f32).to_le_bytes());
        uniform[8..12].copy_from_slice(&(crop.w / w as f32).to_le_bytes());
        uniform[12..16].copy_from_slice(&(crop.h / h as f32).to_le_bytes());
        self.queue.write_buffer(&self.uniform_buf, 0, &uniform);

        // 3. Render pass.
        {
            let view = self
                .out_tex
                .create_view(&wgpu::TextureViewDescriptor::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("kelios-zoom-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        // 4. Readback.
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.out_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback_buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.pitch),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);

        // 5. Map readback and strip row padding.
        let (tx, rx) = std::sync::mpsc::channel::<Result<(), wgpu::BufferAsyncError>>();
        self.readback_buf
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        let _ = self.device.poll(wgpu::PollType::Wait);
        rx.recv()
            .map_err(|e| anyhow::anyhow!("readback map signal lost: {e}"))?
            .map_err(|e| anyhow::anyhow!("readback map failed: {e}"))?;
        let padded = self.readback_buf.slice(..).get_mapped_range();
        let mut out = Vec::with_capacity(expected);
        for row in 0..h as usize {
            let start = row * self.pitch as usize;
            out.extend_from_slice(&padded[start..start + w as usize * 4]);
        }
        drop(padded);
        self.readback_buf.unmap();
        Ok(out)
    }
}

fn align256(v: u32) -> u32 {
    v.div_ceil(256) * 256
}

/// Arrow cursor outline in local units, tip (hotspot) at the origin.
///
/// Drawn ~15% larger than the native arrow (see `CURSOR_COVER`) for the
/// chunky reference-video look. Capture disables the OS cursor
/// (`SetIsCursorCaptureEnabled(false)`), so this overlay is the only
/// cursor in the recording.
mod cursor;
pub use cursor::{RIPPLE_DURATION_MS, overlay_cursor, overlay_pip, overlay_ripple};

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
const ARROW_POLY: [(f32, f32); 7] = [
    (0.0, 0.0),
    (0.0, 26.0),
    (6.5, 20.0),
    (10.0, 27.5),
    (13.0, 26.0),
    (9.5, 18.5),
    (16.0, 18.5),
];

/// Pointing-hand outline (link hover), fingertip hotspot at the origin.
const HAND_POLY: [(f32, f32); 15] = [
    (0.0, 0.0),
    (4.0, 0.0),
    (4.0, 10.0),
    (6.0, 12.0),
    (6.0, 21.0),
    (4.0, 24.0),
    (-4.0, 24.0),
    (-6.0, 21.0),
    (-6.0, 20.0),
    (-9.0, 18.0),
    (-9.0, 15.0),
    (-6.0, 13.0),
    (-5.0, 11.0),
    (-4.0, 10.0),
    (0.0, 10.0),
];

/// Text-caret outline (typing), hotspot at its center.
const IBEAM_POLY: [(f32, f32); 12] = [
    (-5.0, -12.0),
    (5.0, -12.0),
    (5.0, -9.0),
    (1.2, -9.0),
    (1.2, 9.0),
    (5.0, 9.0),
    (5.0, 12.0),
    (-5.0, 12.0),
    (-5.0, 9.0),
    (-1.2, 9.0),
    (-1.2, -9.0),
    (-5.0, -9.0),
];

/// Longest cursor outline (the hand); sizes the scratch buffer below.
const CURSOR_MAX_POINTS: usize = 15;

/// Oversize factor so the overlay hides the baked-in captured cursor.
const CURSOR_COVER: f32 = 1.15;

/// Composites a crisp cursor onto a contiguous BGRA `frame`.
///
/// `x`/`y` is the hotspot position in output pixels; `zoom_scale` scales
/// the cursor so it stays sharp and readable while zoomed (the reference
/// behavior: the cursor grows with the zoom instead of blurring with the
/// upscaled pixels). `pixel_scale` preserves the native apparent size on
/// Retina captures. `Hidden` draws nothing. Fully clipped — drawing
/// off-screen is a no-op. Out-of-bounds positions are ignored.
pub fn overlay_cursor(
    frame: &mut [u8],
    width: u32,
    height: u32,
    x: f32,
    y: f32,
    zoom_scale: f32,
    pixel_scale: f32,
    kind: CursorKind,
) {
    if kind == CursorKind::Hidden {
        return;
    }
    let expected = (width * height * 4) as usize;
    if frame.len() != expected || width == 0 || height == 0 {
        return;
    }
    let s = zoom_scale.clamp(1.0, 4.0) * pixel_scale.clamp(1.0, 4.0) * CURSOR_COVER;
    let stroke = 1.5 + 0.75 * s; // outline width, output px
    let (shx, shy) = (2.0 * s, 2.5 * s); // drop-shadow offset, output px
    let margin = stroke + shx.max(shy) + 1.0;

    // Scaled polygon in output pixels, hotspot at (x, y).
    let mut buf = [(0.0f32, 0.0f32); CURSOR_MAX_POINTS];
    let n = match kind {
        CursorKind::Arrow => scale_poly(&ARROW_POLY, &mut buf, x, y, s),
        CursorKind::Hand => scale_poly(&HAND_POLY, &mut buf, x, y, s),
        CursorKind::IBeam => scale_poly(&IBEAM_POLY, &mut buf, x, y, s),
        CursorKind::Hidden => return,
    };
    let poly = &buf[..n];
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &(px, py) in poly {
        min_x = min_x.min(px);
        min_y = min_y.min(py);
        max_x = max_x.max(px);
        max_y = max_y.max(py);
    }
    let x0 = ((min_x - margin).floor() as i32).max(0) as u32;
    let y0 = ((min_y - margin).floor() as i32).max(0) as u32;
    let x1 = ((max_x + margin).ceil() as i32).min(width as i32).max(0) as u32;
    let y1 = ((max_y + margin).ceil() as i32).min(height as i32).max(0) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    for py in y0..y1 {
        for px in x0..x1 {
            let cx = px as f32 + 0.5;
            let cy = py as f32 + 0.5;
            let inside = point_in_poly(cx, cy, &poly);
            let edge = dist_to_poly(cx, cy, &poly);
            let idx = ((py * width + px) * 4) as usize;
            if inside {
                // White fill.
                frame[idx] = 255;
                frame[idx + 1] = 255;
                frame[idx + 2] = 255;
                frame[idx + 3] = 255;
            } else if edge <= stroke {
                // Near-black outline.
                frame[idx] = 12;
                frame[idx + 1] = 12;
                frame[idx + 2] = 12;
                frame[idx + 3] = 255;
            } else {
                // Soft drop shadow behind the cursor body.
                let sx = cx - shx;
                let sy = cy - shy;
                if point_in_poly(sx, sy, &poly) || dist_to_poly(sx, sy, &poly) <= 1.0 {
                    blend_pixel(&mut frame[idx..idx + 4], 0, 0, 0, 110);
                }
            }
        }
    }
}

/// Lifetime of one click ripple, ms (engine-epoch clock).
pub const RIPPLE_DURATION_MS: u64 = 450;

/// Composites an expanding click ripple onto a contiguous BGRA `frame`.
///
/// `x`/`y` is the press position in output pixels; `progress` runs 0
/// (press instant) to 1 (fully faded) — values outside `[0, 1)` draw
/// nothing. The ring expands with an ease-out curve while fading, so
/// clicks read clearly at any zoom level without obscuring content.
pub fn overlay_ripple(frame: &mut [u8], width: u32, height: u32, x: f32, y: f32, progress: f32) {
    if !(0.0..1.0).contains(&progress) {
        return;
    }
    let expected = (width * height * 4) as usize;
    if frame.len() != expected || width == 0 || height == 0 {
        return;
    }
    // Ease-out expansion 10 → 44 px with linear fade.
    let eased = 1.0 - (1.0 - progress).powi(3);
    let radius = 10.0 + 34.0 * eased;
    let alpha = (230.0 * (1.0 - progress)) as u8;
    let thickness = 3.0;
    let margin = radius + thickness + 2.0;

    let x0 = ((x - margin).floor() as i32).max(0) as u32;
    let y0 = ((y - margin).floor() as i32).max(0) as u32;
    let x1 = ((x + margin).ceil() as i32).min(width as i32).max(0) as u32;
    let y1 = ((y + margin).ceil() as i32).min(height as i32).max(0) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    for py in y0..y1 {
        for px in x0..x1 {
            let dx = px as f32 + 0.5 - x;
            let dy = py as f32 + 0.5 - y;
            let d = (dx * dx + dy * dy).sqrt();
            let idx = ((py * width + px) * 4) as usize;
            if (d - radius).abs() <= thickness * 0.5 {
                // White ring.
                blend_pixel(&mut frame[idx..idx + 4], 255, 255, 255, alpha);
            } else if (d - radius).abs() <= thickness * 0.5 + 1.5 {
                // Dark rim for contrast on light backgrounds.
                let rim = (alpha as u16 * 3 / 4) as u8;
                blend_pixel(&mut frame[idx..idx + 4], 10, 10, 10, rim);
            }
        }
    }
}

/// Composites a webcam PiP tile onto a contiguous BGRA `frame`.
///
/// `pip` is BGRA at exactly `w`×`h`, drawn with its top-left at (`x`,`y`)
/// inside a rounded rect with an ink outline (the sticker look). Pixels
/// outside the rounded rect keep the frame. Fully clipped.
pub fn overlay_pip(
    frame: &mut [u8],
    width: u32,
    height: u32,
    pip: &[u8],
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    radius: u32,
    border: u32,
) {
    if w == 0 || h == 0 || pip.len() != (w * h * 4) as usize {
        return;
    }
    if frame.len() != (width * height * 4) as usize {
        return;
    }
    // Ink outline, matching the UI sticker style.
    const INK: (u8, u8, u8) = (30, 30, 60);
    let (radius, border) = (radius as f32, border as f32);
    let x0 = x.min(width);
    let y0 = y.min(height);
    let x1 = (x + w).min(width);
    let y1 = (y + h).min(height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for py in y0..y1 {
        for px in x0..x1 {
            // Signed distance to the rounded rect (negative = inside).
            let lx = px as f32 - x as f32;
            let ly = py as f32 - y as f32;
            let qx = (lx - w as f32 * 0.5).abs() - (w as f32 * 0.5 - radius);
            let qy = (ly - h as f32 * 0.5).abs() - (h as f32 * 0.5 - radius);
            let ax = qx.max(0.0);
            let ay = qy.max(0.0);
            let d = (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - radius;
            let idx = ((py * width + px) * 4) as usize;
            if d <= -border {
                let s = (((py - y) * w + (px - x)) * 4) as usize;
                frame[idx..idx + 4].copy_from_slice(&pip[s..s + 4]);
            } else if d <= 0.0 {
                frame[idx] = INK.0;
                frame[idx + 1] = INK.1;
                frame[idx + 2] = INK.2;
                frame[idx + 3] = 255;
            }
        }
    }
}

fn blend_pixel(px: &mut [u8], r: u8, g: u8, b: u8, alpha: u8) {
    // Source-over blend onto an opaque BGRA frame.
    let a = alpha as u32;
    let inv = 255 - a;
    px[0] = ((b as u32 * a + px[0] as u32 * inv) / 255) as u8;
    px[1] = ((g as u32 * a + px[1] as u32 * inv) / 255) as u8;
    px[2] = ((r as u32 * a + px[2] as u32 * inv) / 255) as u8;
    px[3] = 255;
}

fn scale_poly<const N: usize>(
    src: &[(f32, f32); N],
    dst: &mut [(f32, f32)],
    x: f32,
    y: f32,
    s: f32,
) -> usize {
    for (i, &(px, py)) in src.iter().enumerate() {
        dst[i] = (x + px * s, y + py * s);
    }
    N
}

fn point_in_poly(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    // Even-odd rule.
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) {
            let intersect = xi + (xj - xi) * (y - yi) / (yj - yi);
            if x < intersect {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

fn dist_to_poly(x: f32, y: f32, poly: &[(f32, f32)]) -> f32 {
    let n = poly.len();
    let mut best = f32::INFINITY;
    for i in 0..n {
        let (ax, ay) = poly[i];
        let (bx, by) = poly[(i + 1) % n];
        best = best.min(dist_to_segment(x, y, ax, ay, bx, by));
    }
    best
}

fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= f32::EPSILON {
        0.0
    } else {
        ((px - ax) * dx + (py - ay) * dy) / len2
    };
    let t = t.clamp(0.0, 1.0);
    let cx = ax + dx * t - px;
    let cy = ay + dy * t - py;
    (cx * cx + cy * cy).sqrt()
}

#[cfg(test)]
mod cursor_tests {
    use super::*;

    fn gray_frame(w: u32, h: u32) -> Vec<u8> {
        vec![0x80; (w * h * 4) as usize]
    }

    fn is_white(px: &[u8]) -> bool {
        px[0] > 200 && px[1] > 200 && px[2] > 200
    }

    #[test]
    fn draws_white_body_near_tip() {
        let (w, h) = (320, 200);
        let mut frame = gray_frame(w, h);
        overlay_cursor(&mut frame, w, h, 50.0, 60.0, 1.0, 1.0, CursorKind::Arrow);
        // Interior sample ≈ polygon centroid scaled by cover factor.
        let s = 1.0 * CURSOR_COVER;
        let ix = (50.0 + 8.4 * s) as u32;
        let iy = (60.0 + 20.0 * s) as u32;
        let idx = ((iy * w + ix) * 4) as usize;
        assert!(is_white(&frame[idx..idx + 4]), "cursor body not drawn");
    }

    #[test]
    fn hand_draws_white_palm() {
        let (w, h) = (320, 200);
        let mut frame = gray_frame(w, h);
        overlay_cursor(&mut frame, w, h, 100.0, 60.0, 1.0, 1.0, CursorKind::Hand);
        // Palm interior: local (-1, 16) sits inside the hand polygon.
        let s = 1.0 * CURSOR_COVER;
        let ix = (100.0 - 1.0 * s) as u32;
        let iy = (60.0 + 16.0 * s) as u32;
        let idx = ((iy * w + ix) * 4) as usize;
        assert!(is_white(&frame[idx..idx + 4]), "hand body not drawn");
    }

    #[test]
    fn ibeam_draws_white_stem() {
        let (w, h) = (320, 200);
        let mut frame = gray_frame(w, h);
        overlay_cursor(&mut frame, w, h, 100.0, 60.0, 1.0, 1.0, CursorKind::IBeam);
        // Stem center (the hotspot) must be lit.
        let idx = ((60 * w + 100) * 4) as usize;
        assert!(is_white(&frame[idx..idx + 4]), "ibeam stem not drawn");
    }

    #[test]
    fn hidden_draws_nothing() {
        let (w, h) = (320, 200);
        let mut frame = gray_frame(w, h);
        overlay_cursor(&mut frame, w, h, 100.0, 60.0, 4.0, 1.0, CursorKind::Hidden);
        assert!(frame.iter().all(|&b| b == 0x80));
    }

    #[test]
    fn cursor_grows_with_zoom() {
        let (w, h) = (640, 480);
        let count = |scale: f32| {
            let mut frame = gray_frame(w, h);
            overlay_cursor(
                &mut frame,
                w,
                h,
                100.0,
                100.0,
                scale,
                1.0,
                CursorKind::Arrow,
            );
            frame
                .chunks_exact(4)
                .filter(|px| is_white(px) || (px[0] < 0x40 && px[1] < 0x40 && px[2] < 0x40))
                .count()
        };
        let small = count(1.0);
        let big = count(4.0);
        assert!(small > 0, "nothing drawn at 1x");
        assert!(
            big > small * 4,
            "cursor did not grow with zoom ({small} → {big})"
        );
    }

    #[test]
    fn cursor_preserves_apparent_size_on_retina_frames() {
        let (w, h) = (640, 480);
        let count = |pixel_scale: f32| {
            let mut frame = gray_frame(w, h);
            overlay_cursor(
                &mut frame,
                w,
                h,
                100.0,
                100.0,
                1.0,
                pixel_scale,
                CursorKind::Arrow,
            );
            frame
                .chunks_exact(4)
                .filter(|px| is_white(px) || (px[0] < 0x40 && px[1] < 0x40 && px[2] < 0x40))
                .count()
        };
        let standard = count(1.0);
        let retina = count(2.0);
        assert!(
            retina > standard * 3,
            "Retina cursor did not scale with its backing pixels ({standard} -> {retina})"
        );
    }

    #[test]
    fn off_screen_is_noop() {
        let (w, h) = (160, 100);
        let mut frame = gray_frame(w, h);
        overlay_cursor(&mut frame, w, h, -500.0, -500.0, 4.0, 1.0, CursorKind::Hand);
        assert!(frame.iter().all(|&b| b == 0x80));
        // Partially clipped tip still draws without panicking.
        overlay_cursor(
            &mut frame,
            w,
            h,
            w as f32 - 2.0,
            h as f32 - 2.0,
            2.0,
            1.0,
            CursorKind::IBeam,
        );
    }

    #[test]
    fn wrong_size_frame_is_ignored() {
        let mut frame = vec![0x80; 16];
        overlay_cursor(
            &mut frame,
            320,
            200,
            50.0,
            50.0,
            2.0,
            1.0,
            CursorKind::Arrow,
        );
        assert!(frame.iter().all(|&b| b == 0x80));
    }

    fn pip_tile(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let mut pip = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            pip.extend_from_slice(&rgba);
        }
        pip
    }

    #[test]
    fn pip_pastes_center_and_keeps_corners() {
        let (w, h) = (200, 120);
        let mut frame = gray_frame(w, h);
        // Opaque red tile, big radius: center pasted, corners kept.
        overlay_pip(
            &mut frame,
            w,
            h,
            &pip_tile(60, 40, [0, 0, 255, 255]),
            50,
            30,
            60,
            40,
            12,
            3,
        );
        let center = ((50 * w + 80) * 4) as usize;
        assert_eq!(&frame[center..center + 4], &[0, 0, 255, 255]);
        // Far corner of the tile (outside the rounded rect) stays gray.
        let corner = ((30 * w + 50) * 4) as usize;
        assert_eq!(&frame[corner..corner + 4], &[0x80, 0x80, 0x80, 0x80]);
    }

    #[test]
    fn pip_draws_ink_border_ring() {
        let (w, h) = (200, 120);
        let mut frame = gray_frame(w, h);
        overlay_pip(
            &mut frame,
            w,
            h,
            &pip_tile(60, 40, [0, 0, 255, 255]),
            50,
            30,
            60,
            40,
            12,
            3,
        );
        // Top edge middle: on the straight border band, not the tile.
        let edge = ((30 * w + 80) * 4) as usize;
        assert_eq!(&frame[edge..edge + 4], &[30, 30, 60, 255]);
    }

    #[test]
    fn pip_clipped_and_bad_inputs_are_safe() {
        let (w, h) = (200, 120);
        let mut frame = gray_frame(w, h);
        // Half off-screen: draws without panicking, content stays aligned.
        overlay_pip(
            &mut frame,
            w,
            h,
            &pip_tile(60, 40, [0, 0, 255, 255]),
            170,
            100,
            60,
            40,
            12,
            3,
        );
        let inside = ((110 * w + 180) * 4) as usize;
        assert_eq!(&frame[inside..inside + 4], &[0, 0, 255, 255]);
        // Wrong-size tile / frame are ignored.
        overlay_pip(&mut frame, w, h, &[1, 2, 3], 10, 10, 60, 40, 12, 3);
        overlay_pip(
            &mut frame,
            w,
            h,
            &pip_tile(60, 40, [0, 0, 255, 255]),
            10,
            10,
            0,
            40,
            12,
            3,
        );
    }

    #[test]
    fn ripple_draws_ring_then_fades() {
        let (w, h) = (320, 200);
        // Fresh press: ring near radius 10 → pixel 10px right of center lit.
        let mut frame = gray_frame(w, h);
        overlay_ripple(&mut frame, w, h, 100.0, 60.0, 0.0);
        let idx = ((60 * w + 110) * 4) as usize;
        let lit = frame[idx] != 0x80 || frame[idx + 1] != 0x80 || frame[idx + 2] != 0x80;
        assert!(lit, "ripple ring not drawn at press instant");
        // Finished (or invalid) progress draws nothing.
        for p in [1.0, 1.5, -0.5] {
            let mut frame = gray_frame(w, h);
            overlay_ripple(&mut frame, w, h, 100.0, 60.0, p);
            assert!(
                frame.iter().all(|&b| b == 0x80),
                "ripple drew at progress {p}"
            );
        }
    }

    #[test]
    fn ripple_expands_over_time() {
        // Count lit pixels early vs late: the ring grows (more circumference
        // pixels) even as it fades.
        let (w, h) = (320, 200);
        let count = |p: f32| {
            let mut frame = gray_frame(w, h);
            overlay_ripple(&mut frame, w, h, 160.0, 100.0, p);
            frame
                .chunks_exact(4)
                .filter(|px| px[0] != 0x80 || px[1] != 0x80 || px[2] != 0x80)
                .count()
        };
        let early = count(0.05);
        let late = count(0.6);
        assert!(early > 0 && late > 0, "ripple missing ({early}, {late})");
        assert!(late > early, "ripple did not expand ({early} → {late})");
    }
}

use super::{
    TrackingState,
    model::{Model, Vertex},
};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec3};
use std::time::Instant;
use wgpu::util::DeviceExt;
const SIZE: u32 = 512;
#[cfg(test)] fn head_rotation(raw:Quat,calibration:&mut Option<Quat>)->Quat{
    // Match OpenSeeIKTarget's OpenSeeFace conversion and multiplication order.
    // The tracker's landmark image coordinates are Y,X, not conventional X,Y.
    let converted=super::pose::convert(raw);
    let neutral=*calibration.get_or_insert(converted);
    // Mirrored self-view: yaw and roll follow the user like a mirror. The
    // OpenSeeFace packet quaternion is inverse-pose (see matrix_to_quaternion),
    // so pitch must also be reversed to keep nodding down pointing down.
    // q and -q are the same orientation: clamp the shortest rotation only.
    super::pose::mapped_relative(converted,neutral)
}
#[cfg(test)]mod rotation_tests{
    use super::*;
    #[test]fn tracking_axes_do_not_cross_or_reverse_after_calibration(){
        // Include the non-identity/rolled rest orientation used by the tracker.
        for neutral in [Quat::IDENTITY,Quat::from_euler(glam::EulerRot::XYZ,2.9,0.12,1.55)] {
            for angle in [-0.35f32,0.35] {
                for (raw_delta,expected) in [(Quat::from_rotation_x(angle),Quat::from_rotation_y(-angle)),(Quat::from_rotation_y(angle),Quat::from_rotation_x(-angle)),(Quat::from_rotation_z(angle),Quat::from_rotation_z(-angle))]{
                    let mut zero=None;assert!(head_rotation(neutral,&mut zero).angle_between(Quat::IDENTITY)<0.0001);
                    let result=head_rotation(neutral*raw_delta,&mut zero);assert!(result.angle_between(expected)<0.001,"Tracker axes crossed or reversed: {result:?} vs {expected:?}");
                    assert!(head_rotation(-(neutral*raw_delta),&mut zero).angle_between(result)<0.001,"Quaternion sign flip changed orientation");
                }
            }
        }
    }
    #[test]fn mirror_turns_left_and_downward_nods_do_not_look_up(){
        let mut zero=None;head_rotation(Quat::IDENTITY,&mut zero);
        let left=head_rotation(Quat::from_rotation_x(0.35),&mut zero)*Vec3::Z;
        assert!(left.x< -0.3 && left.y.abs()<0.0001,"Mirrored head turn must go left, not right or down");
        let down=head_rotation(Quat::from_rotation_y(-0.35),&mut zero)*Vec3::Z;
        assert!(down.y< -0.3 && down.x.abs()<0.0001,"Nodding down must point downward, not upward or sideways");
    }
}
fn framing(center:Vec3,base_span:f32,zoom_percent:u16,vertical_percent:i16)->(Vec3,f32){
    let span=base_span/(f32::from(zoom_percent.clamp(100,300))/100.0);
    // Zoom around the top of the character, not its stomach. This keeps the
    // head inside the viewport when choosing face/shoulder close-ups.
    let center=center+Vec3::Y*((base_span-span)*0.5+base_span*f32::from(vertical_percent.clamp(-100,100))/200.0);
    (center,span)
}
#[cfg(test)] mod framing_tests {
    use super::*;
    #[test] fn closeups_keep_headroom_and_pan_without_changing_scale(){
        let center=Vec3::new(0.0,1.4,0.0);let base=0.8;
        for zoom in [100,160,225,300]{let (c,s)=framing(center,base,zoom,0);assert!((c.y+s*0.5-(center.y+base*0.5)).abs()<0.0001);let (p,ps)=framing(center,base,zoom,40);assert_eq!(s,ps);assert!((p.y-c.y-0.16).abs()<0.0001);}
    }
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    view: [[f32; 4]; 4],
    expression: [f32; 4],
    color: [f32; 4],
    options: [f32; 4],
}
struct Draw {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    bones: wgpu::Buffer,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    count: u32,
    pipeline: usize,
}
pub struct Renderer {
    model: Model,
    device: wgpu::Device,
    queue: wgpu::Queue,
    draws: Vec<Draw>,
    pipelines: Vec<wgpu::RenderPipeline>,
    target: wgpu::Texture,
    depth: wgpu::Texture,
    readback: wgpu::Buffer,
    last: Instant,
    rotation: Quat,
    calibration: super::pose::Calibration,
    expression: [f32; 3],
    errors: std::sync::Arc<std::sync::Mutex<Option<String>>>,
}
impl Renderer {
    pub fn new(model: Model) -> Result<Self> {
        pollster::block_on(Self::new_async(model))
    }
    async fn new_async(model: Model) -> Result<Self> {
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
                power_preference: wgpu::PowerPreference::LowPower,
                force_fallback_adapter: false,
                compatible_surface: None,
            })
            .await
            .context("A GPU supporting native avatar rendering is required.")?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Kelios VRM"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                trace: wgpu::Trace::Off,
            })
            .await?;
        let errors = std::sync::Arc::new(std::sync::Mutex::new(None));
        let error_slot = errors.clone();
        device.on_uncaptured_error(Box::new(move |error| {
            *error_slot.lock().unwrap() = Some(format!("Avatar GPU error: {error}"));
        }));
        device.push_error_scope(wgpu::ErrorFilter::Validation);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("VRM layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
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
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("VRM skin and expressions"),
            source: wgpu::ShaderSource::Wgsl(include_str!("avatar.wgsl").into()),
        });
        let attributes = wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Uint32x4,4=>Float32x4,5=>Float32x3,6=>Float32x3,7=>Float32x3];
        let mut pipelines = Vec::new();
        for blend in [false, true] {
            for double_sided in [false, true] {
                pipelines.push(
                    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("VRM pipeline"),
                        layout: Some(&pipeline_layout),
                        vertex: wgpu::VertexState {
                            module: &module,
                            entry_point: Some("vs"),
                            compilation_options: Default::default(),
                            buffers: &[wgpu::VertexBufferLayout {
                                array_stride: std::mem::size_of::<Vertex>() as u64,
                                step_mode: wgpu::VertexStepMode::Vertex,
                                attributes: &attributes,
                            }],
                        },
                        fragment: Some(wgpu::FragmentState {
                            module: &module,
                            entry_point: Some("fs"),
                            compilation_options: Default::default(),
                            targets: &[Some(wgpu::ColorTargetState {
                                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                                blend: if blend {
                                    Some(wgpu::BlendState::ALPHA_BLENDING)
                                } else {
                                    None
                                },
                                write_mask: wgpu::ColorWrites::ALL,
                            })],
                        }),
                        primitive: wgpu::PrimitiveState {
                            cull_mode: if double_sided {
                                None
                            } else {
                                Some(wgpu::Face::Back)
                            },
                            ..Default::default()
                        },
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: wgpu::TextureFormat::Depth32Float,
                            depth_write_enabled: !blend,
                            depth_compare: wgpu::CompareFunction::LessEqual,
                            stencil: Default::default(),
                            bias: Default::default(),
                        }),
                        multisample: Default::default(),
                        multiview: None,
                        cache: None,
                    }),
                );
            }
        }
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: None,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            ..Default::default()
        });
        let fallback = image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]));
        let views: Vec<_> = model
            .images
            .iter()
            .chain(std::iter::once(&fallback))
            .map(|image| {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("VRM texture"),
                    size: wgpu::Extent3d {
                        width: image.width(),
                        height: image.height(),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    image.as_raw(),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(image.width() * 4),
                        rows_per_image: Some(image.height()),
                    },
                    texture.size(),
                );
                texture.create_view(&Default::default())
            })
            .collect();
        let draws = model
            .primitives
            .iter()
            .map(|p| {
                let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("VRM vertices"),
                    contents: bytemuck::cast_slice(&p.vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("VRM indices"),
                    contents: bytemuck::cast_slice(&p.indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
                let bones = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("VRM joints"),
                    size: p.joints.len().max(1) as u64 * 64,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let uniform = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("VRM pose"),
                    size: std::mem::size_of::<Uniform>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: bones.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(
                                &views[p.image.unwrap_or(model.images.len())],
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&sampler),
                        },
                    ],
                });
                Draw {
                    vertices,
                    indices,
                    bones,
                    uniform,
                    bind,
                    count: p.indices.len() as u32,
                    pipeline: usize::from(p.blend) * 2 + usize::from(p.double_sided),
                }
            })
            .collect();
        let make_texture = |format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: SIZE,
                    height: SIZE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let target = make_texture(
            wgpu::TextureFormat::Rgba8UnormSrgb,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let depth = make_texture(
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("VRM camera readback"),
            size: u64::from(SIZE * SIZE * 4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        if let Some(error) = device.pop_error_scope().await {
            anyhow::bail!("Cannot create VRM renderer: {error}");
        }
        // Geometry/textures are resident on the GPU. Keep only pose/material
        // metadata on the CPU instead of retaining duplicate decoded assets.
        let mut model = model;
        model.images = Vec::new();
        for primitive in &mut model.primitives {
            primitive.vertices = Vec::new();
            primitive.indices = Vec::new();
        }
        Ok(Self {
            model,
            device,
            queue,
            draws,
            pipelines,
            target,
            depth,
            readback,
            last: Instant::now(),
            rotation: Quat::IDENTITY,
            calibration: Default::default(),
            expression: [0.0; 3],
            errors,
        })
    }
    pub fn render(&mut self, state: &TrackingState, now: Instant) -> Result<Vec<u8>> {
        self.render_framed(state,now,100,0)
    }
    pub fn recenter(&mut self){self.calibration.reset();self.rotation=Quat::IDENTITY;}
    pub fn calibrated(&self)->bool{self.calibration.ready()}
    pub fn render_framed(&mut self,state:&TrackingState,now:Instant,zoom_percent:u16,vertical_percent:i16)->Result<Vec<u8>>{
        if let Some(error) = self.errors.lock().unwrap().as_ref() {
            anyhow::bail!("{error}");
        }
        let dt = now
            .saturating_duration_since(self.last)
            .as_secs_f32()
            .clamp(0.001, 0.1);
        self.last = now;
        let smoothing = 1.0 - (-dt * 18.0).exp();
        let target = self.calibration.target(state.rotation,state.updated);
        self.rotation = self.rotation.slerp(target, smoothing);
        let goals = [
            1.0 - state.eye_left,
            1.0 - state.eye_right,
            state.mouth_open,
        ];
        for (i, goal) in goals.into_iter().enumerate() {
            let goal = if self.model.binary[i] {
                if goal >= 0.5 { 1.0 } else { 0.0 }
            } else {
                goal.clamp(0.0, 1.0)
            };
            self.expression[i] += (goal - self.expression[i]) * smoothing;
        }
        let mut rotations = vec![Quat::IDENTITY; self.model.nodes.len()];
        // VRM's exported T-pose is not a useful talking-head idle pose.
        if let Some(left) = self.model.arms[0] {
            rotations[left] = Quat::from_rotation_z(-1.15);
        }
        if let Some(right) = self.model.arms[1] {
            rotations[right] = Quat::from_rotation_z(1.15);
        }
        rotations[self.model.head] = Quat::IDENTITY.slerp(self.rotation, 0.8);
        if let Some(neck) = self.model.neck {
            rotations[neck] = Quat::IDENTITY.slerp(self.rotation, 0.2);
        }
        let world = self.model.world(&rotations);
        let (center,span)=framing(self.model.center,self.model.span,zoom_percent,vertical_percent);
        // VRM 1.0 faces +Z; the viewer is on the +Z side looking towards it.
        let projection =
            Mat4::orthographic_rh(-span * 0.5, span * 0.5, -span * 0.5, span * 0.5, 0.01, 20.0)
                * Mat4::look_at_rh(center + Vec3::Z * 4.0, center, Vec3::Y);
        for (p, draw) in self.model.primitives.iter().zip(&self.draws) {
            let matrices: Vec<_> = if p.joints.is_empty() {
                vec![world[p.node].to_cols_array_2d()]
            } else {
                p.joints
                    .iter()
                    .map(|(j, bind)| (world[*j] * *bind).to_cols_array_2d())
                    .collect()
            };
            self.queue
                .write_buffer(&draw.bones, 0, bytemuck::cast_slice(&matrices));
            self.queue.write_buffer(
                &draw.uniform,
                0,
                bytemuck::bytes_of(&Uniform {
                    view: projection.to_cols_array_2d(),
                    expression: [
                        self.expression[0],
                        self.expression[1],
                        self.expression[2],
                        0.0,
                    ],
                    color: p.color,
                    options: [p.cutoff, if p.blend { 1.0 } else { 0.0 }, 0.0, 0.0],
                }),
            );
        }
        let view = self.target.create_view(&Default::default());
        let depth = self.depth.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("VRM avatar"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            // Opaque/masked materials populate depth first; transparent materials
            // follow, sorted back-to-front by their skinned mesh origin.
            let mut order: Vec<_> = (0..self.draws.len()).collect();
            order.sort_by(|&a, &b| {
                let pa = &self.model.primitives[a];
                let pb = &self.model.primitives[b];
                pa.blend
                    .cmp(&pb.blend)
                    .then_with(|| world[pa.node].w_axis.z.total_cmp(&world[pb.node].w_axis.z))
            });
            for i in order {
                let draw = &self.draws[i];
                pass.set_pipeline(&self.pipelines[draw.pipeline]);
                pass.set_bind_group(0, &draw.bind, &[]);
                pass.set_vertex_buffer(0, draw.vertices.slice(..));
                pass.set_index_buffer(draw.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..draw.count, 0, 0..1);
            }
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(SIZE * 4),
                    rows_per_image: Some(SIZE),
                },
            },
            self.target.size(),
        );
        self.queue.submit(Some(encoder.finish()));
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        self.device.poll(wgpu::PollType::Wait)?;
        rx.recv_timeout(std::time::Duration::from_secs(3))
            .context("Avatar GPU readback stopped.")??;
        let data = self.readback.slice(..).get_mapped_range();
        let mut pixels = data.to_vec();
        drop(data);
        self.readback.unmap();
        // Alpha blending produces premultiplied RGB in the render target.
        // Camera/encoder pixels use straight-alpha BGRA throughout Kelios.
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2);
            if p[3] == 0 {
                p.fill(0);
            } else if p[3] < 255 {
                // The sRGB attachment stores gamma-encoded premultiplied linear
                // color. Unpremultiply in linear space, not on encoded bytes.
                let alpha = f32::from(p[3]) / 255.0;
                for c in 0..3 {
                    let encoded = f32::from(p[c]) / 255.0;
                    let linear = if encoded <= 0.04045 {
                        encoded / 12.92
                    } else {
                        ((encoded + 0.055) / 1.055).powf(2.4)
                    };
                    let straight = (linear / alpha).clamp(0.0, 1.0);
                    let encoded = if straight <= 0.0031308 {
                        straight * 12.92
                    } else {
                        1.055 * straight.powf(1.0 / 2.4) - 0.055
                    };
                    p[c] = (encoded * 255.0).round() as u8;
                }
            }
        }
        ensure!(
            pixels.len() == (SIZE * SIZE * 4) as usize,
            "Incomplete VRM frame."
        );
        Ok(pixels)
    }
}

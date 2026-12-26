use super::*;
use glam::{Mat4, Vec3};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use wgpu::{self as w, util::DeviceExt};
const COLOR: w::TextureFormat = w::TextureFormat::Rgba8UnormSrgb;
const DEPTH: w::TextureFormat = w::TextureFormat::Depth32Float;
const PICK: w::TextureFormat = w::TextureFormat::R32Uint;
const GLOBAL_FLOATS: usize = 92;
fn texture_bytes(m: &Mesh) -> usize {
    (0..3)
        .map(|i| {
            m.materials
                .iter()
                .map(|mat| &mat.maps[i])
                .collect::<std::collections::HashSet<_>>()
                .iter()
                .map(|key| {
                    m.blocks.get(*key).map_or_else(
                        || m.textures.get(*key).map_or(4, |t| t.width * t.height * 4),
                        |b| b.data.len(),
                    )
                })
                .sum::<usize>()
        })
        .sum::<usize>()
}
pub(super) struct Scene {
    lod: usize,
    texture_bytes: usize,
    vertices: w::Buffer,
    indices: w::Buffer,
    edges: Option<w::Buffer>,
    groups: Vec<w::BindGroup>,
    centers: Vec<Vec3>,
    center: Vec3,
    extent: f32,
    inverse_bind: Vec<Mat4>,
    joints: w::Buffer,
    pose: Pose,
    palette: Vec<Mat4>,
    shadow_key: Option<((usize, u8), Vec<usize>)>,
}
struct Targets {
    size: [u32; 2],
    samples: u32,
    output: w::Texture,
    resolved: w::TextureView,
    msaa: Option<w::TextureView>,
    depth: w::TextureView,
    staging: w::Buffer,
}
pub(super) struct Gpu {
    pub color: w::TextureFormat,
    targets: Option<Targets>,
    device: w::Device,
    queue: w::Queue,
    name: String,
    lost: Arc<AtomicBool>,
    pub scene: Option<Scene>,
    material: w::BindGroupLayout,
    globals: w::Buffer,
    main: w::BindGroup,
    light: w::BindGroup,
    shadow: w::TextureView,
    pipelines: [std::sync::OnceLock<w::RenderPipeline>; 10],
    shader: w::ShaderModule,
    camera: w::BindGroupLayout,
    sun: w::BindGroupLayout,
}
fn layout(d: &w::Device, types: &[w::BindingType]) -> w::BindGroupLayout {
    let entries = types
        .iter()
        .enumerate()
        .map(|(i, ty)| w::BindGroupLayoutEntry {
            binding: i as _,
            visibility: w::ShaderStages::VERTEX_FRAGMENT,
            ty: *ty,
            count: None,
        })
        .collect::<Vec<_>>();
    d.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
        label: None,
        entries: &entries,
    })
}
fn bind(
    d: &w::Device,
    layout: &w::BindGroupLayout,
    resources: &[w::BindingResource],
) -> w::BindGroup {
    let entries = resources
        .iter()
        .enumerate()
        .map(|(i, r)| w::BindGroupEntry {
            binding: i as _,
            resource: r.clone(),
        })
        .collect::<Vec<_>>();
    d.create_bind_group(&w::BindGroupDescriptor {
        label: None,
        layout,
        entries: &entries,
    })
}
fn desc(
    width: u32,
    height: u32,
    sample_count: u32,
    format: w::TextureFormat,
    usage: w::TextureUsages,
) -> w::TextureDescriptor<'static> {
    w::TextureDescriptor {
        label: None,
        size: w::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: w::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    }
}
fn buffer<T: bytemuck::Pod>(d: &w::Device, data: &[T], usage: w::BufferUsages) -> w::Buffer {
    d.create_buffer_init(&w::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(data),
        usage,
    })
}
impl Gpu {
    pub fn new(bgra: bool) -> Result<Self> {
        // Initializing both Windows graphics stacks keeps two driver runtimes resident.
        let request = |backends| {
            let instance = w::Instance::new(&w::InstanceDescriptor {
                backends,
                ..Default::default()
            });
            pollster::block_on(instance.request_adapter(&w::RequestAdapterOptions {
                power_preference: w::PowerPreference::HighPerformance,
                ..Default::default()
            }))
        };
        #[cfg(windows)]
        let adapter = match request(w::Backends::VULKAN) {
            Ok(a) if a.get_info().device_type != w::DeviceType::Cpu => a,
            _ => request(w::Backends::DX12)?,
        };
        #[cfg(not(windows))]
        let adapter = request(w::Backends::PRIMARY)?;
        let name = adapter.get_info().name;
        let (device, queue) = pollster::block_on(adapter.request_device(&w::DeviceDescriptor {
            required_features: adapter.features() & w::Features::TEXTURE_COMPRESSION_BC,
            memory_hints: w::MemoryHints::MemoryUsage,
            ..Default::default()
        }))?;
        let d = &device;
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        d.set_device_lost_callback(move |_, _| flag.store(true, Ordering::Release));
        let shader = d.create_shader_module(w::include_wgsl!("model.wgsl"));
        use w::BindingType::*;
        let uniform = Buffer {
            ty: w::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let tex = |sample_type| Texture {
            sample_type,
            view_dimension: w::TextureViewDimension::D2,
            multisampled: false,
        };
        let color = tex(w::TextureSampleType::Float { filterable: true });
        let material = layout(
            d,
            &[
                Sampler(w::SamplerBindingType::Filtering),
                color,
                color,
                color,
                uniform,
            ],
        );
        let camera = layout(
            d,
            &[
                uniform,
                tex(w::TextureSampleType::Depth),
                Sampler(w::SamplerBindingType::Comparison),
            ],
        );
        let sun = layout(d, &[uniform]);
        let globals = buffer(
            d,
            &vec![0f32; GLOBAL_FLOATS + 1024 * 12],
            w::BufferUsages::UNIFORM | w::BufferUsages::COPY_DST,
        );
        let shadow = d
            .create_texture(&desc(
                1024,
                1024,
                1,
                DEPTH,
                w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::TEXTURE_BINDING,
            ))
            .create_view(&Default::default());
        let sampler = d.create_sampler(&w::SamplerDescriptor {
            compare: Some(w::CompareFunction::LessEqual),
            ..Default::default()
        });
        let main = bind(
            d,
            &camera,
            &[
                globals.as_entire_binding(),
                w::BindingResource::TextureView(&shadow),
                w::BindingResource::Sampler(&sampler),
            ],
        );
        let light = bind(d, &sun, &[globals.as_entire_binding()]);
        Ok(Self {
            device,
            color: if bgra {
                w::TextureFormat::Bgra8UnormSrgb
            } else {
                COLOR
            },
            queue,
            name,
            lost,
            scene: None,
            targets: None,
            material,
            globals,
            main,
            light,
            shadow,
            pipelines: Default::default(),
            shader,
            camera,
            sun,
        })
    }
    fn pipeline(&self, i: usize) -> &w::RenderPipeline {
        let Self {
            device: d,
            shader,
            camera,
            sun,
            material,
            ..
        } = self;
        // Four variants per sample count (solid/blended, filled/edges), then shadow and pick.
        self.pipelines[i].get_or_init(|| {
            let depth = i == 8;
            let blend = i < 8 && i % 2 == 1;
            let (vertex, fragment, format) = match i {
                8 => ("shadow", "cut", self.color),
                9 => ("pick_vs", "pick_fs", PICK),
                _ => ("vs", "fs", self.color),
            };
            let layout = d.create_pipeline_layout(&w::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[if depth { sun } else { camera }, material],
                push_constant_ranges: &[],
            });
            let targets = [Some(w::ColorTargetState {
                format,
                blend: blend.then_some(w::BlendState::ALPHA_BLENDING),
                write_mask: w::ColorWrites::ALL,
            })];
            d.create_render_pipeline(&w::RenderPipelineDescriptor {
                label: None,
                layout: Some(&layout),
                cache: None,
                vertex: w::VertexState {
                    module: shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[w::VertexBufferLayout {
                        array_stride: 32,
                        step_mode: w::VertexStepMode::Vertex,
                        attributes: &w::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2],
                    },w::VertexBufferLayout {array_stride:12,step_mode:w::VertexStepMode::Vertex,attributes:&w::vertex_attr_array![3=>Uint16x4,4=>Uint8x4]}],
                },
                fragment: Some(w::FragmentState {
                    module: shader,
                    entry_point: Some(fragment),
                    targets: if depth { &[] } else { &targets },
                    compilation_options: Default::default(),
                }),
                primitive: w::PrimitiveState {
                    topology: if i & 2 != 0 {
                        w::PrimitiveTopology::LineList
                    } else {
                        w::PrimitiveTopology::TriangleList
                    },
                    ..Default::default()
                },
                depth_stencil: Some(w::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: !blend,
                    depth_compare: w::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: if depth {
                        w::DepthBiasState {
                            constant: 2,
                            slope_scale: 2.,
                            clamp: 0.,
                        }
                    } else {
                        Default::default()
                    },
                }),
                multisample: w::MultisampleState {
                    count: if i & 4 != 0 { 4 } else { 1 },
                    ..Default::default()
                },
                multiview: None,
            })
        })
    }
    pub fn supports_bc(&self) -> bool {
        self.device
            .features()
            .contains(w::Features::TEXTURE_COMPRESSION_BC)
    }
    fn upload(&self, m: &Mesh, texture_bytes: usize) -> Result<Scene> {
        let d = &self.device;
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        for v in &m.vertices {
            let p = Vec3::from_slice(v);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let extent = (hi - lo).max_element();
        ensure!(extent > 1e-8, "Empty bounds");
        let vertices = m
            .vertices
            .iter()
            .zip(&m.normals)
            .map(|(v, n)| {
                let p = (Vec3::from_slice(v) - (lo + hi) * 0.5) / extent;
                [p.x, p.y, p.z, n[0], n[1], n[2], v[3], v[4]]
            })
            .collect::<Vec<_>>();
        let centers = m
            .parts
            .iter()
            .map(|part| {
                let tris = &m.triangles[part.first..part.first + part.count];
                tris.iter()
                    .flatten()
                    .map(|&i| Vec3::from_slice(&vertices[i as usize]))
                    .sum::<Vec3>()
                    / (3 * part.count) as f32
            })
            .collect();
        let groups = if let Some(scene) = &self.scene {
            scene.groups.clone()
        } else {
            let sampler = d.create_sampler(&w::SamplerDescriptor {
                address_mode_u: w::AddressMode::Repeat,
                address_mode_v: w::AddressMode::Repeat,
                mag_filter: w::FilterMode::Linear,
                min_filter: w::FilterMode::Linear,
                mipmap_filter: w::FilterMode::Linear,
                ..Default::default()
            });
            let mut views = std::collections::HashMap::new();
            let mut groups = vec![];
            for mat in &m.materials {
                let mut missing = false;
                let maps: [_; 3] = std::array::from_fn(|i| {
                    let key = &mat.maps[i];
                    let img = m.textures.get(key);
                    missing |= !key.is_empty() && img.is_none();
                    views
                        .entry((i, key))
                        .or_insert_with(|| {
                            let fallback =
                                [[205, 209, 218, 255], [128, 128, 255, 255], [12, 75, 0, 255]];
                            let (width, height, bytes) = img
                                .map_or((1, 1, &fallback[i][..]), |p| {
                                    (p.width as u32, p.height as u32, p.pixels.as_slice())
                                });
                            let mut descriptor = desc(
                                width,
                                height,
                                1,
                                if i == 0 {
                                    COLOR
                                } else {
                                    w::TextureFormat::Rgba8Unorm
                                },
                                w::TextureUsages::TEXTURE_BINDING,
                            );
                            let bytes = if let Some(blocks) = m.blocks.get(key) {
                                use w::TextureFormat::*;
                                descriptor.format = match (blocks.bc1, i == 0) {
                                    (true, true) => Bc1RgbaUnormSrgb,
                                    (true, false) => Bc1RgbaUnorm,
                                    (false, true) => Bc3RgbaUnormSrgb,
                                    (false, false) => Bc3RgbaUnorm,
                                };
                                descriptor.mip_level_count = blocks.levels;
                                blocks.data.as_slice()
                            } else {
                                bytes
                            };
                            d.create_texture_with_data(
                                &self.queue,
                                &descriptor,
                                w::util::TextureDataOrder::LayerMajor,
                                bytes,
                            )
                            .create_view(&Default::default())
                        })
                        .clone()
                });
                let flags = buffer(
                    d,
                    &[
                        mat.bucket as f32,
                        missing as u8 as f32,
                        mat.bump,
                        mat.specular,
                        mat.falloff,
                        mat.fresnel,
                        mat.emissive,
                        0.,
                    ],
                    w::BufferUsages::UNIFORM,
                );
                use w::BindingResource::*;
                groups.push(bind(
                    d,
                    &self.material,
                    &[
                        Sampler(&sampler),
                        TextureView(&maps[0]),
                        TextureView(&maps[1]),
                        TextureView(&maps[2]),
                        flags.as_entire_binding(),
                    ],
                ));
            }
            groups
        };
        let joints = m
            .influences
            .iter()
            .map(|influences| {
                let mut packed = [0u8; 12];
                for (i, &(id, weight)) in influences.iter().enumerate() {
                    if (id as usize) < m.bones.len() {
                        packed[2 * i..2 * i + 2].copy_from_slice(&id.to_le_bytes());
                        packed[8 + i] = weight;
                    }
                }
                packed
            })
            .collect::<Vec<_>>();
        Ok(Scene {
            lod: m.lod,
            inverse_bind: Vec::new(),
            joints: buffer(d, &joints, w::BufferUsages::VERTEX),
            texture_bytes,
            vertices: buffer(d, &vertices, w::BufferUsages::VERTEX),
            indices: buffer(d, &m.triangles, w::BufferUsages::INDEX),
            edges: None,
            groups,
            centers,
            center: (lo + hi) * 0.5,
            extent,
            pose: Vec::new(),
            palette: Vec::new(),
            shadow_key: None,
        })
    }
    pub fn draw(&mut self, m: &Mesh, o: &Options, info: &mut Report) -> Result<Readback> {
        ensure!(!self.lost.load(Ordering::Acquire), "Device lost");
        let [w, h] = o.size;
        let row = (w * 4).next_multiple_of(256);
        let frame_bytes = u64::from(row * h);
        let texture_bytes = self
            .scene
            .as_ref()
            .map_or_else(|| texture_bytes(m), |scene| scene.texture_bytes);
        let base = 4 * 1024 * 1024
            + m.vertices.len() * 44
            + m.triangles.len() * if o.wire { 36 } else { 12 }
            + row as usize * h as usize * 2
            + texture_bytes;
        let budget = o.mb * 1024 * 1024;
        let pixels = (w * h) as usize;
        let aa = o.aa && base + 32 * pixels <= budget;
        info.memory = base + if aa { 32 } else { 4 } * pixels;
        ensure!(info.memory <= budget, "Increase viewer memory budget");
        info.device = self.name.clone();
        info.samples = if aa { 4 } else { 1 };
        let variant = 4 * aa as usize + 2 * o.wire as usize;
        if o.shadows {
            self.pipeline(8);
        }
        if o.pick.is_some() {
            self.pipeline(9);
        }
        for mtl in &m.materials {
            self.pipeline(variant + matches!(mtl.bucket, 1 | 2) as usize);
        }
        if self
            .targets
            .as_ref()
            .is_some_and(|t| t.size != o.size || t.samples != info.samples)
        {
            self.targets = None;
        }
        if self.scene.as_ref().is_none_or(|s| s.lod != m.lod) {
            self.scene = Some(self.upload(m, texture_bytes)?);
        }
        let scene = self.scene.as_mut().unwrap();
        if !o.wire {
            scene.edges = None;
        }
        // Camera changes and screenshot strips share the same skinning matrices.
        if scene.pose != o.pose {
            if o.pose.is_empty() {
                scene.palette.clear();
            } else {
                if scene.inverse_bind.is_empty() {
                    scene.inverse_bind = inverse_bind(m)?;
                }
                scene.palette = palette(m, o, &scene.inverse_bind)?;
            }
            scene.pose.clone_from(&o.pose);
            scene.shadow_key = None;
            if !scene.palette.is_empty() {
                let mut rows = Vec::with_capacity(scene.palette.len() * 3);
                for matrix in &scene.palette {
                    for i in 0..3 {
                        rows.push(matrix.row(i).to_array());
                    }
                }
                self.queue.write_buffer(
                    &self.globals,
                    (GLOBAL_FLOATS * 4) as u64,
                    bytemuck::cast_slice(&rows),
                );
            }
        }
        let d = &self.device;
        let (s, c) = o.yaw.sin_cos();
        let (t, p) = o.pitch.clamp(-1.54, 1.54).sin_cos();
        let eye = Vec3::new(s * p, c * p, t) * 3.;
        let [index, count] = o.strip.unwrap_or([0, 1]);
        let aspect = w as f32 / (h * count) as f32;
        let x = 0.69 * aspect.max(1.) / o.zoom;
        let y = x / aspect;
        let view = Mat4::from_translation(Vec3::new(o.pan[0], o.pan[1], 0.))
            * Mat4::orthographic_rh(-x, x, -y, y, 0.1, 6.)
            * Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Z);
        // Remap only clip-space Y so lighting and shadow coordinates stay unchanged.
        let view = Mat4::from_translation(Vec3::new(0., (2 * index + 1) as f32 - count as f32, 0.))
            * Mat4::from_scale(Vec3::new(1., count as f32, 1.))
            * view;
        let (sun, tint, strength) = match o.preset {
            1 => (Vec3::new(0.6, -0.25, 1.), [1., 0.94, 0.78, 0.55], 1.55),
            2 => (Vec3::new(-1., -0.4, 0.4), [0.48, 0.68, 1., 0.18], 1.15),
            _ => (Vec3::new(-0.6, 0.8, 1.), [0.95, 0.98, 1., 0.38], 1.1),
        };
        let direction = (o.preset, o.azimuth % 8);
        let sun = glam::Mat3::from_rotation_z(f32::from(direction.1) * std::f32::consts::FRAC_PI_4)
            * sun.normalize();
        let strength = strength * f32::from(o.intensity.min(200)) / 100.;
        let light = Mat4::orthographic_rh(-0.95, 0.95, -0.95, 0.95, 0.1, 4.)
            * Mat4::look_at_rh(sun * 2., Vec3::ZERO, Vec3::Z);
        let mut data = [0.0f32; GLOBAL_FLOATS];
        if let Some([x, y]) = o.pick {
            data[88..92].copy_from_slice(&[x, y, w as f32, h as f32]);
        }
        if !scene.palette.is_empty() {
            data[84..88].copy_from_slice(&scene.center.extend(scene.extent).to_array());
        }
        data[0..16].copy_from_slice(&view.to_cols_array());
        data[16..32].copy_from_slice(&light.to_cols_array());
        data[32..36].copy_from_slice(&eye.extend(1.).to_array());
        data[36..40].copy_from_slice(&sun.extend(strength).to_array());
        data[40..44].copy_from_slice(&tint);
        data[44..48].copy_from_slice(&[
            o.channel as f32,
            o.highlight as u8 as f32,
            o.shadows as u8 as f32,
            o.wire as u8 as f32,
        ]);
        data[48..84].copy_from_slice(
            o.environment
                .as_ref()
                .unwrap_or(&[[0.; 4]; 9])
                .as_flattened(),
        );
        self.queue
            .write_buffer(&self.globals, 0, bytemuck::cast_slice(&data));
        let mut hidden = vec![false; m.parts.len()];
        for &id in &o.hidden {
            if let Some(flag) = hidden.get_mut(id) {
                *flag = true;
            }
        }
        let mut order = (0..m.parts.len())
            .filter(|&id| !hidden[id])
            .collect::<Vec<_>>();
        let blend = |id: usize| matches!(m.materials[m.parts[id].material].bucket, 1 | 2);
        order.sort_by(|&a, &b| {
            let ba = blend(a);
            let bb = blend(b);
            ba.cmp(&bb).then_with(|| {
                let da = eye.dot(scene.centers[a]);
                let db = eye.dot(scene.centers[b]);
                if ba {
                    da.total_cmp(&db)
                } else {
                    db.total_cmp(&da)
                }
            })
        });
        let Targets {
            output,
            resolved,
            msaa,
            depth,
            staging,
            ..
        } = self.targets.get_or_insert_with(|| {
            use w::TextureUsages as U;
            let output = d.create_texture(&desc(
                w,
                h,
                1,
                self.color,
                U::COPY_SRC | U::RENDER_ATTACHMENT,
            ));
            let resolved = output.create_view(&Default::default());
            let target = |fmt| {
                d.create_texture(&desc(w, h, info.samples, fmt, U::RENDER_ATTACHMENT))
                    .create_view(&Default::default())
            };
            let msaa = aa.then(|| target(self.color));
            let depth = target(DEPTH);
            let staging = d.create_buffer(&w::BufferDescriptor {
                label: None,
                // Reserve one trailing pixel for the optional part ID in the same readback.
                size: frame_bytes + 4,
                usage: w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            Targets {
                size: o.size,
                samples: info.samples,
                output,
                resolved,
                msaa,
                depth,
                staging,
            }
        });
        let mut enc = d.create_command_encoder(&Default::default());
        if o.pick.is_some() {
            use w::TextureUsages as U;
            let pixel = d.create_texture(&desc(1, 1, 1, PICK, U::COPY_SRC | U::RENDER_ATTACHMENT));
            let z = d.create_texture(&desc(1, 1, 1, DEPTH, U::RENDER_ATTACHMENT));
            let mut pass = enc.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("Pick visible part"),
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &pixel.create_view(&Default::default()),
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color::TRANSPARENT),
                        store: w::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                    view: &z.create_view(&Default::default()),
                    depth_ops: Some(w::Operations {
                        load: w::LoadOp::Clear(1.),
                        store: w::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(self.pipelines[9].get().context("Missing pick pipeline")?);
            pass.set_bind_group(0, &self.main, &[]);
            pass.set_vertex_buffer(0, scene.vertices.slice(..));
            pass.set_vertex_buffer(1, scene.joints.slice(..));
            pass.set_index_buffer(scene.indices.slice(..), w::IndexFormat::Uint32);
            for &id in &order {
                let part = &m.parts[id];
                let instance = id as u32 + 1;
                pass.set_bind_group(1, &scene.groups[part.material], &[]);
                pass.draw_indexed(
                    (3 * part.first) as u32..(3 * (part.first + part.count)) as u32,
                    0,
                    instance..instance + 1,
                );
            }
            drop(pass);
            enc.copy_texture_to_buffer(
                pixel.as_image_copy(),
                w::TexelCopyBufferInfo {
                    buffer: staging,
                    layout: w::TexelCopyBufferLayout {
                        offset: frame_bytes,
                        ..Default::default()
                    },
                },
                pixel.size(),
            );
        }
        let [r, g, b] = match o.background {
            1 => [0.28, 0.30, 0.33],
            2 => [0.88, 0.9, 0.95],
            3 | 4 => [0.; 3],
            _ => [0.01, 0.013, 0.018],
        };
        let colors = [Some(w::RenderPassColorAttachment {
            view: msaa.as_ref().unwrap_or(resolved),
            resolve_target: aa.then_some(resolved),
            ops: w::Operations {
                load: w::LoadOp::Clear(w::Color {
                    r,
                    g,
                    b,
                    a: if o.background == 4 { 0. } else { 1. },
                }),
                store: if aa {
                    w::StoreOp::Discard
                } else {
                    w::StoreOp::Store
                },
            },
        })];
        for shadow in [true, false] {
            if shadow {
                if !o.shadows
                    || scene
                        .shadow_key
                        .as_ref()
                        .is_some_and(|(light, hidden)| *light == direction && *hidden == o.hidden)
                {
                    continue;
                }
                scene.shadow_key = Some((direction, o.hidden.clone()));
            }
            let mut pass = enc.begin_render_pass(&w::RenderPassDescriptor {
                label: None,
                color_attachments: if shadow { &[] } else { &colors },
                depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                    view: if shadow { &self.shadow } else { depth },
                    depth_ops: Some(w::Operations {
                        load: w::LoadOp::Clear(1.),
                        store: if shadow {
                            w::StoreOp::Store
                        } else {
                            w::StoreOp::Discard
                        },
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            let wire = o.wire && !shadow;
            pass.set_vertex_buffer(0, scene.vertices.slice(..));
            pass.set_vertex_buffer(1, scene.joints.slice(..));
            pass.set_index_buffer(
                if wire {
                    scene
                        .edges
                        .get_or_insert_with(|| {
                            let edges = m
                                .triangles
                                .iter()
                                .flat_map(|&[a, b, c]| [a, b, b, c, c, a])
                                .collect::<Vec<_>>();
                            buffer(d, &edges, w::BufferUsages::INDEX)
                        })
                        .slice(..)
                } else {
                    scene.indices.slice(..)
                },
                w::IndexFormat::Uint32,
            );
            pass.set_bind_group(0, if shadow { &self.light } else { &self.main }, &[]);
            let mut last_pipeline = usize::MAX;
            let mut last_material = usize::MAX;
            for &id in &order {
                let part = &m.parts[id];
                let pipeline = if shadow {
                    8
                } else {
                    variant + blend(id) as usize
                };
                if pipeline != last_pipeline {
                    pass.set_pipeline(
                        self.pipelines[pipeline]
                            .get()
                            .context("Missing draw pipeline")?,
                    );
                    last_pipeline = pipeline;
                }
                if part.material != last_material {
                    pass.set_bind_group(1, &scene.groups[part.material], &[]);
                    last_material = part.material;
                }
                let count = if wire { 6 } else { 3 };
                pass.draw_indexed(
                    (count * part.first) as u32..(count * (part.first + part.count)) as u32,
                    0,
                    0..1,
                );
            }
        }
        enc.copy_texture_to_buffer(
            output.as_image_copy(),
            w::TexelCopyBufferInfo {
                buffer: staging,
                layout: w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            output.size(),
        );
        self.queue.submit([enc.finish()]);
        let (tx, rx) = mpsc::channel();
        staging
            .slice(..)
            .map_async(w::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        d.poll(w::PollType::Wait)?;
        rx.recv()??;
        if o.pick.is_some() {
            let id = staging.slice(frame_bytes..).get_mapped_range();
            info.picked = (u32::from_le_bytes(id[..].try_into()?) as usize).checked_sub(1);
        }
        let readback = Readback::Mapped(staging.clone(), row as usize, frame_bytes);
        // Screenshots can otherwise keep a full 4K multisample surface alive until the next input.
        if o.transient {
            self.targets = None;
        }

        Ok(readback)
    }
}

// YCD local tracks replace the corresponding bind components. Weighted vertices
// start in model space, so the palette must include the inverse bind transform.
fn inverse_bind(m: &Mesh) -> Result<Vec<Mat4>> {
    let mut rest: Vec<Mat4> = Vec::with_capacity(m.bones.len());
    for bone in &m.bones {
        let q = glam::Quat::from_array(bone.rotation);
        ensure!(q.length_squared() > 0.00001, "Invalid bind rotation");
        let local = Mat4::from_scale_rotation_translation(
            bone.scale.into(),
            q.normalize(),
            bone.translation.into(),
        );
        rest.push(if bone.parent < 0 {
            local
        } else {
            rest[bone.parent as usize] * local
        });
    }
    Ok(rest.into_iter().map(|m| m.inverse()).collect())
}
fn palette(m: &Mesh, o: &Options, inverse: &[Mat4]) -> Result<Vec<Mat4>> {
    use glam::Quat;
    let mut current: Vec<Mat4> = Vec::with_capacity(m.bones.len());
    let mut palette = Vec::with_capacity(m.bones.len());
    let mut pose_map = std::collections::HashMap::<
        u16,
        (Option<[f32; 4]>, Option<[f32; 4]>, Option<[f32; 4]>),
    >::with_capacity(o.pose.len());
    for &(tag, track, v) in &o.pose {
        let entry = pose_map.entry(tag).or_default();
        match track {
            0 => entry.0 = Some(v),
            1 => entry.1 = Some(v),
            2 => entry.2 = Some(v),
            _ => {}
        }
    }
    for (bone, bind) in m.bones.iter().zip(inverse) {
        let mut t = Vec3::from_array(bone.translation);
        let mut q = Quat::from_array(bone.rotation);
        let mut s = Vec3::from_array(bone.scale);
        let world = |list: &[Mat4], mat| {
            if bone.parent < 0 {
                mat
            } else {
                list[bone.parent as usize] * mat
            }
        };
        if let Some(&(pt, pq, ps)) = pose_map.get(&bone.tag) {
            if let Some(v) = pt {
                t = Vec3::from_slice(&v);
            }
            if let Some(v) = pq {
                q = Quat::from_array(v);
            }
            if let Some(v) = ps {
                s = Vec3::from_slice(&v);
            }
        }
        let pose = world(
            &current,
            Mat4::from_scale_rotation_translation(s, q.normalize(), t),
        );
        current.push(pose);
        let delta = pose * *bind;
        ensure!(delta.is_finite(), "Invalid animation transform");
        palette.push(delta);
    }
    Ok(palette)
}
#[test]
fn pose_respects_bind_and_parent() -> Result<()> {
    use vweapons_core::Bone;
    let mut m = Mesh::default();
    m.bones.push(Bone {
        tag: 0,
        parent: -1,
        translation: [0.; 3],
        scale: [1.; 3],
        rotation: [0., 0., 0., 1.],
    });
    m.bones.push(Bone {
        tag: 42,
        parent: 0,
        translation: [1., 0., 0.],
        scale: [1.; 3],
        rotation: [0., 0., 0., 1.],
    });
    let mut o = Options::default();
    let bind = inverse_bind(&m)?;
    let rest = palette(&m, &o, &bind)?;
    assert_eq!(rest, [Mat4::IDENTITY, Mat4::IDENTITY]);
    o.pose = vec![(0, 0, [2., 0., 0., 0.]), (42, 0, [3., 0., 0., 0.])];
    let moved = palette(&m, &o, &bind)?;
    assert_eq!(moved[0].transform_point3(Vec3::X), Vec3::X * 3.);
    assert_eq!(moved[1].transform_point3(Vec3::X), Vec3::X * 5.);
    o.pose = vec![(42, 1, [0.; 4])];
    assert!(palette(&m, &o, &inverse_bind(&m)?).is_err());
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter"]
fn pick_frontmost_visible_part() -> Result<()> {
    let mut mesh = Mesh {
        triangles: vec![[0, 1, 2], [3, 4, 5]],
        normals: vec![[0., 1., 0.]; 6],
        influences: vec![[(0, 0); 4]; 6],
        materials: vec![
            Material::default(),
            Material {
                bucket: 3,
                maps: ["alpha".into(), String::new(), String::new()],
                ..Default::default()
            },
        ],
        parts: (0..2)
            .map(|first| Part {
                first,
                count: 1,
                material: first,
            })
            .collect(),
        ..Default::default()
    };
    for y in [-0.1, 0.1] {
        mesh.vertices.extend([
            [-0.5, y, -0.5, 0., 0.],
            [0.5, y, -0.5, 0., 0.],
            [0., y, 0.5, 0., 0.],
        ]);
    }
    mesh.textures.insert(
        "alpha".into(),
        PixelsPreview {
            width: 1,
            height: 1,
            pixels: vec![255, 0, 0, 0],
            bytes: 4,
        },
    );
    let mut gpu = Gpu::new(false)?;
    let mut pick = |point, channel, hidden| -> Result<Option<usize>> {
        let options = Options {
            pitch: 0.,
            size: [64, 64],
            pick: Some(point),
            channel,
            hidden,
            ..Default::default()
        };
        let mut report = Report::default();
        gpu.draw(&mesh, &options, &mut report)?;
        Ok(report.picked)
    };
    assert_eq!(pick([0., 0.], 0, vec![])?, Some(0));
    assert_eq!(pick([0., 0.], 1, vec![])?, Some(1));
    assert_eq!(pick([0., 0.], 1, vec![1])?, Some(0));
    assert_eq!(pick([0., 0.], 0, vec![0])?, None);
    assert_eq!(pick([0.9, 0.9], 1, vec![])?, None);
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter"]
fn gpu_pose_moves_and_restores_geometry() -> Result<()> {
    use vweapons_core::Bone;
    let mesh = Mesh {
        bones: vec![Bone {
            tag: 42,
            parent: -1,
            translation: [0.; 3],
            rotation: [0., 0., 0., 1.],
            scale: [1.; 3],
        }],
        vertices: vec![
            [-0.5, 0., -0.5, 0., 0.],
            [0.5, 0., -0.5, 0., 0.],
            [0., 0., 0.5, 0., 0.],
        ],
        normals: vec![[0., 1., 0.]; 3],
        influences: vec![[(0, 255), (0, 0), (0, 0), (0, 0)]; 3],
        triangles: vec![[0, 1, 2]],
        materials: vec![Material::default()],
        parts: vec![Part {
            first: 0,
            count: 1,
            material: 0,
        }],
        ..Default::default()
    };
    let mut gpu = Gpu::new(false)?;
    let mut draw = |pose, expected_pick| -> Result<Vec<u8>> {
        let opts = Options {
            size: [96, 96],
            background: 4,
            pose,
            pick: Some([0.2, 0.]),
            ..Default::default()
        };
        let mut pixels = Vec::new();
        let mut report = Report::default();
        gpu.draw(&mesh, &opts, &mut report)?
            .write(96, &mut pixels)?;
        assert_eq!(pixels.len(), 96 * 96 * 4);
        assert_eq!(report.picked, expected_pick);
        Ok(pixels)
    };
    let original = draw(vec![], Some(0))?;
    let shifted = draw(vec![(42, 0, [0.25, 0., 0., 0.])], None)?;
    // From +Y, a positive X translation moves the triangle to the left.
    let alpha = |pixels: &[u8], x: usize| pixels[(48 * 96 + x) * 4 + 3];
    assert_eq!((alpha(&original, 25), alpha(&original, 55)), (0, 255));
    assert_eq!((alpha(&shifted, 25), alpha(&shifted, 55)), (255, 0));
    assert_eq!(shifted, draw(vec![(42, 0, [0.25, 0., 0., 0.])], None)?);
    assert_eq!(original, draw(vec![], Some(0))?);
    Ok(())
}

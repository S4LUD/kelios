use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec3};
use serde_json::Value;
use std::io::Cursor;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
    pub blink_left: [f32; 3],
    pub blink_right: [f32; 3],
    pub mouth: [f32; 3],
}
pub struct Primitive {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub node: usize,
    pub joints: Vec<(usize, Mat4)>,
    pub image: Option<usize>,
    pub color: [f32; 4],
    pub cutoff: f32,
    pub blend: bool,
    pub double_sided: bool,
}
pub struct Node {
    pub local: Mat4,
    pub parent: Option<usize>,
}
pub struct Model {
    pub name: String,
    pub authors: String,
    pub nodes: Vec<Node>,
    pub primitives: Vec<Primitive>,
    pub images: Vec<image::RgbaImage>,
    pub head: usize,
    pub neck: Option<usize>,
    pub arms: [Option<usize>; 2],
    pub center: Vec3,
    pub span: f32,
    pub binary: [bool; 3],
}
fn node_index(value: &Value, len: usize) -> Option<usize> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .filter(|&v| v < len)
}
impl Model {
    pub fn load(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= super::MAX_FILE_BYTES as usize,
            "VRM file must be at most 64 MB."
        );
        ensure!(
            bytes.len() >= 20 && &bytes[..4] == b"glTF",
            "Choose a binary VRM 1.0 file."
        );
        let gltf = gltf::Gltf::from_slice(bytes).context("Invalid VRM/glTF structure")?;
        let document = &gltf.document;
        let vrm = document
            .extension_value("VRMC_vrm")
            .context("VRM 1.0 required. Export VRM 1.0, not VRM 0.0.")?;
        ensure!(vrm["specVersion"] == "1.0", "Only VRM 1.0 is supported.");
        for extension in document.extensions_required() {
            ensure!(
                matches!(
                    extension,
                    "VRMC_vrm" | "VRMC_materials_mtoon" | "KHR_materials_unlit"
                ),
                "Unsupported required extension: {extension}"
            );
        }
        let bin = gltf
            .blob
            .as_deref()
            .context("VRM must contain embedded geometry.")?;
        ensure!(
            document.buffers().count() == 1,
            "Only self-contained VRM files are supported."
        );
        for buffer in document.buffers() {
            ensure!(
                matches!(buffer.source(), gltf::buffer::Source::Bin)
                    && buffer.length() <= bin.len(),
                "External or incomplete VRM buffer."
            );
        }
        ensure!(
            document.nodes().len() > 0 && document.nodes().len() <= 512,
            "VRM supports up to 512 nodes."
        );
        ensure!(
            document.images().len() <= 64 && document.meshes().len() <= 128,
            "VRM has too many textures or meshes."
        );
        // Reject accessors whose claimed count could cause huge allocations even
        // with tiny/sparse backing data. Validate every buffer view before use.
        for view in document.views() {
            ensure!(
                view.offset()
                    .checked_add(view.length())
                    .is_some_and(|end| end <= bin.len()),
                "VRM buffer view is out of bounds."
            );
        }
        for accessor in document.accessors() {
            ensure!(
                accessor.count() > 0 && accessor.count() <= 900_000,
                "VRM accessor exceeds resource limits."
            );
            if let Some(view) = accessor.view() {
                let stride = view.stride().unwrap_or(accessor.size());
                ensure!(
                    stride >= accessor.size() && stride <= 256,
                    "Invalid accessor stride."
                );
                ensure!(
                    accessor
                        .count()
                        .checked_sub(1)
                        .and_then(|n| n.checked_mul(stride))
                        .and_then(|n| n.checked_add(accessor.offset()))
                        .and_then(|n| n.checked_add(accessor.size()))
                        .is_some_and(|end| end <= view.length()),
                    "Accessor exceeds its buffer view."
                );
            }
            if let Some(sparse) = accessor.sparse() {
                ensure!(
                    sparse.count() > 0 && sparse.count() <= accessor.count(),
                    "Invalid sparse accessor count."
                );
                let indices = sparse.indices();
                let view = indices.view();
                let size = indices.index_type().size();
                let stride = view.stride().unwrap_or(size);
                ensure!(
                    stride >= size
                        && sparse
                            .count()
                            .checked_sub(1)
                            .and_then(|n| n.checked_mul(stride))
                            .and_then(|n| n.checked_add(indices.offset()))
                            .and_then(|n| n.checked_add(size))
                            .is_some_and(|n| n <= view.length()),
                    "Invalid sparse index range."
                );
                let mut previous = None;
                for i in 0..sparse.count() {
                    let offset = view.offset() + indices.offset() + i * stride;
                    let index = match size {
                        1 => usize::from(bin[offset]),
                        2 => usize::from(u16::from_le_bytes(bin[offset..offset + 2].try_into()?)),
                        _ => u32::from_le_bytes(bin[offset..offset + 4].try_into()?) as usize,
                    };
                    ensure!(
                        index < accessor.count() && previous.is_none_or(|p| index > p),
                        "Sparse indices must be sorted, unique and in range."
                    );
                    previous = Some(index);
                }
                let values = sparse.values();
                let view = values.view();
                let stride = view.stride().unwrap_or(accessor.size());
                ensure!(
                    stride >= accessor.size()
                        && sparse
                            .count()
                            .checked_sub(1)
                            .and_then(|n| n.checked_mul(stride))
                            .and_then(|n| n.checked_add(values.offset()))
                            .and_then(|n| n.checked_add(accessor.size()))
                            .is_some_and(|n| n <= view.length()),
                    "Invalid sparse value range."
                );
            }
        }
        let mut nodes: Vec<_> = document
            .nodes()
            .map(|n| Node {
                local: Mat4::from_cols_array_2d(&n.transform().matrix()),
                parent: None,
            })
            .collect();
        for n in document.nodes() {
            ensure!(
                nodes[n.index()].local.is_finite()
                    && nodes[n.index()].local.determinant().abs() > 1e-10,
                "Invalid node transform."
            );
            for child in n.children() {
                ensure!(
                    nodes[child.index()].parent.is_none(),
                    "VRM node has multiple parents."
                );
                nodes[child.index()].parent = Some(n.index());
            }
        }
        // Validate hierarchy iteratively, before any world-transform traversal.
        for i in 0..nodes.len() {
            let mut p = Some(i);
            let mut steps = 0;
            while let Some(j) = p {
                steps += 1;
                ensure!(steps <= nodes.len(), "Cyclic VRM hierarchy.");
                p = nodes[j].parent;
            }
        }
        let bones = &vrm["humanoid"]["humanBones"];
        let head = node_index(&bones["head"]["node"], nodes.len())
            .context("VRM needs a humanoid head bone.")?;
        let neck = node_index(&bones["neck"]["node"], nodes.len());
        let arms = [
            node_index(&bones["leftUpperArm"]["node"], nodes.len()),
            node_index(&bones["rightUpperArm"]["node"], nodes.len()),
        ];
        let preset = &vrm["expressions"]["preset"];
        let mut binary = [false; 3];
        let names = ["blinkLeft", "blinkRight", "aa"];
        let mut binds = [Vec::new(), Vec::new(), Vec::new()];
        for (channel, name) in names.iter().enumerate() {
            let expression = if channel < 2 && preset[*name].is_null() {
                &preset["blink"]
            } else {
                &preset[*name]
            };
            binary[channel] = expression["isBinary"].as_bool().unwrap_or(false);
            if let Some(entries) = expression["morphTargetBinds"].as_array() {
                ensure!(entries.len() <= 512, "Too many expression bindings.");
                for bind in entries {
                    let node = node_index(&bind["node"], nodes.len())
                        .context("Invalid expression node.")?;
                    let index = bind["index"]
                        .as_u64()
                        .context("Invalid expression target.")?
                        as usize;
                    let weight = bind["weight"]
                        .as_f64()
                        .context("Invalid expression weight.")?
                        as f32;
                    ensure!(
                        weight.is_finite() && (0.0..=1.0).contains(&weight) && index < 256,
                        "Invalid expression binding."
                    );
                    // A shared blink expression is divided across both eye channels.
                    let weight = if channel < 2 && preset[*name].is_null() {
                        weight * 0.5
                    } else {
                        weight
                    };
                    binds[channel].push((node, index, weight));
                }
            }
        }
        ensure!(
            !binds[0].is_empty() && !binds[1].is_empty() && !binds[2].is_empty(),
            "Avatar must provide blink (or left/right blink) and aa mouth expressions."
        );
        let mut images = Vec::new();
        let mut decoded_bytes = 0u64;
        for img in document.images() {
            let gltf::image::Source::View { view, mime_type } = img.source() else {
                anyhow::bail!("VRM textures must be embedded; external URLs are not loaded.");
            };
            ensure!(
                matches!(mime_type, "image/png" | "image/jpeg"),
                "Only PNG/JPEG VRM textures are supported."
            );
            let mut reader = image::ImageReader::new(Cursor::new(
                &bin[view.offset()..view.offset() + view.length()],
            ))
            .with_guessed_format()?;
            let (w, h) = reader.into_dimensions()?;
            ensure!(
                w > 0 && h > 0 && w <= 4096 && h <= 4096,
                "VRM texture dimensions must be at most 4096 × 4096."
            );
            decoded_bytes += u64::from(w) * u64::from(h) * 4;
            ensure!(
                decoded_bytes <= 256 * 1024 * 1024,
                "VRM decoded textures exceed 256 MB."
            );
            reader = image::ImageReader::new(Cursor::new(
                &bin[view.offset()..view.offset() + view.length()],
            ))
            .with_guessed_format()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(4096);
            limits.max_image_height = Some(4096);
            limits.max_alloc = Some(128 * 1024 * 1024);
            reader.limits(limits);
            images.push(reader.decode()?.to_rgba8());
        }
        let mut primitives = Vec::new();
        let mut vertex_count = 0;
        let mut index_count = 0;
        for node in document.nodes() {
            let node_id = node.index();
            let Some(mesh) = node.mesh() else {
                continue;
            };
            let joints = if let Some(skin) = node.skin() {
                ensure!(
                    skin.joints().len() <= 256,
                    "VRM skin supports up to 256 joints."
                );
                if let Some(a) = skin.inverse_bind_matrices() {
                    ensure!(
                        a.dimensions() == gltf::accessor::Dimensions::Mat4
                            && a.data_type() == gltf::accessor::DataType::F32,
                        "Invalid inverse bind accessor type."
                    );
                }
                let inverse: Vec<_> = skin
                    .reader(|_| Some(bin))
                    .read_inverse_bind_matrices()
                    .map(|r| r.map(|m| Mat4::from_cols_array_2d(&m)).collect())
                    .unwrap_or_else(|| vec![Mat4::IDENTITY; skin.joints().len()]);
                ensure!(
                    inverse.len() == skin.joints().len() && inverse.iter().all(|m| m.is_finite()),
                    "Invalid skin bind matrices."
                );
                skin.joints()
                    .zip(inverse)
                    .map(|(j, m)| (j.index(), m))
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            for primitive in mesh.primitives() {
                ensure!(
                    primitives.len() < 256 && primitive.mode() == gltf::mesh::Mode::Triangles,
                    "VRM must use triangle meshes (at most 256 draw calls)."
                );
                for (semantic, a) in primitive.attributes() {
                    use gltf::{
                        Semantic,
                        accessor::{DataType as T, Dimensions as D},
                    };
                    let valid = match semantic {
                        Semantic::Positions | Semantic::Normals => {
                            a.dimensions() == D::Vec3 && a.data_type() == T::F32
                        }
                        Semantic::TexCoords(0) => {
                            a.dimensions() == D::Vec2
                                && matches!(a.data_type(), T::F32 | T::U8 | T::U16)
                        }
                        Semantic::Joints(0) => {
                            a.dimensions() == D::Vec4 && matches!(a.data_type(), T::U8 | T::U16)
                        }
                        Semantic::Weights(0) => {
                            a.dimensions() == D::Vec4
                                && matches!(a.data_type(), T::F32 | T::U8 | T::U16)
                        }
                        _ => true,
                    };
                    ensure!(valid, "Unsupported vertex accessor type.");
                }
                if let Some(a) = primitive.indices() {
                    ensure!(
                        a.dimensions() == gltf::accessor::Dimensions::Scalar
                            && matches!(
                                a.data_type(),
                                gltf::accessor::DataType::U8
                                    | gltf::accessor::DataType::U16
                                    | gltf::accessor::DataType::U32
                            ),
                        "Invalid triangle index accessor type."
                    );
                }
                for target in primitive.morph_targets() {
                    if let Some(a) = target.positions() {
                        ensure!(
                            a.dimensions() == gltf::accessor::Dimensions::Vec3
                                && a.data_type() == gltf::accessor::DataType::F32,
                            "Invalid morph accessor type."
                        );
                    }
                }
                let reader = primitive.reader(|_| Some(bin));
                let positions: Vec<_> = reader
                    .read_positions()
                    .context("Missing vertex positions.")?
                    .collect();
                vertex_count += positions.len();
                ensure!(
                    vertex_count <= 300_000 && !positions.is_empty(),
                    "VRM supports up to 300,000 vertices."
                );
                let normals: Vec<_> = reader
                    .read_normals()
                    .context("Avatar needs vertex normals.")?
                    .collect();
                let uv: Vec<_> = reader
                    .read_tex_coords(0)
                    .map(|r| r.into_f32().collect())
                    .unwrap_or_else(|| vec![[0.0; 2]; positions.len()]);
                let joint_ids: Vec<_> = reader
                    .read_joints(0)
                    .map(|r| r.into_u16().collect())
                    .unwrap_or_else(|| vec![[0; 4]; positions.len()]);
                let weights: Vec<_> = reader
                    .read_weights(0)
                    .map(|r| r.into_f32().collect())
                    .unwrap_or_else(|| vec![[1.0, 0.0, 0.0, 0.0]; positions.len()]);
                if !joints.is_empty() {
                    ensure!(primitive.get(&gltf::Semantic::Joints(0)).is_some() && primitive.get(&gltf::Semantic::Weights(0)).is_some(),"Skinned avatar meshes need joint and weight attributes.");
                } else {
                    ensure!(joint_ids.iter().flatten().all(|&j|j==0),"Unskinned avatar mesh has invalid joint references.");
                }
                ensure!(
                    [normals.len(), uv.len(), joint_ids.len(), weights.len()]
                        .iter()
                        .all(|&n| n == positions.len()),
                    "Mismatched vertex attributes."
                );
                let mut vertices = Vec::with_capacity(positions.len());
                for i in 0..positions.len() {
                    ensure!(
                        positions[i]
                            .iter()
                            .chain(normals[i].iter())
                            .chain(uv[i].iter())
                            .chain(weights[i].iter())
                            .all(|v| v.is_finite()),
                        "Non-finite vertex attribute."
                    );
                    ensure!(
                        weights[i].iter().all(|v| (0.0..=1.0).contains(v))
                            && weights[i].iter().sum::<f32>() > 0.0001,
                        "Invalid vertex weights."
                    );
                    ensure!(
                        joints.is_empty()
                            || joint_ids[i].iter().all(|&j| usize::from(j) < joints.len()),
                        "Invalid skin joint index."
                    );
                    let sum = weights[i].iter().sum::<f32>();
                    vertices.push(Vertex {
                        position: positions[i],
                        normal: normals[i],
                        uv: uv[i],
                        joints: joint_ids[i].map(u32::from),
                        weights: weights[i].map(|w| w / sum),
                        blink_left: [0.0; 3],
                        blink_right: [0.0; 3],
                        mouth: [0.0; 3],
                    });
                }
                let indices: Vec<_> = reader
                    .read_indices()
                    .map(|r| r.into_u32().collect())
                    .unwrap_or_else(|| (0..vertices.len() as u32).collect());
                index_count += indices.len();
                ensure!(
                    index_count <= 900_000
                        && indices.len().is_multiple_of(3)
                        && indices.iter().all(|&i| (i as usize) < vertices.len()),
                    "Invalid or excessive triangle indices."
                );
                for (index, (delta, _, _)) in reader.read_morph_targets().enumerate() {
                    let matched: Vec<_> = binds
                        .iter()
                        .enumerate()
                        .flat_map(|(c, b)| {
                            b.iter()
                                .filter(move |&&(n, i, _)| n == node_id && i == index)
                                .map(move |&(_, _, w)| (c, w))
                        })
                        .collect();
                    if matched.is_empty() {
                        continue;
                    }
                    let deltas: Vec<_> = delta
                        .context("Expression target needs position deltas.")?
                        .collect();
                    ensure!(
                        deltas.len() == vertices.len()
                            && deltas.iter().flatten().all(|v| v.is_finite()),
                        "Invalid morph target."
                    );
                    for (vertex, delta) in vertices.iter_mut().zip(deltas) {
                        for &(c, w) in &matched {
                            let target = match c {
                                0 => &mut vertex.blink_left,
                                1 => &mut vertex.blink_right,
                                _ => &mut vertex.mouth,
                            };
                            for k in 0..3 {
                                target[k] += delta[k] * w;
                            }
                        }
                    }
                }
                let material = primitive.material();
                let pbr = material.pbr_metallic_roughness();
                let image = pbr
                    .base_color_texture()
                    .map(|t| t.texture().source().index());
                ensure!(
                    pbr.base_color_texture().is_none_or(|t| t.tex_coord() == 0),
                    "Only UV0 textures are supported."
                );
                let color = pbr.base_color_factor();
                ensure!(
                    color.iter().all(|v| v.is_finite()),
                    "Invalid material color."
                );
                primitives.push(Primitive {
                    vertices,
                    indices,
                    node: node.index(),
                    joints: joints.clone(),
                    image,
                    color,
                    cutoff: if material.alpha_mode() == gltf::material::AlphaMode::Mask {
                        material.alpha_cutoff().unwrap_or(0.5)
                    } else {
                        0.001
                    },
                    blend: material.alpha_mode() == gltf::material::AlphaMode::Blend,
                    double_sided: material.double_sided(),
                });
            }
        }
        ensure!(
            !primitives.is_empty(),
            "Avatar contains no renderable geometry."
        );
        for channel in &binds {
            for &(node, index, _) in channel {
                let mesh = document
                    .nodes()
                    .nth(node)
                    .and_then(|n| n.mesh())
                    .context("Expression node has no mesh.")?;
                ensure!(
                    mesh.primitives().all(|p| p.morph_targets().len() > index),
                    "Expression references a missing morph target."
                );
            }
        }
        let mut model = Self {
            name: vrm["meta"]["name"]
                .as_str()
                .unwrap_or("VRM avatar")
                .chars()
                .take(120)
                .collect(),
            authors: vrm["meta"]["authors"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .take(8)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default()
                .chars()
                .take(240)
                .collect(),
            nodes,
            primitives,
            images,
            head,
            neck,
            arms,
            center: Vec3::ZERO,
            span: 1.0,
            binary,
        };
        let world = model.world(&vec![Quat::IDENTITY; model.nodes.len()]);
        let head_pos = world[head].transform_point3(Vec3::ZERO);
        let mut top = head_pos.y;
        for p in &model.primitives {
            for v in &p.vertices {
                let position = model.vertex_world(p, v, &world);
                if (position.x - head_pos.x).abs() < 0.3 {
                    top = top.max(position.y);
                }
            }
        }
        ensure!(
            top.is_finite() && (top - head_pos.y).abs() < 5.0,
            "Invalid avatar bounds."
        );
        model.span = ((top - head_pos.y).max(0.12) * 3.8).clamp(0.55, 1.6);
        model.center = head_pos + Vec3::new(0.0, (top - head_pos.y) - model.span * 0.48, 0.0);
        Ok(model)
    }
    pub fn world(&self, rotations: &[Quat]) -> Vec<Mat4> {
        let local: Vec<_> = self
            .nodes
            .iter()
            .zip(rotations)
            .map(|(n, r)| n.local * Mat4::from_quat(*r))
            .collect();
        (0..self.nodes.len())
            .map(|i| {
                let mut m = local[i];
                let mut parent = self.nodes[i].parent;
                while let Some(p) = parent {
                    m = local[p] * m;
                    parent = self.nodes[p].parent;
                }
                m
            })
            .collect()
    }
    fn vertex_world(&self, p: &Primitive, v: &Vertex, world: &[Mat4]) -> Vec3 {
        let point = Vec3::from(v.position);
        if p.joints.is_empty() {
            world[p.node].transform_point3(point)
        } else {
            (0..4)
                .map(|i| {
                    let (j, m) = p.joints[v.joints[i] as usize];
                    (world[j] * m).transform_point3(point) * v.weights[i]
                })
                .sum()
        }
    }
}

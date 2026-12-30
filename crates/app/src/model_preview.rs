//! Bounded static shaded preview for the Windows GPUI image backend.
use gpui::RenderImage;
use image::{Frame, Rgba, RgbaImage};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};
use wow_export_core::model::{M2, Mesh, Rig, Wmo};

const SIDE: u32 = 256;
const MAX_TRIANGLES: usize = 30_000;
const MAX_PIXEL_TESTS: usize = 8_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewOptions {
    pub grid: bool,
    pub wireframe: bool,
    pub bones: bool,
    pub textures: bool,
    pub background: bool,
}
impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            grid: true,
            wireframe: false,
            bones: false,
            textures: true,
            background: false,
        }
    }
}

pub struct ModelPreview {
    pub mesh: Arc<Mesh>,
    pub textures: Arc<BTreeMap<u32, RgbaImage>>,
    pub hidden: Arc<BTreeSet<usize>>,
    pub image: Arc<RenderImage>,
    pub yaw: i32,
    pub zoom: f32,
    pub limited: bool,
    pub pose: Option<(usize, u32)>,
    pub options: PreviewOptions,
}

impl ModelPreview {
    pub fn load(bytes: &[u8], read: impl FnMut(u32) -> io::Result<Vec<u8>>) -> io::Result<Self> {
        Self::load_with_variants(bytes, &[], read)
    }
    pub fn load_with_variants(
        bytes: &[u8],
        variants: &[u32],
        mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
    ) -> io::Result<Self> {
        let mesh = if bytes.starts_with(b"MD21") {
            let mut model = M2::parse(bytes)?;
            model.set_creature_textures(variants);
            if let Some(id) = model.skeleton_id {
                model.rig = load_skeleton(id, &mut read)?;
            }
            model.mesh(&read(model.skin_ids[0])?)?
        } else {
            Wmo::parse(bytes)?.mesh(&mut read)?
        };
        Ok(Self::with_textures(Arc::new(mesh), &mut read))
    }

    pub fn new(mesh: Arc<Mesh>, yaw: i32, zoom: f32) -> Self {
        Self::at_pose(
            mesh,
            Arc::new(BTreeMap::new()),
            Arc::new(BTreeSet::new()),
            yaw,
            zoom,
            None,
            PreviewOptions::default(),
        )
    }

    pub fn with_textures(
        mesh: Arc<Mesh>,
        mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
    ) -> Self {
        let ids: BTreeSet<_> = mesh
            .primitives
            .iter()
            .filter_map(texture_id)
            .take(1024)
            .collect();
        let mut textures = BTreeMap::new();
        for id in ids.into_iter().take(32) {
            let Ok(bytes) = read(id) else { continue };
            let Ok(blp) = wow_export_core::blp::Blp::parse(&bytes) else {
                continue;
            };
            let level = (0..blp.mip_count())
                .find(|&i| (blp.width.max(blp.height) >> i).max(1) <= 256)
                .unwrap_or(blp.mip_count() - 1);
            let Ok(image) = blp.decode(level, 15) else {
                continue;
            };
            let image = if image.width().max(image.height()) > 256 {
                image::imageops::thumbnail(&image, 256, 256)
            } else {
                image
            };
            textures.insert(id, image);
        }
        Self::at_pose(
            mesh,
            Arc::new(textures),
            Arc::new(BTreeSet::new()),
            0,
            1.,
            None,
            PreviewOptions::default(),
        )
    }
    pub fn at_pose(
        mesh: Arc<Mesh>,
        textures: Arc<BTreeMap<u32, RgbaImage>>,
        hidden: Arc<BTreeSet<usize>>,
        yaw: i32,
        zoom: f32,
        pose: Option<(usize, u32)>,
        options: PreviewOptions,
    ) -> Self {
        let zoom = zoom.clamp(0.5, 2.5);
        let sample = pose.and_then(|(clip, time)| crate::pose::sample_pose(&mesh, clip, time));
        let (frame, limited) = rasterize(
            &mesh,
            &textures,
            &hidden,
            yaw,
            zoom,
            sample.as_ref(),
            options,
        );
        Self {
            mesh,
            textures,
            hidden,
            image: Arc::new(RenderImage::new([Frame::new(frame)])),
            yaw,
            zoom,
            limited: limited || (pose.is_some() && sample.is_none()),
            pose,
            options,
        }
    }
}

pub(crate) fn selected_mesh(mesh: Arc<Mesh>, hidden: &BTreeSet<usize>) -> Arc<Mesh> {
    if hidden.is_empty() {
        return mesh;
    }
    Arc::new(Mesh {
        vertices: mesh.vertices.clone(),
        rig: mesh.rig.clone(),
        primitives: mesh
            .primitives
            .iter()
            .enumerate()
            .filter(|(i, _)| !hidden.contains(i))
            .map(|(_, p)| p.clone())
            .collect(),
    })
}

pub(super) fn load_skeleton(
    mut id: u32,
    read: &mut impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> io::Result<Rig> {
    let mut chain = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    loop {
        if chain.len() >= 16 || !seen.insert(id) {
            return Err(io::Error::other("cyclic or excessive skeleton chain"));
        }
        let rig = Rig::from_skel(&read(id)?)?;
        let parent = rig.parent_skeleton;
        chain.push(rig);
        match parent {
            Some(parent) => id = parent,
            None => break,
        }
    }
    let mut rig = chain.pop().expect("read skeleton");
    for child in chain.into_iter().rev() {
        rig.merge_child(child);
    }
    Ok(rig)
}

fn texture_id(primitive: &wow_export_core::model::Primitive) -> Option<u32> {
    primitive
        .materials
        .iter()
        .flat_map(|m| m.texture_ids.iter())
        .copied()
        .find(|&id| id != 0)
}
fn draw_line(image: &mut RgbaImage, a: [f64; 3], b: [f64; 3], color: Rgba<u8>) {
    if !a.iter().chain(b.iter()).all(|v| v.is_finite()) {
        return;
    }
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    // ponytail: cap projected line work even for a model with extreme pivots.
    let steps = dx.abs().max(dy.abs()).ceil().clamp(1., 512.) as usize;
    for step in 0..=steps {
        let t = step as f64 / steps as f64;
        let x = (a[0] + dx * t).round();
        let y = (a[1] + dy * t).round();
        if (0.0..f64::from(SIDE)).contains(&x) && (0.0..f64::from(SIDE)).contains(&y) {
            image.put_pixel(x as u32, y as u32, color);
        }
    }
}
fn rasterize(
    mesh: &Mesh,
    textures: &BTreeMap<u32, RgbaImage>,
    hidden: &BTreeSet<usize>,
    yaw: i32,
    zoom: f32,
    sample: Option<&crate::pose::PoseSample>,
    options: PreviewOptions,
) -> (RgbaImage, bool) {
    let mut image = RgbaImage::from_pixel(
        SIDE,
        SIDE,
        Rgba([0, 0, 0, if options.background { 255 } else { 0 }]),
    );
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for vertex in &mesh.vertices {
        for (i, &value) in vertex.position.iter().enumerate() {
            min[i] = min[i].min(f64::from(value));
            max[i] = max[i].max(f64::from(value));
        }
    }
    let center: [f64; 3] = std::array::from_fn(|i| (min[i] + max[i]) * 0.5);
    let radius = min
        .iter()
        .zip(max)
        .map(|(&min, max)| (max - min).powi(2))
        .sum::<f64>()
        .sqrt()
        .max(0.0001)
        * 0.5;
    let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
    let (pitch_sin, pitch_cos) = 20f64.to_radians().sin_cos();
    let project = |position: [f32; 3]| {
        let [x, y, z] = std::array::from_fn(|i| (f64::from(position[i]) - center[i]) / radius);
        let (x, z) = (x * cos + z * sin, z * cos - x * sin);
        let (y, z) = (y * pitch_cos - z * pitch_sin, y * pitch_sin + z * pitch_cos);
        let scale = f64::from(SIDE) * f64::from(zoom) / (3.0 - z).max(0.2);
        [
            f64::from(SIDE) / 2.0 + x * scale,
            f64::from(SIDE) / 2.0 - y * scale,
            z,
        ]
    };
    let projected: Vec<_> = mesh
        .vertices
        .iter()
        .enumerate()
        .map(|(i, v)| project(sample.map_or(v.position, |s| s.vertices[i])))
        .collect();
    if options.grid && min.iter().all(|v| v.is_finite()) && radius.is_finite() {
        let (cx, cy, cz) = (center[0] as f32, min[1] as f32, center[2] as f32);
        let extent = (radius as f32).max(0.0001);
        for i in -5..=5 {
            let offset = extent * i as f32 / 5.;
            let color = Rgba(if i == 0 {
                [105, 105, 105, 255]
            } else {
                [65, 65, 65, 255]
            });
            draw_line(
                &mut image,
                project([cx - extent, cy, cz + offset]),
                project([cx + extent, cy, cz + offset]),
                color,
            );
            draw_line(
                &mut image,
                project([cx + offset, cy, cz - extent]),
                project([cx + offset, cy, cz + extent]),
                color,
            );
        }
    }
    let triangles: usize = mesh
        .primitives
        .iter()
        .enumerate()
        .filter(|(i, _)| !hidden.contains(i))
        .map(|(_, p)| p.indices.len() / 3)
        .sum();
    let stride = triangles.div_ceil(MAX_TRIANGLES).max(1);
    let mut z_buffer = vec![f64::NEG_INFINITY; SIDE as usize * SIDE as usize];
    let mut tests = 0usize;
    let mut triangle_index = 0usize;
    let edge = |a: [f64; 3], b: [f64; 3], x: f64, y: f64| {
        (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
    };
    let mut limited = stride > 1;
    'groups: for (group, primitive) in mesh.primitives.iter().enumerate() {
        if hidden.contains(&group) {
            continue;
        }
        let palette = [
            [95, 180, 245],
            [180, 205, 95],
            [225, 130, 175],
            [95, 215, 175],
        ];
        let color = palette[group % palette.len()];
        let texture = if options.textures && !options.wireframe {
            texture_id(primitive).and_then(|id| textures.get(&id))
        } else {
            None
        };
        let alpha_test = primitive
            .materials
            .first()
            .is_some_and(|m| m.blend_mode != 0);
        for [a, b, c] in primitive.indices.as_chunks::<3>().0 {
            triangle_index += 1;
            if !(triangle_index - 1).is_multiple_of(stride) {
                continue;
            }
            let uv = [a, b, c].map(|index| mesh.vertices[*index as usize].uv);
            let [a, b, c] = [a, b, c].map(|index| projected[*index as usize]);
            let area = edge(a, b, c[0], c[1]);
            if area.abs() < 0.001 {
                continue;
            }
            let min_x = a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize;
            let min_y = a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize;
            let max_x = a[0]
                .max(b[0])
                .max(c[0])
                .ceil()
                .clamp(0.0, f64::from(SIDE) - 1.0) as usize;
            let max_y = a[1]
                .max(b[1])
                .max(c[1])
                .ceil()
                .clamp(0.0, f64::from(SIDE) - 1.0) as usize;
            if min_x > max_x || min_y > max_y {
                continue;
            }
            tests += (max_x - min_x + 1) * (max_y - min_y + 1);
            if tests > MAX_PIXEL_TESTS {
                limited = true;
                break 'groups;
            }
            let altitudes = if options.wireframe {
                [(b, c), (c, a), (a, b)]
                    .map(|(p, q)| area.abs() / (p[0] - q[0]).hypot(p[1] - q[1]).max(0.0001))
            } else {
                [0.; 3]
            };
            let shade = (0.72 + (area.abs() / 200.0).min(0.28)).min(1.0);
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let (x_f, y_f) = (x as f64 + 0.5, y as f64 + 0.5);
                    let w = [
                        edge(b, c, x_f, y_f) / area,
                        edge(c, a, x_f, y_f) / area,
                        edge(a, b, x_f, y_f) / area,
                    ];
                    if w.iter().any(|&w| w < 0.0) {
                        continue;
                    }
                    if options.wireframe && (0..3).all(|i| w[i] * altitudes[i] > 1.1) {
                        continue;
                    }
                    let depth = w[0] * a[2] + w[1] * b[2] + w[2] * c[2];
                    let pixel = y * SIDE as usize + x;
                    if depth > z_buffer[pixel] {
                        let color = if let Some(texture) = texture {
                            let q = [a, b, c].map(|p| 1. / (3. - p[2]).max(0.2));
                            let weights = [0, 1, 2].map(|i| w[i] * q[i]);
                            let sum: f64 = weights.iter().sum();
                            let coord = |axis: usize| {
                                (0..3)
                                    .map(|i| weights[i] * f64::from(uv[i][axis]))
                                    .sum::<f64>()
                                    / sum
                            };
                            let x = (coord(0).rem_euclid(1.) * f64::from(texture.width())) as u32;
                            let y = (coord(1).rem_euclid(1.) * f64::from(texture.height())) as u32;
                            let [r, g, b, alpha] = texture
                                .get_pixel(x.min(texture.width() - 1), y.min(texture.height() - 1))
                                .0;
                            if alpha_test && alpha < 128 {
                                continue;
                            }
                            [b, g, r]
                        } else {
                            color
                        };
                        z_buffer[pixel] = depth;
                        image.put_pixel(
                            x as u32,
                            y as u32,
                            Rgba([
                                (f64::from(color[0]) * shade) as u8,
                                (f64::from(color[1]) * shade) as u8,
                                (f64::from(color[2]) * shade) as u8,
                                255,
                            ]),
                        );
                    }
                }
            }
        }
    }
    if options.bones {
        for (i, bone) in mesh.rig.bones.iter().enumerate().take(4096) {
            let point = |index: usize| {
                project(sample.map_or(mesh.rig.bones[index].pivot, |s| s.joints[index]))
            };
            let start = point(i);
            let end = bone
                .parent
                .filter(|p| *p < mesh.rig.bones.len())
                .map_or(start, point);
            draw_line(&mut image, start, end, Rgba([0x36, 0xe3, 0xff, 255]));
        }
        limited |= mesh.rig.bones.len() > 4096;
    }
    (image, limited)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_export_core::model::{Primitive, Vertex};

    #[test]
    fn model_preview_rotates_actual_triangle() {
        let vertices = [[-1., -1., 0.], [1., -1., 0.], [0., 1., 0.]]
            .into_iter()
            .map(|position| Vertex {
                position,
                normal: [0., 0., 1.],
                uv: [0.; 2],
                uv2: [0.; 2],
                weights: [0; 4],
                joints: [0; 4],
            })
            .collect();
        let mut mesh = Mesh {
            vertices,
            rig: Default::default(),
            primitives: vec![Primitive {
                name: "triangle".into(),
                indices: vec![0, 1, 2],
                materials: vec![],
            }],
        };
        let options = PreviewOptions {
            grid: false,
            ..Default::default()
        };
        let (front, limited) = rasterize(
            &mesh,
            &BTreeMap::new(),
            &BTreeSet::new(),
            0,
            1.,
            None,
            options,
        );
        assert!(!limited);
        assert!(front.pixels().any(|pixel| pixel.0 != [0, 0, 0, 0]));
        assert_ne!(
            front,
            rasterize(
                &mesh,
                &BTreeMap::new(),
                &BTreeSet::new(),
                45,
                1.0,
                None,
                options
            )
            .0
        );
        mesh.primitives[0]
            .materials
            .push(wow_export_core::model::MaterialLayer {
                flags: 0,
                blend_mode: 1,
                shader_id: 0,
                texture_ids: vec![7],
            });
        let textures = BTreeMap::from([(7, RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 255])))]);
        let textured = rasterize(&mesh, &textures, &BTreeSet::new(), 0, 1., None, options).0;
        assert!(
            textured
                .pixels()
                .any(|p| p[0] == 0 && p[1] == 0 && p[2] > 180)
        );
        assert!(
            rasterize(&mesh, &textures, &BTreeSet::from([0]), 0, 1., None, options)
                .0
                .pixels()
                .all(|p| p.0 == [0, 0, 0, 0])
        );
        assert!(
            selected_mesh(Arc::new(mesh.clone()), &BTreeSet::from([0]))
                .primitives
                .is_empty()
        );
        let wire = rasterize(
            &mesh,
            &textures,
            &BTreeSet::new(),
            0,
            1.,
            None,
            PreviewOptions {
                wireframe: true,
                ..options
            },
        )
        .0;
        assert!(
            wire.pixels().filter(|p| p[3] != 0).count()
                < textured.pixels().filter(|p| p[3] != 0).count()
        );
        assert_ne!(
            textured,
            rasterize(
                &mesh,
                &textures,
                &BTreeSet::new(),
                0,
                1.,
                None,
                PreviewOptions {
                    textures: false,
                    ..options
                }
            )
            .0
        );
        assert_ne!(
            textured,
            rasterize(
                &mesh,
                &textures,
                &BTreeSet::new(),
                0,
                1.,
                None,
                PreviewOptions {
                    grid: true,
                    ..options
                }
            )
            .0
        );
        assert!(
            rasterize(
                &mesh,
                &textures,
                &BTreeSet::new(),
                0,
                1.,
                None,
                PreviewOptions {
                    background: true,
                    ..options
                }
            )
            .0
            .pixels()
            .all(|p| p[3] == 255)
        );
        mesh.rig.bones = vec![
            wow_export_core::model::Bone {
                name_crc: 0,
                parent: None,
                pivot: [-0.5, 0., 0.],
            },
            wow_export_core::model::Bone {
                name_crc: 0,
                parent: Some(0),
                pivot: [0.5, 0., 0.],
            },
        ];
        assert!(
            rasterize(
                &mesh,
                &textures,
                &BTreeSet::new(),
                0,
                1.,
                None,
                PreviewOptions {
                    bones: true,
                    ..options
                }
            )
            .0
            .pixels()
            .any(|p| p.0 == [0x36, 0xe3, 0xff, 255])
        );
        let masked = BTreeMap::from([(7, RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 0])))]);
        assert!(
            rasterize(&mesh, &masked, &BTreeSet::new(), 0, 1., None, options)
                .0
                .pixels()
                .all(|p| p.0 == [0, 0, 0, 0])
        );
    }
}

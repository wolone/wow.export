//! Bounded static shaded preview for the Windows GPUI image backend.
use gpui::RenderImage;
use image::{Frame, Rgba, RgbaImage};
use std::{io, sync::Arc};
use wow_export_core::model::{M2, Mesh, Rig, Wmo};

const SIDE: u32 = 256;
const MAX_TRIANGLES: usize = 30_000;
const MAX_PIXEL_TESTS: usize = 8_000_000;

pub struct ModelPreview {
    pub mesh: Arc<Mesh>,
    pub image: Arc<RenderImage>,
    pub yaw: i32,
    pub zoom: f32,
    pub limited: bool,
    pub pose: Option<(usize, u32)>,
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
            Wmo::parse(bytes)?.mesh(read)?
        };
        Ok(Self::new(Arc::new(mesh), 0, 1.0))
    }

    pub fn new(mesh: Arc<Mesh>, yaw: i32, zoom: f32) -> Self {
        Self::at_pose(mesh, yaw, zoom, None)
    }

    pub fn at_pose(mesh: Arc<Mesh>, yaw: i32, zoom: f32, pose: Option<(usize, u32)>) -> Self {
        let zoom = zoom.clamp(0.5, 2.5);
        let positions = pose.and_then(|(clip, time)| crate::pose::positions(&mesh, clip, time));
        let (frame, limited) = rasterize(&mesh, yaw, zoom, positions.as_deref());
        Self {
            mesh,
            image: Arc::new(RenderImage::new([Frame::new(frame)])),
            yaw,
            zoom,
            limited: limited || (pose.is_some() && positions.is_none()),
            pose,
        }
    }
}

fn load_skeleton(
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

fn rasterize(
    mesh: &Mesh,
    yaw: i32,
    zoom: f32,
    positions: Option<&[[f32; 3]]>,
) -> (RgbaImage, bool) {
    let mut image = RgbaImage::from_pixel(SIDE, SIDE, Rgba([34, 28, 23, 255]));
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
    let projected: Vec<[f64; 3]> = mesh
        .vertices
        .iter()
        .enumerate()
        .map(|(i, vertex)| {
            let position = positions.map_or(vertex.position, |positions| positions[i]);
            let [x, y, z] = std::array::from_fn(|i| (f64::from(position[i]) - center[i]) / radius);
            let (x, z) = (x * cos + z * sin, z * cos - x * sin);
            let (y, z) = (y * pitch_cos - z * pitch_sin, y * pitch_sin + z * pitch_cos);
            let scale = f64::from(SIDE) * f64::from(zoom) / (3.0 - z).max(0.2);
            [
                f64::from(SIDE) / 2.0 + x * scale,
                f64::from(SIDE) / 2.0 - y * scale,
                z,
            ]
        })
        .collect();
    let triangles = mesh.triangle_count();
    let stride = triangles.div_ceil(MAX_TRIANGLES).max(1);
    let mut z_buffer = vec![f64::NEG_INFINITY; SIDE as usize * SIDE as usize];
    let mut tests = 0usize;
    let mut triangle_index = 0usize;
    let edge = |a: [f64; 3], b: [f64; 3], x: f64, y: f64| {
        (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
    };
    for (group, primitive) in mesh.primitives.iter().enumerate() {
        let palette = [
            [95, 180, 245],
            [180, 205, 95],
            [225, 130, 175],
            [95, 215, 175],
        ];
        let color = palette[group % palette.len()];
        for [a, b, c] in primitive.indices.as_chunks::<3>().0 {
            triangle_index += 1;
            if !(triangle_index - 1).is_multiple_of(stride) {
                continue;
            }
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
                return (image, true);
            }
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
                    let depth = w[0] * a[2] + w[1] * b[2] + w[2] * c[2];
                    let pixel = y * SIDE as usize + x;
                    if depth > z_buffer[pixel] {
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
    (image, stride > 1)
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
        let mesh = Mesh {
            vertices,
            rig: Default::default(),
            primitives: vec![Primitive {
                name: "triangle".into(),
                indices: vec![0, 1, 2],
                materials: vec![],
            }],
        };
        let (front, limited) = rasterize(&mesh, 0, 1.0, None);
        assert!(!limited);
        assert!(front.pixels().any(|pixel| pixel.0 != [34, 28, 23, 255]));
        assert_ne!(front, rasterize(&mesh, 45, 1.0, None).0);
    }
}

//! CPU skinning for the bounded model animation preview, reusing euclid transforms.
use euclid::default::{Point3D, Rotation3D, Transform3D, Vector3D};
use wow_export_core::model::{Mesh, TrackPath};

const MAX_ANIMATED_VERTICES: usize = 200_000;

pub struct PoseSample {
    pub vertices: Vec<[f32; 3]>,
    pub joints: Vec<[f32; 3]>,
}
pub fn sample_pose(mesh: &Mesh, clip: usize, time: u32) -> Option<PoseSample> {
    sample_skin(mesh, clip, time, None)
}

/// Apply the current pose without changing UVs, groups, or the bind model.
pub fn bake_pose(mesh: &mut Mesh, clip: usize, time: u32) -> Option<()> {
    let mut normals = Vec::with_capacity(mesh.vertices.len().min(MAX_ANIMATED_VERTICES));
    let sample = sample_skin(mesh, clip, time, Some(&mut normals))?;
    for ((vertex, position), normal) in mesh.vertices.iter_mut().zip(sample.vertices).zip(normals) {
        vertex.position = position;
        vertex.normal = normal;
    }
    Some(())
}

fn sample_skin(
    mesh: &Mesh,
    clip: usize,
    time: u32,
    mut normals: Option<&mut Vec<[f32; 3]>>,
) -> Option<PoseSample> {
    if mesh.vertices.len() > MAX_ANIMATED_VERTICES || mesh.rig.bones.is_empty() {
        return None;
    }
    let rig = &mesh.rig;
    let clip = rig.clips.get(clip)?;
    if clip.channels.is_empty() {
        return None;
    }
    let mut translations: Vec<_> = (0..rig.bones.len()).map(|i| rig.local_pivot(i)).collect();
    let mut rotations = vec![[0., 0., 0., 1.]; rig.bones.len()];
    let mut scales = vec![[1.; 3]; rig.bones.len()];
    for channel in &clip.channels {
        let value = channel.sample(time);
        let i = channel.bone;
        match channel.path {
            TrackPath::Translation => {
                for j in 0..3 {
                    translations[i][j] += value[j]
                }
            }
            TrackPath::Rotation => rotations[i] = value,
            TrackPath::Scale => scales[i].copy_from_slice(&value[..3]),
        }
    }
    let local: Vec<_> = (0..rig.bones.len())
        .map(|i| {
            let [x, y, z] = translations[i];
            let [sx, sy, sz] = scales[i];
            let [qx, qy, qz, qw] = rotations[i];
            Transform3D::scale(sx, sy, sz)
                .then(&Rotation3D::unit_quaternion(qx, qy, qz, qw).to_transform())
                .then_translate(Vector3D::new(x, y, z))
        })
        .collect();
    let mut world: Vec<Option<Transform3D<f32>>> = vec![None; rig.bones.len()];
    for i in 0..rig.bones.len() {
        let mut chain = Vec::new();
        let mut current = Some(i);
        while let Some(index) = current {
            if world[index].is_some() {
                break;
            }
            if chain.len() >= rig.bones.len() {
                return None;
            }
            chain.push(index);
            current = rig.bones[index].parent;
        }
        for index in chain.into_iter().rev() {
            world[index] = Some(match rig.bones[index].parent {
                Some(parent) => local[index].then(&world.get(parent).copied().flatten()?),
                None => local[index],
            });
        }
    }
    let joints = world
        .iter()
        .map(|transform| {
            let point = transform
                .as_ref()?
                .transform_point3d(Point3D::new(0., 0., 0.))?;
            let p = [point.x, point.y, point.z];
            p.iter().all(|v| v.is_finite()).then_some(p)
        })
        .collect::<Option<Vec<_>>>()?;
    let vertices = mesh
        .vertices
        .iter()
        .map(|vertex| {
            let mut position = [0.; 3];
            let mut normal = [0.; 3];
            let mut sum = 0.;
            for (&joint, &weight) in vertex.joints.iter().zip(&vertex.weights) {
                if weight == 0 {
                    continue;
                }
                let i = joint as usize;
                let bone = rig.bones.get(i)?;
                let [x, y, z] = std::array::from_fn(|i| vertex.position[i] - bone.pivot[i]);
                let point = world[i]?.transform_point3d(Point3D::new(x, y, z))?;
                let weight = f32::from(weight);
                for (i, value) in [point.x, point.y, point.z].into_iter().enumerate() {
                    position[i] += value * weight;
                }
                // Match the original renderer's baked mat3 normal transform, with
                // normalized weighted vectors and no translation.
                if normals.is_some() {
                    let [nx, ny, nz] = vertex.normal;
                    let n = world[i]?.transform_vector3d(Vector3D::new(nx, ny, nz));
                    for (j, value) in [n.x, n.y, n.z].into_iter().enumerate() {
                        normal[j] += value * weight;
                    }
                }
                sum += weight;
            }
            if sum == 0. {
                if let Some(normals) = normals.as_deref_mut() {
                    normals.push(vertex.normal);
                }
                return Some(vertex.position);
            }
            if let Some(normals) = normals.as_deref_mut() {
                let length = normal.iter().map(|v| v * v).sum::<f32>().sqrt();
                if !length.is_finite() {
                    return None;
                }
                normals.push(if length > 0.0001 {
                    normal.map(|v| v / length)
                } else {
                    vertex.normal
                });
            }
            let position = position.map(|v| v / sum);
            position.iter().all(|v| v.is_finite()).then_some(position)
        })
        .collect::<Option<Vec<_>>>()?;
    Some(PoseSample { vertices, joints })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_export_core::model::{Bone, Channel, Clip, Primitive, Rig, Vertex};
    #[test]
    fn baked_pose_rotates_normals_and_preserves_source_uvs() {
        let mut rig = Rig::default();
        rig.bones.push(Bone {
            name_crc: 0,
            parent: None,
            pivot: [0.; 3],
        });
        rig.clips.push(Clip {
            id: 1,
            variation: 0,
            duration_ms: 1000,
            flags: 0,
            channels: vec![
                Channel {
                    bone: 0,
                    path: TrackPath::Rotation,
                    step: false,
                    times: vec![0, 1000],
                    values: vec![
                        [0., 0., 0., 1.],
                        [
                            0.,
                            0.,
                            std::f32::consts::FRAC_1_SQRT_2,
                            std::f32::consts::FRAC_1_SQRT_2,
                        ],
                    ],
                },
                Channel {
                    bone: 0,
                    path: TrackPath::Translation,
                    step: false,
                    times: vec![0, 1000],
                    values: vec![[0.; 4], [2., 0., 0., 0.]],
                },
            ],
        });
        let mut mesh = Mesh {
            rig,
            vertices: vec![
                Vertex {
                    position: [1., 0., 0.],
                    normal: [1., 0., 0.],
                    uv: [0.5, 0.7],
                    uv2: [0.; 2],
                    weights: [255, 0, 0, 0],
                    joints: [0; 4],
                },
                Vertex {
                    position: [3., 4., 5.],
                    normal: [0., 1., 0.],
                    uv: [0.; 2],
                    uv2: [0.; 2],
                    weights: [0; 4],
                    joints: [0; 4],
                },
            ],
            primitives: vec![],
        };
        let original = mesh.clone();
        bake_pose(&mut mesh, 0, 1000).unwrap();
        for (actual, expected) in mesh.vertices[0].position.into_iter().zip([2., 1., 0.]) {
            assert!((actual - expected).abs() < 0.0001);
        }
        for (actual, expected) in mesh.vertices[0].normal.into_iter().zip([0., 1., 0.]) {
            assert!((actual - expected).abs() < 0.0001);
        }
        assert_eq!(mesh.vertices[0].uv, original.vertices[0].uv);
        assert_eq!(mesh.vertices[1].position, original.vertices[1].position);
        assert_eq!(mesh.vertices[1].normal, original.vertices[1].normal);
        assert_eq!(original.vertices[0].position, [1., 0., 0.]);
    }

    #[test]
    fn skinned_pose_interpolates_parent_translation() {
        let mut rig = Rig::default();
        rig.bones = vec![
            Bone {
                name_crc: 0,
                parent: None,
                pivot: [0.; 3],
            },
            Bone {
                name_crc: 0,
                parent: Some(0),
                pivot: [1., 0., 0.],
            },
        ];
        rig.clips.push(Clip {
            id: 0,
            variation: 0,
            duration_ms: 1000,
            flags: 0,
            channels: vec![Channel {
                bone: 0,
                path: TrackPath::Translation,
                step: false,
                times: vec![0, 1000],
                values: vec![[0.; 4], [2., 0., 0., 0.]],
            }],
        });
        let mesh = Mesh {
            vertices: vec![Vertex {
                position: [1., 0., 0.],
                normal: [0., 1., 0.],
                uv: [0.; 2],
                uv2: [0.; 2],
                weights: [255, 0, 0, 0],
                joints: [1, 0, 0, 0],
            }],
            primitives: vec![Primitive {
                name: "point".into(),
                indices: vec![0, 0, 0],
                materials: vec![],
            }],
            rig,
        };
        assert_eq!(sample_pose(&mesh, 0, 0).unwrap().vertices[0], [1., 0., 0.]);
        let sample = sample_pose(&mesh, 0, 500).unwrap();
        assert_eq!(sample.vertices[0], [2., 0., 0.]);
        assert_eq!(sample.joints, [[1., 0., 0.], [2., 0., 0.]]);
    }
}

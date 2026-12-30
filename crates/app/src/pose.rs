//! CPU skinning for the bounded model animation preview, reusing euclid transforms.
use euclid::default::{Point3D, Rotation3D, Transform3D, Vector3D};
use wow_export_core::model::{Channel, Mesh, TrackPath};

const MAX_ANIMATED_VERTICES: usize = 200_000;

pub struct PoseSample {
    pub vertices: Vec<[f32; 3]>,
    pub joints: Vec<[f32; 3]>,
}
pub fn sample_pose(mesh: &Mesh, clip: usize, time: u32) -> Option<PoseSample> {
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
        let value = sample(channel, time);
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
                sum += weight;
            }
            if sum == 0. {
                return Some(vertex.position);
            }
            let position = position.map(|v| v / sum);
            position.iter().all(|v| v.is_finite()).then_some(position)
        })
        .collect::<Option<Vec<_>>>()?;
    Some(PoseSample { vertices, joints })
}

fn sample(channel: &Channel, time: u32) -> [f32; 4] {
    let right = channel.times.partition_point(|&key| key <= time);
    if right == 0 {
        return channel.values[0];
    }
    let left = right - 1;
    if right == channel.times.len() || channel.step {
        return channel.values[left];
    }
    let fraction =
        (time - channel.times[left]) as f32 / (channel.times[right] - channel.times[left]) as f32;
    let (a, b) = (channel.values[left], channel.values[right]);
    if channel.path == TrackPath::Rotation {
        let q = Rotation3D::unit_quaternion(a[0], a[1], a[2], a[3]);
        let r = Rotation3D::unit_quaternion(b[0], b[1], b[2], b[3]);
        let result = q.slerp(&r, fraction);
        [result.i, result.j, result.k, result.r]
    } else {
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * fraction)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_export_core::model::{Bone, Clip, Primitive, Rig, Vertex};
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

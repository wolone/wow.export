//! M2 and standalone SKEL bone hierarchy and animation tracks.
use super::{array, chunks, float, get, invalid, required, u16_at, u32_at, vector};
use std::io;

const MAX_BONES: usize = 4096;
const MAX_CLIPS: usize = 4096;
const MAX_KEYS: usize = 2_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub parent: Option<usize>,
    pub pivot: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackPath {
    Translation,
    Rotation,
    Scale,
}

impl TrackPath {
    pub fn components(self) -> usize {
        if self == Self::Rotation { 4 } else { 3 }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Translation => "translation",
            Self::Rotation => "rotation",
            Self::Scale => "scale",
        }
    }
    fn stride(self) -> usize {
        if self == Self::Rotation { 8 } else { 12 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub bone: usize,
    pub path: TrackPath,
    pub step: bool,
    pub times: Vec<u32>,
    pub values: Vec<[f32; 4]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: u16,
    pub variation: u16,
    pub duration_ms: u32,
    pub flags: u32,
    pub channels: Vec<Channel>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rig {
    pub bones: Vec<Bone>,
    pub clips: Vec<Clip>,
    pub parent_skeleton: Option<u32>,
    pub unsupported_tracks: usize,
}

impl Rig {
    pub(super) fn parse(
        body: &[u8],
        bone_header: usize,
        sequences: &[u8],
        sequence_header: usize,
    ) -> io::Result<Self> {
        let bone_data = array(body, bone_header, 88, MAX_BONES)?.as_chunks::<88>().0;
        let sequence_data = array(sequences, sequence_header, 64, MAX_CLIPS)?
            .as_chunks::<64>()
            .0;
        let mut clips: Vec<_> = sequence_data
            .iter()
            .map(|sequence| Clip {
                id: u16_at(sequence, 0),
                variation: u16_at(sequence, 2),
                duration_ms: u32_at(sequence, 4),
                flags: u32_at(sequence, 12),
                channels: Vec::new(),
            })
            .collect();
        let mut bones = Vec::new();
        let mut unsupported = 0usize;
        let mut total = 0usize;
        for (bone_index, bone) in bone_data.iter().enumerate() {
            let parent = i16::from_le_bytes(bone[8..10].try_into().unwrap());
            let parent = match parent {
                -1 => None,
                p if p >= 0 && (p as usize) < bone_data.len() && p as usize != bone_index => {
                    Some(p as usize)
                }
                _ => return Err(invalid("M2 bone parent out of range")),
            };
            bones.push(Bone {
                parent,
                pivot: vector(bone, 76)?,
            });
            for (offset, path) in [
                (16, TrackPath::Translation),
                (36, TrackPath::Rotation),
                (56, TrackPath::Scale),
            ] {
                let track = &bone[offset..offset + 20];
                let interpolation = u16_at(track, 0);
                let global = u16_at(track, 2);
                let times = descriptor_table(body, &track[4..12])?;
                let values = descriptor_table(body, &track[12..20])?;
                if times.len() != values.len() {
                    return Err(invalid("M2 track timestamp/value table mismatch"));
                }
                if times.is_empty() {
                    continue;
                }
                if interpolation > 1 || global != u16::MAX {
                    unsupported += 1;
                    continue;
                }
                for (i, (ts, vs)) in times.iter().zip(values).enumerate() {
                    let count = u32_at(ts, 0) as usize;
                    if count != u32_at(vs, 0) as usize {
                        return Err(invalid("M2 keyframe timestamp/value count mismatch"));
                    }
                    if count == 0 {
                        continue;
                    }
                    let Some(clip) = clips.get_mut(i) else {
                        unsupported += 1;
                        continue;
                    };
                    if clip.flags & 0x20 == 0 {
                        unsupported += 1;
                        continue;
                    }
                    total = total
                        .checked_add(count)
                        .filter(|&total| total <= MAX_KEYS)
                        .ok_or_else(|| invalid("M2 keyframe budget exceeded"))?;
                    let timestamps = range(body, ts, 4)?.as_chunks::<4>().0;
                    let raw = range(body, vs, path.stride())?;
                    let mut channel = Channel {
                        bone: bone_index,
                        path,
                        step: interpolation == 0,
                        times: Vec::with_capacity(count),
                        values: Vec::with_capacity(count),
                    };
                    for (j, ts) in timestamps.iter().enumerate() {
                        let t = u32::from_le_bytes(*ts);
                        let v =
                            decode_value(&raw[j * path.stride()..(j + 1) * path.stride()], path)?;
                        if let Some(&previous) = channel.times.last() {
                            if t < previous {
                                return Err(invalid("M2 keyframes not ordered"));
                            }
                            if t == previous {
                                *channel.values.last_mut().unwrap() = v;
                                continue;
                            }
                        }
                        channel.times.push(t);
                        channel.values.push(v);
                    }
                    clip.channels.push(channel);
                }
            }
        }
        for index in 0..bones.len() {
            let mut parent = bones[index].parent;
            for _ in 0..bones.len() {
                match parent {
                    Some(p) => parent = bones[p].parent,
                    None => break,
                }
            }
            if parent.is_some() {
                return Err(invalid("cyclic M2 bone hierarchy"));
            }
        }
        Ok(Self {
            bones,
            clips,
            parent_skeleton: None,
            unsupported_tracks: unsupported,
        })
    }

    pub fn from_skel(bytes: &[u8]) -> io::Result<Self> {
        let chunks = chunks(bytes)?;
        let bones = required(&chunks, b"SKB1")?;
        let sequences = required(&chunks, b"SKS1")?;
        if bones.len() < 8 || sequences.len() < 16 {
            return Err(invalid("truncated SKEL headers"));
        }
        let mut rig = Self::parse(bones, 0, sequences, 8)?;
        if let Some(parent) = get(&chunks, b"SKPD") {
            if parent.len() < 12 {
                return Err(invalid("truncated SKPD"));
            }
            rig.parent_skeleton = Some(u32_at(parent, 8)).filter(|&id| id != 0);
        }
        Ok(rig)
    }

    pub fn local_pivot(&self, index: usize) -> [f32; 3] {
        let bone = &self.bones[index];
        let parent = bone
            .parent
            .map_or([0.; 3], |parent| self.bones[parent].pivot);
        std::array::from_fn(|i| bone.pivot[i] - parent[i])
    }
}

fn descriptor_table<'a>(body: &'a [u8], descriptor: &[u8]) -> io::Result<&'a [[u8; 8]]> {
    if u32_at(descriptor, 0) as usize > MAX_CLIPS {
        return Err(invalid("M2 track clip budget exceeded"));
    }
    Ok(range(body, descriptor, 8)?.as_chunks::<8>().0)
}

fn range<'a>(body: &'a [u8], descriptor: &[u8], stride: usize) -> io::Result<&'a [u8]> {
    let count = u32_at(descriptor, 0) as usize;
    let offset = u32_at(descriptor, 4) as usize;
    if count == 0 {
        return Ok(&[]);
    }
    let end = offset
        .checked_add(
            count
                .checked_mul(stride)
                .ok_or_else(|| invalid("M2 track length overflow"))?,
        )
        .ok_or_else(|| invalid("M2 track range overflow"))?;
    body.get(offset..end)
        .ok_or_else(|| invalid("M2 track outside chunk"))
}

fn decode_value(data: &[u8], path: TrackPath) -> io::Result<[f32; 4]> {
    Ok(match path {
        TrackPath::Translation => {
            let [x, y, z] = vector(data, 0)?;
            [x, y, z, 0.]
        }
        TrackPath::Scale => [float(data, 0)?, float(data, 8)?, float(data, 4)?, 0.],
        TrackPath::Rotation => {
            let [x, y, z, w] =
                std::array::from_fn(|i| (f32::from(u16_at(data, i * 2)) - 32767.) / 32768.);
            let q = [x, z, -y, w];
            let norm = q.iter().map(|v| v * v).sum::<f32>().sqrt();
            if norm > 0.0 {
                q.map(|v| v / norm)
            } else {
                [0., 0., 0., 1.]
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn put32(data: &mut [u8], offset: usize, value: u32) {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn internal_rig_converts_pivots_and_animation_keys() {
        let mut data = vec![0; 8 + 88 + 64 + 16 + 8 + 24];
        put32(&mut data, 0, 1);
        put32(&mut data, 4, 8);
        data[16..18].copy_from_slice(&(-1i16).to_le_bytes());
        data[24..26].copy_from_slice(&1u16.to_le_bytes());
        data[26..28].copy_from_slice(&u16::MAX.to_le_bytes());
        put32(&mut data, 28, 1);
        put32(&mut data, 32, 160);
        put32(&mut data, 36, 1);
        put32(&mut data, 40, 168);
        put32(&mut data, 84, 1f32.to_bits());
        put32(&mut data, 88, 2f32.to_bits());
        put32(&mut data, 92, 3f32.to_bits());
        // Sequence data has a separate descriptor.
        let mut sequences = vec![0; 72];
        put32(&mut sequences, 0, 1);
        put32(&mut sequences, 4, 8);
        put32(&mut sequences, 12, 1000);
        put32(&mut sequences, 20, 0x20);
        put32(&mut data, 160, 2);
        put32(&mut data, 164, 176);
        put32(&mut data, 168, 2);
        put32(&mut data, 172, 184);
        put32(&mut data, 180, 1000);
        put32(&mut data, 196, 1f32.to_bits());
        put32(&mut data, 200, 2f32.to_bits());
        put32(&mut data, 204, 3f32.to_bits());
        let rig = Rig::parse(&data, 0, &sequences, 0).unwrap();
        assert_eq!(rig.bones[0].pivot, [1., 3., -2.]);
        let channel = &rig.clips[0].channels[0];
        assert_eq!(channel.times, [0, 1000]);
        assert_eq!(channel.values[1], [1., 3., -2., 0.]);
        assert_eq!(rig.local_pivot(0), [1., 3., -2.]);
    }
}

//! M2 and standalone SKEL bone hierarchy and animation tracks.
use super::{array, chunks, float, get, invalid, required, u16_at, u32_at, vector};
use euclid::default::Rotation3D;
use std::{collections::BTreeMap, io};

const MAX_BONES: usize = 4096;
const MAX_CLIPS: usize = 4096;
const MAX_KEYS: usize = 2_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name_crc: u32,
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

impl Channel {
    /// Sample a converted keyframe channel with the same interpolation as the preview.
    pub fn sample(&self, time: u32) -> [f32; 4] {
        if self.times.is_empty() || self.times.len() != self.values.len() {
            return match self.path {
                TrackPath::Translation => [0.; 4],
                TrackPath::Rotation => [0., 0., 0., 1.],
                TrackPath::Scale => [1., 1., 1., 0.],
            };
        }
        let right = self.times.partition_point(|&key| key <= time);
        if right == 0 {
            return self.values[0];
        }
        let left = right - 1;
        if right == self.times.len() || self.step {
            return self.values[left];
        }
        let fraction =
            (time - self.times[left]) as f32 / (self.times[right] - self.times[left]) as f32;
        let (a, b) = (self.values[left], self.values[right]);
        if self.path == TrackPath::Rotation {
            let q = Rotation3D::unit_quaternion(a[0], a[1], a[2], a[3]);
            let r = Rotation3D::unit_quaternion(b[0], b[1], b[2], b[3]);
            let result = q.slerp(&r, fraction);
            [result.i, result.j, result.k, result.r]
        } else {
            std::array::from_fn(|i| a[i] + (b[i] - a[i]) * fraction)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: u16,
    pub variation: u16,
    pub duration_ms: u32,
    pub flags: u32,
    pub channels: Vec<Channel>,
}

#[derive(Clone, Debug, PartialEq)]
struct Pending {
    clip: usize,
    source: (u16, u16),
    bone: usize,
    path: TrackPath,
    step: bool,
    timestamps: [u8; 8],
    values: [u8; 8],
    file: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rig {
    pub bones: Vec<Bone>,
    pub clips: Vec<Clip>,
    pub parent_skeleton: Option<u32>,
    pub unsupported_tracks: usize,
    pending: Vec<Pending>,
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
        let global_loops = if let Some(header) = sequence_header.checked_sub(8) {
            array(sequences, header, 4, MAX_CLIPS)?.as_chunks::<4>().0
        } else {
            &[]
        };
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
        let sources: Vec<_> = (0..sequence_data.len())
            .map(|i| animation_source(sequence_data, i))
            .collect();
        for (i, source) in sources.iter().enumerate() {
            if let Some(source) = source
                && *source != i
                && clips[i].duration_ms == 0
            {
                clips[i].duration_ms = u32_at(&sequence_data[*source], 4);
            }
        }
        let mut bones = Vec::new();
        let mut unsupported = sources.iter().filter(|source| source.is_none()).count();
        let mut total = 0usize;
        let mut pending = Vec::new();
        for (bone_index, bone) in bone_data.iter().enumerate() {
            let parent = bone_parent(bone, bone_index, bone_data.len())?;
            bones.push(Bone {
                name_crc: u32_at(bone, 12),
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
                if interpolation > 1 {
                    unsupported += 1;
                    continue;
                }
                for (i, (ts, vs)) in times.iter().zip(values).enumerate() {
                    let count = u32_at(ts, 0) as usize;
                    if count != u32_at(vs, 0) as usize {
                        return Err(invalid("M2 keyframe timestamp/value count mismatch"));
                    }
                    if global == u16::MAX && i >= clips.len() && count != 0 {
                        unsupported += 1;
                    }
                }
                for (i, (&source, clip)) in sources.iter().zip(&mut clips).enumerate() {
                    let Some(source) = source else { continue };
                    // Alias descriptors can explicitly override the source offsets.
                    let own = times
                        .get(i)
                        .zip(values.get(i))
                        .filter(|(ts, _)| u32_at(*ts, 0) != 0);
                    let Some((ts, vs)) = own
                        .or_else(|| times.get(source).zip(values.get(source)))
                        .or_else(|| {
                            (global != u16::MAX)
                                .then(|| times.first().zip(values.first()))
                                .flatten()
                        })
                    else {
                        continue;
                    };
                    let count = u32_at(ts, 0) as usize;
                    if count == 0 {
                        continue;
                    }
                    if count > MAX_KEYS {
                        return Err(invalid("M2 keyframe budget exceeded"));
                    }
                    let source_seq = &sequence_data[source];
                    if global != u16::MAX {
                        let Some(period) = global_loops
                            .get(usize::from(global))
                            .map(|v| u32::from_le_bytes(*v))
                        else {
                            unsupported += 1;
                            continue;
                        };
                        // Global tracks always reside in the model or skeleton. If only
                        // one descriptor exists, it applies to every animation.
                        let track = Pending {
                            clip: i,
                            source: (u16_at(source_seq, 0), u16_at(source_seq, 2)),
                            bone: bone_index,
                            path,
                            step: interpolation == 0,
                            timestamps: *ts,
                            values: *vs,
                            file: None,
                        };
                        let channel = decode_channel(body, &track)?;
                        if let Some(channel) =
                            repeat_global(&channel, period, clip.duration_ms, MAX_KEYS - total)
                        {
                            total += channel.times.len();
                            clip.channels.push(channel);
                        } else {
                            unsupported += 1;
                        }
                        continue;
                    }
                    total = total
                        .checked_add(count)
                        .filter(|&total| total <= MAX_KEYS)
                        .ok_or_else(|| invalid("M2 keyframe budget exceeded"))?;
                    let track = Pending {
                        clip: i,
                        source: (u16_at(source_seq, 0), u16_at(source_seq, 2)),
                        bone: bone_index,
                        path,
                        step: interpolation == 0,
                        timestamps: *ts,
                        values: *vs,
                        file: None,
                    };
                    if u32_at(source_seq, 12) & 0x20 == 0 {
                        pending.push(track);
                    } else {
                        clip.channels.push(decode_channel(body, &track)?);
                    }
                }
            }
        }
        validate_hierarchy(&bones)?;
        Ok(Self {
            bones,
            clips,
            parent_skeleton: None,
            unsupported_tracks: unsupported,
            pending,
        })
    }

    /// Vanilla/TBC use inclusive key ranges on one absolute timeline.
    pub(super) fn parse_legacy(body: &[u8], vanilla: bool) -> io::Result<Self> {
        let bone_header = if vanilla { 52 } else { 44 };
        let first_track = if vanilla { 12 } else { 16 };
        let stride = first_track + 84 + 12;
        let bone_data = array(body, bone_header, stride, MAX_BONES)?;
        let sequences = array(body, 28, 68, MAX_CLIPS)?.as_chunks::<68>().0;
        let global_loops = array(body, 20, 4, MAX_CLIPS)?.as_chunks::<4>().0;
        let mut rig = Self::default();
        let mut spans = Vec::with_capacity(sequences.len());
        for seq in sequences {
            let start = u32_at(seq, 4);
            let end = u32_at(seq, 8);
            let duration_ms = end
                .checked_sub(start)
                .ok_or_else(|| invalid("legacy M2 animation ends before start"))?;
            spans.push((start, end));
            rig.clips.push(Clip {
                id: u16_at(seq, 0),
                variation: u16_at(seq, 2),
                duration_ms,
                flags: u32_at(seq, 16),
                channels: Vec::new(),
            });
        }
        let mut total = 0usize;
        for (bone_index, bone) in bone_data.chunks_exact(stride).enumerate() {
            rig.bones.push(Bone {
                name_crc: if vanilla { 0 } else { u32_at(bone, 12) },
                parent: bone_parent(bone, bone_index, bone_data.len() / stride)?,
                pivot: vector(bone, first_track + 84)?,
            });
            for (index, path) in [
                TrackPath::Translation,
                TrackPath::Rotation,
                TrackPath::Scale,
            ]
            .into_iter()
            .enumerate()
            {
                let offset = first_track + index * 28;
                let track = &bone[offset..offset + 28];
                let interpolation = u16_at(track, 0);
                let count = u32_at(track, 12) as usize;
                if count != u32_at(track, 20) as usize
                    || count > MAX_KEYS
                    || u32_at(track, 4) as usize > MAX_CLIPS
                {
                    return Err(invalid("invalid legacy M2 keyframe count"));
                }
                if count == 0 {
                    continue;
                }
                if interpolation > 1 {
                    rig.unsupported_tracks += 1;
                    continue;
                }
                let global = u16_at(track, 2);
                if global != u16::MAX {
                    let Some(period) = global_loops
                        .get(usize::from(global))
                        .map(|v| u32::from_le_bytes(*v))
                    else {
                        rig.unsupported_tracks += 1;
                        continue;
                    };
                    let global_track = Pending {
                        clip: 0,
                        source: (0, 0),
                        bone: bone_index,
                        path,
                        step: interpolation == 0,
                        timestamps: track[12..20].try_into().unwrap(),
                        values: track[20..28].try_into().unwrap(),
                        file: None,
                    };
                    let channel = decode_channel(body, &global_track)?;
                    for clip in &mut rig.clips {
                        if let Some(channel) =
                            repeat_global(&channel, period, clip.duration_ms, MAX_KEYS - total)
                        {
                            total += channel.times.len();
                            clip.channels.push(channel);
                        } else {
                            rig.unsupported_tracks += 1;
                        }
                    }
                    continue;
                }
                let ranges = range(body, &track[4..12], 8)?.as_chunks::<8>().0;
                let timestamps = range(body, &track[12..20], 4)?.as_chunks::<4>().0;
                let values = range(body, &track[20..28], path.stride())?;
                let times: Vec<_> = timestamps.iter().map(|t| u32::from_le_bytes(*t)).collect();
                if times.windows(2).any(|pair| pair[0] > pair[1]) {
                    return Err(invalid("legacy M2 keyframes not ordered"));
                }
                for (clip_index, (&(start, end), clip)) in
                    spans.iter().zip(&mut rig.clips).enumerate()
                {
                    let (first, last) = if let Some(range) = ranges.get(clip_index) {
                        let first = u32_at(range, 0) as usize;
                        let last = u32_at(range, 4) as usize;
                        if first > last || last >= count {
                            return Err(invalid("legacy M2 key range outside track"));
                        }
                        (first, last + 1)
                    } else {
                        (0, count)
                    };
                    let selected = &times[first..last];
                    let (from, to) = if selected.len() == 1 {
                        (first, last)
                    } else {
                        (
                            first + selected.partition_point(|&time| time < start),
                            first + selected.partition_point(|&time| time <= end),
                        )
                    };
                    if from == to {
                        // ponytail: no invented boundary keys; report tracks with no keys in the clip.
                        rig.unsupported_tracks += 1;
                        continue;
                    }
                    total = total
                        .checked_add(to - from)
                        .filter(|&n| n <= MAX_KEYS)
                        .ok_or_else(|| invalid("M2 keyframe budget exceeded"))?;
                    let mut channel = Channel {
                        bone: bone_index,
                        path,
                        step: interpolation == 0,
                        times: Vec::new(),
                        values: Vec::new(),
                    };
                    for (i, &absolute) in times.iter().enumerate().take(to).skip(from) {
                        let time = if selected.len() == 1 {
                            0
                        } else {
                            absolute - start
                        };
                        let value = decode_value(
                            &values[i * path.stride()..(i + 1) * path.stride()],
                            path,
                        )?;
                        if channel.times.last() == Some(&time) {
                            *channel.values.last_mut().unwrap() = value;
                        } else {
                            channel.times.push(time);
                            channel.values.push(value);
                        }
                    }
                    clip.channels.push(channel);
                }
            }
        }
        validate_hierarchy(&rig.bones)?;
        Ok(rig)
    }

    pub fn from_skel(bytes: &[u8]) -> io::Result<Self> {
        let chunks = chunks(bytes)?;
        let bones = required(&chunks, b"SKB1")?;
        let sequences = required(&chunks, b"SKS1")?;
        if bones.len() < 8 || sequences.len() < 16 {
            return Err(invalid("truncated SKEL headers"));
        }
        let mut rig = Self::parse(bones, 0, sequences, 8)?;
        rig.bind_afids(get(&chunks, b"AFID"))?;
        if let Some(parent) = get(&chunks, b"SKPD") {
            if parent.len() < 12 {
                return Err(invalid("truncated SKPD"));
            }
            rig.parent_skeleton = Some(u32_at(parent, 8)).filter(|&id| id != 0);
        }
        Ok(rig)
    }

    pub(super) fn bind_afids(&mut self, bytes: Option<&[u8]>) -> io::Result<()> {
        let (entries, tail) = bytes.unwrap_or(&[]).as_chunks::<8>();
        if !tail.is_empty() || entries.len() > MAX_CLIPS * 4 {
            return Err(invalid("invalid AFID table"));
        }
        let files: BTreeMap<_, _> = entries
            .iter()
            .map(|entry| ((u16_at(entry, 0), u16_at(entry, 2)), u32_at(entry, 4)))
            .collect();
        for pending in &mut self.pending {
            pending.file = files.get(&pending.source).copied().filter(|&id| id != 0);
        }
        Ok(())
    }

    /// Unique external animation sources used by the WotLK named ANIM convention.
    pub(super) fn legacy_animation_sources(&self) -> std::collections::BTreeSet<(u16, u16)> {
        self.pending.iter().map(|pending| pending.source).collect()
    }

    /// Bind WotLK named .anim files without loading their keys until preview/export.
    pub(super) fn bind_legacy_names(
        &mut self,
        stem: &str,
        mut resolve: impl FnMut(&str) -> Option<u32>,
    ) {
        let mut files = BTreeMap::new();
        for pending in &mut self.pending {
            pending.file = *files.entry(pending.source).or_insert_with(|| {
                let (id, variation) = pending.source;
                resolve(&format!("{stem}{id:04}-{variation:02}.anim")).filter(|&id| id != 0)
            });
        }
    }

    /// Resolve each external AFID once, preferring the skeleton-bone chunk over AFM2.
    /// Missing or malformed tracks are reported rather than replaced with invented keyframes.
    pub fn resolve_external(&mut self, mut read: impl FnMut(u32) -> io::Result<Vec<u8>>) -> usize {
        let mut missing = 0;
        let mut files: BTreeMap<u32, Vec<Pending>> = BTreeMap::new();
        for pending in std::mem::take(&mut self.pending) {
            if let Some(file) = pending.file {
                files.entry(file).or_default().push(pending);
            } else {
                missing += 1;
            }
        }
        for (file, tracks) in files {
            let Ok(bytes) = read(file) else {
                missing += tracks.len();
                continue;
            };
            let data = if bytes.starts_with(b"AFM2")
                || bytes.starts_with(b"AFSB")
                || bytes.starts_with(b"AFSA")
            {
                match chunks(&bytes) {
                    Ok(chunks) => get(&chunks, b"AFSB").or_else(|| get(&chunks, b"AFM2")),
                    Err(_) => None,
                }
            } else {
                Some(bytes.as_slice())
            };
            let Some(data) = data else {
                missing += tracks.len();
                continue;
            };
            for track in tracks {
                match decode_channel(data, &track) {
                    Ok(channel) => {
                        let clip = &mut self.clips[track.clip];
                        clip.channels
                            .retain(|old| old.bone != channel.bone || old.path != channel.path);
                        clip.channels.push(channel);
                    }
                    Err(_) => missing += 1,
                }
            }
        }
        missing
    }

    /// Child skeletons override matching parent channels, but retain parent fallback keys.
    pub fn merge_child(&mut self, child: Rig) {
        self.unsupported_tracks += child.unsupported_tracks;
        for (child_index, child_clip) in child.clips.into_iter().enumerate() {
            let Some(index) = self.clips.iter().position(|clip| {
                clip.id == child_clip.id && clip.variation == child_clip.variation
            }) else {
                continue;
            };
            for channel in child_clip
                .channels
                .into_iter()
                .filter(|channel| channel.bone < self.bones.len())
            {
                self.clips[index]
                    .channels
                    .retain(|old| old.bone != channel.bone || old.path != channel.path);
                self.pending.retain(|old| {
                    old.clip != index || old.bone != channel.bone || old.path != channel.path
                });
                self.clips[index].channels.push(channel);
            }
            for mut pending in child
                .pending
                .iter()
                .filter(|pending| pending.clip == child_index && pending.bone < self.bones.len())
                .cloned()
            {
                pending.clip = index;
                self.pending.retain(|old| {
                    old.clip != index || old.bone != pending.bone || old.path != pending.path
                });
                self.pending.push(pending);
            }
        }
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
    pub fn local_pivot(&self, index: usize) -> [f32; 3] {
        let bone = &self.bones[index];
        let parent = bone
            .parent
            .map_or([0.; 3], |parent| self.bones[parent].pivot);
        std::array::from_fn(|i| bone.pivot[i] - parent[i])
    }
}

// ponytail: bake global loops from phase zero per clip (the independent continuous
// clock across clip changes is not represented by glTF); use a 1ms wrap transition.
fn repeat_global(channel: &Channel, period: u32, duration: u32, budget: usize) -> Option<Channel> {
    if channel.times.is_empty() || budget == 0 {
        return None;
    }
    let mut out = Channel {
        bone: channel.bone,
        path: channel.path,
        step: channel.step,
        times: Vec::new(),
        values: Vec::new(),
    };
    if period == 0 || channel.times.len() == 1 {
        out.times.push(0);
        out.values.push(channel.values[0]);
        return Some(out);
    }
    if channel.times.last().copied()? > period {
        return None;
    }
    let cycles = u64::from(duration / period) + 1;
    let upper = cycles.checked_mul(channel.times.len() as u64 + 2)?;
    if upper > budget as u64 {
        return None;
    }
    let mut push = |time, value| {
        if out.times.last() != Some(&time) {
            out.times.push(time);
            out.values.push(value);
        }
    };
    let mut start = 0u32;
    loop {
        let end = (period - 1).min(duration - start);
        push(start, channel.sample(0));
        for (&time, &value) in channel.times.iter().zip(&channel.values) {
            if time > end {
                break;
            }
            if time != 0 {
                push(start + time, value);
            }
        }
        push(start + end, channel.sample(end));
        if duration - start < period {
            break;
        }
        start += period;
    }
    Some(out)
}

fn animation_source(sequences: &[[u8; 64]], index: usize) -> Option<usize> {
    let mut current = index;
    for _ in 0..sequences.len() {
        let source = sequences.get(current)?;
        if u32_at(source, 12) & 0x40 == 0 {
            return Some(current);
        }
        current = u16_at(source, 62) as usize;
    }
    // Invalid/cyclic aliases are unsupported, rather than making a valid mesh unusable.
    None
}

fn bone_parent(bone: &[u8], index: usize, count: usize) -> io::Result<Option<usize>> {
    match i16::from_le_bytes(bone[8..10].try_into().unwrap()) {
        -1 => Ok(None),
        p if p >= 0 && (p as usize) < count && p as usize != index => Ok(Some(p as usize)),
        _ => Err(invalid("M2 bone parent out of range")),
    }
}

fn validate_hierarchy(bones: &[Bone]) -> io::Result<()> {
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
    Ok(())
}

fn decode_channel(data: &[u8], track: &Pending) -> io::Result<Channel> {
    let path = track.path;
    let count = u32_at(&track.timestamps, 0) as usize;
    let timestamps = range(data, &track.timestamps, 4)?.as_chunks::<4>().0;
    let raw = range(data, &track.values, path.stride())?;
    let mut channel = Channel {
        bone: track.bone,
        path,
        step: track.step,
        times: Vec::with_capacity(count),
        values: Vec::with_capacity(count),
    };
    for (j, ts) in timestamps.iter().enumerate() {
        let t = u32::from_le_bytes(*ts);
        let v = decode_value(&raw[j * path.stride()..(j + 1) * path.stride()], path)?;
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
    Ok(channel)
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
    #[test]
    fn global_loop_bakes_exact_relative_keys_with_bounded_budget() {
        let channel = Channel {
            bone: 0,
            path: TrackPath::Translation,
            step: false,
            times: vec![0, 250, 500],
            values: vec![[0.; 4], [2., 0., 0., 0.], [0.; 4]],
        };
        let baked = repeat_global(&channel, 500, 1125, 100).unwrap();
        assert_eq!(baked.times, [0, 250, 499, 500, 750, 999, 1000, 1125]);
        assert_eq!(baked.sample(750), [2., 0., 0., 0.]);
        assert_eq!(baked.sample(1125), [1., 0., 0., 0.]);
        assert!(repeat_global(&channel, 500, u32::MAX, 100).is_none());
        assert!(repeat_global(&channel, 200, 1000, 100).is_none());
        assert_eq!(repeat_global(&channel, 0, 1000, 1).unwrap().times, [0]);
    }

    #[test]
    fn chained_aliases_share_source_file_and_keep_clip_ids() {
        let mut body = vec![0; 8 + 88 + 8 + 8];
        put32(&mut body, 0, 1);
        put32(&mut body, 4, 8);
        body[16..18].copy_from_slice(&(-1i16).to_le_bytes());
        body[24..26].copy_from_slice(&1u16.to_le_bytes());
        body[26..28].copy_from_slice(&u16::MAX.to_le_bytes());
        put32(&mut body, 28, 1);
        put32(&mut body, 32, 96);
        put32(&mut body, 36, 1);
        put32(&mut body, 40, 104);
        put32(&mut body, 96, 2);
        put32(&mut body, 104, 2);
        put32(&mut body, 108, 8);
        let mut sequences = vec![0; 8 + 4 * 64];
        put32(&mut sequences, 0, 4);
        put32(&mut sequences, 4, 8);
        for i in 0..4 {
            let offset = 8 + 64 * i;
            sequences[offset..offset + 2].copy_from_slice(&(5 + i as u16).to_le_bytes());
            if i == 0 {
                sequences[offset + 2..offset + 4].copy_from_slice(&2u16.to_le_bytes());
                put32(&mut sequences, offset + 4, 1000);
            } else {
                put32(&mut sequences, offset + 12, 0x40);
                let target = if i == 3 { 3 } else { i - 1 };
                sequences[offset + 62..offset + 64].copy_from_slice(&(target as u16).to_le_bytes());
            }
        }
        let mut rig = Rig::parse(&body, 0, &sequences, 0).unwrap();
        assert_eq!(rig.pending_count(), 3);
        assert_eq!(rig.unsupported_tracks, 1);
        assert_eq!(rig.clips[1].duration_ms, 1000);
        let mut afid = [0; 8];
        afid[..2].copy_from_slice(&5u16.to_le_bytes());
        afid[2..4].copy_from_slice(&2u16.to_le_bytes());
        put32(&mut afid, 4, 42);
        rig.bind_afids(Some(&afid)).unwrap();
        let mut payload = vec![0; 32];
        put32(&mut payload, 4, 1000);
        put32(&mut payload, 20, 3f32.to_bits());
        let mut reads = 0;
        assert_eq!(
            rig.resolve_external(|id| {
                assert_eq!(id, 42);
                reads += 1;
                Ok(payload.clone())
            }),
            0
        );
        assert_eq!(reads, 1);
        for (i, clip) in rig.clips.iter().take(3).enumerate() {
            assert_eq!(clip.id, 5 + i as u16);
            assert_eq!(clip.channels[0].values[1], [3., 0., 0., 0.]);
        }
        assert!(rig.clips[3].channels.is_empty());
        // An out-of-range alias is also isolated.
        sequences[8 + 3 * 64 + 62..8 + 3 * 64 + 64].copy_from_slice(&u16::MAX.to_le_bytes());
        assert_eq!(
            Rig::parse(&body, 0, &sequences, 0)
                .unwrap()
                .unsupported_tracks,
            1
        );
    }

    #[test]
    fn afid_resolves_external_afsb_and_reports_missing() {
        let mut rig = Rig {
            bones: vec![Bone {
                name_crc: 0,
                parent: None,
                pivot: [0.; 3],
            }],
            clips: vec![Clip {
                id: 7,
                variation: 2,
                duration_ms: 1000,
                flags: 0,
                channels: Vec::new(),
            }],
            ..Rig::default()
        };
        let mut timestamps = [0; 8];
        let mut values = [0; 8];
        put32(&mut timestamps, 0, 2);
        put32(&mut timestamps, 4, 0);
        put32(&mut values, 0, 2);
        put32(&mut values, 4, 8);
        rig.pending.push(Pending {
            clip: 0,
            source: (7, 2),
            bone: 0,
            path: TrackPath::Translation,
            step: false,
            timestamps,
            values,
            file: None,
        });
        let mut afid = [0; 8];
        afid[..2].copy_from_slice(&7u16.to_le_bytes());
        afid[2..4].copy_from_slice(&2u16.to_le_bytes());
        put32(&mut afid, 4, 99);
        rig.bind_afids(Some(&afid)).unwrap();
        let mut missing = rig.clone();
        assert_eq!(
            missing.resolve_external(|_| Err(io::Error::other("missing"))),
            1
        );
        let mut payload = vec![0; 32];
        put32(&mut payload, 4, 1000);
        put32(&mut payload, 20, 1f32.to_bits());
        let mut chunk = b"AFSB".to_vec();
        chunk.extend(32u32.to_le_bytes());
        chunk.extend(payload);
        assert_eq!(
            rig.resolve_external(|id| {
                assert_eq!(id, 99);
                Ok(chunk.clone())
            }),
            0
        );
        assert_eq!(rig.clips[0].channels[0].times, [0, 1000]);
        assert_eq!(rig.clips[0].channels[0].values[1], [1., 0., 0., 0.]);
    }
}

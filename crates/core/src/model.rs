//! Bounded static mesh data shared by the M2 and WMO readers.
use std::io;
mod attachment;
pub mod doodads;
pub mod minimap;
pub use attachment::{Attachment, attachment_points};
mod legacy;
mod m3;
mod mdx;
pub use m3::m3_mesh;
pub use mdx::mdx_mesh;
mod rig;
pub use legacy::{legacy_mesh, legacy_raw_references};
pub use rig::{Bone, Channel, Clip, Rig, TrackPath};

const MAX_VERTICES: usize = 2_000_000;
const MAX_INDICES: usize = 6_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub uv2: [f32; 2],
    pub weights: [u8; 4],
    pub joints: [u8; 4],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialLayer {
    pub flags: u32,
    pub blend_mode: u32,
    pub shader_id: u32,
    pub texture_ids: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Primitive {
    pub name: String,
    pub indices: Vec<u32>,
    pub materials: Vec<MaterialLayer>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub primitives: Vec<Primitive>,
    pub rig: Rig,
}

impl Mesh {
    pub fn triangle_count(&self) -> usize {
        self.primitives
            .iter()
            .map(|primitive| primitive.indices.len() / 3)
            .sum()
    }
}

/// Decode optional MD21 or supported legacy MD20 collision meshes independently of the skin.
/// Face normals are expanded per triangle; absent normals are derived from geometry.
pub fn m2_collision_mesh(data: &[u8]) -> io::Result<Option<Mesh>> {
    let entries;
    let (body, header) = if data.starts_with(b"MD21") {
        entries = chunks(data)?;
        (required(&entries, b"MD21")?, 216)
    } else if data.starts_with(b"MD20") && data.len() >= 8 {
        let header = match u32_at(data, 4) {
            256 | 257 => 236, // playable animation lookup, inline skins, texture flipbooks
            260..=263 => 220, // inline skins
            264 => 216,       // external skins
            _ => return Ok(None),
        };
        (data, header)
    } else {
        return Ok(None);
    };
    if body.len() < header + 24 || !body.starts_with(b"MD20") {
        return Ok(None);
    }
    let indices = u16s(array(body, header, 2, MAX_INDICES)?)?;
    let positions = array(body, header + 8, 12, MAX_VERTICES)?
        .as_chunks::<12>()
        .0
        .iter()
        .map(|v| vector(v, 0))
        .collect::<io::Result<Vec<_>>>()?;
    if indices.is_empty() && positions.is_empty() {
        return Ok(None);
    }
    if indices.is_empty()
        || positions.is_empty()
        || !indices.len().is_multiple_of(3)
        || indices.iter().any(|&i| usize::from(i) >= positions.len())
    {
        return Err(invalid("invalid M2 collision triangles"));
    }
    let normals = array(body, header + 16, 12, MAX_VERTICES)?
        .as_chunks::<12>()
        .0
        .iter()
        .map(|v| vector(v, 0))
        .collect::<io::Result<Vec<_>>>()?;
    let vertex = |position, normal| Vertex {
        position,
        normal,
        uv: [0.; 2],
        uv2: [0.; 2],
        weights: [0; 4],
        joints: [0; 4],
    };
    let (vertices, indices) = if normals.len() == positions.len() {
        (
            positions
                .into_iter()
                .zip(normals)
                .map(|(p, n)| vertex(p, n))
                .collect(),
            indices.into_iter().map(u32::from).collect(),
        )
    } else {
        if !normals.is_empty() && normals.len() != indices.len() / 3 {
            return Err(invalid("invalid M2 collision normal count"));
        }
        if indices.len() > MAX_VERTICES {
            return Err(invalid("M2 collision face expansion exceeds item budget"));
        }
        let mut vertices = Vec::with_capacity(indices.len());
        for (face, triangle) in indices.as_chunks::<3>().0.iter().enumerate() {
            let [a, b, c] = triangle.map(|i| positions[usize::from(i)]);
            let normal = normals.get(face).copied().unwrap_or_else(|| {
                let u: [f64; 3] = std::array::from_fn(|i| f64::from(b[i]) - f64::from(a[i]));
                let v: [f64; 3] = std::array::from_fn(|i| f64::from(c[i]) - f64::from(a[i]));
                let n = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let length = n.iter().map(|x| x * x).sum::<f64>().sqrt();
                if length > f64::EPSILON {
                    n.map(|x| (x / length) as f32)
                } else {
                    [0., 1., 0.]
                }
            });
            vertices.extend([vertex(a, normal), vertex(b, normal), vertex(c, normal)]);
        }
        let indices = (0..vertices.len() as u32).collect();
        (vertices, indices)
    };
    Ok(Some(Mesh {
        vertices,
        primitives: vec![Primitive {
            name: "Collision".into(),
            indices,
            materials: Vec::new(),
        }],
        rig: Rig::default(),
    }))
}
/// One raw FileDataID dependency, without decoding mesh or animation data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawReference {
    pub id: u32,
    pub group: &'static str,
    pub extension: &'static str,
    pub animation: Option<(u16, u16)>,
    /// Original archive path for name-based dependencies (ID is resolved by the source).
    pub source_path: Option<String>,
}

/// Enumerate raw modern M2 or SKEL references, including extra SFID LODs.
pub fn raw_references(data: &[u8], skeleton: bool) -> io::Result<Vec<RawReference>> {
    let tables = chunks(data)?;
    let mut refs = Vec::new();
    let mut add = |id, group, extension, animation| {
        if id != 0 {
            refs.push(RawReference {
                id,
                group,
                extension,
                animation,
                source_path: None,
            });
        }
    };
    let read_ids = |chunk: &[u8; 4]| -> io::Result<Vec<u32>> {
        let bytes = get(&tables, chunk).unwrap_or_default();
        if bytes.len() > 8192 * 4 {
            return Err(invalid("raw model dependency budget exceeded"));
        }
        ids(bytes)
    };
    if skeleton {
        required(&tables, b"SKB1")?;
        required(&tables, b"SKS1")?;
        if let Some(parent) = get(&tables, b"SKPD") {
            if parent.len() < 12 {
                return Err(invalid("truncated SKPD"));
            }
            add(u32_at(parent, 8), "parentSkeleton", "skel", None);
        }
    } else {
        let header = required(&tables, b"MD21")?;
        if header.len() < 72 || !header.starts_with(b"MD20") {
            return Err(invalid("invalid MD21 model header"));
        }
        let skins = read_ids(b"SFID")?;
        let views = u32_at(header, 68) as usize;
        if views > skins.len() {
            return Err(invalid("M2 SFID does not contain its declared skins"));
        }
        for (i, id) in skins.into_iter().enumerate() {
            add(
                id,
                if i < views { "skins" } else { "lodSkins" },
                "skin",
                None,
            );
        }
        for id in read_ids(b"TXID")? {
            add(id, "textures", "blp", None);
        }
        if let Some(skel) = get(&tables, b"SKID") {
            if skel.len() != 4 {
                return Err(invalid("invalid SKID"));
            }
            add(u32_at(skel, 0), "skeleton", "skel", None);
        }
    }
    for id in read_ids(b"BFID")? {
        add(id, "bones", "bone", None);
    }
    let (animations, tail) = get(&tables, b"AFID").unwrap_or_default().as_chunks::<8>();
    if !tail.is_empty() || animations.len() > 8192 {
        return Err(invalid("invalid AFID table"));
    }
    for entry in animations {
        add(
            u32_at(entry, 4),
            "anims",
            "anim",
            Some((u16_at(entry, 0), u16_at(entry, 2))),
        );
    }
    if refs.len() > 8192 {
        return Err(invalid("raw model dependency budget exceeded"));
    }
    Ok(refs)
}

/// Chunked modern M2. Skin meshes reference a separate SFID resource.
pub struct M2 {
    vertices: Vec<Vertex>,
    pub skin_ids: Vec<u32>,
    pub texture_ids: Vec<u32>,
    texture_types: Vec<u32>,
    texture_lookup: Vec<u16>,
    material_flags: Vec<(u16, u16)>,
    pub skeleton_id: Option<u32>,
    pub rig: Rig,
}

impl M2 {
    pub fn parse(data: &[u8]) -> io::Result<Self> {
        let chunks = chunks(data)?;
        let body = required(&chunks, b"MD21")?;
        if body.len() < 136 || !body.starts_with(b"MD20") {
            return Err(invalid("invalid MD21 model header"));
        }
        let vertices = read_vertices(body, 60)?;
        let views = u32_at(body, 68) as usize;
        let all_skins = ids(required(&chunks, b"SFID")?)?;
        if views == 0 || views > all_skins.len() || all_skins[..views].contains(&0) {
            return Err(invalid("M2 SFID does not contain its declared skins"));
        }
        let texture_types: Vec<_> = array(body, 80, 16, MAX_VERTICES)?
            .as_chunks::<16>()
            .0
            .iter()
            .map(|tex| u32_at(tex, 0))
            .collect();
        let texture_count = texture_types.len();
        let texture_ids = match get(&chunks, b"TXID") {
            Some(data) => {
                let ids = ids(data)?;
                if ids.len() < texture_count {
                    return Err(invalid("M2 TXID too short"));
                }
                ids
            }
            None => vec![0; texture_count],
        };
        let texture_lookup = u16s(array(body, 128, 2, MAX_INDICES)?)?;
        let material_flags = array(body, 112, 4, MAX_VERTICES)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|data| (u16_at(data, 0), u16_at(data, 2)))
            .collect();
        let mut rig = Rig::parse(body, 44, body, 28)?;
        rig.bind_afids(get(&chunks, b"AFID"))?;
        Ok(Self {
            vertices,
            skin_ids: all_skins,
            texture_ids,
            texture_types,
            texture_lookup,
            material_flags,
            skeleton_id: get(&chunks, b"SKID")
                .filter(|bytes| bytes.len() == 4)
                .map(|bytes| u32_at(bytes, 0))
                .filter(|&id| id != 0),
            rig,
        })
    }

    /// Apply CreatureDisplayInfo slots only to replaceable monster texture types 11–13.
    pub fn set_creature_textures(&mut self, variants: &[u32]) {
        for (&kind, id) in self.texture_types.iter().zip(&mut self.texture_ids) {
            if (11..=13).contains(&kind)
                && let Some(&replacement) = variants.get((kind - 11) as usize)
                && replacement != 0
            {
                *id = replacement;
            }
        }
    }

    /// Override only explicitly resolved non-skin replaceable texture types.
    pub fn set_direct_textures(&mut self, textures: &std::collections::BTreeMap<u32, u32>) {
        for (&kind, id) in self.texture_types.iter().zip(&mut self.texture_ids) {
            if !matches!(kind, 0 | 1 | 8)
                && let Some(&replacement) = textures.get(&kind).filter(|&&value| value != 0)
            {
                *id = replacement;
            }
        }
    }
    pub fn has_texture_type(&self, kind: u32) -> bool {
        self.texture_types.contains(&kind)
    }
    pub fn texture_for_type(&self, kind: u32) -> Option<u32> {
        self.texture_types
            .iter()
            .zip(&self.texture_ids)
            .find(|(index, id)| **index == kind && **id != 0)
            .map(|(_, id)| *id)
    }
    /// Bind generated skin textures only to the two composite skin types.
    pub fn set_skin_textures(&mut self, textures: &std::collections::BTreeMap<u32, u32>) {
        for (&kind, id) in self.texture_types.iter().zip(&mut self.texture_ids) {
            if matches!(kind, 1 | 8)
                && let Some(&replacement) = textures.get(&kind).filter(|&&value| value != 0)
            {
                *id = replacement;
            }
        }
    }
    /// Apply one verified equipment texture to the first replaceable slot
    /// as the original attachment renderer does with a single texture ID.
    pub fn set_equipment_texture(&mut self, texture: u32) {
        if texture != 0 {
            for (&kind, id) in self.texture_types.iter().zip(&mut self.texture_ids) {
                if matches!(kind, 2 | 11) {
                    *id = texture;
                }
            }
        }
    }
    /// Resolve the two-level SKIN index mapping and preserve each submesh and texture layer.
    pub fn mesh(&self, skin: &[u8]) -> io::Result<Mesh> {
        if skin.len() < 48 || !skin.starts_with(b"SKIN") {
            return Err(invalid("invalid SKIN header"));
        }
        self.mesh_at(skin, 4, 48)
    }

    fn mesh_at(&self, skin: &[u8], header: usize, stride: usize) -> io::Result<Mesh> {
        if skin.get(header..header + 40).is_none() {
            return Err(invalid("truncated M2 skin/view header"));
        }
        let lookup = u16s(array(skin, header, 2, MAX_INDICES)?)?;
        let triangles = u16s(array(skin, header + 8, 2, MAX_INDICES)?)?;
        if lookup
            .iter()
            .any(|&index| index as usize >= self.vertices.len())
            || triangles
                .iter()
                .any(|&index| index as usize >= lookup.len())
        {
            return Err(invalid("SKIN index outside vertex lookup"));
        }
        let submeshes = array(skin, header + 24, stride, MAX_VERTICES)?;
        let units = array(skin, header + 32, 24, MAX_VERTICES)?;
        let mut layers = vec![Vec::new(); submeshes.len() / stride];
        let mut total_textures = 0usize;
        for unit in units.as_chunks::<24>().0 {
            let section = u16_at(unit, 4) as usize;
            let material = u16_at(unit, 10) as usize;
            let count = u16_at(unit, 14) as usize;
            total_textures = total_textures
                .checked_add(count)
                .filter(|&total| total <= MAX_INDICES)
                .ok_or_else(|| invalid("SKIN texture reference budget exceeded"))?;
            let start = u16_at(unit, 16) as usize;
            let section_layers = layers
                .get_mut(section)
                .ok_or_else(|| invalid("SKIN texture unit section out of range"))?;
            let &(flags, blend) = self
                .material_flags
                .get(material)
                .ok_or_else(|| invalid("SKIN material out of range"))?;
            let texture_ids = self
                .texture_lookup
                .get(start..start + count)
                .ok_or_else(|| invalid("SKIN texture lookup out of range"))?
                .iter()
                .map(|&index| {
                    self.texture_ids
                        .get(index as usize)
                        .copied()
                        .ok_or_else(|| invalid("M2 texture index out of range"))
                })
                .collect::<io::Result<Vec<_>>>()?;
            section_layers.push(MaterialLayer {
                flags: flags.into(),
                blend_mode: blend.into(),
                shader_id: u16_at(unit, 2).into(),
                texture_ids,
            });
        }
        let mut total = 0usize;
        let mut primitives = Vec::new();
        for (i, (section, materials)) in submeshes.chunks_exact(stride).zip(layers).enumerate() {
            let start = (u16_at(section, 2) as usize) * 65536 + u16_at(section, 8) as usize;
            let count = u16_at(section, 10) as usize;
            if count == 0 {
                continue;
            }
            total = total
                .checked_add(count)
                .filter(|&total| total <= MAX_INDICES)
                .ok_or_else(|| invalid("SKIN primitive budget exceeded"))?;
            if !count.is_multiple_of(3) {
                return Err(invalid("SKIN primitive is not triangular"));
            }
            let indices = triangles
                .get(start..start + count)
                .ok_or_else(|| invalid("SKIN primitive range out of bounds"))?
                .iter()
                .map(|&index| u32::from(lookup[index as usize]))
                .collect();
            primitives.push(Primitive {
                name: format!("geoset_{}_{}", u16_at(section, 0), i),
                indices,
                materials,
            });
        }
        if primitives.is_empty() {
            return Err(invalid("SKIN has no renderable triangles"));
        }
        Ok(Mesh {
            vertices: self.vertices.clone(),
            rig: self.rig.clone(),
            primitives,
        })
    }
}

fn read_vertices(body: &[u8], header: usize) -> io::Result<Vec<Vertex>> {
    let vertex_data = array(body, header, 48, MAX_VERTICES)?;
    if vertex_data.is_empty() {
        return Err(invalid("M2 has no vertices"));
    }
    vertex_data
        .as_chunks::<48>()
        .0
        .iter()
        .map(|vertex| {
            Ok(Vertex {
                position: vector(vertex, 0)?,
                normal: vector(vertex, 20)?,
                uv: uv(vertex, 32)?,
                uv2: uv(vertex, 40)?,
                weights: vertex[12..16].try_into().unwrap(),
                joints: vertex[16..20].try_into().unwrap(),
            })
        })
        .collect::<io::Result<Vec<_>>>()
}
/// Modern WMO root, with FileDataIDs for its groups and texture layers.
pub struct Wmo {
    pub group_ids: Vec<u32>,
    materials: Vec<MaterialLayer>,
}

impl Wmo {
    pub fn parse(data: &[u8]) -> io::Result<Self> {
        let root = chunks(data)?;
        check_wmo_version(&root)?;
        let header = required(&root, b"DHOM")?;
        if header.len() < 64 || get(&root, b"XTOM").is_some() {
            return Err(invalid(
                "unsupported WMO root header or legacy texture names",
            ));
        }
        let group_count = u32_at(header, 4) as usize;
        let group_ids = ids(required(&root, b"DIFG")?)?;
        if group_count == 0
            || group_count > 4096
            || group_count > group_ids.len()
            || group_ids[..group_count].contains(&0)
        {
            return Err(invalid("invalid WMO group ID table"));
        }
        let (records, tail) = required(&root, b"TMOM")?.as_chunks::<64>();
        if !tail.is_empty() || records.len() != u32_at(header, 0) as usize || records.len() > 65_536
        {
            return Err(invalid("invalid WMO material table"));
        }
        let materials = records
            .iter()
            .map(|material| MaterialLayer {
                flags: u32_at(material, 0),
                shader_id: u32_at(material, 4),
                blend_mode: u32_at(material, 8),
                texture_ids: [12, 24, 36]
                    .into_iter()
                    .map(|offset| u32_at(material, offset))
                    .collect(),
            })
            .collect();
        Ok(Self {
            group_ids: group_ids[..group_count].to_vec(),
            materials,
        })
    }

    /// RAW includes all nonzero group IDs (including LODs) and material BLP references.
    /// Unlike the preview, no group or texture geometry is decoded.
    pub fn raw_references(data: &[u8]) -> io::Result<Vec<RawReference>> {
        let model = Self::parse(data)?;
        let tables = chunks(data)?;
        let group_table = required(&tables, b"DIFG")?;
        if group_table.len() > 8192 * 4 {
            return Err(invalid("raw WMO group budget exceeded"));
        }
        let groups = ids(group_table)?;
        let refs = groups
            .into_iter()
            .filter(|&id| id != 0)
            .map(|id| RawReference {
                id,
                group: "groups",
                extension: "wmo",
                animation: None,
                source_path: None,
            })
            .chain(
                model
                    .materials
                    .iter()
                    .flat_map(|m| m.texture_ids.iter().copied())
                    .filter(|&id| id != 0)
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .map(|id| RawReference {
                        id,
                        group: "textures",
                        extension: "blp",
                        animation: None,
                        source_path: None,
                    }),
            )
            .take(8193)
            .collect::<Vec<_>>();
        if refs.len() > 8192 {
            return Err(invalid("raw WMO dependency budget exceeded"));
        }
        Ok(refs)
    }

    /// Resolve each group sequentially and merge its local vertex indices.
    pub fn mesh(&self, mut read_group: impl FnMut(u32) -> io::Result<Vec<u8>>) -> io::Result<Mesh> {
        let mut combined = Mesh {
            vertices: Vec::new(),
            primitives: Vec::new(),
            rig: Rig::default(),
        };
        let mut total_indices = 0usize;
        for (index, &id) in self.group_ids.iter().enumerate() {
            let bytes = read_group(id)?;
            let group = self.group(&bytes, index)?;
            if combined.vertices.len() + group.vertices.len() > MAX_VERTICES {
                return Err(invalid("WMO vertex budget exceeded"));
            }
            let offset = combined.vertices.len() as u32;
            for mut primitive in group.primitives {
                total_indices = total_indices
                    .checked_add(primitive.indices.len())
                    .filter(|&count| count <= MAX_INDICES)
                    .ok_or_else(|| invalid("WMO index budget exceeded"))?;
                for vertex in &mut primitive.indices {
                    *vertex += offset;
                }
                combined.primitives.push(primitive);
            }
            combined.vertices.extend(group.vertices);
        }
        if combined.primitives.is_empty() {
            return Err(invalid("WMO has no renderable triangles"));
        }
        Ok(combined)
    }

    fn group(&self, data: &[u8], group_index: usize) -> io::Result<Mesh> {
        let outer = chunks(data)?;
        check_wmo_version(&outer)?;
        let header = required(&outer, b"PGOM")?;
        let inner = chunks(
            header
                .get(68..)
                .ok_or_else(|| invalid("truncated WMO group header"))?,
        )?;
        let batches = get(&inner, b"ABOM").unwrap_or(&[]);
        let (batches, tail) = batches.as_chunks::<24>();
        if !tail.is_empty() || batches.len() > MAX_INDICES / 3 {
            return Err(invalid("invalid WMO render batches"));
        }
        if batches.is_empty() {
            return Ok(Mesh {
                vertices: Vec::new(),
                primitives: Vec::new(),
                rig: Rig::default(),
            });
        }
        let (positions, tail) = required(&inner, b"TVOM")?.as_chunks::<12>();
        let (normals, normal_tail) = required(&inner, b"RNOM")?.as_chunks::<12>();
        let mut uv_layers = inner
            .iter()
            .filter(|(name, _)| name == b"VTOM")
            .map(|(_, data)| *data);
        let (uv1, uv_tail) = uv_layers
            .next()
            .ok_or_else(|| invalid("missing WMO texture coordinates"))?
            .as_chunks::<8>();
        let uv2 = uv_layers.next().unwrap_or(&[]);
        let (uv2, uv2_tail) = uv2.as_chunks::<8>();
        if !tail.is_empty()
            || !normal_tail.is_empty()
            || !uv_tail.is_empty()
            || !uv2_tail.is_empty()
            || positions.len() > MAX_VERTICES
            || positions.len() != normals.len()
            || positions.len() != uv1.len()
            || (!uv2.is_empty() && uv2.len() != positions.len())
        {
            return Err(invalid("WMO vertex attribute counts differ"));
        }
        let vertices = positions
            .iter()
            .zip(normals)
            .zip(uv1)
            .enumerate()
            .map(|(i, ((position, normal), tex))| {
                Ok(Vertex {
                    position: vector(position, 0)?,
                    normal: vector(normal, 0)?,
                    uv: uv(tex, 0)?,
                    uv2: uv(uv2.get(i).unwrap_or(tex), 0)?,
                    weights: [0; 4],
                    joints: [0; 4],
                })
            })
            .collect::<io::Result<Vec<_>>>()?;
        let indices = u16s(required(&inner, b"IVOM")?)?;
        if indices
            .iter()
            .any(|&index| index as usize >= vertices.len())
        {
            return Err(invalid("WMO index outside vertex table"));
        }
        let mut total = 0usize;
        let mut primitives = Vec::new();
        for (index, batch) in batches.iter().enumerate() {
            let start = u32_at(batch, 12) as usize;
            let count = u16_at(batch, 16) as usize;
            if count == 0 {
                continue;
            }
            total = total
                .checked_add(count)
                .filter(|&count| count <= MAX_INDICES)
                .ok_or_else(|| invalid("WMO batch index budget exceeded"))?;
            if !count.is_multiple_of(3) {
                return Err(invalid("WMO batch is not triangular"));
            }
            let range = indices
                .get(
                    start
                        ..start
                            .checked_add(count)
                            .ok_or_else(|| invalid("WMO batch range overflow"))?,
                )
                .ok_or_else(|| invalid("WMO batch exceeds indices"))?;
            let material = if batch[22] & 2 != 0 {
                u16_at(batch, 10) as usize
            } else {
                batch[23] as usize
            };
            let material = self
                .materials
                .get(material)
                .ok_or_else(|| invalid("WMO material outside root table"))?;
            primitives.push(Primitive {
                name: format!("group_{group_index}_batch_{index}"),
                indices: range.iter().map(|&index| u32::from(index)).collect(),
                materials: vec![material.clone()],
            });
        }
        Ok(Mesh {
            vertices,
            primitives,
            rig: Rig::default(),
        })
    }
}

fn check_wmo_version(chunks: &Chunks<'_>) -> io::Result<()> {
    if required(chunks, b"REVM")? != 17u32.to_le_bytes() {
        return Err(invalid("unsupported WMO version"));
    }
    Ok(())
}

/// WoW chunk IDs are stored in opposite orders for M2 and WMO; callers specify exact bytes.
pub(crate) type Chunks<'a> = Vec<([u8; 4], &'a [u8])>;

pub(crate) fn chunks(mut data: &[u8]) -> io::Result<Chunks<'_>> {
    let mut chunks = Vec::new();
    while !data.is_empty() {
        if data.len() < 8 || chunks.len() >= 65_536 {
            return Err(invalid("truncated or excessive model chunks"));
        }
        let name = data[..4].try_into().unwrap();
        let size = u32_at(data, 4) as usize;
        let body = data
            .get(8..8 + size)
            .ok_or_else(|| invalid("model chunk exceeds file"))?;
        chunks.push((name, body));
        data = &data[8 + size..];
    }
    Ok(chunks)
}

pub(crate) fn get<'a>(chunks: &Chunks<'a>, name: &[u8; 4]) -> Option<&'a [u8]> {
    chunks
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, data)| *data)
}

pub(crate) fn required<'a>(chunks: &Chunks<'a>, name: &[u8; 4]) -> io::Result<&'a [u8]> {
    get(chunks, name).ok_or_else(|| invalid("missing mandatory model chunk"))
}

fn array(data: &[u8], header: usize, stride: usize, max: usize) -> io::Result<&[u8]> {
    let count = u32_at(data, header) as usize;
    let offset = u32_at(data, header + 4) as usize;
    if count > max {
        return Err(invalid("model array exceeds item budget"));
    }
    if count == 0 {
        return Ok(&[]);
    }
    data.get(
        offset
            ..offset
                .checked_add(count * stride)
                .ok_or_else(|| invalid("model array range overflow"))?,
    )
    .ok_or_else(|| invalid("model array outside chunk"))
}

fn ids(data: &[u8]) -> io::Result<Vec<u32>> {
    let (records, tail) = data.as_chunks::<4>();
    if !tail.is_empty() || records.len() > MAX_VERTICES {
        return Err(invalid("invalid model ID table"));
    }
    Ok(records
        .iter()
        .map(|value| u32::from_le_bytes(*value))
        .collect())
}

fn u16s(data: &[u8]) -> io::Result<Vec<u16>> {
    let (records, tail) = data.as_chunks::<2>();
    if !tail.is_empty() || records.len() > MAX_INDICES {
        return Err(invalid("invalid model index table"));
    }
    Ok(records
        .iter()
        .map(|value| u16::from_le_bytes(*value))
        .collect())
}

pub(crate) fn u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}
pub(crate) fn u16_at(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(data[offset..offset + 2].try_into().unwrap())
}

pub(crate) fn float(data: &[u8], offset: usize) -> io::Result<f32> {
    let value = f32::from_bits(u32_at(data, offset));
    if value.is_finite() {
        Ok(value)
    } else {
        Err(invalid("non-finite model coordinate"))
    }
}

/// The original exporter converts WoW Z-up to (x, z, -y).
fn vector(data: &[u8], offset: usize) -> io::Result<[f32; 3]> {
    Ok([
        float(data, offset)?,
        float(data, offset + 8)?,
        -float(data, offset + 4)?,
    ])
}

fn uv(data: &[u8], offset: usize) -> io::Result<[f32; 2]> {
    Ok([float(data, offset)?, float(data, offset + 4)?])
}

pub(crate) fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    #[test]
    fn legacy_m2_collision_header_layouts() {
        for (version, header) in [
            (256u32, 236usize),
            (257, 236),
            (260, 220),
            (263, 220),
            (264, 216),
        ] {
            let start = header + 24;
            let mut data = vec![0; start];
            data[..4].copy_from_slice(b"MD20");
            let put =
                |b: &mut [u8], at: usize, n: u32| b[at..at + 4].copy_from_slice(&n.to_le_bytes());
            put(&mut data, 4, version);
            for (offset, n) in [
                (0, 3),
                (4, start as u32),
                (8, 3),
                (12, (start + 6) as u32),
                (16, 1),
                (20, (start + 42) as u32),
            ] {
                put(&mut data, header + offset, n);
            }
            for i in [0u16, 1, 2] {
                data.extend(i.to_le_bytes());
            }
            for n in [0f32, 0., 0., 2., 0., 0., 0., 3., 0., 0., 0., 1.] {
                data.extend(n.to_le_bytes());
            }
            let mesh = super::m2_collision_mesh(&data).unwrap().unwrap();
            assert_eq!(mesh.triangle_count(), 1);
            assert_eq!(mesh.vertices[2].position, [0., 0., -3.]);
            assert_eq!(mesh.vertices[0].normal, [0., 1., 0.]);
        }
    }
    #[test]
    fn modern_m2_collision_bounds_face_normals_and_geometry() {
        let mut body = vec![0u8; 240];
        body[..4].copy_from_slice(b"MD20");
        let put = |b: &mut [u8], at: usize, n: u32| b[at..at + 4].copy_from_slice(&n.to_le_bytes());
        for (at, n) in [
            (216, 3),
            (220, 240),
            (224, 3),
            (228, 246),
            (232, 1),
            (236, 282),
        ] {
            put(&mut body, at, n);
        }
        for i in [0u16, 1, 2] {
            body.extend(i.to_le_bytes());
        }
        for n in [0f32, 0., 0., 2., 0., 0., 0., 3., 0., 0., 0., 1.] {
            body.extend(n.to_le_bytes());
        }
        let wrap = |body: &[u8]| {
            let mut data = b"MD21".to_vec();
            data.extend((body.len() as u32).to_le_bytes());
            data.extend(body);
            data
        };
        let data = wrap(&body);
        let mesh = super::m2_collision_mesh(&data).unwrap().unwrap();
        assert_eq!(mesh.triangle_count(), 1);
        assert_eq!(mesh.vertices[1].position, [2., 0., 0.]);
        assert_eq!(mesh.vertices[2].position, [0., 0., -3.]);
        assert_eq!(mesh.vertices[0].normal, [0., 1., 0.]);
        put(&mut body, 232, 0);
        let mesh = super::m2_collision_mesh(&wrap(&body)).unwrap().unwrap();
        assert_eq!(mesh.vertices[0].normal, [0., 1., 0.]);
        put(&mut body, 220, u32::MAX);
        assert!(super::m2_collision_mesh(&wrap(&body)).is_err());
        assert!(super::m2_collision_mesh(b"MD20").unwrap().is_none());
    }
    use super::*;
    #[test]
    fn creature_variant_slots_preserve_zero_and_nonreplaceable_textures() {
        let mut model = M2 {
            vertices: Vec::new(),
            skin_ids: vec![],
            texture_ids: vec![90, 91, 92, 93],
            texture_types: vec![0, 11, 12, 13],
            texture_lookup: vec![],
            material_flags: vec![],
            skeleton_id: None,
            rig: Rig::default(),
        };
        model.set_creature_textures(&[0, 44, 45]);
        assert_eq!(model.texture_ids, [90, 91, 44, 45]);
    }

    fn put32(data: &mut [u8], offset: usize, value: u32) {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn put16(data: &mut [u8], offset: usize, value: u16) {
        data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    fn chunk(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut bytes = name.to_vec();
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
        bytes
    }

    fn m2() -> Vec<u8> {
        let mut body = vec![0; 136 + 3 * 48 + 16 + 4 + 2];
        body[..4].copy_from_slice(b"MD20");
        for (header, count, offset) in [(60, 3, 136), (80, 1, 280), (112, 1, 296), (128, 1, 300)] {
            put32(&mut body, header, count);
            put32(&mut body, header + 4, offset);
        }
        put32(&mut body, 68, 1);
        for (i, position) in [[0.0f32, 0., 0.], [1., 2., 3.], [-1., 0., 0.]]
            .into_iter()
            .enumerate()
        {
            for (j, value) in position.into_iter().enumerate() {
                put32(&mut body, 136 + i * 48 + j * 4, value.to_bits());
            }
            body[136 + i * 48 + 12] = 255;
            put32(&mut body, 136 + i * 48 + 28, 1f32.to_bits());
        }
        let mut bytes = chunk(b"MD21", &body);
        bytes.extend(chunk(b"SFID", &42u32.to_le_bytes()));
        bytes.extend(chunk(b"TXID", &43u32.to_le_bytes()));
        bytes
    }

    fn skin() -> Vec<u8> {
        let mut skin = vec![0; 48 + 6 + 6 + 48 + 24];
        skin[..4].copy_from_slice(b"SKIN");
        for (header, count, offset) in [(4, 3, 48), (12, 3, 54), (28, 1, 60), (36, 1, 108)] {
            put32(&mut skin, header, count);
            put32(&mut skin, header + 4, offset);
        }
        for (i, (lookup, index)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
            put16(&mut skin, 48 + i * 2, lookup);
            put16(&mut skin, 54 + i * 2, index);
        }
        put16(&mut skin, 60, 101);
        put16(&mut skin, 70, 3);
        put16(&mut skin, 122, 1);
        skin
    }

    #[test]
    fn modern_m2_skin_resolves_vertex_indices_and_material() {
        let model = M2::parse(&m2()).unwrap();
        assert_eq!(model.skin_ids, [42]);
        let mesh = model.mesh(&skin()).unwrap();
        assert_eq!(mesh.vertices[1].position, [1., 3., -2.]);
        assert_eq!(mesh.vertices[1].normal, [0., 1., 0.]);
        assert_eq!(mesh.vertices[1].weights, [255, 0, 0, 0]);
        assert_eq!(mesh.triangle_count(), 1);
        assert_eq!(mesh.primitives[0].indices, [0, 1, 2]);
        assert_eq!(mesh.primitives[0].name, "geoset_101_0");
        assert_eq!(mesh.primitives[0].materials[0].texture_ids, [43]);
    }

    #[test]
    fn modern_m2_rejects_bad_ranges_and_indices() {
        let mut bytes = m2();
        put32(&mut bytes, 8 + 64, u32::MAX);
        assert!(M2::parse(&bytes).is_err());
        let model = M2::parse(&m2()).unwrap();
        let mut bytes = skin();
        put16(&mut bytes, 54, 99);
        assert!(model.mesh(&bytes).is_err());
        let mut bytes = skin();
        put16(&mut bytes, 70, 4);
        assert!(model.mesh(&bytes).is_err());
        assert!(M2::parse(&m2()[..20]).is_err());
    }
    fn wmo_root() -> Vec<u8> {
        let mut root = chunk(b"REVM", &17u32.to_le_bytes());
        let mut header = [0; 64];
        put32(&mut header, 0, 1);
        put32(&mut header, 4, 2);
        root.extend(chunk(b"DHOM", &header));
        let mut material = [0; 64];
        put32(&mut material, 4, 3);
        put32(&mut material, 12, 99);
        root.extend(chunk(b"TMOM", &material));
        let mut ids = Vec::new();
        ids.extend(7u32.to_le_bytes());
        ids.extend(8u32.to_le_bytes());
        root.extend(chunk(b"DIFG", &ids));
        root
    }

    fn wmo_group() -> Vec<u8> {
        let mut data = vec![0; 68];
        let positions: Vec<_> = [0.0f32, 0., 0., 1., 2., 3., 0., 1., 0.]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        data.extend(chunk(b"TVOM", &positions));
        let normals: Vec<_> = [0.0f32, 0., 1.]
            .repeat(3)
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        data.extend(chunk(b"RNOM", &normals));
        let tex: Vec<_> = [0.0f32, 0., 1., 0., 0., 1.]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        data.extend(chunk(b"VTOM", &tex));
        data.extend(chunk(b"IVOM", &[0, 0, 1, 0, 2, 0]));
        let mut batch = [0; 24];
        put16(&mut batch, 16, 3);
        batch[22] = 2;
        batch[23] = 255;
        data.extend(chunk(b"ABOM", &batch));
        let mut group = chunk(b"REVM", &17u32.to_le_bytes());
        group.extend(chunk(b"PGOM", &data));
        group
    }

    #[test]
    fn wmo_groups_merge_offsets_and_keep_extended_material() {
        let root = Wmo::parse(&wmo_root()).unwrap();
        assert_eq!(root.group_ids, [7, 8]);
        let mesh = root
            .mesh(|id| {
                assert!(id == 7 || id == 8);
                Ok(wmo_group())
            })
            .unwrap();
        assert_eq!(mesh.vertices.len(), 6);
        assert_eq!(mesh.vertices[1].position, [1., 3., -2.]);
        assert_eq!(mesh.primitives[0].indices, [0, 1, 2]);
        assert_eq!(mesh.primitives[1].indices, [3, 4, 5]);
        assert_eq!(mesh.primitives[1].materials[0].texture_ids, [99, 0, 0]);
        assert_eq!(mesh.triangle_count(), 2);
    }

    #[test]
    fn wmo_rejects_truncated_group_and_version() {
        let root = Wmo::parse(&wmo_root()).unwrap();
        assert!(root.mesh(|_| Ok(wmo_group()[..30].to_vec())).is_err());
        let mut wrong = wmo_root();
        wrong[8] = 16;
        assert!(Wmo::parse(&wrong).is_err());
        let mut group = wmo_group();
        let index = group
            .windows(4)
            .position(|window| window == b"IVOM")
            .unwrap();
        group[index + 8] = 100;
        assert!(root.mesh(|_| Ok(group.clone())).is_err());
    }
}

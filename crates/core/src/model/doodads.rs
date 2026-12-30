//! WMO root doodad sets, resource references and static instance transforms.
use super::{Mesh, chunks, float, get, ids, invalid, u32_at};
use std::{io, ops::Range};

#[derive(Clone, Debug, PartialEq)]
pub enum Reference {
    File(u32),
    Name(String),
}
#[derive(Clone, Debug)]
pub struct Placement {
    pub model: Option<Reference>,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: f32,
    pub flags: u8,
    pub color: [u8; 4],
}
#[derive(Clone, Debug)]
pub struct Set {
    pub name: String,
    pub instances: Range<usize>,
}
#[derive(Clone, Debug)]
pub struct Doodads {
    pub sets: Vec<Set>,
    pub placements: Vec<Placement>,
}
impl Doodads {
    pub fn parse(bytes: &[u8]) -> io::Result<Option<Self>> {
        let root = chunks(bytes)?;
        let Some(sets) = get(&root, b"SDOM") else {
            return Ok(None);
        };
        let (sets, tail) = sets.as_chunks::<32>();
        let (placements, placement_tail) = get(&root, b"DDOM").unwrap_or(&[]).as_chunks::<40>();
        if !tail.is_empty()
            || !placement_tail.is_empty()
            || sets.len() > 4096
            || placements.len() > 100_000
        {
            return Err(invalid("invalid WMO doodad table"));
        }
        if sets.is_empty() {
            return Ok(None);
        }
        let file_ids = get(&root, b"IDOM").map(ids).transpose()?;
        let names = get(&root, b"NDOM").unwrap_or(&[]);
        let mut result = Self {
            sets: Vec::with_capacity(sets.len()),
            placements: Vec::with_capacity(placements.len()),
        };
        let mut total_instances = 0usize;
        for row in sets {
            let name = row[..20].split(|&b| b == 0).next().unwrap_or(&[]);
            let start = u32_at(row, 20) as usize;
            let end = start
                .checked_add(u32_at(row, 24) as usize)
                .filter(|&end| end <= placements.len())
                .ok_or_else(|| invalid("WMO doodad set exceeds placements"))?;
            total_instances = total_instances
                .checked_add(end - start)
                .filter(|&n| n <= 200_000)
                .ok_or_else(|| invalid("WMO total set instance budget exceeded"))?;
            result.sets.push(Set {
                name: String::from_utf8_lossy(name).into_owned(),
                instances: start..end,
            });
        }
        for row in placements {
            let offset = (u32_at(row, 0) & 0x00ff_ffff) as usize;
            let model = if let Some(file_ids) = &file_ids {
                file_ids
                    .get(offset)
                    .copied()
                    .filter(|&id| id != 0)
                    .map(Reference::File)
            } else {
                names.get(offset..).and_then(|s| {
                    if offset > 0 && names[offset - 1] != 0 {
                        return None;
                    }
                    let end = s.iter().position(|&b| b == 0)?;
                    let mut name = std::str::from_utf8(&s[..end]).ok()?.to_ascii_lowercase();
                    if name.ends_with(".mdx") {
                        name.truncate(name.len() - 4);
                        name.push_str(".m2");
                    }
                    (!name.is_empty()).then_some(Reference::Name(name))
                })
            };
            let mut rotation = [0.; 4];
            for (i, angle) in rotation.iter_mut().enumerate() {
                *angle = float(row, 16 + i * 4)?;
            }
            let scale = float(row, 32)?;
            if scale <= 0. {
                return Err(invalid("invalid WMO doodad scale"));
            }
            result.placements.push(Placement {
                model,
                position: [float(row, 4)?, float(row, 8)?, float(row, 12)?],
                rotation,
                scale,
                flags: row[3],
                color: row[36..40].try_into().unwrap(),
            });
        }
        Ok(Some(result))
    }
}
pub const DOODAD_HEADER: &str = "ModelFile;PositionX;PositionY;PositionZ;RotationW;RotationX;RotationY;RotationZ;ScaleFactor;DoodadSet;FileDataID";

/// Original WMO placement CSV stores unconverted WoW coordinates and WXYZ.
pub fn write_placements<'a>(
    rows: impl IntoIterator<Item = (&'a Placement, &'a str, &'a str, u32)>,
    mut output: impl io::Write,
) -> io::Result<()> {
    use crate::terrain_scene::csv_field;
    writeln!(output, "{DOODAD_HEADER}")?;
    for (placement, path, set, id) in rows {
        let [x, y, z, w] = placement.rotation;
        let mut fields = vec![csv_field(path)];
        fields.extend(
            placement
                .position
                .into_iter()
                .chain([w, x, y, z, placement.scale])
                .map(|v| v.to_string()),
        );
        fields.extend([csv_field(set), id.to_string()]);
        writeln!(output, "{}", fields.join(";"))?;
    }
    Ok(())
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
impl Mesh {
    /// Static WMO instance: convert WoW placement axes the same way as M2
    /// vertices, rotate normals, and discard child skin weights.
    pub fn append_doodad(
        &mut self,
        mut child: Mesh,
        placement: &Placement,
        name: &str,
    ) -> io::Result<()> {
        let [x, y, z, w] = placement.rotation;
        let norm = (x * x + y * y + z * z + w * w).sqrt();
        if !norm.is_finite() || norm <= 0. || !placement.scale.is_finite() || placement.scale <= 0.
        {
            return Err(invalid("invalid doodad transform"));
        }
        let q = [x / norm, z / norm, -y / norm];
        let w = w / norm;
        let rotate = |v: [f32; 3]| {
            let t = cross(q, v).map(|v| 2. * v);
            let c = cross(q, t);
            std::array::from_fn(|i| v[i] + w * t[i] + c[i])
        };
        let [x, y, z] = placement.position;
        let offset = [x, z, -y];
        for vertex in &mut child.vertices {
            let v = rotate(vertex.position);
            vertex.position = std::array::from_fn(|i| v[i] * placement.scale + offset[i]);
            vertex.normal = rotate(vertex.normal);
            if vertex
                .position
                .iter()
                .chain(&vertex.normal)
                .any(|v| !v.is_finite())
            {
                return Err(invalid("non-finite doodad vertex"));
            }
            vertex.weights = [0; 4];
            vertex.joints = [0; 4];
        }
        self.append_equipment(child, &format!("doodad_{name}"))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Primitive, Rig, Vertex};
    fn chunk(tag: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
        let mut result = tag.to_vec();
        result.extend((bytes.len() as u32).to_le_bytes());
        result.extend(bytes);
        result
    }
    #[test]
    fn sets_resolve_file_ids_and_legacy_names_without_crossing_ranges() {
        let mut set = [0; 32];
        set[..4].copy_from_slice(b"Test");
        set[24..28].copy_from_slice(&1u32.to_le_bytes());
        let mut row = [0; 40];
        row[3] = 7;
        row[4..8].copy_from_slice(&2f32.to_le_bytes());
        row[28..32].copy_from_slice(&1f32.to_le_bytes());
        row[32..36].copy_from_slice(&2f32.to_le_bytes());
        row[36..40].copy_from_slice(&[1, 2, 3, 4]);
        let root = |tag, refs: &[u8]| {
            [chunk(b"SDOM", &set), chunk(b"DDOM", &row), chunk(tag, refs)].concat()
        };
        let modern = Doodads::parse(&root(b"IDOM", &42u32.to_le_bytes()))
            .unwrap()
            .unwrap();
        assert_eq!(modern.sets[0].instances, 0..1);
        assert_eq!(modern.placements[0].model, Some(Reference::File(42)));
        assert_eq!(modern.placements[0].flags, 7);
        assert_eq!(modern.placements[0].color, [1, 2, 3, 4]);
        assert_eq!(
            Doodads::parse(&root(b"NDOM", b"World\\Test.MDX\0"))
                .unwrap()
                .unwrap()
                .placements[0]
                .model,
            Some(Reference::Name("world\\test.m2".into()))
        );
        let mut bad = set;
        bad[24] = 2;
        assert!(Doodads::parse(&[chunk(b"SDOM", &bad), chunk(b"DDOM", &row)].concat()).is_err());
    }
    #[test]
    fn placement_csv_keeps_native_coordinates_wxyz_and_escaped_sets() {
        let p = Placement {
            model: Some(Reference::File(42)),
            position: [1., 2., 3.],
            rotation: [0.1, 0.2, 0.3, 0.4],
            scale: 2.,
            flags: 0,
            color: [255; 4],
        };
        let mut output = Vec::new();
        write_placements([(&p, "models/file_42.obj", "A;B", 42)], &mut output).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            format!("{DOODAD_HEADER}\nmodels/file_42.obj;1;2;3;0.4;0.1;0.2;0.3;2;\"A;B\";42\n")
        );
    }
    #[test]
    fn placement_rotates_scales_and_offsets_static_vertices() {
        let mut parent = Mesh {
            vertices: Vec::new(),
            primitives: Vec::new(),
            rig: Rig::default(),
        };
        let child = Mesh {
            vertices: vec![Vertex {
                position: [1., 0., 0.],
                normal: [1., 0., 0.],
                uv: [0.; 2],
                uv2: [0.; 2],
                weights: [255, 0, 0, 0],
                joints: [1, 0, 0, 0],
            }],
            primitives: vec![Primitive {
                name: "child".into(),
                indices: vec![0, 0, 0],
                materials: vec![],
            }],
            rig: Rig::default(),
        };
        let q = std::f32::consts::FRAC_1_SQRT_2;
        let placement = Placement {
            model: Some(Reference::File(42)),
            position: [1., 2., 3.],
            rotation: [0., 0., q, q],
            scale: 2.,
            flags: 0,
            color: [255; 4],
        };
        parent.append_doodad(child, &placement, "0_42").unwrap();
        let v = &parent.vertices[0];
        for (actual, expected) in v.position.iter().zip([1., 3., -4.]) {
            assert!((actual - expected).abs() < 0.0001);
        }
        for (actual, expected) in v.normal.iter().zip([0., 0., -1.]) {
            assert!((actual - expected).abs() < 0.0001);
        }
        assert_eq!(v.weights, [0; 4]);
        assert_eq!(parent.primitives[0].name, "doodad_0_42_child");
    }
}

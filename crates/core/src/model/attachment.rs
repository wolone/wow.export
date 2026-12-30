//! Modern M2 and SKEL attachment lookup, matching the original renderer.
use super::{MAX_INDICES, MAX_VERTICES, Mesh, array, chunks, get, invalid, u16_at, u32_at, vector};
use std::{collections::BTreeMap, io};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attachment {
    pub bone: u16,
    pub position: [f32; 3],
}

/// Resolve the attachment lookup by ID, not by the raw entry order.
/// Older compact MD20 test/legacy headers do not contain the attachment arrays.
pub fn attachment_points(bytes: &[u8]) -> io::Result<BTreeMap<u32, Attachment>> {
    let parts = chunks(bytes)?;
    if let Some(body) = get(&parts, b"MD21") {
        if body.len() < 136 || !body.starts_with(b"MD20") {
            return Err(invalid("invalid MD21 header for attachments"));
        }
        // The complete header ends at byte 304 (before optional combos).
        // Check the first declared array so compact headers cannot be mistaken
        // for an attachment table merely because vertices extend past it.
        let first = [
            8, 20, 28, 36, 44, 52, 60, 72, 80, 88, 96, 104, 112, 120, 128, 136, 144, 152,
        ]
        .into_iter()
        .filter(|&offset| offset + 8 <= body.len() && u32_at(body, offset) != 0)
        .map(|offset| u32_at(body, offset + 4))
        .min();
        if body.len() < 304 || first.is_some_and(|offset| offset < 304) {
            return Ok(BTreeMap::new());
        }
        parse(body, 240)
    } else if let Some(body) = get(&parts, b"SKA1") {
        parse(body, 0)
    } else {
        Ok(BTreeMap::new())
    }
}

fn parse(body: &[u8], header: usize) -> io::Result<BTreeMap<u32, Attachment>> {
    if body.get(header..header + 16).is_none() {
        return Err(invalid("truncated attachment header"));
    }
    let records = array(body, header, 40, 4096)?;
    let lookup = array(body, header + 8, 2, 4096)?;
    let mut result = BTreeMap::new();
    for (id, entry) in lookup.as_chunks::<2>().0.iter().enumerate() {
        let index = u16_at(entry, 0) as i16;
        if index < 0 {
            continue;
        }
        let row = records
            .get(index as usize * 40..index as usize * 40 + 40)
            .ok_or_else(|| invalid("attachment lookup out of range"))?;
        result.insert(
            id as u32,
            Attachment {
                bone: u16_at(row, 4),
                position: vector(row, 8)?,
            },
        );
    }
    Ok(result)
}

impl Mesh {
    /// Rigidly bind an equipment mesh to an existing parent bone. As in the
    /// original renderer, attachment positions are in model bind coordinates;
    /// the parent skin matrix (including inverse pivot) handles animation.
    pub fn attach(&mut self, mut equipment: Mesh, point: Attachment, name: &str) -> io::Result<()> {
        let joint = u8::try_from(point.bone)
            .map_err(|_| invalid("attachment bone exceeds vertex joint range"))?;
        if self.rig.bones.get(usize::from(joint)).is_none() {
            return Err(invalid("attachment bone outside parent skeleton"));
        }
        if self.vertices.len().saturating_add(equipment.vertices.len()) > MAX_VERTICES
            || self
                .triangle_count()
                .saturating_add(equipment.triangle_count())
                > MAX_INDICES / 3
        {
            return Err(invalid("attached mesh exceeds geometry budget"));
        }
        let base = self.vertices.len() as u32;
        for vertex in &mut equipment.vertices {
            for (coord, offset) in vertex.position.iter_mut().zip(point.position) {
                *coord += offset;
                if !coord.is_finite() {
                    return Err(invalid("non-finite attachment vertex"));
                }
            }
            vertex.weights = [255, 0, 0, 0];
            vertex.joints = [joint, 0, 0, 0];
        }
        for primitive in &mut equipment.primitives {
            primitive.name = format!("attachment_{name}_{}", primitive.name);
            for index in &mut primitive.indices {
                if *index as usize >= equipment.vertices.len() {
                    return Err(invalid("equipment index outside mesh"));
                }
                *index += base;
            }
        }
        self.vertices.append(&mut equipment.vertices);
        self.primitives.append(&mut equipment.primitives);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Bone, Primitive, Rig, Vertex};

    fn put32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn chunk(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut result = tag.to_vec();
        result.extend((body.len() as u32).to_le_bytes());
        result.extend(body);
        result
    }
    fn fixture(header: usize, array_offset: usize) -> Vec<u8> {
        let mut body = vec![0; array_offset + 40 + 24];
        for (offset, value) in [
            (header, 1),
            (header + 4, array_offset as u32),
            (header + 8, 12),
            (header + 12, array_offset as u32 + 40),
        ] {
            put32(&mut body, offset, value);
        }
        put32(&mut body, array_offset, 11);
        body[array_offset + 4..array_offset + 6].copy_from_slice(&1u16.to_le_bytes());
        for (index, value) in [1.0f32, 2., 3.].into_iter().enumerate() {
            put32(&mut body, array_offset + 8 + index * 4, value.to_bits());
        }
        body[array_offset + 40..].fill(255);
        body[array_offset + 62..array_offset + 64].fill(0);
        body
    }
    #[test]
    fn m2_and_skel_lookup_and_bounds() {
        let mut modern = fixture(240, 304);
        modern[..4].copy_from_slice(b"MD20");
        let expected = BTreeMap::from([(
            11,
            Attachment {
                bone: 1,
                position: [1., 3., -2.],
            },
        )]);
        assert_eq!(
            attachment_points(&chunk(b"MD21", &modern)).unwrap(),
            expected
        );
        assert_eq!(
            attachment_points(&chunk(b"SKA1", &fixture(0, 16))).unwrap(),
            expected
        );
        modern[364] = 2;
        modern[365] = 0;
        assert!(attachment_points(&chunk(b"MD21", &modern)).is_err());
        put32(&mut modern, 60, 1);
        put32(&mut modern, 64, 136);
        assert!(
            attachment_points(&chunk(b"MD21", &modern))
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn rigid_attachment_preserves_parent_and_materials() {
        let vertex = Vertex {
            position: [2., 0., 1.],
            normal: [0., 1., 0.],
            uv: [0.; 2],
            uv2: [0.; 2],
            weights: [255, 0, 0, 0],
            joints: [0; 4],
        };
        let mut parent = Mesh {
            vertices: vec![vertex.clone()],
            primitives: vec![],
            rig: Rig::default(),
        };
        parent.rig.bones = vec![
            Bone {
                parent: None,
                pivot: [0.; 3],
            },
            Bone {
                parent: Some(0),
                pivot: [9., 0., 0.],
            },
        ];
        let child = Mesh {
            vertices: vec![vertex; 3],
            primitives: vec![Primitive {
                name: "geoset_0_0".into(),
                indices: vec![0, 1, 2],
                materials: vec![],
            }],
            rig: Rig::default(),
        };
        let point = Attachment {
            bone: 1,
            position: [1., 3., -2.],
        };
        parent.attach(child, point, "helmet").unwrap();
        assert_eq!(parent.vertices[1].position, [3., 3., -1.]);
        assert_eq!(parent.vertices[1].joints, [1, 0, 0, 0]);
        assert_eq!(parent.vertices[1].weights, [255, 0, 0, 0]);
        assert_eq!(parent.primitives[0].indices, [1, 2, 3]);
        assert_eq!(parent.primitives[0].name, "attachment_helmet_geoset_0_0");
        assert_eq!(parent.rig.bones.len(), 2);
    }
}

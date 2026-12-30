//! Static M3 meshes using the original M3DT/MES3 chunk layout.
use super::{
    MAX_INDICES, MAX_VERTICES, Mesh, Primitive, Rig, Vertex, invalid, u16s, u32_at, uv, vector,
};
use std::io;

type Chunk<'a> = ([u8; 4], [u8; 4], u32, &'a [u8]);
fn chunks16(mut data: &[u8]) -> io::Result<Vec<Chunk<'_>>> {
    let mut out = Vec::new();
    while !data.is_empty() {
        if data.len() < 16 || out.len() >= 65536 {
            return Err(invalid("invalid M3 chunk header"));
        }
        let len = u32_at(data, 4) as usize;
        let (entry, tail) = data
            .split_at_checked(16 + len)
            .ok_or_else(|| invalid("M3 chunk exceeds file"))?;
        out.push((
            entry[..4].try_into().unwrap(),
            entry[8..12].try_into().unwrap(),
            u32_at(entry, 12),
            &entry[16..],
        ));
        data = tail;
    }
    Ok(out)
}

pub fn m3_mesh(bytes: &[u8]) -> io::Result<Mesh> {
    let root = chunks16(bytes)?;
    let mesh = root
        .iter()
        .find(|(tag, ..)| tag == b"MES3")
        .ok_or_else(|| invalid("missing M3 MES3"))?;
    let entries = chunks16(mesh.3)?;
    let required = |tag: &[u8; 4], format: &[u8; 4]| -> io::Result<&[u8]> {
        let (_, actual, _, data) = entries
            .iter()
            .find(|(t, ..)| t == tag)
            .ok_or_else(|| invalid("missing M3 vertex buffer"))?;
        if format != actual {
            return Err(invalid("unsupported M3 vertex format"));
        }
        Ok(data)
    };
    let (pos, tail) = required(b"VPOS", b"3F32")?.as_chunks::<12>();
    let (normal, ntail) = required(b"VNML", b"3F32")?.as_chunks::<12>();
    let (tex, ttail) = required(b"VUV0", b"2F32")?.as_chunks::<8>();
    let tex2 = if entries.iter().any(|(tag, ..)| tag == b"VUV1") {
        required(b"VUV1", b"2F32")?
    } else {
        &[]
    };
    let (tex2, tail2) = tex2.as_chunks::<8>();
    if !tail.is_empty()
        || !ntail.is_empty()
        || !ttail.is_empty()
        || !tail2.is_empty()
        || pos.len() > MAX_VERTICES
        || normal.len() != pos.len()
        || tex.len() != pos.len()
        || (!tex2.is_empty() && tex2.len() != pos.len())
    {
        return Err(invalid("invalid M3 vertex buffer lengths"));
    }
    let vertices = pos
        .iter()
        .zip(normal)
        .zip(tex)
        .enumerate()
        .map(|(i, ((p, n), t))| {
            Ok(Vertex {
                position: vector(p, 0)?,
                normal: vector(n, 0)?,
                uv: uv(t, 0)?,
                uv2: uv(tex2.get(i).unwrap_or(t), 0)?,
                weights: [0; 4],
                joints: [0; 4],
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    let indices = u16s(required(b"VINX", b"1U16")?)?;
    if indices.len() > MAX_INDICES || indices.iter().any(|&i| i as usize >= vertices.len()) {
        return Err(invalid("invalid M3 triangle index"));
    }
    let (_, nbytes, _, geo) = entries
        .iter()
        .find(|(tag, ..)| tag == b"VGEO")
        .ok_or_else(|| invalid("missing M3 geosets"))?;
    let (geosets, tail) = geo.as_chunks::<36>();
    if !tail.is_empty()
        || geosets.len() != u32::from_le_bytes(*nbytes) as usize
        || geosets.len() > 65536
    {
        return Err(invalid("invalid M3 geoset table"));
    }
    let (_, lod_count, base_count, lods) = entries
        .iter()
        .find(|(tag, ..)| tag == b"LODS")
        .ok_or_else(|| invalid("missing M3 LOD table"))?;
    let lod_count = u32::from_le_bytes(*lod_count) as usize + 1;
    let base_count = *base_count as usize;
    if base_count == 0
        || base_count.checked_mul(lod_count) != Some(geosets.len())
        || lods.len() != lod_count * 8
    {
        return Err(invalid("invalid M3 LOD count"));
    }
    let names = entries
        .iter()
        .find(|(tag, ..)| tag == b"VSTR")
        .map_or(&[][..], |entry| entry.3);
    let mut primitives = Vec::new();
    let mut total = 0;
    for (i, g) in geosets[..base_count].iter().enumerate() {
        let start = u32_at(g, 12) as usize;
        let count = u32_at(g, 16) as usize;
        let name_start = u32_at(g, 4) as usize;
        let name_len = u32_at(g, 8) as usize;
        total += count;
        if total > MAX_INDICES || !count.is_multiple_of(3) {
            return Err(invalid("invalid M3 geoset index count"));
        }
        if count == 0 {
            continue;
        }
        let name = if name_len == 0 {
            format!("geoset_{i}")
        } else {
            std::str::from_utf8(
                names
                    .get(
                        name_start
                            ..name_start
                                .checked_add(name_len)
                                .ok_or_else(|| invalid("M3 name overflow"))?,
                    )
                    .ok_or_else(|| invalid("M3 name out of bounds"))?,
            )
            .map_err(io::Error::other)?
            .trim_end_matches('\0')
            .to_string()
        };
        let face = indices
            .get(
                start
                    ..start
                        .checked_add(count)
                        .ok_or_else(|| invalid("M3 geoset range overflow"))?,
            )
            .ok_or_else(|| invalid("M3 geoset exceeds index table"))?;
        primitives.push(Primitive {
            name,
            indices: face.iter().map(|&i| u32::from(i)).collect(),
            materials: Vec::new(),
        });
    }
    if primitives.is_empty() {
        return Err(invalid("M3 has no base LOD triangles"));
    }
    Ok(Mesh {
        vertices,
        primitives,
        rig: Rig::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn chunk(tag: &[u8; 4], a: [u8; 4], b: u32, data: &[u8], output: &mut Vec<u8>) {
        output.extend(tag);
        output.extend((data.len() as u32).to_le_bytes());
        output.extend(a);
        output.extend(b.to_le_bytes());
        output.extend(data);
    }
    #[test]
    fn m3_base_lod_and_coordinate_conversion() {
        let mut mesh = Vec::new();
        let mut pos = [0; 36];
        pos[16..20].copy_from_slice(&2f32.to_le_bytes());
        chunk(b"VPOS", *b"3F32", 0, &pos, &mut mesh);
        chunk(b"VNML", *b"3F32", 0, &[0; 36], &mut mesh);
        chunk(b"VUV0", *b"2F32", 0, &[0; 24], &mut mesh);
        chunk(
            b"VINX",
            *b"1U16",
            0,
            &[0, 0, 1, 0, 2, 0, 0, 0, 2, 0, 1, 0],
            &mut mesh,
        );
        let mut geosets = [0; 72];
        geosets[16] = 3;
        geosets[48] = 3;
        geosets[52] = 3;
        chunk(b"VGEO", 2u32.to_le_bytes(), 0, &geosets, &mut mesh);
        chunk(b"LODS", 1u32.to_le_bytes(), 1, &[0; 16], &mut mesh);
        let mut bytes = Vec::new();
        chunk(b"MES3", [0; 4], 0, &mesh, &mut bytes);
        let m = m3_mesh(&bytes).unwrap();
        assert_eq!(m.triangle_count(), 1);
        assert_eq!(m.vertices[1].position, [0., 0., -2.]);
        assert!(m3_mesh(&bytes[..bytes.len() - 1]).is_err());
    }
}

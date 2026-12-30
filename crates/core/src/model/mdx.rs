//! Alpha MDLX static geometry for versions 1300 and 1500.
use super::{
    MAX_INDICES, MAX_VERTICES, MaterialLayer, Mesh, Primitive, Rig, Vertex, chunks, get, invalid,
    required, u16_at, u16s, u32_at, uv, vector,
};
use std::io;
fn take<'a>(data: &mut &'a [u8], size: usize) -> io::Result<&'a [u8]> {
    let (head, rest) = data
        .split_at_checked(size)
        .ok_or_else(|| invalid("truncated MDX geoset"))?;
    *data = rest;
    Ok(head)
}
fn number(data: &mut &[u8]) -> io::Result<usize> {
    Ok(u32_at(take(data, 4)?, 0) as usize)
}
fn tag(data: &mut &[u8], name: &[u8; 4]) -> io::Result<()> {
    if take(data, 4)? != name {
        return Err(invalid("unexpected MDX geoset tag"));
    }
    Ok(())
}
fn array<'a>(
    data: &mut &'a [u8],
    name: &[u8; 4],
    stride: usize,
    max: usize,
) -> io::Result<&'a [u8]> {
    tag(data, name)?;
    let count = number(data)?;
    if count > max {
        return Err(invalid("MDX array exceeds budget"));
    }
    take(data, count * stride)
}
fn vertex(p: &[u8], n: &[u8], t: Option<&[u8]>, t2: Option<&[u8]>) -> io::Result<Vertex> {
    let tex = t.map(|t| uv(t, 0)).transpose()?.unwrap_or([0.; 2]);
    Ok(Vertex {
        position: vector(p, 0)?,
        normal: vector(n, 0)?,
        uv: tex,
        uv2: t2.map(|t| uv(t, 0)).transpose()?.unwrap_or(tex),
        weights: [0; 4],
        joints: [0; 4],
    })
}
fn append(
    mesh: &mut Mesh,
    verts: Vec<Vertex>,
    faces: &[u8],
    material: usize,
    materials: &[Vec<MaterialLayer>],
    total_indices: &mut usize,
) -> io::Result<()> {
    let indices = u16s(faces)?;
    if mesh.vertices.len() + verts.len() > MAX_VERTICES
        || *total_indices + indices.len() > MAX_INDICES
        || !indices.len().is_multiple_of(3)
        || indices.iter().any(|&i| i as usize >= verts.len())
    {
        return Err(invalid("invalid MDX face/vertex count"));
    }
    if indices.is_empty() {
        return Ok(());
    }
    *total_indices += indices.len();
    let base = mesh.vertices.len() as u32;
    let layers = if materials.is_empty() || material == u32::MAX as usize {
        Vec::new()
    } else {
        materials
            .get(material)
            .ok_or_else(|| invalid("MDX material out of range"))?
            .clone()
    };
    mesh.primitives.push(Primitive {
        name: format!("geoset_{}", mesh.primitives.len()),
        indices: indices.into_iter().map(|i| base + u32::from(i)).collect(),
        materials: layers,
    });
    mesh.vertices.extend(verts);
    Ok(())
}

pub fn mdx_mesh(
    bytes: &[u8],
    mut resolve: impl FnMut(&str) -> Option<u32>,
) -> io::Result<(Mesh, usize)> {
    if !bytes.starts_with(b"MDLX") {
        return Err(invalid("invalid MDX magic"));
    }
    let entries = chunks(&bytes[4..])?;
    let version =
        get(&entries, b"VERS").map_or(1300, |v| if v.len() == 4 { u32_at(v, 0) } else { 0 });
    if !(1300..=1500).contains(&version) {
        return Err(invalid("unsupported MDX version"));
    }
    let mut missing = 0;
    let mut textures = Vec::new();
    let (tex, tail) = get(&entries, b"TEXS")
        .unwrap_or_default()
        .as_chunks::<268>();
    if !tail.is_empty() || tex.len() > 65536 {
        return Err(invalid("invalid MDX texture table"));
    }
    for t in tex {
        let name = std::str::from_utf8(&t[4..264])
            .map_err(io::Error::other)?
            .trim_end_matches('\0');
        textures.push(if name.is_empty() {
            0
        } else {
            resolve(name).unwrap_or_else(|| {
                missing += 1;
                0
            })
        });
    }
    let mut materials = Vec::new();
    if let Some(mut data) = get(&entries, b"MTLS") {
        let count = number(&mut data)?;
        take(&mut data, 4)?;
        if count > 65536 {
            return Err(invalid("too many MDX materials"));
        }
        for _ in 0..count {
            take(&mut data, 8)?;
            let count = number(&mut data)?;
            if count > 64 {
                return Err(invalid("too many MDX material layers"));
            }
            let mut layers = Vec::new();
            for _ in 0..count {
                let size = number(&mut data)?;
                if size < 28 {
                    return Err(invalid("invalid MDX material layer size"));
                }
                let layer = take(&mut data, size - 4)?;
                let texture = u32_at(layer, 8);
                let id = if texture == u32::MAX {
                    0
                } else {
                    *textures
                        .get(texture as usize)
                        .ok_or_else(|| invalid("MDX texture index out of range"))?
                };
                layers.push(MaterialLayer {
                    flags: u32_at(layer, 4),
                    blend_mode: u32_at(layer, 0),
                    shader_id: 0,
                    texture_ids: vec![id],
                });
            }
            materials.push(layers);
        }
    }
    let mut geo = required(&entries, b"GEOS")?;
    let count = number(&mut geo)?;
    if count == 0 || count > 65536 {
        return Err(invalid("invalid MDX geoset count"));
    }
    let mut mesh = Mesh {
        vertices: Vec::new(),
        primitives: Vec::new(),
        rig: Rig::default(),
    };
    let mut total_indices = 0;
    if version == 1500 {
        let mut headers = Vec::with_capacity(count);
        let mut total = 0;
        for _ in 0..count {
            let material = u32_at(take(&mut geo, 32)?, 0) as usize;
            tag(&mut geo, b"PVTX")?;
            let n = number(&mut geo)?;
            total += n;
            if total > MAX_VERTICES {
                return Err(invalid("MDX vertex budget exceeded"));
            }
            tag(&mut geo, b"PTYP")?;
            take(&mut geo, 4)?;
            tag(&mut geo, b"PVTX")?;
            take(&mut geo, 12)?;
            headers.push((material, n));
        }
        for (material, n) in headers {
            let mut vertices = Vec::with_capacity(n);
            for v in take(&mut geo, n * 48)?.as_chunks::<48>().0 {
                let mut vertex = vertex(&v[..12], &v[20..32], Some(&v[32..40]), None)?;
                vertex.weights = v[12..16].try_into().unwrap();
                vertex.joints = v[16..20].try_into().unwrap();
                vertices.push(vertex);
            }
            let face_header = take(&mut geo, 16)?;
            let count = u16_at(face_header, 8) as usize;
            let faces = take(&mut geo, count * 2)?;
            take(&mut geo, ((8 - count % 8) % 8) * 2)?;
            append(
                &mut mesh,
                vertices,
                faces,
                material,
                &materials,
                &mut total_indices,
            )?;
        }
    } else {
        for _ in 0..count {
            take(&mut geo, 4)?;
            let pos = array(&mut geo, b"VRTX", 12, MAX_VERTICES)?;
            let norm = array(&mut geo, b"NRMS", 12, MAX_VERTICES)?;
            if pos.len() != norm.len() {
                return Err(invalid("MDX normal count mismatch"));
            }
            let n = pos.len() / 12;
            let mut tex = None;
            let mut tex2 = None;
            if geo.starts_with(b"UVAS") {
                tag(&mut geo, b"UVAS")?;
                let count = number(&mut geo)?;
                if count > 8 {
                    return Err(invalid("too many MDX UV layers"));
                }
                for i in 0..count {
                    let data = take(&mut geo, n * 8)?;
                    if i == 0 {
                        tex = Some(data)
                    } else if i == 1 {
                        tex2 = Some(data)
                    }
                }
            }
            let types = array(&mut geo, b"PTYP", 1, MAX_INDICES)?;
            if types.iter().any(|&t| t != 4) {
                return Err(invalid("unsupported MDX primitive type"));
            }
            array(&mut geo, b"PCNT", 4, MAX_INDICES)?;
            let faces = array(&mut geo, b"PVTX", 2, MAX_INDICES)?;
            array(&mut geo, b"GNDX", 1, MAX_VERTICES)?;
            array(&mut geo, b"MTGC", 4, MAX_VERTICES)?;
            array(&mut geo, b"MATS", 4, MAX_INDICES)?;
            array(&mut geo, b"BIDX", 4, MAX_VERTICES)?;
            array(&mut geo, b"BWGT", 4, MAX_VERTICES)?;
            let material = number(&mut geo)?;
            take(&mut geo, 36)?;
            let anims = number(&mut geo)?;
            if anims > 65536 {
                return Err(invalid("too many MDX extents"));
            }
            take(&mut geo, anims * 28)?;
            let vertices = pos
                .as_chunks::<12>()
                .0
                .iter()
                .zip(norm.as_chunks::<12>().0)
                .enumerate()
                .map(|(i, (p, n))| {
                    vertex(
                        p,
                        n,
                        tex.map(|t| &t[i * 8..i * 8 + 8]),
                        tex2.map(|t| &t[i * 8..i * 8 + 8]),
                    )
                })
                .collect::<io::Result<Vec<_>>>()?;
            append(
                &mut mesh,
                vertices,
                faces,
                material,
                &materials,
                &mut total_indices,
            )?;
        }
    }
    if mesh.primitives.is_empty() {
        return Err(invalid("MDX no renderable geometry"));
    }
    Ok((mesh, missing))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn chunk(tag: &[u8; 4], body: &[u8], out: &mut Vec<u8>) {
        out.extend(tag);
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
    }
    fn arr(tag: &[u8; 4], count: u32, body: &[u8], out: &mut Vec<u8>) {
        out.extend(tag);
        out.extend(count.to_le_bytes());
        out.extend(body);
    }
    #[test]
    fn mdx_two_alpha_versions() {
        for version in [1300u32, 1500] {
            let mut geo = 1u32.to_le_bytes().to_vec();
            if version == 1300 {
                geo.extend([0; 4]);
                arr(b"VRTX", 3, &[0; 36], &mut geo);
                arr(b"NRMS", 3, &[0; 36], &mut geo);
                arr(b"UVAS", 1, &[0; 24], &mut geo);
                arr(b"PTYP", 1, &[4], &mut geo);
                arr(b"PCNT", 1, &3u32.to_le_bytes(), &mut geo);
                arr(b"PVTX", 3, &[0, 0, 1, 0, 2, 0], &mut geo);
                for tag in [b"GNDX", b"MTGC", b"MATS", b"BIDX", b"BWGT"] {
                    arr(tag, 0, &[], &mut geo)
                }
                geo.extend([0; 44]);
            } else {
                geo.extend([0; 32]);
                arr(b"PVTX", 3, &[], &mut geo);
                arr(b"PTYP", 1, &[], &mut geo);
                arr(b"PVTX", 3, &[0; 8], &mut geo);
                geo.extend([0; 144]);
                let mut header = [0; 16];
                header[8] = 3;
                geo.extend(header);
                geo.extend([0, 0, 1, 0, 2, 0]);
                geo.extend([0; 10]);
            }
            let mut bytes = b"MDLX".to_vec();
            chunk(b"VERS", &version.to_le_bytes(), &mut bytes);
            chunk(b"GEOS", &geo, &mut bytes);
            let (mesh, _) = mdx_mesh(&bytes, |_| None).unwrap();
            assert_eq!(mesh.triangle_count(), 1);
            assert!(mdx_mesh(&bytes[..bytes.len() - 1], |_| None).is_err());
        }
    }
}

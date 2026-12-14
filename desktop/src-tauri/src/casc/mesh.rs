// MD21 vertex and SKIN index layouts mirror the legacy M2Loader and Skin readers (MIT).
use super::{bytes, le32, tables::model_chunk, CascResult};

const MAX_VERTICES: usize = 65_536;
const MAX_INDICES: usize = 3_000_000;

fn md20(model: &[u8]) -> CascResult<&[u8]> {
    let header = model_chunk(model, b"MD21")?.ok_or("casc_not_model")?;
    if header.len() < 72 || !header.starts_with(b"MD20") {
        return Err("casc_corrupt");
    }
    Ok(header)
}

pub fn skin_file_id(model: &[u8]) -> CascResult<u32> {
    let views = le32(md20(model)?, 68)? as usize;
    let skins = model_chunk(model, b"SFID")?.ok_or("preview_no_skin")?;
    if views == 0 || skins.len() < 4 {
        return Err("preview_no_skin");
    }
    if skins.len() % 4 != 0 || views > skins.len() / 4 {
        return Err("casc_corrupt");
    }
    let id = le32(skins, 0)?;
    if id == 0 {
        Err("preview_no_skin")
    } else {
        Ok(id)
    }
}

pub fn encode(model: &[u8], skin: &[u8]) -> CascResult<Vec<u8>> {
    let model = md20(model)?;
    let count = le32(model, 60)? as usize;
    if count == 0 {
        return Err("preview_empty_mesh");
    }
    if count > MAX_VERTICES {
        return Err("casc_limit");
    }
    let vertices = bytes(model, le32(model, 64)? as usize, count * 48)?;
    if !skin.starts_with(b"SKIN") || skin.len() < 48 {
        return Err("casc_corrupt");
    }

    let lookup_count = le32(skin, 4)? as usize;
    let triangle_count = le32(skin, 12)? as usize;
    let sections_count = le32(skin, 28)? as usize;
    if lookup_count > MAX_VERTICES || triangle_count > MAX_INDICES || sections_count > MAX_VERTICES
    {
        return Err("casc_limit");
    }
    let lookup = bytes(skin, le32(skin, 8)? as usize, lookup_count * 2)?;
    let triangles = bytes(skin, le32(skin, 16)? as usize, triangle_count * 2)?;
    let sections = bytes(skin, le32(skin, 32)? as usize, sections_count * 48)?;
    let mut ranges = Vec::new();
    let mut indices = 0;
    for row in sections.chunks_exact(48) {
        let start = (usize::from(word(row, 2)) << 16) | usize::from(word(row, 8));
        let length = usize::from(word(row, 10));
        if length % 3 != 0
            || start
                .checked_add(length)
                .is_none_or(|end| end > triangle_count)
        {
            return Err("casc_corrupt");
        }
        indices += length;
        if indices > MAX_INDICES {
            return Err("casc_limit");
        }
        ranges.push((start, length));
    }
    if indices == 0 {
        return Err("preview_empty_mesh");
    }

    // WMP1: header, then tightly packed xyz positions, xyz normals, and u16 indices.
    let mut output = Vec::with_capacity(12 + count * 24 + indices * 2);
    output.extend_from_slice(b"WMP1");
    output.extend_from_slice(&(count as u32).to_le_bytes());
    output.extend_from_slice(&(indices as u32).to_le_bytes());
    for field in [0, 20] {
        for vertex in vertices.chunks_exact(48) {
            let read = |offset| f32::from_le_bytes(vertex[offset..offset + 4].try_into().unwrap());
            for value in [read(field), read(field + 8), -read(field + 4)] {
                if !value.is_finite() {
                    return Err("casc_corrupt");
                }
                output.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    for (start, length) in ranges {
        for step in start..start + length {
            let index = usize::from(word(triangles, step * 2));
            if index >= lookup_count {
                return Err("casc_corrupt");
            }
            let vertex = word(lookup, index * 2);
            if usize::from(vertex) >= count {
                return Err("casc_corrupt");
            }
            output.extend_from_slice(&vertex.to_le_bytes());
        }
    }
    Ok(output)
}

fn word(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(data[offset..offset + 2].try_into().unwrap())
}

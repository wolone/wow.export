// MD21 vertex and SKIN index layouts mirror the legacy M2Loader and Skin readers (MIT).
use super::{blp, bytes, le32, material, tables::model_chunk, CascResult};
use std::collections::HashMap;

const MAX_VERTICES: usize = 65_536;
const MAX_INDICES: usize = 3_000_000;
const MAX_TEXTURES: usize = 32;
const MAX_TEXTURE_BYTES: usize = 32 * 1024 * 1024;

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

pub fn encode(
    container: &[u8],
    skin: &[u8],
    mut read_texture: impl FnMut(u32) -> CascResult<Vec<u8>>,
) -> CascResult<Vec<u8>> {
    let model = md20(container)?;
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
    let bindings = material::bindings(container, model, skin, sections_count).ok();
    let mut ranges = Vec::new();
    let mut indices = 0;
    for (section, row) in sections.chunks_exact(48).enumerate() {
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
        if length > 0 {
            ranges.push((start, length, section, u32::from(word(row, 0))));
        }
    }
    if indices == 0 {
        return Err("preview_empty_mesh");
    }

    // WMP3: geometry plus geoset-tagged submesh ranges and shared, bounded RGBA textures.
    let mut output = Vec::with_capacity(20 + count * 40 + indices * 2 + ranges.len() * 20);
    output.extend_from_slice(b"WMP3");
    for value in [count, indices, ranges.len(), 0] {
        output.extend_from_slice(&(value as u32).to_le_bytes());
    }
    for (field, len) in [(0, 3), (20, 3), (32, 2), (40, 2)] {
        for vertex in vertices.chunks_exact(48) {
            let read = |offset| f32::from_le_bytes(vertex[offset..offset + 4].try_into().unwrap());
            let values = if len == 3 {
                [read(field), read(field + 8), -read(field + 4)]
            } else {
                [read(field), read(field + 4), 0.0]
            };
            for value in &values[..len] {
                if !value.is_finite() {
                    return Err("casc_corrupt");
                }
                output.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    for &(start, length, _, _) in &ranges {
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

    let mut textures = Vec::new();
    let mut cache = HashMap::new();
    let mut total_bytes = 0;
    let mut start = 0;
    for (_, length, section, geoset_id) in ranges {
        let binding = bindings.as_ref().and_then(|bindings| bindings[section]);
        let (mut index, mut flags) = (u32::MAX, 0);
        if let Some(binding) = binding {
            if !cache.contains_key(&binding.file_id) && cache.len() < MAX_TEXTURES {
                let loaded = read_texture(binding.file_id)
                    .and_then(|raw| blp::decode(&raw))
                    .ok()
                    .filter(|texture| total_bytes + texture.rgba.len() <= MAX_TEXTURE_BYTES)
                    .map(|texture| {
                        let index = textures.len() as u32;
                        total_bytes += texture.rgba.len();
                        textures.push(texture);
                        index
                    });
                cache.insert(binding.file_id, loaded);
            }
            if let Some(Some(mapped)) = cache.get(&binding.file_id) {
                index = *mapped;
                flags = binding.flags;
            }
        }
        for word in [start as u32, length as u32, index, flags, geoset_id] {
            output.extend_from_slice(&word.to_le_bytes());
        }
        start += length;
    }
    output[16..20].copy_from_slice(&(textures.len() as u32).to_le_bytes());
    for texture in textures {
        output.extend_from_slice(&texture.width.to_le_bytes());
        output.extend_from_slice(&texture.height.to_le_bytes());
        output.extend_from_slice(&texture.rgba);
    }
    Ok(output)
}

fn word(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(data[offset..offset + 2].try_into().unwrap())
}

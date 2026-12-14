// Base texture assignment mirrors wow.export's M2 texture-combo and SKIN unit lookup (MIT).
use super::{bytes, le32, tables::model_chunk, CascResult};

#[derive(Clone, Copy)]
pub struct Binding {
    pub file_id: u32,
    pub flags: u32,
}

fn table(data: &[u8], offset: usize, stride: usize) -> CascResult<&[u8]> {
    let count = le32(data, offset)? as usize;
    let start = le32(data, offset + 4)? as usize;
    if count > 65_536 {
        return Err("casc_limit");
    }
    if count == 0 {
        return Ok(&[]);
    }
    bytes(data, start, count * stride)
}

// A malformed or unsupported material never hides valid geometry.
pub fn bindings(
    model: &[u8],
    md20: &[u8],
    skin: &[u8],
    sections: usize,
) -> CascResult<Vec<Option<Binding>>> {
    let mut out = vec![None; sections];
    let Some(txids) = model_chunk(model, b"TXID")? else {
        return Ok(out);
    };
    let textures = table(md20, 80, 16)?;
    let materials = table(md20, 112, 4)?;
    let combos = table(md20, 128, 2)?;
    let coords = table(md20, 136, 2)?;
    let units = table(skin, 36, 24)?;
    let mut seen = vec![false; sections];
    for unit in units.chunks_exact(24) {
        let section = word(unit, 4);
        if section >= sections || seen[section] || word(unit, 12) != 0 {
            continue;
        }
        seen[section] = true;
        if word(unit, 14) != 1 {
            continue;
        }
        let Some(material) = materials.get(word(unit, 10) * 4..word(unit, 10) * 4 + 4) else {
            continue;
        };
        let blend = word(material, 2);
        if blend > 1 {
            continue;
        }
        let Some(combo) = combos.get(word(unit, 16) * 2..word(unit, 16) * 2 + 2) else {
            continue;
        };
        let slot = word(combo, 0);
        let Some(texture) = textures.get(slot * 16..slot * 16 + 16) else {
            continue;
        };
        if le32(texture, 0)? != 0 {
            continue;
        }
        let file_id = le32(txids, slot * 4).unwrap_or(0);
        if file_id == 0 {
            continue;
        }
        let uv = if coords.is_empty() {
            0
        } else {
            let Some(coord) = coords.get(word(unit, 18) * 2..word(unit, 18) * 2 + 2) else {
                continue;
            };
            word(coord, 0)
        };
        if uv > 1 {
            continue;
        }
        let flags = le32(texture, 4)? & 3
            | ((blend == 1) as u32) << 2
            | (((word(material, 0) & 1) != 0) as u32) << 3
            | (uv as u32) << 4;
        out[section] = Some(Binding { file_id, flags });
    }
    Ok(out)
}

fn word(data: &[u8], offset: usize) -> usize {
    u16::from_le_bytes(data[offset..offset + 2].try_into().unwrap()) as usize
}

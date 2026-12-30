//! Modern MH2O liquid data; the JSON shape follows the legacy exporter.
use crate::{
    model::{chunks, float, get, invalid, u16_at, u32_at},
    terrain::{TILE_SIZE, Terrain},
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, io};

pub fn liquids(bytes: &[u8], terrain: &Terrain) -> io::Result<Option<Value>> {
    let entries = chunks(bytes)?;
    let Some(data) = get(&entries, b"O2HM") else {
        return Ok(None);
    };
    const HEADER: usize = 256 * 12;
    let headers = data
        .get(..HEADER)
        .ok_or_else(|| invalid("truncated MH2O header"))?;
    let slice = |offset: usize, len: usize| {
        if offset < HEADER {
            return Err(invalid("MH2O offset inside header"));
        }
        data.get(
            offset
                ..offset
                    .checked_add(len)
                    .ok_or_else(|| invalid("MH2O offset overflow"))?,
        )
        .ok_or_else(|| invalid("truncated MH2O data"))
    };
    let mut offsets = BTreeSet::from([data.len()]);
    for h in headers.as_chunks::<12>().0.iter() {
        let count = u32_at(h, 4) as usize;
        if count > 16 {
            return Err(invalid("too many MH2O layers"));
        }
        let attrs = u32_at(h, 8) as usize;
        if attrs != 0 {
            slice(attrs, 16)?;
            offsets.insert(attrs);
        }
        if count > 0 {
            let start = u32_at(h, 0) as usize;
            offsets.insert(start);
            for i in slice(start, count * 24)?.as_chunks::<24>().0.iter() {
                for ofs in [u32_at(i, 16), u32_at(i, 20)] {
                    if ofs > 0 {
                        slice(ofs as usize, 1)?;
                        offsets.insert(ofs as usize);
                    }
                }
            }
        }
    }
    let mut output = Vec::with_capacity(256);
    for (ci, h) in headers.as_chunks::<12>().0.iter().enumerate() {
        let attrs_at = u32_at(h, 8) as usize;
        let attrs = if attrs_at == 0 {
            [0; 16]
        } else {
            slice(attrs_at, 16)?.try_into().unwrap()
        };
        let mut instances = Vec::new();
        let count = u32_at(h, 4) as usize;
        if count > 0 {
            for (ii, i) in slice(u32_at(h, 0) as usize, count * 24)?
                .as_chunks::<24>()
                .0
                .iter()
                .enumerate()
            {
                let kind = u16_at(i, 0);
                let object = u16_at(i, 2);
                let min = float(i, 4)?;
                let max = float(i, 8)?;
                let [x, y, w, h] = if object <= 41 {
                    [0, 0, 8, 8]
                } else {
                    i[12..16].try_into().unwrap()
                };
                if w == 0
                    || h == 0
                    || u16::from(x) + u16::from(w) > 8
                    || u16::from(y) + u16::from(h) > 8
                    || min > max
                {
                    return Err(invalid("invalid MH2O extent"));
                }
                let bitmap_at = u32_at(i, 16) as usize;
                let vertex_at = u32_at(i, 20) as usize;
                let bitmap = if bitmap_at == 0 {
                    vec![]
                } else {
                    slice(bitmap_at, (usize::from(w) * usize::from(h)).div_ceil(8))?.to_vec()
                };
                let n = (usize::from(w) + 1) * (usize::from(h) + 1);
                let avg = min / 2. + max / 2.;
                let mut heights = vec![avg; n];
                let mut uv = Vec::new();
                let mut depth = Vec::new();
                if vertex_at != 0 {
                    let end = *offsets
                        .range((
                            std::ops::Bound::Excluded(vertex_at),
                            std::ops::Bound::Unbounded,
                        ))
                        .next()
                        .ok_or_else(|| invalid("missing MH2O data end"))?;
                    let v = slice(vertex_at, end - vertex_at)?;
                    if v.len() % n != 0 {
                        return Err(invalid("invalid MH2O vertex data size"));
                    }
                    let stride = v.len() / n;
                    if !matches!(stride, 1 | 5 | 8 | 9) {
                        return Err(invalid("unsupported MH2O vertex format"));
                    }
                    if stride != 1 {
                        for (j, value) in heights.iter_mut().enumerate() {
                            *value = float(v, j * 4)?;
                        }
                    }
                    if matches!(stride, 8 | 9) {
                        for pair in v[n * 4..n * 8].as_chunks::<4>().0.iter() {
                            uv.push(json!({"x":u16_at(pair,0),"y":u16_at(pair,2)}));
                        }
                    }
                    if matches!(stride, 1 | 5 | 9) {
                        depth.extend_from_slice(&v[v.len() - n..]);
                    }
                }
                let base = terrain
                    .chunk_position(ci)
                    .ok_or_else(|| invalid("MH2O references missing terrain chunk"))?;
                let unit = TILE_SIZE / 128.;
                let mut vertices = json!({"height":heights});
                if !uv.is_empty() {
                    vertices["uv"] = json!(uv)
                }
                if !depth.is_empty() {
                    vertices["depth"] = json!(depth)
                }
                instances.push(json!({"chunkIndex":ci,"instanceIndex":ii,"liquidType":kind,"liquidObject":object,
                    "minHeightLevel":min,"maxHeightLevel":max,"xOffset":x,"yOffset":y,"width":w,"height":h,
                    "bitmap":bitmap,"vertexData":vertices,"offsetExistsBitmap":bitmap_at,"offsetVertexData":vertex_at,
                    "worldPosition":[base[1]-(f32::from(x)+f32::from(w)/2.)*unit, avg+base[2],base[0]-(f32::from(y)+f32::from(h)/2.)*unit],
                    "terrainChunkPosition":base}));
            }
        }
        output.push(json!({"attributes":{"fishable":u64::from_le_bytes(attrs[..8].try_into().unwrap()),"deep":u64::from_le_bytes(attrs[8..].try_into().unwrap())},"instances":instances}));
    }
    Ok(Some(json!({"liquidChunks":output})))
}

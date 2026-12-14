use super::{be32, bytes, le32, CascResult, Key};

pub fn encoding_key(table: &[u8], target: Key) -> CascResult<Key> {
    if bytes(table, 0, 2)? != b"EN" {
        return Err("casc_corrupt");
    }
    if bytes(table, 2, 3)? != [1, 16, 16] {
        return Err("casc_unsupported");
    }

    let page_size = u16::from_be_bytes(bytes(table, 5, 2)?.try_into().unwrap()) as usize * 1024;
    let page_count = be32(table, 9)? as usize;
    let spec_size = be32(table, 18)? as usize;
    if page_size == 0 || page_count == 0 {
        return Err("casc_corrupt");
    }
    let records = page_count.checked_mul(page_size).ok_or("casc_corrupt")?;
    let start = page_count
        .checked_mul(32)
        .and_then(|header| header.checked_add(spec_size))
        .and_then(|header| header.checked_add(22))
        .ok_or("casc_corrupt")?;
    for page in bytes(table, start, records)?.chunks_exact(page_size) {
        let mut offset = 0;
        while offset < page_size {
            let count = page[offset] as usize;
            if count == 0 {
                break;
            }
            let entry = bytes(page, offset, 22 + count * 16)?;
            if entry[6..22] == target {
                return Ok(entry[22..38].try_into().unwrap());
            }
            offset += entry.len();
        }
    }
    Err("casc_missing")
}

// The desktop slice uses modern TSFM roots only; game locale is independent of UI locale.
pub fn root_key(root: &[u8], file_id: u32, locale: u32) -> CascResult<Key> {
    if bytes(root, 0, 4)? != b"TSFM" {
        return Err("casc_unsupported");
    }
    let header = le32(root, 4)? as usize;
    let version = if header == 24 { le32(root, 8)? } else { 0 };
    let (mut pos, total, named) = match version {
        0 => (12, le32(root, 4)?, le32(root, 8)?),
        1 | 2 => (24, le32(root, 12)?, le32(root, 16)?),
        _ => return Err("casc_unsupported"),
    };
    if named > total {
        return Err("casc_corrupt");
    }

    while pos < root.len() {
        let header_size = if version == 2 { 17 } else { 12 };
        let block = bytes(root, pos, header_size)?;
        let count = le32(block, 0)? as usize;
        let (content, locales) = if version == 2 {
            (
                le32(block, 8)? | le32(block, 12)? | (u32::from(block[16]) << 17),
                le32(block, 4)?,
            )
        } else {
            (le32(block, 4)?, le32(block, 8)?)
        };
        pos += header_size;
        let nameless = named != total && content & 0x10000000 != 0;
        let len = count
            .checked_mul(if nameless { 20 } else { 28 })
            .ok_or("casc_corrupt")?;
        let payload = bytes(root, pos, len)?;
        pos += len;
        if content & 0x80 != 0 || locales & locale == 0 {
            continue;
        }

        let mut next = 0i64;
        for (i, delta) in payload[..count * 4].chunks_exact(4).enumerate() {
            let id = next + i64::from(i32::from_le_bytes(delta.try_into().unwrap()));
            let id = u32::try_from(id).map_err(|_| "casc_corrupt")?;
            if id == file_id {
                return Ok(bytes(payload, count * 4 + i * 16, 16)?.try_into().unwrap());
            }
            next = i64::from(id) + 1;
        }
    }
    Err("casc_missing")
}

pub fn model_chunk<'a>(model: &'a [u8], kind: &[u8; 4]) -> CascResult<Option<&'a [u8]>> {
    if bytes(model, 0, 4)? != b"MD21" {
        return Err("casc_not_model");
    }
    let mut offset = 0;
    while offset < model.len() {
        let chunk = bytes(model, offset, 8)?;
        let len = le32(chunk, 4)? as usize;
        offset += 8;
        let payload = bytes(model, offset, len)?;
        if chunk.starts_with(kind) {
            return Ok(Some(payload));
        }
        offset += len;
    }
    Ok(None)
}

pub fn first_texture(model: &[u8]) -> CascResult<Option<u32>> {
    let Some(payload) = model_chunk(model, b"TXID")? else {
        return Ok(None);
    };
    if payload.len() % 4 != 0 {
        return Err("casc_corrupt");
    }
    Ok(payload
        .chunks_exact(4)
        .map(|id| u32::from_le_bytes(id.try_into().unwrap()))
        .find(|id| *id != 0))
}

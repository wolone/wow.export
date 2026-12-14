use super::{be32, bytes, CascResult, Key};
use flate2::bufread::ZlibDecoder;
use std::io::Read;

const MAX_DECODED: usize = 256 * 1024 * 1024;

pub fn decode(raw: &[u8], key: Key) -> CascResult<Vec<u8>> {
    if bytes(raw, 0, 4)? != b"BLTE" {
        return Err("casc_corrupt");
    }
    let header = be32(raw, 4)? as usize;
    let hashed = if header == 0 {
        raw
    } else {
        bytes(raw, 0, header)?
    };
    if md5::compute(hashed).0 != key {
        return Err("casc_corrupt");
    }

    let mut output = Vec::new();
    if header == 0 {
        append(
            bytes(raw, 8, raw.len().saturating_sub(8))?,
            None,
            &mut output,
        )?;
        return Ok(output);
    }
    let info = bytes(raw, 8, 4)?;
    let n = u32::from_be_bytes([0, info[1], info[2], info[3]]) as usize;
    if info[0] != 15 || n == 0 || header != 12 + n * 24 {
        return Err("casc_corrupt");
    }

    let mut offset = header;
    for row in raw[12..header].chunks_exact(24) {
        let compressed = be32(row, 0)? as usize;
        let size = be32(row, 4)? as usize;
        let frame = bytes(raw, offset, compressed)?;
        let hash = bytes(row, 8, 16)?;
        if hash.iter().any(|&byte| byte != 0) && md5::compute(frame).0 != hash {
            return Err("casc_corrupt");
        }
        append(frame, Some(size), &mut output)?;
        offset += compressed;
    }
    if offset != raw.len() {
        return Err("casc_corrupt");
    }
    Ok(output)
}

fn append(frame: &[u8], size: Option<usize>, output: &mut Vec<u8>) -> CascResult<()> {
    let (kind, data) = frame.split_first().ok_or("casc_corrupt")?;
    let remaining = MAX_DECODED - output.len();
    if size.is_some_and(|size| size > remaining) {
        return Err("casc_limit");
    }
    let start = output.len();
    match kind {
        b'N' if data.len() <= remaining => output.extend_from_slice(data),
        b'N' => return Err("casc_limit"),
        b'Z' => {
            let cap = size.unwrap_or(remaining);
            let mut reader = ZlibDecoder::new(data);
            (&mut reader)
                .take(cap as u64 + 1)
                .read_to_end(output)
                .map_err(|_| "casc_corrupt")?;
            if output.len() - start > cap {
                return Err(if size.is_none() {
                    "casc_limit"
                } else {
                    "casc_corrupt"
                });
            }
            if reader.total_in() != data.len() as u64 {
                return Err("casc_corrupt");
            }
        }
        b'E' => return Err("casc_encrypted"),
        _ => return Err("casc_unsupported"),
    }
    if size.is_some_and(|size| size != output.len() - start) {
        return Err("casc_corrupt");
    }
    Ok(())
}

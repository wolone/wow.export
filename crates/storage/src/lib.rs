//! Bounded readers for World of Warcraft resource archives.

pub mod build;
pub mod listfile;
pub mod local;
pub mod mpq;
pub mod remote;
pub mod tables;
pub mod tact;

use flate2::read::ZlibDecoder;
use std::io::{self, Read};
use tact::TactKeys;

/// Decode a BLTE file, checking the encoding key, optional chunk hashes and
/// decoded sizes. The caller supplies a ceiling on total decoded bytes.
pub fn decode_blte(
    input: &[u8],
    encoding_key: [u8; 16],
    max_decoded_size: usize,
) -> io::Result<Vec<u8>> {
    decode_blte_internal(input, encoding_key, max_decoded_size, None)
}

/// Decode encrypted BLTE using explicitly imported key material.
pub fn decode_blte_with_keys(
    input: &[u8],
    encoding_key: [u8; 16],
    max_decoded_size: usize,
    keys: &TactKeys,
) -> io::Result<Vec<u8>> {
    decode_blte_internal(input, encoding_key, max_decoded_size, Some(keys))
}

pub(crate) fn decode_blte_internal(
    input: &[u8],
    encoding_key: [u8; 16],
    max_decoded_size: usize,
    keys: Option<&TactKeys>,
) -> io::Result<Vec<u8>> {
    if input.get(..4) != Some(b"BLTE") {
        return Err(invalid("invalid BLTE magic"));
    }
    let header_size = be_size(
        input
            .get(4..8)
            .ok_or_else(|| invalid("truncated BLTE header"))?,
    )?;
    let mut output = Vec::new();
    if header_size == 0 {
        verify_md5(input, encoding_key)?;
        append_chunk(&input[8..], None, max_decoded_size, &mut output, 0, keys)?;
        return Ok(output);
    }

    let header = input
        .get(..header_size)
        .ok_or_else(|| invalid("BLTE header outside input"))?;
    let table = header
        .get(8..12)
        .ok_or_else(|| invalid("truncated BLTE table"))?;
    let count = ((table[1] as usize) << 16) | ((table[2] as usize) << 8) | table[3] as usize;
    if table[0] != 0x0f
        || count == 0
        || count.checked_mul(24).and_then(|n| n.checked_add(12)) != Some(header_size)
    {
        return Err(invalid("invalid BLTE table format or size"));
    }
    verify_md5(header, encoding_key)?;

    let mut offset = header_size;
    for (index, entry) in header[12..].as_chunks::<24>().0.iter().enumerate() {
        let compressed = be_size(&entry[..4])?;
        let decoded = be_size(&entry[4..8])?;
        let key: [u8; 16] = entry[8..24]
            .try_into()
            .map_err(|_| invalid("invalid BLTE chunk hash"))?;
        let end = offset
            .checked_add(compressed)
            .ok_or_else(|| invalid("BLTE chunk offset overflow"))?;
        let block = input
            .get(offset..end)
            .ok_or_else(|| invalid("truncated BLTE chunk"))?;
        // Legacy readers accept an all-zero chunk checksum as absent.
        if key != [0; 16] {
            verify_md5(block, key)?;
        }
        let remaining = max_decoded_size
            .checked_sub(output.len())
            .ok_or_else(|| invalid("BLTE output exceeds limit"))?;
        append_chunk(
            block,
            Some(decoded),
            remaining,
            &mut output,
            index as u32,
            keys,
        )?;
        offset = end;
    }
    if offset != input.len() {
        return Err(invalid("extra bytes after BLTE chunks"));
    }
    Ok(output)
}

fn append_chunk(
    block: &[u8],
    expected: Option<usize>,
    budget: usize,
    destination: &mut Vec<u8>,
    chunk_index: u32,
    keys: Option<&TactKeys>,
) -> io::Result<()> {
    let decrypted;
    let block = if let Some(payload) = block.strip_prefix(b"E") {
        let keys = keys.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                "encrypted BLTE requires imported TACT keys",
            )
        })?;
        decrypted = keys.decrypt_chunk(payload, chunk_index)?;
        decrypted.as_slice()
    } else {
        block
    };
    let (&mode, payload) = block
        .split_first()
        .ok_or_else(|| invalid("empty BLTE chunk"))?;
    if expected.is_some_and(|size| size > budget) {
        return Err(invalid("BLTE declared decoded size exceeds limit"));
    }
    let limit = expected.unwrap_or(budget);
    let before = destination.len();
    match mode {
        b'N' => {
            if payload.len() > limit {
                return Err(invalid("BLTE chunk exceeds decoded limit"));
            }
            destination.extend_from_slice(payload);
        }
        b'Z' => {
            ZlibDecoder::new(payload)
                .take((limit as u64).saturating_add(1))
                .read_to_end(destination)?;
        }
        b'E' => {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "nested encrypted BLTE blocks are unsupported",
            ));
        }
        b'F' => {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "recursive BLTE frames are unsupported",
            ));
        }
        _ => return Err(invalid("unknown BLTE chunk mode")),
    }
    let appended = destination.len() - before;
    if appended > limit || expected.is_some_and(|size| size != appended) {
        return Err(invalid(
            "BLTE decoded size mismatch or output exceeds limit",
        ));
    }
    Ok(())
}

fn be_size(bytes: &[u8]) -> io::Result<usize> {
    let bytes = bytes
        .try_into()
        .map_err(|_| invalid("truncated BLTE size"))?;
    Ok(u32::from_be_bytes(bytes) as usize)
}

fn verify_md5(bytes: &[u8], expected: [u8; 16]) -> io::Result<()> {
    if md5::compute(bytes).0 == expected {
        Ok(())
    } else {
        Err(invalid("BLTE MD5 checksum mismatch"))
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    fn compressed(data: &[u8]) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(vec![b'Z'], Compression::default());
        encoder.write_all(data).expect("compress synthetic payload");
        encoder.finish().expect("finish synthetic payload")
    }

    fn table_container(blocks: &[(&[u8], u32)]) -> (Vec<u8>, [u8; 16]) {
        let header_size = 12 + blocks.len() * 24;
        let mut input = b"BLTE".to_vec();
        input.extend((header_size as u32).to_be_bytes());
        input.extend([0x0f, 0, 0, blocks.len() as u8]);
        for (block, decoded_size) in blocks {
            input.extend((block.len() as u32).to_be_bytes());
            input.extend(decoded_size.to_be_bytes());
            input.extend(md5::compute(block).0);
        }
        let key = md5::compute(&input).0;
        for (block, _) in blocks {
            input.extend(*block);
        }
        (input, key)
    }

    #[test]
    fn single_chunks_and_multi_chunk_container_verify_integrity() {
        let plain = b"BLTE\0\0\0\0Nhello";
        assert_eq!(
            decode_blte(plain, md5::compute(plain).0, 5).unwrap(),
            b"hello"
        );
        let zip = compressed(b" world");
        let single = [b"BLTE\0\0\0\0".as_slice(), &zip].concat();
        assert_eq!(
            decode_blte(&single, md5::compute(&single).0, 6).unwrap(),
            b" world"
        );

        let (mut data, key) = table_container(&[(b"Nhello", 5), (&zip, 6)]);
        assert_eq!(decode_blte(&data, key, 11).unwrap(), b"hello world");
        assert!(decode_blte(&data, key, 10).is_err());
        assert!(decode_blte(&data[..data.len() - 1], key, 11).is_err());
        assert!(decode_blte(&data, [1; 16], 11).is_err());
        data.push(0);
        assert!(decode_blte(&data, key, 11).is_err());
        data.pop();
        let last = data.last_mut().unwrap();
        *last ^= 1;
        assert!(decode_blte(&data, key, 11).is_err());
    }

    #[test]
    fn malformed_encrypted_and_over_budget_chunks_fail_safely() {
        let encrypted = b"BLTE\0\0\0\0Eabc";
        assert_eq!(
            decode_blte(encrypted, md5::compute(encrypted).0, 32)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Unsupported
        );
        let invalid_mode = b"BLTE\0\0\0\0Q";
        assert!(decode_blte(invalid_mode, md5::compute(invalid_mode).0, 32).is_err());
        assert!(decode_blte(b"BLTE", [0; 16], 128).is_err());
        let compressed = compressed(&[42; 4096]);
        let (data, key) = table_container(&[(&compressed, 5)]);
        assert!(decode_blte(&data, key, 5).is_err());
        let (data, key) = table_container(&[(&compressed, 4096)]);
        assert!(decode_blte(&data, key, 1).is_err());
    }
}

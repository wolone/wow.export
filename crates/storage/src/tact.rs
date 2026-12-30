//! TACT keyring import and encrypted BLTE chunk decoding.
//! Keys are supplied by a local or public metadata keyring; no keys are embedded or logged.

use crate::{
    invalid,
    local::{parse_key, read_limited},
};
use salsa20::{
    Salsa20, SalsaCore,
    cipher::{StreamCipher, consts::U10},
};
use std::{collections::HashMap, io, path::Path};

/// Imported 16-byte or 32-byte TACT keys indexed by numeric key name.
#[derive(Default)]
pub struct TactKeys {
    keys: HashMap<u64, Vec<u8>>,
}

impl TactKeys {
    /// Read a local TACT key text file or original wow.export JSON keyring.
    pub fn read(path: &Path) -> io::Result<Self> {
        let bytes = read_limited(path, 4 * 1024 * 1024)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| invalid("TACT keys must be UTF-8"))?;
        Self::parse(text)
    }

    /// Parse a keyring without exposing key bytes in errors.
    pub fn parse(text: &str) -> io::Result<Self> {
        let text = text.trim_start_matches('\u{feff}').trim();
        let mut ring = Self::default();
        if text.starts_with('{') {
            let keys: HashMap<String, String> =
                serde_json::from_str(text).map_err(|_| invalid("invalid TACT JSON keyring"))?;
            for (name, key) in keys {
                ring.insert(&name, &key)?;
            }
        } else {
            for line in text
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
            {
                let mut fields = line.split_ascii_whitespace();
                let name = fields
                    .next()
                    .ok_or_else(|| invalid("missing TACT key name"))?;
                let key = fields
                    .next()
                    .ok_or_else(|| invalid("missing TACT key value"))?;
                if fields.next().is_some() {
                    return Err(invalid("invalid TACT text record"));
                }
                ring.insert(name, key)?;
            }
        }
        if ring.keys.is_empty() {
            return Err(invalid("no valid TACT keys"));
        }
        Ok(ring)
    }

    /// Number of loaded keys (does not reveal key material).
    pub fn count(&self) -> usize {
        self.keys.len()
    }

    fn insert(&mut self, name: &str, material: &str) -> io::Result<()> {
        if name.len() != 16
            || !name.is_ascii()
            || !material.is_ascii()
            || !matches!(material.len(), 32 | 64)
        {
            return Err(invalid("invalid TACT key name or length"));
        }
        let name = u64::from_str_radix(name, 16).map_err(|_| invalid("invalid TACT key name"))?;
        let mut bytes = parse_key(&material[..32])?.to_vec();
        if material.len() == 64 {
            bytes.extend(parse_key(&material[32..])?);
        }
        self.keys.insert(name, bytes);
        Ok(())
    }

    pub(crate) fn decrypt_chunk(&self, payload: &[u8], chunk_index: u32) -> io::Result<Vec<u8>> {
        let rest = payload
            .strip_prefix(&[8])
            .ok_or_else(|| invalid("invalid encrypted BLTE key name size"))?;
        let key_name = u64::from_le_bytes(
            rest.get(..8)
                .ok_or_else(|| invalid("truncated TACT key name"))?
                .try_into()
                .map_err(|_| invalid("invalid TACT key name"))?,
        );
        let rest = rest
            .get(8..)
            .ok_or_else(|| invalid("truncated TACT header"))?;
        let (&iv_size, rest) = rest
            .split_first()
            .ok_or_else(|| invalid("missing TACT IV size"))?;
        if !matches!(iv_size, 4 | 8) {
            return Err(invalid("invalid TACT IV size"));
        }
        let (iv, rest) = rest
            .split_at_checked(usize::from(iv_size))
            .ok_or_else(|| invalid("truncated TACT IV"))?;
        let (&kind, encrypted) = rest
            .split_first()
            .ok_or_else(|| invalid("missing TACT cipher type"))?;
        if kind != b'S' {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "unsupported TACT cipher type",
            ));
        }
        let key = self.keys.get(&key_name).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("missing TACT key name {key_name:016x}"),
            )
        })?;
        let mut nonce = [0u8; 8];
        nonce[..iv.len()].copy_from_slice(iv);
        for (byte, index) in nonce[..4].iter_mut().zip(chunk_index.to_le_bytes()) {
            *byte ^= index;
        }
        let mut decoded = encrypted.to_vec();
        salsa(key, &nonce, &mut decoded)?;
        Ok(decoded)
    }
}

fn salsa(key: &[u8], nonce: &[u8; 8], data: &mut [u8]) -> io::Result<()> {
    let (second, constants) = match key.len() {
        16 => (&key[..16], *b"expand 16-byte k"),
        32 => (&key[16..], *b"expand 32-byte k"),
        _ => return Err(invalid("invalid Salsa20 key size")),
    };
    // The RustCrypto core supplies all cipher rounds. TACT's legacy 128-bit
    // keys require the original tau constants and repeated key words.
    let mut state = [0u32; 16];
    for (slot, word) in [0, 5, 10, 15].into_iter().zip(constants.as_chunks::<4>().0) {
        state[slot] = u32::from_le_bytes(*word);
    }
    for (slot, word) in state[1..5].iter_mut().zip(key[..16].as_chunks::<4>().0) {
        *slot = u32::from_le_bytes(*word);
    }
    for (slot, word) in state[11..15].iter_mut().zip(second.as_chunks::<4>().0) {
        *slot = u32::from_le_bytes(*word);
    }
    for (slot, word) in state[6..8].iter_mut().zip(nonce.as_chunks::<4>().0) {
        *slot = u32::from_le_bytes(*word);
    }
    let mut cipher = Salsa20::from_core(SalsaCore::<U10>::from_raw_state(state));
    cipher
        .try_apply_keystream(data)
        .map_err(|_| invalid("Salsa20 stream limit exceeded"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decode_blte, decode_blte_with_keys};

    #[test]
    fn salsa_matches_original_exporter_and_decrypts_synthetic_blte() {
        let nonce = [0, 1, 2, 3, 4, 5, 6, 7];
        for (len, expected) in [
            (
                16u8,
                "36ed2247b82ba6ab8c31bf24fdf5f993a709b8edbd9f82b580fc007d93ba9a9a73f229cc31054bcd8044c96439fa4923804839dac47447fc4bdc2f53ba298ab2",
            ),
            (
                32u8,
                "2ead0f5f185729ced672b3a928e454f72fdb44a87b9cd8d219e4ec14aef9c6bc77bf057f5659d7753848f8d3fe769ca5fdd8057d46326990e5f136e2fcb7bb7c",
            ),
        ] {
            let key: Vec<_> = (0..len).collect();
            let mut stream = [0u8; 64];
            salsa(&key, &nonce, &mut stream).unwrap();
            assert_eq!(
                stream
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>(),
                expected
            );
        }
        let keys = TactKeys::parse("0102030405060708 000102030405060708090a0b0c0d0e0f").unwrap();
        let mut encrypted = b"Nsynthetic".to_vec();
        salsa(&(0..16u8).collect::<Vec<_>>(), &nonce, &mut encrypted).unwrap();
        let mut blte = b"BLTE\0\0\0\0E".to_vec();
        blte.push(8);
        blte.extend(0x0102030405060708u64.to_le_bytes());
        blte.push(8);
        blte.extend(nonce);
        blte.push(b'S');
        blte.extend(encrypted);
        let hash = md5::compute(&blte).0;
        assert_eq!(
            decode_blte_with_keys(&blte, hash, 64, &keys).unwrap(),
            b"synthetic"
        );
        assert!(decode_blte(&blte, hash, 64).is_err());
        let other = TactKeys::parse("1111111111111111 000102030405060708090a0b0c0d0e0f").unwrap();
        assert_eq!(
            decode_blte_with_keys(&blte, hash, 64, &other)
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
        assert!(TactKeys::parse("bad key").is_err());
        assert_eq!(
            TactKeys::parse("{\"0102030405060708\":\"000102030405060708090a0b0c0d0e0f\"}")
                .unwrap()
                .count(),
            1
        );
    }
}

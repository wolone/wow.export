//! Local CASC journal indexes and archive reads, independent of UI.

use crate::{decode_blte_internal, invalid, tact::TactKeys, verify_md5};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
};

/// Full 16-byte CASC content or encoding checksum.
pub type Key = [u8; 16];

const MAX_INDEX_BYTES: usize = 64 * 1024 * 1024;
const MAX_CONFIG_BYTES: usize = 1024 * 1024;
const DATA_HEADER_BYTES: u32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Location {
    archive: u16,
    offset: u32,
    size: u32,
}

/// Read-only local CASC archive catalog, keyed by the nine-byte index prefix.
pub struct LocalCasc {
    data: PathBuf,
    indexes: HashMap<[u8; 9], Vec<Location>>,
    keys: Option<Arc<TactKeys>>,
}

impl LocalCasc {
    /// Read journal indexes under <installation>/Data/data.
    /// max_entries bounds index memory including duplicate journal records.
    pub fn open(installation: &Path, max_entries: usize) -> io::Result<Self> {
        let data = installation.join("Data");
        let mut files = Vec::new();
        for entry in fs::read_dir(data.join("data"))? {
            let path = entry?.path();
            if path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("idx"))
            {
                files.push(path);
                if files.len() > 1024 {
                    return Err(invalid("too many local CASC index files"));
                }
            }
        }
        files.sort();
        if files.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no local CASC indexes",
            ));
        }
        let mut indexes: HashMap<[u8; 9], Vec<Location>> = HashMap::new();
        let mut count = 0;
        for file in files {
            let bytes = read_limited(&file, MAX_INDEX_BYTES)?;
            for (key, location) in parse_index(&bytes, max_entries.saturating_sub(count))? {
                count += 1;
                if count > max_entries {
                    return Err(invalid("local CASC index exceeds entry limit"));
                }
                indexes.entry(key).or_default().push(location);
            }
        }
        if indexes.is_empty() {
            return Err(invalid("no usable entries in local CASC indexes"));
        }
        Ok(Self {
            data,
            indexes,
            keys: None,
        })
    }

    pub(crate) fn with_keys(mut self, keys: Option<Arc<TactKeys>>) -> Self {
        self.keys = keys;
        self
    }

    /// Number of distinct key prefixes.
    pub fn index_count(&self) -> usize {
        self.indexes.len()
    }

    /// Locate and decode an archive item by its full encoding key.
    /// Duplicate/stale prefix entries are tried until the full MD5 verifies.
    pub fn read(
        &self,
        key: Key,
        max_encoded_size: usize,
        max_decoded_size: usize,
    ) -> io::Result<Vec<u8>> {
        let mut prefix = [0; 9];
        prefix.copy_from_slice(&key[..9]);
        let locations = self.indexes.get(&prefix).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "encoding key not found in local CASC indexes",
            )
        })?;
        let mut last_error = None;
        for location in locations {
            let decoded = self
                .read_location(*location, max_encoded_size)
                .and_then(|bytes| {
                    decode_blte_internal(&bytes, key, max_decoded_size, self.keys.as_deref())
                });
            match decoded {
                Ok(bytes) => return Ok(bytes),
                Err(error) => last_error = Some(error),
            }
        }
        Err(last_error.unwrap_or_else(|| invalid("empty CASC index location list")))
    }

    fn read_location(&self, location: Location, limit: usize) -> io::Result<Vec<u8>> {
        let size = location
            .size
            .checked_sub(DATA_HEADER_BYTES)
            .ok_or_else(|| invalid("CASC data entry shorter than archive header"))?
            as usize;
        if size == 0 || size > limit {
            return Err(invalid("CASC encoded item exceeds limit or is empty"));
        }
        let path = self
            .data
            .join("data")
            .join(format!("data.{:03}", location.archive));
        let mut archive = File::open(path)?;
        let offset = u64::from(location.offset) + u64::from(DATA_HEADER_BYTES);
        let end = offset
            .checked_add(size as u64)
            .ok_or_else(|| invalid("archive range overflow"))?;
        if end > archive.metadata()?.len() {
            return Err(invalid("CASC entry outside archive"));
        }
        archive.seek(SeekFrom::Start(offset))?;
        let mut bytes = vec![0; size];
        archive.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    /// Load and hash-check a local build/CDN configuration.
    pub fn read_config(&self, key: Key) -> io::Result<HashMap<String, String>> {
        let key_hex = format_key(&key);
        let path = self
            .data
            .join("config")
            .join(&key_hex[..2])
            .join(&key_hex[2..4])
            .join(&key_hex);
        let bytes = read_limited(&path, MAX_CONFIG_BYTES)?;
        parse_config(&bytes, key)
    }
}

pub(crate) fn parse_config(bytes: &[u8], key: Key) -> io::Result<HashMap<String, String>> {
    verify_md5(bytes, key)?;
    let text = std::str::from_utf8(bytes).map_err(|_| invalid("config is not UTF-8"))?;
    let mut lines = text.lines();
    if !lines
        .next()
        .is_some_and(|line| line.trim().starts_with("# "))
    {
        return Err(invalid("invalid CDN config header"));
    }
    let mut result = HashMap::new();
    for line in lines
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let (name, value) = line
            .split_once('=')
            .ok_or_else(|| invalid("invalid CDN config field"))?;
        let name = name.trim();
        if name.is_empty() || name.contains(char::is_whitespace) {
            return Err(invalid("invalid CDN config field name"));
        }
        result.insert(name.to_owned(), value.trim().to_owned());
    }
    Ok(result)
}

/// Parse a 32-character hexadecimal content or encoding key without using
/// untrusted strings directly as filesystem paths.
pub fn parse_key(hex: &str) -> io::Result<Key> {
    let mut key = [0; 16];
    if hex.len() != 32 || !hex.is_ascii() {
        return Err(invalid("expected a 32-character hexadecimal CASC key"));
    }
    for (byte, pair) in key.iter_mut().zip(hex.as_bytes().as_chunks::<2>().0) {
        let high = char::from(pair[0])
            .to_digit(16)
            .ok_or_else(|| invalid("invalid CASC key"))?;
        let low = char::from(pair[1])
            .to_digit(16)
            .ok_or_else(|| invalid("invalid CASC key"))?;
        *byte = ((high << 4) | low) as u8;
    }
    Ok(key)
}

pub(crate) fn format_key(key: &Key) -> String {
    key.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn read_limited(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid("CASC metadata file exceeds read limit"));
    }
    Ok(bytes)
}

/// Local journal layout mirrors casc-source-local.js: header padded to 16
/// bytes, then data length/hash and 18-byte entries. Payload integrity is
/// ultimately checked against the full BLTE encoding key.
fn parse_index(data: &[u8], max_entries: usize) -> io::Result<Vec<([u8; 9], Location)>> {
    let header_size = u32_le(
        data.get(..4)
            .ok_or_else(|| invalid("truncated CASC index header"))?,
    )? as usize;
    let section = header_size
        .checked_add(8 + 15)
        .map(|offset| offset & !15)
        .ok_or_else(|| invalid("CASC index header overflow"))?;
    let start = section
        .checked_add(8)
        .ok_or_else(|| invalid("CASC index section overflow"))?;
    let header = data
        .get(section..start)
        .ok_or_else(|| invalid("truncated CASC index section"))?;
    let length = u32_le(&header[..4])? as usize;
    if !length.is_multiple_of(18) {
        return Err(invalid("invalid CASC index entry length"));
    }
    if length / 18 > max_entries {
        return Err(invalid("local CASC index exceeds entry limit"));
    }
    let end = start
        .checked_add(length)
        .ok_or_else(|| invalid("CASC index section overflow"))?;
    let entries = data
        .get(start..end)
        .ok_or_else(|| invalid("truncated CASC index entries"))?;
    let mut result = Vec::new();
    for record in entries.as_chunks::<18>().0 {
        let key = record[..9]
            .try_into()
            .map_err(|_| invalid("invalid index key"))?;
        let low = u32::from_be_bytes(
            record[10..14]
                .try_into()
                .map_err(|_| invalid("invalid archive offset"))?,
        );
        let archive = (u16::from(record[9]) << 2) | ((low >> 30) as u16);
        let offset = low & 0x3fff_ffff;
        let size = u32_le(&record[14..])?;
        result.push((
            key,
            Location {
                archive,
                offset,
                size,
            },
        ));
    }
    Ok(result)
}

fn u32_le(bytes: &[u8]) -> io::Result<u32> {
    Ok(u32::from_le_bytes(
        bytes
            .try_into()
            .map_err(|_| invalid("truncated little-endian integer"))?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_archive_and_config_roundtrip() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!("wow-export-casc-{}", std::process::id()));
        fs::create_dir(&root)?;
        let result = (|| {
            let archive_dir = root.join("Data/data");
            fs::create_dir_all(&archive_dir)?;
            let blte = b"BLTE\0\0\0\0Nsynthetic";
            let key = md5::compute(blte).0;
            let mut archive = vec![0; 3 + DATA_HEADER_BYTES as usize];
            archive.extend(blte);
            fs::write(archive_dir.join("data.006"), archive)?;
            let mut index = vec![0; 24];
            index[16..20].copy_from_slice(&18u32.to_le_bytes());
            index.extend(&key[..9]);
            index.push(1);
            index.extend((0x8000_0000u32 | 3).to_be_bytes());
            index.extend((blte.len() as u32 + DATA_HEADER_BYTES).to_le_bytes());
            fs::write(archive_dir.join("0000000001.idx"), &index)?;

            let config = b"# Build Configuration\nroot = 012345\nencoding = alpha beta\n";
            let config_key = md5::compute(config).0;
            let hex = format_key(&config_key);
            let config_dir = root.join("Data/config").join(&hex[..2]).join(&hex[2..4]);
            fs::create_dir_all(&config_dir)?;
            fs::write(config_dir.join(&hex), config)?;

            let casc = LocalCasc::open(&root, 2)?;
            assert_eq!(casc.index_count(), 1);
            assert_eq!(casc.read(key, 1024, 1024)?, b"synthetic");
            assert_eq!(casc.read_config(config_key)?["encoding"], "alpha beta");
            assert_eq!(parse_key(&hex)?, config_key);
            assert!(parse_key("../not-a-key").is_err());
            assert!(casc.read(key, 1, 1024).is_err());
            let mut wrong = key;
            wrong[15] ^= 1;
            assert!(casc.read(wrong, 1024, 1024).is_err());
            assert!(LocalCasc::open(&root, 0).is_err());
            assert!(parse_index(&index[..index.len() - 1], 2).is_err());
            Ok(())
        })();
        fs::remove_dir_all(root)?;
        result
    }
}

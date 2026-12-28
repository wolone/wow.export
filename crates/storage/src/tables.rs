//! Bounded encoding and root table parsers for local and remote CASC.

use crate::{invalid, local::Key};
use std::{collections::HashMap, io};

const LOW_VIOLENCE: u32 = 0x80;
const NO_NAME_HASH: u32 = 0x1000_0000;

/// A CASC content key can have more than one encoded representation.
#[derive(Debug, PartialEq, Eq)]
pub struct EncodingEntry {
    pub decoded_size: u64,
    pub encoding_keys: Vec<Key>,
}

/// Parse the content-key pages of an already-decoded EN encoding table.
pub fn parse_encoding(data: &[u8], max_entries: usize) -> io::Result<HashMap<Key, EncodingEntry>> {
    let mut rest = data;
    if take(&mut rest, 2)? != b"EN" || array::<1>(&mut rest)?[0] != 1 {
        return Err(invalid("unsupported encoding magic or version"));
    }
    if array::<2>(&mut rest)? != [16, 16] {
        return Err(invalid("unsupported encoding hash sizes"));
    }
    let page_size = usize::from(u16::from_be_bytes(array(&mut rest)?)) * 1024;
    if page_size == 0 {
        return Err(invalid("zero encoding page size"));
    }
    take(&mut rest, 2)?; // EKey page size.
    let page_count = u32::from_be_bytes(array(&mut rest)?) as usize;
    take(&mut rest, 5)?; // EKey page count and flags.
    let spec_length = u32::from_be_bytes(array(&mut rest)?) as usize;
    take(&mut rest, spec_length)?;
    // Per-page first content key and checksum, already protected by the parent BLTE.
    take(&mut rest, product(page_count, 32)?)?;
    let pages = take(&mut rest, product(page_count, page_size)?)?;

    let mut entries = HashMap::new();
    let mut seen = 0;
    for mut page in pages.chunks_exact(page_size) {
        while !page.is_empty() {
            let count = usize::from(array::<1>(&mut page)?[0]);
            if count == 0 {
                break;
            }
            if seen >= max_entries {
                return Err(invalid("encoding table exceeds entry limit"));
            }
            seen += 1;
            let [a, b, c, d, e] = array::<5>(&mut page)?;
            let decoded_size = u64::from_be_bytes([0, 0, 0, a, b, c, d, e]);
            let content_key = array::<16>(&mut page)?;
            let keys = take(&mut page, product(count, 16)?)?;
            let encoding_keys = keys.as_chunks::<16>().0.to_vec();
            entries.insert(
                content_key,
                EncodingEntry {
                    decoded_size,
                    encoding_keys,
                },
            );
        }
    }
    if entries.is_empty() {
        return Err(invalid("empty encoding table"));
    }
    Ok(entries)
}

#[derive(Debug)]
struct RootVariant {
    content_key: Key,
    content_flags: u32,
    locale_flags: u32,
}

/// Parsed FileDataID mapping with locale and content variants.
pub struct RootTable {
    entries: HashMap<u32, Vec<RootVariant>>,
}

impl RootTable {
    /// Choose the first matching locale without a low-violence content flag.
    pub fn content_key(&self, id: u32, locale: u32) -> Option<Key> {
        self.entries
            .get(&id)?
            .iter()
            .find(|variant| {
                variant.locale_flags & locale != 0 && variant.content_flags & LOW_VIOLENCE == 0
            })
            .map(|variant| variant.content_key)
    }

    /// Return matching file IDs in stable numeric order.
    pub fn file_ids(&self, locale: u32) -> Vec<u32> {
        let mut ids: Vec<_> = self
            .entries
            .keys()
            .copied()
            .filter(|id| self.content_key(*id, locale).is_some())
            .collect();
        ids.sort_unstable();
        ids
    }
}

/// Parse decoded TSFM version 0/1/2 or legacy root records. The caller caps
/// total records, including locale variants.
pub fn parse_root(data: &[u8], max_records: usize) -> io::Result<RootTable> {
    let mut rest = data;
    let mut modern_version = None;
    let mut allow_nameless = false;
    if rest.starts_with(b"TSFM") {
        take(&mut rest, 4)?;
        let header_or_total = le32(&mut rest)?;
        let version_or_named = le32(&mut rest)?;
        if header_or_total == 24 {
            if !matches!(version_or_named, 1 | 2) {
                return Err(invalid("unsupported TSFM root version"));
            }
            modern_version = Some(version_or_named);
            let total = le32(&mut rest)?;
            let named = le32(&mut rest)?;
            if named > total {
                return Err(invalid("invalid TSFM root counts"));
            }
            allow_nameless = total != named;
            take(&mut rest, 4)?; // reserved header field
        } else {
            if version_or_named > header_or_total {
                return Err(invalid("invalid TSFM legacy root counts"));
            }
            modern_version = Some(0);
            allow_nameless = header_or_total != version_or_named;
        }
    }
    let mut root = RootTable {
        entries: HashMap::new(),
    };
    let mut seen = 0usize;
    while !rest.is_empty() {
        let count = le32(&mut rest)? as usize;
        seen = seen
            .checked_add(count)
            .ok_or_else(|| invalid("root record count overflow"))?;
        if seen > max_records {
            return Err(invalid("root table exceeds record limit"));
        }
        let (content_flags, locale_flags) = if modern_version == Some(2) {
            let locale = le32(&mut rest)?;
            let flags1 = le32(&mut rest)?;
            let flags2 = le32(&mut rest)?;
            let flags3 = u32::from(array::<1>(&mut rest)?[0]) << 17;
            (flags1 | flags2 | flags3, locale)
        } else {
            (le32(&mut rest)?, le32(&mut rest)?)
        };
        let deltas = take(&mut rest, product(count, 4)?)?;
        let mut base = 0_i64;
        for delta in deltas.as_chunks::<4>().0 {
            let id = base
                .checked_add(i64::from(i32::from_le_bytes(*delta)))
                .and_then(|id| u32::try_from(id).ok())
                .ok_or_else(|| invalid("root FileDataID overflow"))?;
            base = i64::from(id) + 1;
            let content_key = array::<16>(&mut rest)?;
            if modern_version.is_none() {
                take(&mut rest, 8)?; // legacy lookup hash interleaved with content key
            }
            root.entries.entry(id).or_default().push(RootVariant {
                content_key,
                content_flags,
                locale_flags,
            });
        }
        if modern_version.is_some() && !(allow_nameless && content_flags & NO_NAME_HASH != 0) {
            take(&mut rest, product(count, 8)?)?;
        }
    }
    if root.entries.is_empty() {
        return Err(invalid("empty CASC root table"));
    }
    Ok(root)
}

fn take<'a>(rest: &mut &'a [u8], count: usize) -> io::Result<&'a [u8]> {
    let (bytes, tail) = rest
        .split_at_checked(count)
        .ok_or_else(|| invalid("truncated CASC table"))?;
    *rest = tail;
    Ok(bytes)
}

fn array<const N: usize>(rest: &mut &[u8]) -> io::Result<[u8; N]> {
    take(rest, N)?
        .try_into()
        .map_err(|_| invalid("truncated CASC field"))
}

fn le32(rest: &mut &[u8]) -> io::Result<u32> {
    Ok(u32::from_le_bytes(array(rest)?))
}

fn product(a: usize, b: usize) -> io::Result<usize> {
    a.checked_mul(b)
        .ok_or_else(|| invalid("CASC table length overflow"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_pages_keep_all_keys_and_reject_truncation() {
        let mut data = vec![b'E', b'N', 1, 16, 16, 0, 1, 0, 1];
        data.extend(1u32.to_be_bytes());
        data.extend(0u32.to_be_bytes());
        data.push(0);
        data.extend(0u32.to_be_bytes());
        data.extend([0; 32]); // CKey page lookup data
        let page_start = data.len();
        data.extend([2, 0, 0, 0, 0, 7]);
        data.extend([1; 16]);
        data.extend([2; 16]);
        data.extend([3; 16]);
        data.resize(page_start + 1024, 0);
        let entries = parse_encoding(&data, 1).unwrap();
        assert_eq!(
            entries[&[1; 16]],
            EncodingEntry {
                decoded_size: 7,
                encoding_keys: vec![[2; 16], [3; 16]]
            }
        );
        assert!(parse_encoding(&data, 0).is_err());
        assert!(parse_encoding(&data[..data.len() - 1], 1).is_err());
    }

    fn root_block(
        version: Option<u32>,
        flags: u32,
        locale: u32,
        id: i32,
        key: Key,
        named: bool,
    ) -> Vec<u8> {
        let mut bytes = 1u32.to_le_bytes().to_vec();
        if version == Some(2) {
            bytes.extend(locale.to_le_bytes());
            bytes.extend(flags.to_le_bytes());
            bytes.extend(0u32.to_le_bytes());
            bytes.push(0);
        } else {
            bytes.extend(flags.to_le_bytes());
            bytes.extend(locale.to_le_bytes());
        }
        bytes.extend(id.to_le_bytes());
        bytes.extend(key);
        if named {
            bytes.extend([0; 8]);
        }
        bytes
    }

    #[test]
    fn root_versions_resolve_locale_variants_and_bounds() {
        let mut root = b"TSFM".to_vec();
        root.extend(24u32.to_le_bytes());
        root.extend(2u32.to_le_bytes());
        root.extend(3u32.to_le_bytes());
        root.extend(2u32.to_le_bytes());
        root.extend(0u32.to_le_bytes());
        root.extend(root_block(Some(2), LOW_VIOLENCE, 2, 42, [8; 16], true));
        root.extend(root_block(Some(2), NO_NAME_HASH, 2, 42, [1; 16], false));
        root.extend(root_block(Some(2), 0, 0x40, 42, [2; 16], true));
        let table = parse_root(&root, 3).unwrap();
        assert_eq!(table.content_key(42, 2), Some([1; 16]));
        assert_eq!(table.content_key(42, 0x40), Some([2; 16]));
        assert_eq!(table.file_ids(2), vec![42]);
        assert!(parse_root(&root, 2).is_err());
        assert!(parse_root(&root[..root.len() - 1], 3).is_err());

        let mut older = b"TSFM".to_vec();
        older.extend(1u32.to_le_bytes());
        older.extend(1u32.to_le_bytes());
        older.extend(root_block(Some(0), 0, 2, 7, [3; 16], true));
        assert_eq!(
            parse_root(&older, 1).unwrap().content_key(7, 2),
            Some([3; 16])
        );

        let classic = root_block(None, 0, 2, 5, [4; 16], true);
        assert_eq!(
            parse_root(&classic, 1).unwrap().content_key(5, 2),
            Some([4; 16])
        );
        let negative = root_block(None, 0, 2, -1, [4; 16], true);
        assert!(parse_root(&negative, 1).is_err());
    }
}

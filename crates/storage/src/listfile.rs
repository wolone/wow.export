//! Legacy text listfile names and case-insensitive resource lookup.

use crate::{invalid, local::read_limited};
use std::{collections::HashMap, io, path::Path};

/// FileDataID-to-path mappings from a local semicolon-delimited listfile.
/// Malformed rows are counted and skipped, matching the legacy reader.
#[derive(Default)]
pub struct Listfile {
    names: HashMap<u32, String>,
    skipped: usize,
}

impl Listfile {
    /// Names from a bounded MPQ catalog; indices are not game FileDataIDs.
    pub fn from_names<'a>(names: impl IntoIterator<Item = (u32, &'a str)>) -> Self {
        Self {
            names: names
                .into_iter()
                .map(|(id, name)| (id, normalize(name)))
                .collect(),
            skipped: 0,
        }
    }
    /// Read bounded UTF-8 text from a user-selected listfile.
    pub fn read(path: &Path, max_bytes: usize, max_entries: usize) -> io::Result<Self> {
        if path.is_dir() {
            return Self::read_binary(path, max_bytes, max_entries);
        }
        let bytes = read_limited(path, max_bytes)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| invalid("listfile is not UTF-8"))?;
        Self::parse(text, max_entries)
    }

    /// Read the original binary listfile directory: nine-byte ID index and
    /// the referenced null-terminated string buckets. Limit total disk bytes
    /// and records before allocating or dereferencing offsets.
    pub fn read_binary(directory: &Path, max_bytes: usize, max_entries: usize) -> io::Result<Self> {
        let index = read_limited(&directory.join("listfile-id-index.dat"), max_bytes)?;
        if !index.len().is_multiple_of(9) || index.len() / 9 > max_entries {
            return Err(invalid(
                "invalid binary listfile index length or record limit",
            ));
        }
        const BUCKETS: [&str; 7] = [
            "listfile-strings.dat",
            "listfile-pf-models.dat",
            "listfile-pf-textures.dat",
            "listfile-pf-sounds.dat",
            "listfile-pf-videos.dat",
            "listfile-pf-text.dat",
            "listfile-pf-fonts.dat",
        ];
        let mut records: [Vec<(u32, usize)>; 7] = std::array::from_fn(|_| Vec::new());
        for row in index.as_chunks::<9>().0 {
            let id = u32::from_be_bytes(
                row[..4]
                    .try_into()
                    .map_err(|_| invalid("invalid binary ID"))?,
            );
            let offset = u32::from_be_bytes(
                row[4..8]
                    .try_into()
                    .map_err(|_| invalid("invalid string offset"))?,
            ) as usize;
            let bucket = records
                .get_mut(row[8] as usize)
                .ok_or_else(|| invalid("invalid binary listfile bucket"))?;
            bucket.push((id, offset));
        }
        let mut remaining = max_bytes - index.len();
        drop(index);
        let mut list = Self::default();
        for (filename, records) in BUCKETS.into_iter().zip(records) {
            if records.is_empty() {
                continue;
            }
            let bytes = read_limited(&directory.join(filename), remaining)?;
            remaining -= bytes.len();
            for (id, offset) in records {
                let tail = bytes
                    .get(offset..)
                    .ok_or_else(|| invalid("binary listfile offset outside bucket"))?;
                let window = &tail[..tail.len().min(4096)];
                let end = window
                    .iter()
                    .position(|byte| *byte == 0)
                    .or_else(|| (tail.len() < 4096).then_some(tail.len()))
                    .ok_or_else(|| invalid("binary listfile path exceeds length limit"))?;
                let name = std::str::from_utf8(&tail[..end])
                    .map_err(|_| invalid("invalid binary listfile UTF-8"))?;
                if name.is_empty() || list.names.insert(id, normalize(name)).is_some() {
                    return Err(invalid("empty path or duplicate binary listfile ID"));
                }
            }
        }
        if list.names.is_empty() {
            return Err(invalid("empty binary listfile"));
        }
        Ok(list)
    }

    /// Parse FileDataID;relative/path rows; last valid name wins for duplicates.
    pub fn parse(text: &str, max_entries: usize) -> io::Result<Self> {
        let mut list = Self::default();
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parsed = line.split_once(';').and_then(|(id, name)| {
                let id = id.trim().parse::<u32>().ok()?;
                let name = normalize(name.trim());
                (!name.is_empty() && !name.contains(';')).then_some((id, name))
            });
            let Some((id, name)) = parsed else {
                list.skipped += 1;
                continue;
            };
            if list.names.len() >= max_entries && !list.names.contains_key(&id) {
                return Err(invalid("listfile exceeds entry limit"));
            }
            list.names.insert(id, name);
        }
        if list.names.is_empty() {
            return Err(invalid("no valid listfile names"));
        }
        Ok(list)
    }

    /// Number of named resources.
    pub fn count(&self) -> usize {
        self.names.len()
    }

    /// Number of malformed records ignored.
    pub fn skipped(&self) -> usize {
        self.skipped
    }

    /// Get a normalized path for a FileDataID.
    /// ponytail: scan only for legacy name references; add reverse index if profiling requires.
    pub fn id_for_name(&self, name: &str) -> Option<u32> {
        let name = normalize(name);
        self.names
            .iter()
            .filter(|(_, n)| **n == name)
            .map(|(&id, _)| id)
            .min()
    }

    pub fn name(&self, id: u32) -> Option<&str> {
        self.names.get(&id).map(String::as_str)
    }
}

/// Search the supplied current-locale file IDs by exact numeric ID, or by
/// case-insensitive path substring. Unnamed numeric IDs remain findable.
pub fn filter_ids(ids: &[u32], listfile: Option<&Listfile>, query: &str) -> Vec<u32> {
    let query = normalize(query.trim());
    if query.is_empty() {
        return ids.to_vec();
    }
    if let Ok(id) = query.parse::<u32>() {
        return ids
            .iter()
            .copied()
            .filter(|candidate| *candidate == id)
            .collect();
    }
    // ponytail: one bounded background scan; add an inverted index only if
    // profiling a real community listfile shows the need.
    ids.iter()
        .copied()
        .filter(|id| {
            listfile
                .and_then(|file| file.name(*id))
                .is_some_and(|name| name.contains(&query))
        })
        .collect()
}

fn normalize(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_listfile_reads_bucket_offsets_and_rejects_mismatch() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("wow-export-listfile-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let result = (|| -> io::Result<()> {
            let mut index = Vec::new();
            index.extend(42u32.to_be_bytes());
            index.extend(0u32.to_be_bytes());
            index.push(0);
            index.extend(43u32.to_be_bytes());
            index.extend(4u32.to_be_bytes());
            index.push(1);
            std::fs::write(dir.join("listfile-id-index.dat"), &index)?;
            std::fs::write(dir.join("listfile-strings.dat"), b"World\\Test.blp\0")?;
            std::fs::write(
                dir.join("listfile-pf-models.dat"),
                b"\0\0\0\0Creature/Wolf.m2\0",
            )?;
            let list = Listfile::read_binary(&dir, 1024, 2)?;
            assert_eq!(list.name(42), Some("world/test.blp"));
            assert_eq!(filter_ids(&[42, 43], Some(&list), "WOLF"), [43]);
            assert!(Listfile::read_binary(&dir, 10, 2).is_err());
            index[8] = 7;
            std::fs::write(dir.join("listfile-id-index.dat"), &index)?;
            assert!(Listfile::read_binary(&dir, 1024, 2).is_err());
            Ok(())
        })();
        std::fs::remove_dir_all(dir)?;
        result
    }

    #[test]
    fn listfile_filters_names_and_ids_without_hiding_unnamed_files() {
        let list = Listfile::parse("\u{feff}42;Creature\\Wolf.M2\r\ninvalid\r\n43;World/Tree.blp\n42;Creature/Wolf01.M2\n44;\nnotnum;abc", 2).unwrap();
        assert_eq!(list.count(), 2);
        assert_eq!(list.skipped(), 3);
        assert_eq!(list.name(42), Some("creature/wolf01.m2"));
        assert_eq!(
            filter_ids(&[42, 43, 44], Some(&list), "Creature\\WOLF"),
            [42]
        );
        assert_eq!(filter_ids(&[42, 43, 44], Some(&list), "44"), [44]);
        assert_eq!(filter_ids(&[42, 43], None, "42"), [42]);
        assert!(Listfile::parse("1;a\n2;b", 1).is_err());
        assert!(Listfile::parse("invalid", 2).is_err());
    }
}

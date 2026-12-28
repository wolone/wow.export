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
    /// Read bounded UTF-8 text from a user-selected listfile.
    pub fn read(path: &Path, max_bytes: usize, max_entries: usize) -> io::Result<Self> {
        let bytes = read_limited(path, max_bytes)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| invalid("listfile is not UTF-8"))?;
        Self::parse(text, max_entries)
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

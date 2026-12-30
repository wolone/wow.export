//! Read-only legacy MPQ installation with deterministic archive precedence.
use crate::invalid;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use wow_mpq::{Archive, OpenOptions};

const MAX_FILES: usize = 2_000_000;
const MAX_TABLE_ENTRIES: u64 = 4_000_000;
const MAX_LISTFILE: u64 = 32 * 1024 * 1024;

pub fn discover(root: &Path) -> io::Result<Vec<PathBuf>> {
    if root.is_file()
        && root
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("mpq"))
    {
        return Ok(vec![root.to_path_buf()]);
    }
    let mut pending = vec![root.to_path_buf()];
    let mut archives = Vec::new();
    let mut dirs = 0;
    while let Some(dir) = pending.pop() {
        dirs += 1;
        if dirs > 4096 {
            return Err(invalid("MPQ directory limit exceeded"));
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() && !kind.is_symlink() {
                pending.push(entry.path());
            } else if kind.is_file()
                && entry
                    .path()
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("mpq"))
            {
                archives.push(entry.path());
                if archives.len() > 256 {
                    return Err(invalid("too many MPQ archives"));
                }
            }
        }
    }
    archives.sort_by_key(|p| p.to_string_lossy().to_ascii_lowercase());
    if archives.is_empty() {
        return Err(invalid("no MPQ archives found"));
    }
    Ok(archives)
}

fn normalized(name: &str) -> String {
    name.replace('/', "\\").to_ascii_lowercase()
}

pub struct MpqInstall {
    archives: Vec<Archive>,
    entries: Vec<(String, usize, String)>,
}

impl MpqInstall {
    pub fn open(root: &Path, cancel: &AtomicBool) -> io::Result<Self> {
        let mut archives = Vec::new();
        let mut files = BTreeMap::new();
        let mut tables = 0u64;
        for path in discover(root)? {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "MPQ load cancelled",
                ));
            }
            let mut options = OpenOptions::default();
            options.load_tables = false;
            let mut archive =
                Archive::open_with_options(&path, options).map_err(io::Error::other)?;
            let header = archive.header();
            tables += u64::from(header.hash_table_size) + u64::from(header.block_table_size);
            if tables > MAX_TABLE_ENTRIES || header.block_size > 15 {
                return Err(invalid("MPQ table or sector limit exceeded"));
            }
            archive.load_tables().map_err(io::Error::other)?;
            if let Some(info) = archive.find_file("(listfile)").map_err(io::Error::other)? {
                if info.file_size > MAX_LISTFILE || info.compressed_size > MAX_LISTFILE {
                    return Err(invalid("MPQ listfile exceeds size limit"));
                }
                let raw = archive.read_file("(listfile)").map_err(io::Error::other)?;
                if raw.len() as u64 != info.file_size {
                    return Err(invalid("MPQ listfile length mismatch"));
                }
                let text = String::from_utf8_lossy(&raw);
                for name in text.lines().map(str::trim).filter(|n| !n.is_empty()) {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(io::Error::new(
                            io::ErrorKind::Interrupted,
                            "MPQ load cancelled",
                        ));
                    }
                    if name.len() > 4096 {
                        return Err(invalid("MPQ path exceeds limit"));
                    }
                    let norm = normalized(name);
                    if let Some(info) = archive.find_file(name).map_err(io::Error::other)? {
                        if info.flags & 0x02000000 != 0 {
                            files.remove(&norm);
                        } else if !name.starts_with('(') {
                            files.insert(norm, (archives.len(), name.to_string()));
                        }
                    }
                    if files.len() > MAX_FILES {
                        return Err(invalid("MPQ file count exceeds limit"));
                    }
                }
            }
            archives.push(archive);
        }
        let entries = files
            .into_iter()
            .map(|(name, (index, actual))| (name, index, actual))
            .collect::<Vec<_>>();
        if entries.is_empty() {
            return Err(invalid("MPQ archives contain no named files in listfiles"));
        }
        Ok(Self { archives, entries })
    }

    /// IDs are local catalog indices, never CASC FileDataIDs.
    pub fn names(&self) -> impl Iterator<Item = (u32, &str)> {
        self.entries
            .iter()
            .enumerate()
            .map(|(i, (name, _, _))| ((i + 1) as u32, name.as_str()))
    }

    pub fn id_for_name(&self, name: &str) -> Option<u32> {
        let name = normalized(name);
        self.entries
            .binary_search_by(|entry| entry.0.cmp(&name))
            .ok()
            .map(|i| (i + 1) as u32)
    }

    pub fn read(&mut self, id: u32, max_bytes: usize) -> io::Result<Vec<u8>> {
        let pos = id
            .checked_sub(1)
            .ok_or_else(|| invalid("invalid MPQ catalog index"))? as usize;
        let (_, index, name) = self
            .entries
            .get(pos)
            .ok_or_else(|| invalid("unknown MPQ catalog index"))?;
        let archive = &mut self.archives[*index];
        let info = archive
            .find_file(name)
            .map_err(io::Error::other)?
            .ok_or_else(|| invalid("MPQ file no longer found"))?;
        if info.file_size > max_bytes as u64 || info.compressed_size > max_bytes as u64 {
            return Err(invalid("MPQ file exceeds size limit"));
        }
        let bytes = archive.read_file(name).map_err(io::Error::other)?;
        if bytes.len() as u64 != info.file_size {
            return Err(invalid("MPQ file length mismatch"));
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_mpq::ArchiveBuilder;
    #[test]
    fn ordered_archives_read_named_files_and_limit_size() -> io::Result<()> {
        let directory = std::env::temp_dir().join(format!("wow-export-mpq-{}", std::process::id()));
        fs::create_dir(&directory)?;
        let result = (|| {
            ArchiveBuilder::new()
                .add_file_data(b"base".to_vec(), "Test\\Data.txt")
                .build(directory.join("base.MPQ"))
                .map_err(io::Error::other)?;
            ArchiveBuilder::new()
                .add_file_data(b"patch".to_vec(), "test\\data.txt")
                .add_file_data(vec![7; 1024], "other.bin")
                .build(directory.join("patch.mpq"))
                .map_err(io::Error::other)?;
            let mut install = MpqInstall::open(&directory, &AtomicBool::new(false))?;
            let id = install
                .names()
                .find(|(_, n)| *n == "test\\data.txt")
                .unwrap()
                .0;
            assert_eq!(install.read(id, 32)?, b"patch");
            assert!(install.read(id, 3).is_err());
            assert!(install.read(0, 32).is_err());
            Ok(())
        })();
        fs::remove_dir_all(directory)?;
        result
    }
}

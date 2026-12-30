//! Automatic community listfile loading, independent of the CASC archive data.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime},
};
use wow_export_storage::listfile::Listfile;

const MAX_BYTES: usize = 256 * 1024 * 1024;
const MAX_ENTRIES: usize = 4_000_000;
const TTL: Duration = Duration::from_secs(3 * 24 * 60 * 60);

pub(super) fn load(
    preferred: Option<&Path>,
    installation: Option<&Path>,
    cache: Option<&Path>,
    cancel: &AtomicBool,
) -> io::Result<Listfile> {
    let legacy = cache
        .and_then(|_| std::env::var_os("LOCALAPPDATA"))
        .map_or_else(Vec::new, |base| {
            let base = PathBuf::from(base);
            [
                base.join("wow.export/User Data/Default/wow.export/casc/listfile"),
                base.join("wow.export/casc/listfile"),
            ]
            .into_iter()
            .flat_map(|dir| [dir.join("listfile.txt"), dir])
            .collect()
        });
    load_with(preferred, installation, cache, &legacy, cancel, || {
        wow_export_storage::remote::download_community_listfile(cancel, MAX_BYTES)
    })
}

fn cancelled(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "listfile loading cancelled",
        ))
    } else {
        Ok(())
    }
}
fn read(path: &Path) -> io::Result<Listfile> {
    Listfile::read(path, MAX_BYTES, MAX_ENTRIES)
}
fn fresh(path: &Path) -> bool {
    let marker = if path.is_dir() {
        path.join("listfile-id-index.dat")
    } else {
        path.to_owned()
    };
    fs::metadata(marker)
        .and_then(|m| m.modified())
        .is_ok_and(|time| {
            SystemTime::now()
                .duration_since(time)
                .is_ok_and(|age| age < TTL)
        })
}
fn load_with(
    preferred: Option<&Path>,
    installation: Option<&Path>,
    cache: Option<&Path>,
    legacy: &[PathBuf],
    cancel: &AtomicBool,
    fetch: impl FnOnce() -> io::Result<Vec<u8>>,
) -> io::Result<Listfile> {
    cancelled(cancel)?;
    if let Some(preferred) = preferred {
        match read(preferred) {
            Ok(list) => return Ok(list),
            Err(error) => eprintln!("Saved listfile unavailable: {error}"),
        }
    }
    if let Some(installation) = installation {
        for name in ["listfile-binary", "listfile.csv", "listfile.txt"] {
            let path = installation.join(name);
            if path.exists()
                && let Ok(list) = read(&path)
            {
                return Ok(list);
            }
        }
    }
    let Some(cache) = cache else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "No local listfile available",
        ));
    };
    let current = cache.join("community-listfile.csv");
    let candidates = std::iter::once(&current).chain(legacy.iter());
    for path in candidates.clone().filter(|p| fresh(p)) {
        cancelled(cancel)?;
        if let Ok(list) = read(path) {
            return Ok(list);
        }
    }

    cancelled(cancel)?;
    let downloaded = fetch().and_then(|bytes| {
        cancelled(cancel)?;
        if bytes.len() > MAX_BYTES {
            return Err(io::Error::other("Listfile exceeds byte limit"));
        }
        let text = std::str::from_utf8(&bytes).map_err(io::Error::other)?;
        let list = Listfile::parse(text, MAX_ENTRIES)?;
        cancelled(cancel)?;
        // Only a fully parsed download may replace a known cache.
        let save = (|| -> io::Result<()> {
            fs::create_dir_all(cache)?;
            let mut temporary = tempfile::NamedTempFile::new_in(cache)?;
            temporary.write_all(&bytes)?;
            temporary.flush()?;
            temporary.as_file().sync_all()?;
            cancelled(cancel)?;
            temporary.persist(&current).map_err(io::Error::other)?;
            Ok(())
        })();
        if let Err(error) = save {
            eprintln!("Unable to save listfile cache: {error}");
        }
        Ok(list)
    });
    match downloaded {
        Ok(list) => Ok(list),
        Err(error) => {
            cancelled(cancel)?;
            for path in candidates {
                if let Ok(list) = read(path) {
                    eprintln!("Using cached listfile after refresh failed: {error}");
                    return Ok(list);
                }
            }
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_loads_local_and_cached_names_and_preserves_valid_cache() {
        let t = tempfile::tempdir().unwrap();
        let install = t.path().join("install");
        let cache = t.path().join("cache");
        fs::create_dir(&install).unwrap();
        fs::write(install.join("listfile.csv"), "42;local/test.m2\n").unwrap();
        let flag = AtomicBool::new(false);
        let local = load_with(None, Some(&install), None, &[], &flag, || {
            panic!("local file must not download")
        })
        .unwrap();
        assert_eq!(local.name(42), Some("local/test.m2"));
        let manual = t.path().join("chosen.csv");
        fs::write(&manual, "42;custom/test.m2\n").unwrap();
        let chosen = load_with(Some(&manual), Some(&install), None, &[], &flag, || {
            panic!("manual file must not download")
        })
        .unwrap();
        assert_eq!(chosen.name(42), Some("custom/test.m2"));
        let cached = load_with(None, None, Some(&cache), &[], &flag, || {
            Ok(b"42;cached/test.m2\n".to_vec())
        })
        .unwrap();
        assert_eq!(cached.name(42), Some("cached/test.m2"));
        let file = cache.join("community-listfile.csv");
        let valid = fs::read(&file).unwrap();
        let cached = load_with(None, None, Some(&cache), &[], &flag, || {
            panic!("fresh cache must not download")
        })
        .unwrap();
        assert_eq!(cached.name(42), Some("cached/test.m2"));
        let old = SystemTime::now() - Duration::from_secs(4 * 24 * 60 * 60);
        let times = fs::FileTimes::new().set_modified(old);
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_times(times)
            .unwrap();
        let stale = load_with(None, None, Some(&cache), &[], &flag, || {
            Ok(b"invalid download".to_vec())
        })
        .unwrap();
        assert_eq!(stale.name(42), Some("cached/test.m2"));
        assert_eq!(fs::read(&file).unwrap(), valid);
        let offline = load_with(None, None, Some(&cache), &[], &flag, || {
            Err(io::Error::other("offline"))
        })
        .unwrap();
        assert_eq!(offline.name(42), Some("cached/test.m2"));
        assert_eq!(fs::read(&file).unwrap(), valid);
        let refreshed = load_with(None, None, Some(&cache), &[], &flag, || {
            Ok(b"43;new/test.blp\n".to_vec())
        })
        .unwrap();
        assert_eq!(refreshed.name(43), Some("new/test.blp"));
        flag.store(true, Ordering::Relaxed);
        assert!(load_with(None, None, Some(&cache), &[], &flag, || panic!("cancelled")).is_err());
    }
}

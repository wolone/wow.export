//! Load public TACT metadata or an explicitly selected local keyring. Never log key values.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime},
};
use wow_export_storage::tact::TactKeys;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(3 * 24 * 60 * 60);
fn checked(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "TACT initialization cancelled",
        ))
    } else {
        Ok(())
    }
}
pub(super) fn load(
    preferred: Option<&Path>,
    installation: Option<&Path>,
    cache: Option<&Path>,
    cancel: &AtomicBool,
) -> io::Result<TactKeys> {
    let legacy = cache
        .and_then(|_| std::env::var_os("LOCALAPPDATA"))
        .map_or_else(Vec::new, |base| {
            let base = PathBuf::from(base);
            vec![
                base.join("wow.export/User Data/Default/wow.export/tact.json"),
                base.join("wow.export/tact.json"),
            ]
        });
    load_with(preferred, installation, cache, &legacy, cancel, || {
        wow_export_storage::remote::download_tact_keys(cancel, MAX_BYTES)
    })
}
fn load_with(
    preferred: Option<&Path>,
    installation: Option<&Path>,
    cache: Option<&Path>,
    legacy: &[PathBuf],
    cancel: &AtomicBool,
    fetch: impl FnOnce() -> io::Result<Vec<u8>>,
) -> io::Result<TactKeys> {
    checked(cancel)?;
    if let Some(path) = preferred
        && let Ok(keys) = TactKeys::read(path)
    {
        return Ok(keys);
    }
    if let Some(dir) = installation {
        for name in ["tact-keys.txt", "tact.json"] {
            checked(cancel)?;
            if let Ok(keys) = TactKeys::read(&dir.join(name)) {
                return Ok(keys);
            }
        }
    }
    let Some(cache) = cache else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "No local TACT keyring",
        ));
    };
    let path = cache.join("wow-keys.txt");
    let cached = TactKeys::read(&path).ok();
    let fresh = fs::metadata(&path)
        .and_then(|m| m.modified())
        .is_ok_and(|t| {
            SystemTime::now()
                .duration_since(t)
                .is_ok_and(|age| age < TTL)
        });
    if fresh && let Some(keys) = cached {
        return Ok(keys);
    }
    // Preserve a valid legacy installation keyring before requiring any new network request.
    for path in legacy {
        checked(cancel)?;
        if let Ok(keys) = TactKeys::read(path) {
            return Ok(keys);
        }
    }
    let downloaded = fetch().and_then(|bytes| {
        checked(cancel)?;
        if bytes.len() > MAX_BYTES {
            return Err(io::Error::other("TACT keyring exceeds size limit"));
        }
        let keys = TactKeys::parse(
            std::str::from_utf8(&bytes)
                .map_err(|_| io::Error::other("TACT keyring is not UTF-8"))?,
        )?;
        Ok((bytes, keys))
    });
    checked(cancel)?;
    let (bytes, keys) = match downloaded {
        Ok(data) => data,
        Err(error) => return cached.ok_or(error),
    };
    let saved = (|| -> io::Result<()> {
        fs::create_dir_all(cache)?;
        let mut temp = tempfile::NamedTempFile::new_in(cache)?;
        temp.write_all(&bytes)?;
        temp.flush()?;
        checked(cancel)?;
        temp.persist(&path).map_err(io::Error::other)?;
        Ok(())
    })();
    if saved.is_err() {
        eprintln!("Unable to write TACT metadata cache");
    }
    checked(cancel)?;
    Ok(keys)
}
#[cfg(test)]
mod tests {
    use super::*;
    const SYNTHETIC: &[u8] = b"0000000000000001 000102030405060708090a0b0c0d0e0f\n";
    #[test]
    fn automatic_tact_load_validates_and_preserves_cache() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let cache = dir.join("cache");
        let cancel = AtomicBool::new(false);
        fs::write(dir.join("tact-keys.txt"), SYNTHETIC).unwrap();
        assert_eq!(
            load_with(None, Some(dir), None, &[], &cancel, || panic!(
                "local keyring should not download"
            ))
            .unwrap()
            .count(),
            1
        );
        assert_eq!(
            load_with(None, None, Some(&cache), &[], &cancel, || Ok(
                SYNTHETIC.to_vec()
            ))
            .unwrap()
            .count(),
            1
        );
        assert_eq!(
            load_with(None, None, Some(&cache), &[], &cancel, || panic!(
                "fresh keyring should not download"
            ))
            .unwrap()
            .count(),
            1
        );
        let path = cache.join("wow-keys.txt");
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - TTL - Duration::from_secs(1))
            .unwrap();
        assert_eq!(
            load_with(None, None, Some(&cache), &[], &cancel, || Ok(
                b"invalid".to_vec()
            ))
            .unwrap()
            .count(),
            1
        );
        assert_eq!(fs::read(path).unwrap(), SYNTHETIC);
        cancel.store(true, Ordering::Relaxed);
        assert!(load_with(None, Some(dir), None, &[], &cancel, || panic!("cancelled")).is_err());
    }
}

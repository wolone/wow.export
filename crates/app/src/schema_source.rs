//! Version/layout matched WoWDBDefs metadata, local override and independent cache.
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime},
};
use wow_export_core::dbd::Schema;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_MANIFEST: usize = 8 * 1024 * 1024;

fn valid_name(table: &str) -> bool {
    !table.is_empty()
        && table.len() <= 128
        && table
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn table_name(path: &str) -> Option<&str> {
    let filename = path.rsplit(['/', '\\']).next()?;
    let (stem, extension) = filename.rsplit_once('.')?;
    ((extension.eq_ignore_ascii_case("dbc") || extension.eq_ignore_ascii_case("db2"))
        && valid_name(stem))
    .then_some(stem)
}

fn parse_manifest(bytes: &[u8]) -> io::Result<BTreeMap<u32, String>> {
    if bytes.len() > MAX_MANIFEST {
        return Err(io::Error::other("DBD manifest exceeds size limit"));
    }
    let entries: Vec<serde_json::Value> =
        serde_json::from_slice(bytes).map_err(io::Error::other)?;
    let mut names = BTreeMap::new();
    for entry in entries {
        let Some(name) = entry
            .get("tableName")
            .and_then(serde_json::Value::as_str)
            .filter(|n| valid_name(n))
        else {
            continue;
        };
        let Some(id) = entry
            .get("db2FileDataID")
            .and_then(serde_json::Value::as_u64)
            .and_then(|id| u32::try_from(id).ok())
            .filter(|&id| id != 0)
        else {
            continue;
        };
        if let Some(old) = names.insert(id, name.to_owned())
            && old != name
        {
            return Err(io::Error::other("conflicting manifest FileDataID"));
        }
    }
    if names.is_empty() {
        return Err(io::Error::other("empty DBD manifest"));
    }
    Ok(names)
}

fn read_manifest(path: &Path) -> io::Result<BTreeMap<u32, String>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take((MAX_MANIFEST + 1) as u64)
        .read_to_end(&mut bytes)?;
    parse_manifest(&bytes)
}

fn save_cache(path: &Path, bytes: &[u8], cancel: &AtomicBool) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("missing cache directory"))?;
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.flush()?;
    checked(cancel)?;
    temp.persist(path).map_err(io::Error::other)?;
    Ok(())
}

fn manifest_with(
    dir: Option<&Path>,
    cache: Option<&Path>,
    cancel: &AtomicBool,
    fetch: impl FnOnce() -> io::Result<Vec<u8>>,
) -> io::Result<BTreeMap<u32, String>> {
    checked(cancel)?;
    if let Some(dir) = dir {
        for path in [
            dir.join("manifest.json"),
            dir.join("definitions/manifest.json"),
        ] {
            if let Ok(names) = read_manifest(&path) {
                return Ok(names);
            }
        }
    }
    let Some(cache) = cache else {
        return Ok(BTreeMap::new());
    };
    let path = cache.join("manifest.json");
    let cached = read_manifest(&path).ok();
    let fresh = fs::metadata(&path)
        .and_then(|m| m.modified())
        .is_ok_and(|t| {
            SystemTime::now()
                .duration_since(t)
                .is_ok_and(|age| age < Duration::from_secs(3 * 24 * 60 * 60))
        });
    if fresh && let Some(names) = cached {
        return Ok(names);
    }
    checked(cancel)?;
    let downloaded = fetch().and_then(|bytes| {
        checked(cancel)?;
        let names = parse_manifest(&bytes)?;
        Ok((bytes, names))
    });
    checked(cancel)?;
    let (bytes, names) = match downloaded {
        Ok(data) => data,
        Err(error) => return cached.ok_or(error),
    };
    if let Err(e) = save_cache(&path, &bytes, cancel) {
        eprintln!("Unable to save DBD manifest: {e}");
    }
    checked(cancel)?;
    Ok(names)
}

pub(super) fn manifest(
    dir: Option<&Path>,
    cache: Option<&Path>,
    cancel: &AtomicBool,
) -> io::Result<BTreeMap<u32, String>> {
    manifest_with(dir, cache, cancel, || {
        wow_export_storage::remote::download_dbd_manifest(cancel, MAX_MANIFEST)
    })
}

pub(super) fn load_for_asset(
    id: u32,
    filename: Option<&str>,
    build: Option<&str>,
    layout: Option<u32>,
    dir: Option<&Path>,
    cache: Option<&Path>,
    cancel: &AtomicBool,
) -> io::Result<Schema> {
    let name = filename.and_then(table_name);
    // A matching user definition or cached table needs no manifest request.
    if let Some(name) = name
        && let Ok(schema) = load_with(name, build, layout, dir, cache, cancel, || {
            Err(io::Error::other("no cached definition"))
        })
    {
        return Ok(schema);
    }
    checked(cancel)?;
    let canonical = if layout.is_some() {
        manifest(dir, cache, cancel)
            .ok()
            .and_then(|mut names| names.remove(&id))
    } else {
        None
    };
    checked(cancel)?;
    let table = canonical
        .as_deref()
        .or(name)
        .ok_or_else(|| io::Error::other("Unknown DBD table name"))?;
    load(table, build, layout, dir, cache, cancel)
}

pub(super) fn load(
    table: &str,
    build: Option<&str>,
    layout: Option<u32>,
    dir: Option<&Path>,
    cache: Option<&Path>,
    cancel: &AtomicBool,
) -> io::Result<Schema> {
    load_with(table, build, layout, dir, cache, cancel, || {
        wow_export_storage::remote::download_dbd(table, cancel, MAX_BYTES)
    })
}

fn checked(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "DBD loading cancelled",
        ))
    } else {
        Ok(())
    }
}
fn parse(bytes: &[u8], build: Option<&str>, layout: Option<u32>) -> io::Result<Schema> {
    if bytes.len() > MAX_BYTES {
        return Err(io::Error::other("DBD exceeds size limit"));
    }
    let text = std::str::from_utf8(bytes).map_err(io::Error::other)?;
    Schema::select(text, build, layout)
}
fn read(path: &Path, build: Option<&str>, layout: Option<u32>) -> io::Result<Schema> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    parse(&bytes, build, layout)
}
fn load_with(
    table: &str,
    build: Option<&str>,
    layout: Option<u32>,
    dir: Option<&Path>,
    cache: Option<&Path>,
    cancel: &AtomicBool,
    fetch: impl FnOnce() -> io::Result<Vec<u8>>,
) -> io::Result<Schema> {
    if !valid_name(table) {
        return Err(io::Error::other("Invalid DBD table name"));
    }
    checked(cancel)?;
    let name = format!("{table}.dbd");
    if let Some(dir) = dir {
        for path in [dir.join(&name), dir.join("definitions").join(&name)] {
            if path.is_file()
                && let Ok(schema) = read(&path, build, layout)
            {
                return Ok(schema);
            }
        }
    }
    let Some(cache) = cache else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "No matching local DBD definition",
        ));
    };
    let path = cache.join(name);
    if let Ok(schema) = read(&path, build, layout) {
        return Ok(schema);
    }
    checked(cancel)?;
    let bytes = fetch()?;
    checked(cancel)?;
    let schema = parse(&bytes, build, layout)?;
    checked(cancel)?;
    // Never cache a schema before verifying the exact requested build/layout.
    let save = save_cache(&path, &bytes, cancel);
    if let Err(error) = save {
        eprintln!("Unable to save DBD cache: {error}");
    }
    checked(cancel)?;
    Ok(schema)
}

#[cfg(test)]
mod tests {
    use super::*;
    const CORRECT: &[u8] =
        b"COLUMNS\nint ID\nint Value\n\nLAYOUT 12345678\n$id,noninline$ID<u32>\nValue<u32>\n";
    const OTHER: &[u8] =
        b"COLUMNS\nint ID\nint Value\n\nLAYOUT 99999999\n$id,noninline$ID<u32>\nValue<u32>\n";
    #[test]
    fn manifest_maps_unnamed_ids_validates_entries_and_reuses_cache() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let cancel = AtomicBool::new(false);
        let manifest=br#"[{"tableName":"HouseDecor","db2FileDataID":45},{"tableName":"../bad","db2FileDataID":46}]"#;
        assert_eq!(
            table_name("DBFilesClient\\HouseDecor.DB2"),
            Some("HouseDecor")
        );
        assert_eq!(table_name("bad?.dbc"), None);
        assert_eq!(
            manifest_with(None, Some(dir), &cancel, || Ok(manifest.to_vec()))
                .unwrap()
                .get(&45)
                .map(String::as_str),
            Some("HouseDecor")
        );
        assert!(
            !manifest_with(None, Some(dir), &cancel, || panic!("cache must be reused"))
                .unwrap()
                .contains_key(&46)
        );
        assert!(
            parse_manifest(
                br#"[{"tableName":"A","db2FileDataID":1},{"tableName":"B","db2FileDataID":1}]"#
            )
            .is_err()
        );
        let path = dir.join("manifest.json");
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(4 * 24 * 60 * 60))
            .unwrap();
        assert_eq!(
            manifest_with(None, Some(dir), &cancel, || Err(io::Error::other(
                "offline"
            )))
            .unwrap()
            .get(&45)
            .map(String::as_str),
            Some("HouseDecor")
        );
        assert_eq!(fs::read(&path).unwrap(), manifest);
        fs::write(dir.join("HouseDecor.dbd"), CORRECT).unwrap();
        let schema =
            load_for_asset(45, None, None, Some(0x12345678), Some(dir), None, &cancel).unwrap();
        assert_eq!(schema.fields[1].name, "Value");
    }
    #[test]
    fn validates_dbd_before_caching_and_reuses_matching_local_definitions() {
        let temp = tempfile::tempdir().unwrap();
        let defs = temp.path().join("definitions");
        let cache = temp.path().join("cache");
        fs::create_dir(&defs).unwrap();
        fs::write(defs.join("Test.dbd"), CORRECT).unwrap();
        let cancel = AtomicBool::new(false);
        let local = load_with(
            "Test",
            None,
            Some(0x12345678),
            Some(temp.path()),
            None,
            &cancel,
            || panic!("local cannot download"),
        )
        .unwrap();
        assert_eq!(local.fields[1].name, "Value");
        let fetched = load_with(
            "Test",
            None,
            Some(0x12345678),
            None,
            Some(&cache),
            &cancel,
            || Ok(CORRECT.to_vec()),
        )
        .unwrap();
        assert_eq!(fetched.fields.len(), 2);
        let path = cache.join("Test.dbd");
        assert_eq!(fs::read(&path).unwrap(), CORRECT);
        assert!(
            load_with(
                "Test",
                None,
                Some(0x12345678),
                None,
                Some(&cache),
                &cancel,
                || panic!("matched cache cannot download")
            )
            .is_ok()
        );
        assert!(
            load_with(
                "Test",
                None,
                Some(0xABCD),
                None,
                Some(&cache),
                &cancel,
                || Ok(OTHER.to_vec())
            )
            .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), CORRECT);
        assert!(
            load_with(
                "../bad",
                None,
                Some(0x12345678),
                None,
                Some(&cache),
                &cancel,
                || panic!("invalid name")
            )
            .is_err()
        );
        cancel.store(true, Ordering::Relaxed);
        assert!(
            load_with(
                "Test",
                None,
                Some(0x12345678),
                None,
                Some(&cache),
                &cancel,
                || panic!("cancelled")
            )
            .is_err()
        );
    }
}

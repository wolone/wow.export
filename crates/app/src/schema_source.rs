//! Version/layout matched WoWDBDefs metadata, local override and independent cache.
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use wow_export_core::dbd::Schema;
const MAX_BYTES: usize = 4 * 1024 * 1024;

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
    if table.is_empty()
        || table.len() > 128
        || !table
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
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
    let save = (|| -> io::Result<()> {
        fs::create_dir_all(cache)?;
        let mut temp = tempfile::NamedTempFile::new_in(cache)?;
        temp.write_all(&bytes)?;
        temp.flush()?;
        checked(cancel)?;
        temp.persist(path).map_err(io::Error::other)?;
        Ok(())
    })();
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

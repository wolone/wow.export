use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

const MAX_GLB_BYTES: usize = 64 * 1024 * 1024;

pub fn validate(bytes: &[u8]) -> Result<(), &'static str> {
    if bytes.len() > MAX_GLB_BYTES {
        return Err("export_too_large");
    }
    let number =
        |at| -> Option<u32> { Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?)) };
    if !bytes.starts_with(b"glTF") || number(4) != Some(2) || number(8) != Some(bytes.len() as u32)
    {
        return Err("export_invalid");
    }

    let chunk = |at: usize, kind: &[u8; 4]| -> Option<usize> {
        let length = number(at)? as usize;
        let end = at.checked_add(8)?.checked_add(length)?;
        if length == 0 || length % 4 != 0 || end > bytes.len() || bytes.get(at + 4..at + 8)? != kind
        {
            None
        } else {
            Some(end)
        }
    };
    let json_end = chunk(12, b"JSON").ok_or("export_invalid")?;
    if chunk(json_end, b"BIN\0") != Some(bytes.len()) {
        return Err("export_invalid");
    }
    Ok(())
}

pub fn write_new(mut path: PathBuf, bytes: &[u8]) -> Result<PathBuf, &'static str> {
    if !path.is_absolute() || path.file_name().is_none() {
        return Err("export_path");
    }
    match path.extension() {
        None => {
            path.set_extension("glb");
        }
        Some(value) if value.eq_ignore_ascii_case("glb") => {}
        _ => return Err("export_path"),
    }

    let parent = path
        .parent()
        .ok_or("export_path")?
        .canonicalize()
        .map_err(|_| "export_write")?;
    if parent.ancestors().any(is_game_installation) {
        return Err("export_game_directory");
    }
    let mut temp = tempfile::NamedTempFile::new_in(&parent).map_err(|_| "export_write")?;
    temp.write_all(bytes).map_err(|_| "export_write")?;
    temp.as_file().sync_all().map_err(|_| "export_write")?;
    let destination = parent.join(path.file_name().ok_or("export_path")?);
    temp.persist_noclobber(&destination).map_err(|error| {
        if error.error.kind() == io::ErrorKind::AlreadyExists {
            "export_exists"
        } else {
            "export_write"
        }
    })?;
    Ok(path)
}

fn is_game_installation(root: &Path) -> bool {
    root.join(".build.info").is_file() && root.join("Data/data").is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn minimal_glb() -> Vec<u8> {
        let mut data = b"glTF".to_vec();
        data.extend_from_slice(&2u32.to_le_bytes());
        data.extend_from_slice(&36u32.to_le_bytes());
        data.extend_from_slice(b"\x04\0\0\0JSON{}  \x04\0\0\0BIN\0abcd");
        data
    }

    #[test]
    fn validates_glb_framing_and_size() {
        let mut data = minimal_glb();
        assert_eq!(validate(&data), Ok(()));
        let mut bad = data.clone();
        bad[24] = 5;
        assert_eq!(validate(&bad), Err("export_invalid"));
        data.pop();
        assert_eq!(validate(&data), Err("export_invalid"));
        assert_eq!(
            validate(&vec![0; MAX_GLB_BYTES + 1]),
            Err("export_too_large")
        );
    }

    #[test]
    fn appends_extension_and_does_not_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let stem = dir.path().join("fixture");
        let output = stem.with_extension("glb");
        assert_eq!(write_new(stem.clone(), &minimal_glb()), Ok(output.clone()));
        assert_eq!(write_new(stem, b"must not replace"), Err("export_exists"));
        assert_eq!(fs::read(&output).unwrap(), minimal_glb());
        assert_eq!(
            write_new(output.with_extension("zip"), b""),
            Err("export_path")
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn refuses_to_write_inside_game_installation() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        fs::create_dir_all(game.join("Data/data")).unwrap();
        fs::write(game.join(".build.info"), "").unwrap();
        let output = game.join("Data").join("fixture.glb");
        assert_eq!(
            write_new(output.clone(), &minimal_glb()),
            Err("export_game_directory")
        );
        assert!(!output.exists());
    }
}

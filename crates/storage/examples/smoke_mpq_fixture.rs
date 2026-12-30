//! Generate a tiny, entirely synthetic legacy installation for GPUI smoke.
use std::{io, path::PathBuf};
use wow_mpq::ArchiveBuilder;

fn main() -> io::Result<()> {
    let dir = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or_else(|| io::Error::other("pass a new output directory"))?,
    );
    std::fs::create_dir(&dir)?;
    std::fs::write(
        dir.join("data.dbd"),
        "COLUMNS\nint First\nint Second\n\nBUILD 3.3.5.12340\nFirst<u32>\nSecond<u32>\n",
    )?;
    let mut dbc = b"WDBC".to_vec();
    for value in [1u32, 2, 8, 1, 1, 2] {
        dbc.extend(value.to_le_bytes());
    }
    dbc.push(0);
    let mut manifest = b"IN\x01\x10\0\0\0\0\0\x01synthetic/file\0".to_vec();
    manifest.extend([0; 16]);
    manifest.extend(42u32.to_be_bytes());
    ArchiveBuilder::new()
        .add_file_data(b"old text".to_vec(), "Synthetic\\Asset.txt")
        .add_file_data(dbc, "synthetic\\data.dbc")
        .add_file_data(manifest, "synthetic\\install.bin")
        .build(dir.join("base.mpq"))
        .map_err(io::Error::other)?;
    ArchiveBuilder::new()
        .add_file_data(b"synthetic patch text".to_vec(), "synthetic\\asset.txt")
        .build(dir.join("patch.mpq"))
        .map_err(io::Error::other)?;
    Ok(())
}

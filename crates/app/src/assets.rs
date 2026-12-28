//! Resource inspection, texture preview, and safe single-file export.
use gpui::RenderImage;
use image::Frame;
use std::{
    io::{self, Write},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wow_export_core::blp::{Blp, write_png, write_webp};

pub struct Asset {
    pub id: u32,
    pub bytes: Arc<Vec<u8>>,
    pub texture: Option<Texture>,
    pub preview_error: Option<String>,
}

impl Asset {
    pub fn inspect(id: u32, bytes: Vec<u8>) -> Self {
        let (texture, preview_error) = if bytes.starts_with(b"BLP2") {
            match Texture::decode(&bytes, 0, 15) {
                Ok(texture) => (Some(texture), None),
                Err(error) => (None, Some(error.to_string())),
            }
        } else {
            (None, None)
        };
        Self {
            id,
            bytes: Arc::new(bytes),
            texture,
            preview_error,
        }
    }
}

pub struct Texture {
    pub image: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
    pub level: usize,
    pub mips: usize,
    pub mask: u8,
}

impl Texture {
    pub fn decode(bytes: &[u8], level: usize, mask: u8) -> io::Result<Self> {
        let blp = Blp::parse(bytes)?;
        let rgba = blp.decode(level, mask)?;
        let (width, height) = rgba.dimensions();
        let mut preview = if width > 512 || height > 512 {
            image::DynamicImage::ImageRgba8(rgba)
                .thumbnail(512, 512)
                .into_rgba8()
        } else {
            rgba
        };
        for pixel in preview.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Ok(Self {
            image: Arc::new(RenderImage::new([Frame::new(preview)])),
            width,
            height,
            level,
            mips: blp.mip_count(),
            mask,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Raw,
    Png,
    Webp,
}

impl ExportFormat {
    pub fn filename(self, id: u32, name: Option<&str>) -> String {
        let extension = match self {
            Self::Raw => name
                .and_then(|name| Path::new(name).extension()?.to_str())
                .filter(|extension| {
                    !extension.is_empty()
                        && extension.len() <= 12
                        && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
                })
                .unwrap_or("bin"),
            Self::Png => "png",
            Self::Webp => "webp",
        };
        format!("file_{id}.{extension}")
    }
}

/// Write only a complete, non-overwriting output in the chosen directory.
pub fn export(
    path: &Path,
    bytes: &[u8],
    format: ExportFormat,
    level: usize,
    mask: u8,
    cancel: &AtomicBool,
) -> io::Result<()> {
    let check = || {
        if cancel.load(Ordering::Relaxed) {
            Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "export cancelled",
            ))
        } else {
            Ok(())
        }
    };
    check()?;
    let directory = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    match format {
        ExportFormat::Raw => file.write_all(bytes)?,
        ExportFormat::Png | ExportFormat::Webp => {
            let rgba = Blp::parse(bytes)?.decode(level, mask)?;
            match format {
                ExportFormat::Png => write_png(&rgba, &mut file),
                ExportFormat::Webp => write_webp(&rgba, &mut file),
                ExportFormat::Raw => unreachable!(),
            }
            .map_err(io::Error::other)?;
        }
    }
    file.as_file().sync_all()?;
    check()?;
    file.persist_noclobber(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_export_is_exact_and_does_not_overwrite_or_leave_partial_files() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("file_42.bin");
        let cancel = AtomicBool::new(false);
        export(&output, b"raw data", ExportFormat::Raw, 0, 15, &cancel).unwrap();
        assert_eq!(std::fs::read(&output).unwrap(), b"raw data");
        assert!(export(&output, b"changed", ExportFormat::Raw, 0, 15, &cancel).is_err());
        assert_eq!(std::fs::read(&output).unwrap(), b"raw data");
        assert!(
            export(
                &directory.path().join("invalid.png"),
                b"invalid",
                ExportFormat::Png,
                0,
                15,
                &cancel
            )
            .is_err()
        );
        cancel.store(true, Ordering::Relaxed);
        assert!(
            export(
                &directory.path().join("cancel.bin"),
                b"cancel",
                ExportFormat::Raw,
                0,
                15,
                &cancel
            )
            .is_err()
        );
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
        assert_eq!(
            ExportFormat::Raw.filename(42, Some("../../assets/pic.blp")),
            "file_42.blp"
        );
        assert_eq!(
            ExportFormat::Raw.filename(42, Some("evil.a:b")),
            "file_42.bin"
        );
    }
}

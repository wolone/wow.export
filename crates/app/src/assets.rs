//! Resource inspection, texture preview, and safe single-file export.
use crate::model_preview::ModelPreview;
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
use wow_export_core::table_data::{Dbc, InstallManifest};

pub struct DataPreview {
    pub content: String,
    pub csv: bool,
    pub text: bool,
    pub table: Option<crate::data_grid::TablePage>,
}
fn inspect_data(bytes: &[u8]) -> io::Result<Option<DataPreview>> {
    if bytes.starts_with(b"WDBC") {
        let table = Dbc::parse(bytes)?;
        let mut content = format!(
            "WDBC: {} records, {} fields, {} bytes/record",
            table.record_count, table.field_count, table.record_size
        );
        let csv = table.record_size == table.field_count * 4;
        if csv {
            content.push_str("\nRaw unsigned 32-bit words (no schema):");
            for i in 0..table.record_count.min(6) {
                let words = table.raw_words(i)?;
                content.push_str(&format!("\n{i}: {:?}", &words[..words.len().min(8)]));
            }
        }
        return Ok(Some(DataPreview {
            content,
            csv,
            text: false,
            table: None,
        }));
    }
    if matches!(
        bytes.get(..4),
        Some(b"WDC2" | b"WDC3" | b"WDC4" | b"WDC5" | b"1SLC")
    ) {
        let wdc = wow_export_core::wdc::Wdc::parse(bytes)?;
        let mut content = format!(
            "WDC{} layout {:08X}: {} records, {} fields, {} encrypted rows skipped. {}",
            wdc.version,
            wdc.layout_hash,
            wdc.record_count,
            wdc.field_count(),
            wdc.skipped_encrypted,
            if wdc.sparse {
                "Sparse variable records: import matching DBD."
            } else {
                "Raw numeric values, not typed DBD data."
            }
        );
        for (id, values) in wdc.preview(6)? {
            content.push_str(&format!("\n{id}: {:?}", &values[..values.len().min(8)]));
        }
        return Ok(Some(DataPreview {
            content,
            csv: !wdc.sparse,
            text: false,
            table: None,
        }));
    }
    if bytes.starts_with(b"IN\x01\x10") {
        let manifest = InstallManifest::parse(bytes)?;
        let mut content = format!(
            "Install manifest: {} files, {} tags",
            manifest.files.len(),
            manifest.tags.len()
        );
        for entry in manifest.files.iter().take(8) {
            content.push_str(&format!(
                "\n{} ({} bytes)",
                entry.name.chars().take(120).collect::<String>(),
                entry.size
            ));
        }
        return Ok(Some(DataPreview {
            content,
            csv: true,
            text: false,
            table: None,
        }));
    }
    if bytes.len() <= 1024 * 1024
        && !bytes.is_empty()
        && let Ok(text) = std::str::from_utf8(bytes)
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
    {
        let mut content = text.chars().take(4096).collect::<String>();
        if content.len() < text.len() {
            content.push_str("\n… (preview truncated)");
        }
        return Ok(Some(DataPreview {
            content,
            csv: false,
            text: true,
            table: None,
        }));
    }
    Ok(None)
}

/// This key is local to a generated preview and never a game FileDataID.
pub type GeneratedTextures = std::collections::BTreeMap<u32, GeneratedTexture>;
pub struct GeneratedTexture {
    pub texture_type: u32,
    pub bytes: Arc<Vec<u8>>,
}
pub struct Asset {
    pub id: u32,
    pub display_name: Option<String>,
    pub character_model: Option<u32>,
    pub character_race_entry: Option<u32>,
    pub character_direct: std::collections::BTreeMap<u32, u32>,
    pub character_skinned: wow_export_core::customization::SkinnedModels,
    pub character_source: Option<(u32, Arc<Vec<u8>>)>,
    pub character_skin_layers: Vec<wow_export_core::character_skin::SkinLayer>,
    pub generated_textures: Arc<GeneratedTextures>,
    pub npc_display: Option<u32>,
    pub npc_creature_id: Option<u32>,
    pub equipment_base: Option<ModelPreview>,
    pub equipment_base_hidden: Arc<std::collections::BTreeSet<usize>>,
    pub equipment_base_generated: Arc<GeneratedTextures>,
    pub bytes: Arc<Vec<u8>>,
    pub texture: Option<Texture>,
    pub atlas: Option<Arc<wow_export_core::texture_atlas::Atlas>>,
    pub text_page: usize,
    pub font: Option<crate::font_ui::FontPreview>,
    pub model: Option<ModelPreview>,
    pub wmo_doodads: Option<crate::wmo_ui::WmoPreview>,
    pub global_wmo_id: Option<u32>,
    pub wmo_minimap: Option<Arc<crate::wmo_minimap::Preview>>,
    pub encounter_markers: Vec<wow_export_core::encounters::Marker>,
    pub ribbon: Vec<(u32, Arc<RenderImage>)>,
    pub ribbon_texture: Option<(u32, Texture)>,
    pub map: Option<(wow_export_core::terrain::Wdt, Arc<RenderImage>)>,
    pub minimap: Option<Arc<crate::map_minimap::Preview>>,
    pub terrain: Option<Arc<wow_export_core::terrain::Terrain>>,
    pub map_tile: Option<crate::map_export::MapTile>,
    pub preview_error: Option<String>,
    pub data: Option<DataPreview>,
    pub schema: Option<Arc<wow_export_core::dbd::Schema>>,
}

impl Asset {
    pub fn inspect(
        id: u32,
        bytes: Vec<u8>,
        name: Option<&str>,
        legacy_source: bool,
        variants: &[u32],
        resolve: impl FnMut(&str) -> Option<u32>,
        mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
    ) -> Self {
        let (texture, preview_error) = if bytes.starts_with(b"BLP2") || bytes.starts_with(b"BLP1") {
            match Texture::decode(&bytes, 0, 15) {
                Ok(texture) => (Some(texture), None),
                Err(error) => (None, Some(error.to_string())),
            }
        } else {
            (None, None)
        };
        let v18 = bytes.starts_with(b"REVM") && bytes.get(8..12) == Some(&18u32.to_le_bytes());
        let mut map = None;
        let mut terrain = None;
        let (model, model_error) = if v18 {
            match wow_export_core::terrain::Wdt::parse(&bytes) {
                Ok(wdt) => {
                    let mut image =
                        image::RgbaImage::from_pixel(64, 64, image::Rgba([32, 24, 20, 255]));
                    for tile in &wdt.tiles {
                        image.put_pixel(
                            tile.y.into(),
                            tile.x.into(),
                            image::Rgba([122, 196, 93, 255]),
                        );
                    }
                    map = Some((wdt, Arc::new(RenderImage::new([Frame::new(image)]))));
                    (None, None)
                }
                Err(_) => match wow_export_core::terrain::Terrain::parse(&bytes) {
                    Ok(adt) => {
                        let result = adt.mesh(true);
                        terrain = Some(Arc::new(adt));
                        match result {
                            Ok(mesh) => (Some(ModelPreview::new(Arc::new(mesh), 0, 1.)), None),
                            Err(error) => (None, Some(error.to_string())),
                        }
                    }
                    Err(error) => (None, Some(error.to_string())),
                },
            }
        } else if bytes.starts_with(b"M3DT") || bytes.starts_with(b"MES3") {
            match wow_export_core::model::m3_mesh(&bytes) {
                Ok(mesh) => (Some(ModelPreview::new(Arc::new(mesh), 0, 1.)), None),
                Err(error) => (None, Some(error.to_string())),
            }
        } else if bytes.starts_with(b"MDLX") {
            match wow_export_core::model::mdx_mesh(&bytes, resolve) {
                Ok((mesh, missing)) => (
                    Some(ModelPreview::with_textures(Arc::new(mesh), &mut read)),
                    Some(format!(
                        "Alpha MDX static mesh | Unresolved textures: {missing} | Animation not yet supported"
                    )),
                ),
                Err(error) => (None, Some(error.to_string())),
            }
        } else if bytes.starts_with(b"MD20")
            || (legacy_source
                && bytes.starts_with(b"REVM")
                && name.is_some_and(|n| n.ends_with(".wmo")))
        {
            match wow_export_core::model::legacy_mesh(
                &bytes,
                name.unwrap_or("unknown.m2"),
                resolve,
                &mut read,
            ) {
                Ok((mesh, missing)) => {
                    let status = if bytes.starts_with(b"MD20")
                        && bytes.get(4..8) == Some(&264u32.to_le_bytes())
                    {
                        format!(
                            "Legacy M2 mesh | Unresolved texture names: {missing} | Animation clips: {}",
                            mesh.rig.clips.len()
                        )
                    } else {
                        format!(
                            "Legacy static mesh | Unresolved texture names: {missing} | Animation not yet supported"
                        )
                    };
                    (
                        Some(ModelPreview::with_textures(Arc::new(mesh), &mut read)),
                        Some(status),
                    )
                }
                Err(error) => (None, Some(error.to_string())),
            }
        } else if legacy_source && (bytes.starts_with(b"MD21") || bytes.starts_with(b"REVM")) {
            (
                None,
                Some("FileDataID dependencies cannot use MPQ catalog indices".into()),
            )
        } else if bytes.starts_with(b"MD21") || bytes.starts_with(b"REVM") {
            match ModelPreview::load_with_variants(&bytes, variants, read) {
                Ok(model) => (Some(model), None),
                Err(error) => (None, Some(error.to_string())),
            }
        } else {
            (None, None)
        };
        let (wmo_doodads, doodad_error) =
            if let Some(model) = model.as_ref().filter(|_| bytes.starts_with(b"REVM")) {
                match crate::wmo_ui::WmoPreview::new(&bytes, model) {
                    Ok(value) => (value, None),
                    Err(error) => (None, Some(error.to_string())),
                }
            } else {
                (None, None)
            };
        let ribbon = model
            .as_ref()
            .map(crate::model_ui::texture_ribbon)
            .unwrap_or_default();
        let (data, data_error) = match inspect_data(&bytes) {
            Ok(data) => (data, None),
            Err(error) => (None, Some(error.to_string())),
        };
        Self {
            id,
            display_name: name.map(str::to_owned),
            character_model: None,
            character_race_entry: None,
            character_direct: Default::default(),
            character_skinned: Default::default(),
            character_source: None,
            character_skin_layers: Default::default(),
            generated_textures: Default::default(),
            npc_display: None,
            npc_creature_id: None,
            equipment_base: None,
            equipment_base_hidden: Default::default(),
            equipment_base_generated: Default::default(),
            bytes: Arc::new(bytes),
            texture,
            atlas: None,
            text_page: 0,
            font: None,
            model,
            wmo_doodads,
            global_wmo_id: None,
            wmo_minimap: None,
            encounter_markers: Vec::new(),
            ribbon,
            ribbon_texture: None,
            map,
            minimap: None,
            terrain,
            map_tile: None,
            preview_error: preview_error
                .or(model_error)
                .or(data_error)
                .or(doodad_error),
            data,
            schema: None,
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
    pub encoding: &'static str,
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
            encoding: blp.encoding_name(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Raw,
    Png,
    Webp,
    Csv,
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
            Self::Csv => "csv",
        };
        format!("file_{id}.{extension}")
    }
}

#[derive(Clone, Copy)]
pub struct ExportOptions {
    pub format: ExportFormat,
    pub level: usize,
    pub mask: u8,
    pub overwrite: bool,
}

/// Write only a complete output; replacement is opt-in.
pub fn export(
    path: &Path,
    bytes: &[u8],
    options: ExportOptions,
    cancel: &AtomicBool,
) -> io::Result<()> {
    let ExportOptions {
        format,
        level,
        mask,
        overwrite,
    } = options;
    write_atomic(path, overwrite, cancel, |file| {
        match format {
            ExportFormat::Raw => file.write_all(bytes)?,
            ExportFormat::Csv => {
                let mut writer = io::BufWriter::new(file);
                if bytes.starts_with(b"WDBC") {
                    Dbc::parse(bytes)?.write_csv(&mut writer)?;
                } else if matches!(
                    bytes.get(..4),
                    Some(b"WDC2" | b"WDC3" | b"WDC4" | b"WDC5" | b"1SLC")
                ) {
                    wow_export_core::wdc::Wdc::parse(bytes)?.write_csv(&mut writer)?;
                } else {
                    InstallManifest::parse(bytes)?.write_csv(&mut writer)?;
                }
                writer.flush()?;
            }
            ExportFormat::Png | ExportFormat::Webp => {
                let rgba = Blp::parse(bytes)?.decode(level, mask)?;
                match format {
                    ExportFormat::Png => write_png(&rgba, file),
                    ExportFormat::Webp => write_webp(&rgba, file),
                    ExportFormat::Raw | ExportFormat::Csv => unreachable!(),
                }
                .map_err(io::Error::other)?;
            }
        }
        Ok(())
    })
}

pub fn write_atomic(
    path: &Path,
    overwrite: bool,
    cancel: &AtomicBool,
    write: impl FnOnce(&mut std::fs::File) -> io::Result<()>,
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
    write(file.as_file_mut())?;
    file.as_file().sync_all()?;
    check()?;
    if overwrite {
        file.persist(path)
    } else {
        file.persist_noclobber(path)
    }
    .map_err(|error| error.error)?;
    Ok(())
}

#[derive(Default)]
pub struct BatchReport {
    pub written: usize,
    pub failed: usize,
    pub cancelled: usize,
    pub retry: Vec<u32>,
    pub first_failure: Option<String>,
}

/// Process one resource at a time and retain unsuccessful IDs for an explicit retry.
pub fn batch(
    directory: &Path,
    items: Vec<(u32, String)>,
    options: ExportOptions,
    cancel: &AtomicBool,
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> BatchReport {
    let mut report = BatchReport::default();
    for (id, name) in items {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled += 1;
            report.retry.push(id);
            continue;
        }
        let result =
            read(id).and_then(|bytes| export(&directory.join(name), &bytes, options, cancel));
        match result {
            Ok(()) => report.written += 1,
            Err(error) => {
                report.retry.push(id);
                if cancel.load(Ordering::Relaxed) {
                    report.cancelled += 1;
                } else {
                    report.failed += 1;
                    if report.first_failure.is_none() {
                        report.first_failure = Some(format!("FileDataID {id}: {error}"));
                    }
                }
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_export_is_exact_and_does_not_overwrite_or_leave_partial_files() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("file_42.bin");
        let cancel = AtomicBool::new(false);
        let raw = ExportOptions {
            format: ExportFormat::Raw,
            level: 0,
            mask: 15,
            overwrite: false,
        };
        export(&output, b"raw data", raw, &cancel).unwrap();
        assert_eq!(std::fs::read(&output).unwrap(), b"raw data");
        assert!(export(&output, b"changed", raw, &cancel).is_err());
        assert_eq!(std::fs::read(&output).unwrap(), b"raw data");
        assert!(
            export(
                &directory.path().join("invalid.png"),
                b"invalid",
                ExportOptions {
                    format: ExportFormat::Png,
                    ..raw
                },
                &cancel
            )
            .is_err()
        );
        export(
            &output,
            b"replaced",
            ExportOptions {
                overwrite: true,
                ..raw
            },
            &cancel,
        )
        .unwrap();
        assert_eq!(std::fs::read(&output).unwrap(), b"replaced");
        cancel.store(true, Ordering::Relaxed);
        assert!(
            export(
                &directory.path().join("cancel.bin"),
                b"cancel",
                raw,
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
    #[test]
    fn batch_continues_after_failure_and_preserves_retry_ids() {
        let directory = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let options = ExportOptions {
            format: ExportFormat::Raw,
            level: 0,
            mask: 15,
            overwrite: false,
        };
        let report = batch(
            directory.path(),
            vec![
                (1, "file_1.bin".into()),
                (2, "file_2.bin".into()),
                (3, "file_3.bin".into()),
            ],
            options,
            &cancel,
            |id| {
                if id == 2 {
                    Err(io::Error::other("synthetic read failure"))
                } else {
                    Ok(vec![id as u8])
                }
            },
        );
        assert_eq!((report.written, report.failed, report.cancelled), (2, 1, 0));
        assert_eq!(report.retry, [2]);
        assert_eq!(
            std::fs::read(directory.path().join("file_3.bin")).unwrap(),
            [3]
        );
        cancel.store(true, Ordering::Relaxed);
        let report = batch(
            directory.path(),
            vec![(2, "file_2.bin".into())],
            options,
            &cancel,
            |_| panic!("cancelled read"),
        );
        assert_eq!((report.written, report.failed, report.cancelled), (0, 0, 1));
        assert_eq!(report.retry, [2]);
    }
}

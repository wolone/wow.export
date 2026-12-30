//! Terrain scene and shared-range heightfield export.
use crate::{
    assets::write_atomic,
    model_export::{ModelFormat, export_model},
    model_preview::ModelPreview,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use wow_export_core::{
    blp::{Blp, write_png},
    mesh_export::write_obj,
    terrain::{HeightFormat, Terrain, Tile},
    terrain_liquid::liquids,
    terrain_scene::{placements, write_placements},
    terrain_texture::TerrainTextures,
};

#[derive(Clone, Copy)]
pub struct MapTile {
    pub map_id: u32,
    pub tile: Tile,
    pub flags: u32,
}

#[derive(Clone, Copy)]
pub enum MapExport {
    Scene,
    Height(HeightFormat),
}

pub fn export_tiles(
    directory: &Path,
    tiles: &[MapTile],
    format: MapExport,
    overwrite: bool,
    cancel: &AtomicBool,
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> io::Result<String> {
    let check = || {
        if cancel.load(Ordering::Relaxed) {
            Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "map export cancelled",
            ))
        } else {
            Ok(())
        }
    };
    let mut range = (f32::INFINITY, f32::NEG_INFINITY);
    if matches!(format, MapExport::Height(_)) {
        for entry in tiles {
            check()?;
            let terrain = Terrain::parse(&read(entry.tile.root_adt)?)?;
            if terrain.chunk_count() != 256 {
                return Err(io::Error::other("heightmap requires all 256 chunks"));
            }
            let (lo, hi) = terrain.height_range();
            range = (range.0.min(lo), range.1.max(hi));
        }
    }
    let mut missing = 0;
    for entry in tiles {
        check()?;
        let tile = entry.tile;
        let stem = if entry.map_id == 0 {
            format!("file_{}", tile.root_adt)
        } else {
            format!("adt_{}_{}", tile.x, tile.y)
        };
        let bytes = read(tile.root_adt)?;
        let terrain = Terrain::parse(&bytes)?;
        if let MapExport::Height(kind) = format {
            let ext = match kind {
                HeightFormat::Gray8 => "height8",
                HeightFormat::Gray16 => "height16",
                HeightFormat::FloatRgba => "height_float",
            };
            let resolution = 1024;
            write_atomic(
                &directory.join(format!("{stem}_{ext}.png")),
                overwrite,
                cancel,
                |file| terrain.write_heightmap(resolution, kind, range, file),
            )?;
            write_atomic(
                &directory.join(format!("{stem}_{ext}.json")),
                overwrite,
                cancel,
                |file| {
                    write!(
                        file,
                        "{{\"min\":{},\"max\":{},\"resolution\":{},\"orientation\":\"UV: x=chunkY, y=chunkX\"}}",
                        range.0, range.1, resolution
                    )
                },
            )?;
            continue;
        }
        let folder = directory.join(&stem);
        std::fs::create_dir_all(&folder)?;
        let mesh = terrain.mesh(true)?;
        let mut atlas = false;
        if tile.tex0_adt != 0 {
            let textures = TerrainTextures::parse(&read(tile.tex0_adt)?, Some(entry.flags))?;
            let mut images = BTreeMap::new();
            let mut total = 0usize;
            for id in textures.diffuse_ids() {
                check()?;
                match read(id).and_then(|bytes| Blp::parse(&bytes)?.decode(0, 15)) {
                    Ok(img) if total + img.as_raw().len() <= 128 * 1024 * 1024 => {
                        total += img.as_raw().len();
                        images.insert(id, img);
                    }
                    _ => missing += 1,
                }
            }
            let image = textures.bake(&images, 1024)?;
            write_atomic(
                &folder.join(format!("tex_{stem}.png")),
                overwrite,
                cancel,
                |f| write_png(&image, f).map_err(io::Error::other),
            )?;
            atlas = true;
        }
        let mtl = format!("{stem}.mtl");
        write_atomic(&folder.join(&mtl), overwrite, cancel, |f| {
            for i in 0..mesh.primitives.len() {
                writeln!(f, "newmtl material_{i}\nKd 1 1 1\nd 1")?;
                if atlas {
                    writeln!(f, "map_Kd tex_{stem}.png")?;
                }
            }
            Ok(())
        })?;
        if let Some(liquid) = liquids(&bytes, &terrain)? {
            write_atomic(
                &folder.join(format!("{stem}_LiquidInformation.json")),
                overwrite,
                cancel,
                |f| f.write_all(liquid.to_string().as_bytes()),
            )?;
        }
        if tile.obj0_adt != 0 {
            let objects = placements(&read(tile.obj0_adt)?)?;
            let mut exported = BTreeSet::new();
            let mut failed = BTreeSet::new();
            let models = folder.join("models");
            std::fs::create_dir_all(&models)?;
            for p in &objects {
                check()?;
                if p.id == 0 || exported.contains(&p.id) || failed.contains(&p.id) {
                    continue;
                }
                let result = read(p.id)
                    .and_then(|bytes| ModelPreview::load(&bytes, &mut read))
                    .and_then(|model| {
                        export_model(
                            &models,
                            p.id,
                            &model.mesh,
                            ModelFormat::Obj,
                            overwrite,
                            cancel,
                            &mut read,
                        )
                    });
                match result {
                    Ok(report) => {
                        missing += report.missing_textures;
                        exported.insert(p.id);
                    }
                    Err(_) => {
                        failed.insert(p.id);
                    }
                }
            }
            let rows: Vec<_> = objects
                .iter()
                .filter_map(|p| {
                    if exported.contains(&p.id) {
                        Some((p, format!("models/file_{}.obj", p.id)))
                    } else {
                        missing += 1;
                        None
                    }
                })
                .collect();
            if !rows.is_empty() {
                write_atomic(
                    &folder.join(format!("{stem}_ModelPlacementInformation.csv")),
                    overwrite,
                    cancel,
                    |f| write_placements(rows.iter().map(|(p, path)| (*p, path.as_str(), "")), f),
                )?;
            }
        }
        write_atomic(
            &folder.join(format!("{stem}.obj")),
            overwrite,
            cancel,
            |f| {
                let mut writer = io::BufWriter::new(f);
                write_obj(&mesh, Some(&mtl), &mut writer)?;
                writer.flush()
            },
        )?;
    }
    Ok(format!(
        "Exported {} tiles | Missing textures/placements: {missing}",
        tiles.len()
    ))
}

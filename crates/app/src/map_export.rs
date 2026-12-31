//! Terrain scene and shared-range heightfield export.
use crate::{
    assets::write_atomic,
    model_export::{ModelFormat, export_model},
    sources::ActiveBuild,
    wmo_ui,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use wow_export_core::{
    blp::{Blp, write_png},
    mesh_export::write_obj_named,
    model::{
        Wmo,
        doodads::{Doodads, Reference},
    },
    terrain::{HeightFormat, Terrain, Tile},
    terrain_liquid::liquids,
    terrain_scene::{Placement, placements, write_placements},
    terrain_texture::TerrainTextures,
};
use wow_export_storage::listfile::Listfile;

#[derive(Clone, Copy)]
pub struct MapTile {
    pub map_id: u32,
    pub tile: Tile,
    pub flags: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MapExport {
    Scene,
    Raw,
    Height(HeightFormat),
}

// Resolve ordinary named tile resources when MAID is absent or incomplete.
pub fn fill_named_tiles(
    wdt: &mut wow_export_core::terrain::Wdt,
    name: Option<&str>,
    mut resolve: impl FnMut(&str) -> Option<u32>,
) {
    let Some(prefix) = name
        .and_then(|n| n.strip_suffix(".wdt"))
        .filter(|n| n.to_ascii_lowercase().starts_with("world/maps/"))
    else {
        return;
    };
    for tile in &mut wdt.tiles {
        let stem = format!("{prefix}_{}_{}", tile.x, tile.y);
        for (id, suffix) in [
            (&mut tile.root_adt, ".adt"),
            (&mut tile.tex0_adt, "_tex0.adt"),
            (&mut tile.obj0_adt, "_obj0.adt"),
            (&mut tile.obj1_adt, "_obj1.adt"),
            (&mut tile.lod_adt, "_lod.adt"),
        ] {
            if *id == 0 {
                *id = resolve(&format!("{stem}{suffix}")).unwrap_or(0);
            }
        }
    }
}
const AUX_SUFFIXES: [&str; 7] = [
    "_lgt.wdt",
    "_occ.wdt",
    "_fogs.wdt",
    "_mpv.wdt",
    ".tex",
    ".wdl",
    ".pd4",
];

/// The original RAW mode exports WDT and split resources without interpreting
/// them as geometry. Use safe local stems and preserve each byte exactly.
pub fn export_raw_tiles(
    directory: &Path,
    tiles: &[MapTile],
    map_name: Option<&str>,
    overwrite: bool,
    cancel: &AtomicBool,
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> io::Result<(usize, usize)> {
    let mut missing = 0;
    let mut completed = 0;
    let mut maps = BTreeMap::<u32, String>::new();
    let map_stem = |id| {
        map_name
            .and_then(|name| name.rsplit(['/', '\\']).next())
            .and_then(|name| name.strip_suffix(".wdt"))
            .filter(|stem| {
                !stem.is_empty()
                    && stem
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            })
            .map(str::to_owned)
            .unwrap_or_else(|| format!("map_{id}"))
    };
    let check = || {
        if cancel.load(Ordering::Relaxed) {
            Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "map RAW export cancelled",
            ))
        } else {
            Ok(())
        }
    };
    for entry in tiles {
        check()?;
        if entry.map_id != 0 && !maps.contains_key(&entry.map_id) {
            let stem = map_stem(entry.map_id);
            match read(entry.map_id) {
                Ok(bytes) => {
                    if write_atomic(
                        &directory.join(format!("{stem}.wdt")),
                        overwrite,
                        cancel,
                        |file| file.write_all(&bytes),
                    )
                    .is_err()
                    {
                        missing += 1;
                    }
                    if let Ok(wdt) = wow_export_core::terrain::Wdt::parse(&bytes) {
                        for (child, suffix) in wdt.auxiliary.into_iter().zip(AUX_SUFFIXES) {
                            check()?;
                            if child != 0
                                && read(child)
                                    .and_then(|bytes| {
                                        write_atomic(
                                            &directory.join(format!("{stem}{suffix}")),
                                            overwrite,
                                            cancel,
                                            |file| file.write_all(&bytes),
                                        )
                                    })
                                    .is_err()
                            {
                                missing += 1;
                            }
                        }
                    }
                }
                Err(_) => missing += 1,
            }
            maps.insert(entry.map_id, stem);
        }
        let tile = entry.tile;
        let stem = if entry.map_id == 0 {
            format!("file_{}", tile.root_adt)
        } else {
            format!("{}_{}_{}", maps[&entry.map_id], tile.x, tile.y)
        };
        let mut root_written = false;
        for (id, suffix) in [
            (tile.root_adt, ".adt"),
            (tile.tex0_adt, "_tex0.adt"),
            (tile.obj0_adt, "_obj0.adt"),
            (tile.obj1_adt, "_obj1.adt"),
            (tile.lod_adt, "_lod.adt"),
        ] {
            check()?;
            if id == 0 {
                continue;
            }
            match read(id).and_then(|bytes| {
                write_atomic(
                    &directory.join(format!("{stem}{suffix}")),
                    overwrite,
                    cancel,
                    |f| f.write_all(&bytes),
                )
            }) {
                Ok(()) => {
                    if suffix == ".adt" {
                        root_written = true;
                    }
                }
                Err(_) => missing += 1,
            }
        }
        completed += usize::from(root_written);
    }
    check()?;
    Ok((completed, missing))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextureQuality {
    AlphaMaps,
    CombinedAlphaMaps,
    None,
    Minimap,
    #[default]
    Diffuse1k,
    Shaded1k,
    Diffuse4k,
    Shaded8k,
    Shaded16k,
}
impl TextureQuality {
    pub const ALL: [Self; 9] = [
        Self::AlphaMaps,
        Self::CombinedAlphaMaps,
        Self::None,
        Self::Minimap,
        Self::Diffuse1k,
        Self::Shaded1k,
        Self::Diffuse4k,
        Self::Shaded8k,
        Self::Shaded16k,
    ];
    pub fn code(self) -> i64 {
        match self {
            Self::AlphaMaps => -1,
            Self::CombinedAlphaMaps => -3,
            Self::None => 0,
            Self::Minimap => 512,
            Self::Diffuse1k => -2,
            Self::Shaded1k => 1024,
            Self::Diffuse4k => 4096,
            Self::Shaded8k => 8192,
            Self::Shaded16k => 16384,
        }
    }
    pub fn from_code(code: i64) -> Self {
        Self::ALL
            .into_iter()
            .find(|q| q.code() == code)
            .unwrap_or_default()
    }
    fn split_resolution(self) -> Option<u32> {
        match self {
            Self::Shaded8k => Some(512),
            Self::Shaded16k => Some(1024),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::AlphaMaps => "Alpha Maps",
            Self::CombinedAlphaMaps => "Alpha Maps (combined)",
            Self::None => "None (geometry)",
            Self::Minimap => "Minimap (512)",
            Self::Diffuse1k => "ADT LoD (1k)",
            Self::Shaded1k => "Low (1k shaded CPU)",
            Self::Diffuse4k => "Medium (4k CPU)",
            Self::Shaded8k => "High (8k split CPU)",
            Self::Shaded16k => "Ultra (16k split CPU)",
        }
    }
}
fn chunk_index(name: &str) -> Option<usize> {
    let (x, y) = name.strip_prefix("chunk_")?.split_once('_')?;
    Some(x.parse::<usize>().ok()? * 16 + y.parse::<usize>().ok()?)
}
fn chunk_material(stem: &str, index: usize) -> String {
    format!("tex_{}_{index}", stem.strip_prefix("adt_").unwrap_or(stem))
}
fn export_alpha_maps(
    folder: &Path,
    combined: bool,
    terrain: &Terrain,
    textures: &TerrainTextures,
    overwrite: bool,
    cancel: &AtomicBool,
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> io::Result<(BTreeSet<usize>, usize)> {
    let stem = folder
        .file_name()
        .and_then(|p| p.to_str())
        .ok_or_else(|| io::Error::other("Invalid terrain folder"))?;
    let tile_material = format!("tex_{}", stem.strip_prefix("adt_").unwrap_or(stem));
    let mut combined_images = Vec::<image::RgbaImage>::new();
    let mut combined_layers = Vec::new();
    let mut combined_colors = Vec::new();
    let mut available = BTreeSet::new();
    let mut missing = 0;
    let check = || {
        if cancel.load(Ordering::Relaxed) {
            Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "alpha maps cancelled",
            ))
        } else {
            Ok(())
        }
    };
    let mut exported = BTreeMap::<u32, bool>::new();
    let dir = folder.join("textures");
    std::fs::create_dir_all(&dir)?;
    for (index, layers) in textures.chunks.iter().enumerate() {
        check()?;
        if layers.is_empty() {
            continue;
        }
        let Some((fix_edges, colors)) = terrain.chunk_alpha_info(index) else {
            continue;
        };
        let mut valid = true;
        for id in layers
            .iter()
            .flat_map(|layer| [layer.diffuse_id, layer.height_id])
            .filter(|&id| id != 0)
        {
            check()?;
            let ok = exported.entry(id).or_insert_with(|| {
                read(id)
                    .and_then(|bytes| Blp::parse(&bytes)?.decode(0, 15))
                    .and_then(|image| {
                        write_atomic(
                            &dir.join(format!("file_{id}.png")),
                            overwrite,
                            cancel,
                            |f| write_png(&image, f).map_err(io::Error::other),
                        )
                    })
                    .is_ok()
            });
            if !*ok {
                valid = false;
                missing += 1;
            }
        }
        if !valid || layers.iter().any(|l| l.diffuse_id == 0) {
            continue;
        }
        let mat = chunk_material(stem, index);
        for (i, image) in textures
            .alpha_chunk(index, fix_edges)?
            .into_iter()
            .enumerate()
        {
            check()?;
            if combined {
                if i >= combined_images.len() {
                    combined_images.push(image::RgbaImage::from_pixel(
                        1024,
                        1024,
                        image::Rgba([0, 0, 0, 255]),
                    ));
                }
                image::imageops::replace(
                    &mut combined_images[i],
                    &image,
                    (index % 16 * 64) as i64,
                    (index / 16 * 64) as i64,
                );
                continue;
            }
            let suffix = if i == 0 {
                String::new()
            } else {
                format!("_{i}")
            };
            write_atomic(
                &folder.join(format!("{mat}{suffix}.png")),
                overwrite,
                cancel,
                |f| write_png(&image, f).map_err(io::Error::other),
            )?;
        }
        let mut layers:Vec<_>=layers.iter().enumerate().map(|(i,layer)|{
            let mut value=serde_json::json!({"index":i,"effectID":layer.effect_id,"imageIndex":i.saturating_sub(1)/4,"channelIndex":if i==0{-1}else{((i-1)%4) as i32},
                "scale":layer.scale,"fileDataID":layer.diffuse_id,"file":format!("textures/file_{}.png",layer.diffuse_id),"heightScale":layer.height_scale,"heightOffset":layer.height_offset});
            if layer.height_id!=0{
                value["heightFileDataID"]=serde_json::json!(layer.height_id);
                value["heightFile"]=serde_json::json!(format!("textures/file_{}.png",layer.height_id));
            }
            value
        }).collect();
        if combined {
            for layer in &mut layers {
                layer["chunkIndex"] = serde_json::json!(index);
            }
            combined_layers.extend(layers);
            if let Some(colors) = colors {
                combined_colors.push(serde_json::json!({"chunkIndex":index,"shading":colors}));
            }
            available.insert(index);
            continue;
        }
        let mut data = serde_json::json!({"layers":layers});
        if let Some(colors) = colors {
            data["vertexColors"] = serde_json::json!(colors);
        }
        write_atomic(
            &folder.join(format!("{mat}.json")),
            overwrite,
            cancel,
            |f| serde_json::to_writer(f, &data).map_err(io::Error::other),
        )?;
        available.insert(index);
    }
    if combined && !available.is_empty() {
        for (i, image) in combined_images.iter().enumerate() {
            check()?;
            let suffix = if i == 0 {
                String::new()
            } else {
                format!("_{i}")
            };
            write_atomic(
                &folder.join(format!("{tile_material}{suffix}.png")),
                overwrite,
                cancel,
                |f| write_png(image, f).map_err(io::Error::other),
            )?;
        }
        let mut data = serde_json::json!({"layers":combined_layers});
        if !combined_colors.is_empty() {
            data["vertexColors"] = serde_json::json!(combined_colors);
        }
        write_atomic(
            &folder.join(format!("{tile_material}.json")),
            overwrite,
            cancel,
            |f| serde_json::to_writer(f, &data).map_err(io::Error::other),
        )?;
    }
    Ok((available, missing))
}

pub const HEIGHT_RESOLUTIONS: [u32; 6] = [64, 128, 512, 1024, 2048, 4096];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerrainOptions {
    pub texture: TextureQuality,
    pub height_resolution: u32,
}
impl Default for TerrainOptions {
    fn default() -> Self {
        Self {
            texture: TextureQuality::default(),
            height_resolution: 1024,
        }
    }
}
pub struct MapSource<'a> {
    pub build: &'a ActiveBuild,
    pub list: Option<&'a Listfile>,
    pub locale: u32,
    pub cancel: &'a AtomicBool,
    pub options: TerrainOptions,
    pub map_name: Option<&'a str>,
    pub include_m2: bool,
    pub include_wmo: bool,
    pub include_holes: bool,
    pub include_liquid: bool,
    pub include_collision: bool,
    pub model_options: crate::model_export::ModelExportOptions,
    pub game_objects: &'a BTreeMap<(u8, u8), Vec<Placement>>,
    pub game_object_missing: usize,
}
pub fn export_tiles(
    directory: &Path,
    tiles: &[MapTile],
    format: MapExport,
    overwrite: bool,
    source: MapSource<'_>,
) -> io::Result<(usize, usize)> {
    let MapSource {
        build,
        list,
        locale,
        cancel,
        options,
        map_name,
        include_m2,
        include_wmo,
        include_holes,
        include_liquid,
        include_collision,
        model_options,
        game_objects,
        game_object_missing,
    } = source;
    let mut read = |id| build.read_file(id, locale, cancel);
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
    let mut missing = game_object_missing;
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
            let resolution = options.height_resolution;
            write_atomic(
                &directory.join(format!("{stem}_{ext}.png")),
                overwrite,
                cancel,
                |file| {
                    terrain.write_heightmap_with_cancel(resolution, kind, range, file, || {
                        cancel.load(Ordering::Relaxed)
                    })
                },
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
        let mut mesh = terrain.mesh(include_holes)?;
        let mut atlas = false;
        let mut split_chunks = BTreeSet::new();
        let combined_alpha = options.texture == TextureQuality::CombinedAlphaMaps;
        let tile_material = format!("tex_{}", stem.strip_prefix("adt_").unwrap_or(&stem));
        let split_resolution = options.texture.split_resolution();
        let split = options.texture == TextureQuality::AlphaMaps || split_resolution.is_some();
        if split {
            for vertex in &mut mesh.vertices {
                vertex.uv = vertex.uv2;
            }
        }
        if options.texture == TextureQuality::AlphaMaps || combined_alpha {
            if tile.tex0_adt != 0 {
                let textures = TerrainTextures::parse(&read(tile.tex0_adt)?, Some(entry.flags))?;
                let (chunks, skipped) = export_alpha_maps(
                    &folder,
                    combined_alpha,
                    &terrain,
                    &textures,
                    overwrite,
                    cancel,
                    &mut read,
                )?;
                split_chunks = chunks;
                missing += skipped;
            } else {
                missing += 1;
            }
        } else if options.texture == TextureQuality::Minimap {
            match crate::map_minimap::tile_image(tile, map_name, false, &mut read, |name| {
                build.resolve_name(name, list)
            }) {
                Ok(image) => {
                    let image = if image.dimensions() == (512, 512) {
                        image
                    } else {
                        image::imageops::resize(
                            &image,
                            512,
                            512,
                            image::imageops::FilterType::Triangle,
                        )
                    };
                    write_atomic(
                        &folder.join(format!("tex_{stem}.png")),
                        overwrite,
                        cancel,
                        |f| write_png(&image, f).map_err(io::Error::other),
                    )?;
                    atlas = true;
                }
                Err(_) => missing += 1,
            }
        } else if options.texture != TextureQuality::None && tile.tex0_adt != 0 {
            let textures = TerrainTextures::parse(&read(tile.tex0_adt)?, Some(entry.flags))?;
            let mut images = BTreeMap::new();
            let mut total = 0usize;
            let shaded = matches!(
                options.texture,
                TextureQuality::Shaded1k
                    | TextureQuality::Diffuse4k
                    | TextureQuality::Shaded8k
                    | TextureQuality::Shaded16k
            );
            let ids = if shaded && entry.flags & 0x80 != 0 {
                textures.shaded_ids()
            } else {
                textures.diffuse_ids()
            };
            for id in ids {
                check()?;
                match read(id).and_then(|bytes| Blp::parse(&bytes)?.decode(0, 15)) {
                    Ok(img) if total + img.as_raw().len() <= 128 * 1024 * 1024 => {
                        total += img.as_raw().len();
                        images.insert(id, img);
                    }
                    _ => missing += 1,
                }
            }
            if let Some(resolution) = split_resolution {
                for index in 0..textures.chunks.len() {
                    check()?;
                    let Some(image) = textures.bake_shaded_chunk(
                        index,
                        &images,
                        resolution,
                        entry.flags & 0x80 != 0,
                        |u, v| terrain.shade_at(index, u, v),
                        || cancel.load(Ordering::Relaxed),
                    )?
                    else {
                        continue;
                    };
                    let name = chunk_material(&stem, index);
                    write_atomic(
                        &folder.join(format!("{name}.png")),
                        overwrite,
                        cancel,
                        |f| write_png(&image, f).map_err(io::Error::other),
                    )?;
                    split_chunks.insert(index);
                }
            } else {
                let resolution = if options.texture == TextureQuality::Diffuse4k {
                    4096
                } else {
                    1024
                };
                let image = if shaded {
                    textures.bake_shaded(
                        &images,
                        resolution,
                        entry.flags & 0x80 != 0,
                        |index, u, v| terrain.shade_at(index, u, v),
                        || cancel.load(Ordering::Relaxed),
                    )?
                } else {
                    textures
                        .bake_with_cancel(&images, resolution, || cancel.load(Ordering::Relaxed))?
                };
                write_atomic(
                    &folder.join(format!("tex_{stem}.png")),
                    overwrite,
                    cancel,
                    |f| write_png(&image, f).map_err(io::Error::other),
                )?;
                atlas = true;
            }
        }
        let material_names: Vec<_> = mesh
            .primitives
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if combined_alpha {
                    tile_material.clone()
                } else if split && let Some(index) = chunk_index(&p.name) {
                    chunk_material(&stem, index)
                } else {
                    format!("material_{i}")
                }
            })
            .collect();
        let mtl = format!("{stem}.mtl");
        write_atomic(&folder.join(&mtl), overwrite, cancel, |f| {
            for (i, name) in material_names.iter().enumerate() {
                if combined_alpha && i != 0 {
                    continue;
                }
                writeln!(f, "newmtl {name}\nKd 1 1 1\nd 1")?;
                if (combined_alpha && !split_chunks.is_empty())
                    || (split
                        && chunk_index(&mesh.primitives[i].name)
                            .is_some_and(|index| split_chunks.contains(&index)))
                {
                    writeln!(f, "map_Kd {name}.png")?;
                } else if atlas {
                    writeln!(f, "map_Kd tex_{stem}.png")?;
                }
            }
            Ok(())
        })?;
        if include_liquid && let Some(liquid) = liquids(&bytes, &terrain)? {
            write_atomic(
                &folder.join(format!(
                    "liquid_{}.json",
                    stem.strip_prefix("adt_").unwrap_or(&stem)
                )),
                overwrite,
                cancel,
                |f| f.write_all(liquid.to_string().as_bytes()),
            )?;
        }
        let mut objects = if tile.obj0_adt != 0 && (include_m2 || include_wmo) {
            placements(&read(tile.obj0_adt)?)?
        } else {
            Vec::new()
        };
        objects.retain(|p| if p.wmo { include_wmo } else { include_m2 });
        if let Some(extra) = game_objects.get(&(tile.x, tile.y)) {
            objects.extend(extra.iter().cloned());
        }
        if !objects.is_empty() {
            let models = folder.join("models");
            std::fs::create_dir_all(&models)?;
            // A WMO used with different doodad sets needs an independent child
            // scene directory, otherwise a later placement overwrites its CSV.
            let mut exported = BTreeMap::<(u32, bool, Vec<u16>), Option<(String, String)>>::new();
            let mut rows = Vec::new();
            for (index, p) in objects.iter_mut().enumerate() {
                check()?;
                if let Some(name) = p.name.as_mut() {
                    if !p.wmo && name.to_ascii_lowercase().ends_with(".mdx") {
                        name.truncate(name.len() - 4);
                        name.push_str(".m2");
                    }
                    p.id = build.resolve_name(name, list).unwrap_or(0);
                }
                if p.id == 0 {
                    missing += 1;
                    continue;
                }
                let mut mask = p.doodad_sets.clone();
                if p.wmo {
                    mask.push(0);
                    mask.sort_unstable();
                    mask.dedup();
                } else {
                    mask.clear();
                }
                let key = (p.id, p.wmo, p.doodad_sets.clone());
                let path = exported.entry(key).or_insert_with(|| {
                    let result = (|| -> io::Result<(String, String)> {
                        let name = p
                            .name
                            .as_deref()
                            .or_else(|| list.and_then(|l| l.name(p.id)));
                        if p.wmo {
                            let bytes = read(p.id)?;
                            let mesh = if let Ok(wmo) = Wmo::parse(&bytes) {
                                wmo.mesh(&mut read)?
                            } else {
                                wow_export_core::model::legacy_mesh(
                                    &bytes,
                                    name.ok_or_else(|| io::Error::other("WMO name unavailable"))?,
                                    |name| build.resolve_name(name, list),
                                    &mut read,
                                )?
                                .0
                            };
                            let data = Doodads::parse(&bytes)?;
                            let suffix = p
                                .doodad_sets
                                .iter()
                                .map(u16::to_string)
                                .collect::<Vec<_>>()
                                .join("_");
                            let sub = format!("wmo_{}_sets_{suffix}", p.id);
                            let dir = models.join(&sub);
                            std::fs::create_dir_all(&dir)?;
                            let names = data
                                .as_ref()
                                .map(|data| {
                                    p.doodad_sets
                                        .iter()
                                        .map(|&i| {
                                            data.sets
                                                .get(usize::from(i))
                                                .map_or("", |s| s.name.as_str())
                                        })
                                        .collect::<Vec<_>>()
                                        .join(",")
                                })
                                .unwrap_or_default();
                            if let Some(data) = data {
                                let selected = mask
                                    .iter()
                                    .map(|&i| usize::from(i))
                                    .filter(|&i| i < data.sets.len())
                                    .collect::<BTreeSet<_>>();
                                let (_, _, _, skipped, textures) = wmo_ui::export_scene(
                                    &dir,
                                    p.id,
                                    &mesh,
                                    &data,
                                    &selected,
                                    build,
                                    list,
                                    locale,
                                    overwrite,
                                    include_collision,
                                    model_options,
                                    false,
                                    cancel,
                                )?;
                                missing += skipped + textures;
                            } else {
                                missing += export_model(
                                    &dir,
                                    p.id,
                                    &mesh,
                                    ModelFormat::Obj,
                                    model_options,
                                    overwrite,
                                    cancel,
                                    &mut read,
                                )?
                                .missing_textures;
                            }
                            Ok((format!("models/{sub}/file_{}.obj", p.id), names))
                        } else {
                            let reference = p.name.as_ref().map_or(Reference::File(p.id), |name| {
                                Reference::Name(name.clone())
                            });
                            let mesh =
                                wmo_ui::load_doodad(p.id, &reference, build, list, locale, cancel)?;
                            missing += export_model(
                                &models,
                                p.id,
                                &mesh,
                                ModelFormat::Obj,
                                model_options,
                                overwrite,
                                cancel,
                                &mut read,
                            )?
                            .missing_textures;
                            if include_collision
                                && read(p.id)
                                    .and_then(|bytes| {
                                        crate::model_export::export_optional_collision(
                                            &models, p.id, &bytes, overwrite, cancel,
                                        )
                                    })
                                    .is_err()
                            {
                                missing += 1;
                            }
                            Ok((format!("models/file_{}.obj", p.id), String::new()))
                        }
                    })();
                    result.ok()
                });
                if let Some((path, names)) = path {
                    rows.push((index, path.clone(), names.clone()));
                } else {
                    missing += 1;
                }
            }
            check()?;
            if !rows.is_empty() {
                write_atomic(
                    &folder.join(format!("{stem}_ModelPlacementInformation.csv")),
                    overwrite,
                    cancel,
                    |f| {
                        write_placements(
                            rows.iter().map(|(index, path, names)| {
                                (&objects[*index], path.as_str(), names.as_str())
                            }),
                            f,
                        )
                    },
                )?;
            }
        }
        write_atomic(
            &folder.join(format!("{stem}.obj")),
            overwrite,
            cancel,
            |f| {
                let mut writer = io::BufWriter::new(f);
                write_obj_named(
                    &mesh,
                    Some(&mtl),
                    |i| material_names[i].clone(),
                    &mut writer,
                )?;
                writer.flush()
            },
        )?;
    }
    Ok((tiles.len(), missing))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_adt_fallback_preserves_maid_ids_and_orientation() {
        let tile = Tile {
            x: 2,
            y: 3,
            flags: 1,
            root_adt: 0,
            obj0_adt: 22,
            obj1_adt: 0,
            tex0_adt: 0,
            lod_adt: 0,
            map_texture: 0,
            map_texture_normal: 0,
            minimap_texture: 0,
        };
        let mut wdt = wow_export_core::terrain::Wdt {
            flags: 0,
            tiles: vec![tile],
            global_wmo: None,
            auxiliary: [0; 7],
        };
        fill_named_tiles(
            &mut wdt,
            Some("world/maps/Test/Test.wdt"),
            |name| match name {
                "world/maps/Test/Test_2_3.adt" => Some(10),
                "world/maps/Test/Test_2_3_tex0.adt" => Some(11),
                "world/maps/Test/Test_2_3_obj1.adt" => Some(12),
                "world/maps/Test/Test_2_3_lod.adt" => Some(13),
                _ => panic!("unexpected {name}"),
            },
        );
        let tile = wdt.tiles[0];
        assert_eq!(
            (
                tile.root_adt,
                tile.tex0_adt,
                tile.obj0_adt,
                tile.obj1_adt,
                tile.lod_adt
            ),
            (10, 11, 22, 12, 13)
        );
    }
}

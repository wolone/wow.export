//! Bounded original minimap loading: MAID IDs first, original named path fallback.
use crate::{SourceView, assets};
use gpui::{AppContext, Context, PathPromptOptions, RenderImage};
use image::{
    Frame, RgbaImage,
    imageops::{FilterType, replace, resize},
};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wow_export_core::{
    blp::{Blp, write_png},
    terrain::Tile,
};

const CELL: u32 = 16;
const BATCH: usize = 64;
pub(super) struct Preview {
    pixels: RgbaImage, // BGRA, used only for GPUI display.
    pub image: Arc<RenderImage>,
    pub next: usize,
    pub loaded: usize,
    pub missing: usize,
}
impl Preview {
    pub fn has_tile(&self, tile: Tile) -> bool {
        self.pixels
            .get_pixel(u32::from(tile.y) * CELL, u32::from(tile.x) * CELL)
            .0[3]
            != 0
    }
    pub fn tile_pixel(&self, tile: Tile) -> [u8; 4] {
        self.pixels
            .get_pixel(u32::from(tile.y) * CELL, u32::from(tile.x) * CELL)
            .0
    }
}
fn named_path(name: Option<&str>, tile: Tile) -> Option<String> {
    let parent = name?.rsplit_once('/')?.0;
    let dir = parent.rsplit_once('/')?.1;
    if !parent.to_ascii_lowercase().starts_with("world/maps/")
        || dir.is_empty()
        || dir.contains(['\\', '/'])
        || dir == "."
        || dir == ".."
    {
        return None;
    }
    Some(format!(
        "world/minimaps/{dir}/map{:02}_{:02}.blp",
        tile.y, tile.x
    ))
}
pub(super) fn tile_image(
    tile: Tile,
    name: Option<&str>,
    thumbnail: bool,
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
    resolve: impl FnOnce(&str) -> Option<u32>,
) -> io::Result<RgbaImage> {
    let mut decode = |id| {
        let bytes = read(id)?;
        let blp = Blp::parse(&bytes)?;
        let level = if thumbnail {
            (0..blp.mip_count())
                .find(|&i| (blp.width.max(blp.height) >> i).max(1) <= CELL)
                .unwrap_or(blp.mip_count() - 1)
        } else {
            0
        };
        blp.decode(level, 7)
    };
    if tile.minimap_texture != 0
        && let Ok(image) = decode(tile.minimap_texture)
    {
        return Ok(image);
    }
    if let Some(id) = named_path(name, tile)
        .as_deref()
        .and_then(resolve)
        .filter(|id| *id != 0 && *id != tile.minimap_texture)
    {
        return decode(id);
    }
    Err(io::Error::other("Minimap texture unavailable"))
}
fn check(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Minimap loading cancelled",
        ))
    } else {
        Ok(())
    }
}
pub(super) fn load_batch(
    tiles: &[Tile],
    name: Option<&str>,
    previous: Option<&Preview>,
    cancel: &AtomicBool,
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
    mut resolve: impl FnMut(&str) -> Option<u32>,
) -> io::Result<Preview> {
    let mut pixels = previous.map_or_else(
        || RgbaImage::new(CELL * 64, CELL * 64),
        |p| p.pixels.clone(),
    );
    let start = previous.map_or(0, |p| p.next);
    let end = (start + BATCH).min(tiles.len());
    let mut loaded = previous.map_or(0, |p| p.loaded);
    let mut missing = previous.map_or(0, |p| p.missing);
    for &tile in tiles.get(start..end).unwrap_or_default() {
        check(cancel)?;
        match tile_image(tile, name, true, &mut read, &mut resolve) {
            Ok(image) => {
                let mut thumb = resize(&image, CELL, CELL, FilterType::Triangle);
                for pixel in thumb.pixels_mut() {
                    pixel.0.swap(0, 2);
                }
                replace(
                    &mut pixels,
                    &thumb,
                    i64::from(tile.y) * i64::from(CELL),
                    i64::from(tile.x) * i64::from(CELL),
                );
                loaded += 1;
            }
            Err(_) => missing += 1,
        }
    }
    check(cancel)?;
    let image = Arc::new(RenderImage::new([Frame::new(pixels.clone())]));
    Ok(Preview {
        pixels,
        image,
        next: end,
        loaded,
        missing,
    })
}
fn export_tiles(
    dir: &Path,
    tiles: &[Tile],
    name: Option<&str>,
    overwrite: bool,
    cancel: &AtomicBool,
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
    mut resolve: impl FnMut(&str) -> Option<u32>,
) -> io::Result<(usize, usize)> {
    let mut ok = 0;
    let mut missing = 0;
    for &tile in tiles {
        check(cancel)?;
        let path = dir.join(format!("map{:02}_{:02}.png", tile.y, tile.x));
        match tile_image(tile, name, false, &mut read, &mut resolve).and_then(|image| {
            let image = resize(&image, 512, 512, FilterType::Triangle);
            assets::write_atomic(&path, overwrite, cancel, |file| {
                write_png(&image, file).map_err(io::Error::other)
            })
        }) {
            Ok(()) => ok += 1,
            Err(_) => missing += 1,
        }
    }
    check(cancel)?;
    Ok((ok, missing))
}
struct MapIdentity {
    map_id: Option<u32>,
    directory: String,
    label: String,
    source: Option<String>,
}
/// Stream one tile row at a time rather than allocating a whole 64×64 map.
fn export_stitched(
    dir: &Path,
    tiles: &[Tile],
    map: &MapIdentity,
    overwrite: bool,
    cancel: &AtomicBool,
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
    mut resolve: impl FnMut(&str) -> Option<u32>,
) -> io::Result<(usize, usize)> {
    const SIZE: u32 = 512;
    const TILE_SIZE: f64 = (51200. / 3.) / 32.;
    let min_x = tiles
        .iter()
        .map(|t| t.y)
        .min()
        .ok_or_else(|| io::Error::other("No selected tiles"))?;
    let max_x = tiles.iter().map(|t| t.y).max().unwrap();
    let min_y = tiles.iter().map(|t| t.x).min().unwrap();
    let max_y = tiles.iter().map(|t| t.x).max().unwrap();
    if max_x >= 64 || max_y >= 64 {
        return Err(io::Error::other("Invalid map tile coordinates"));
    }
    let wide = u32::from(max_x - min_x) + 1;
    let high = u32::from(max_y - min_y) + 1;
    let (width, height) = (wide * SIZE, high * SIZE);
    let mut indices: Vec<_> = tiles
        .iter()
        .map(|t| u32::from(t.y) * 64 + u32::from(t.x))
        .collect();
    indices.sort_unstable();
    let hash = format!(
        "{:x}",
        md5::compute(
            indices
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",")
        )
    );
    let stem = format!("{}_{}", map.directory, &hash[..8]);
    let path = dir.join(format!("{stem}.png"));
    let meta_path = dir.join(format!("{stem}.json"));
    if !overwrite && (path.exists() || meta_path.exists()) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Map PNG or metadata already exists",
        ));
    }
    let mut count = 0;
    let mut missing = 0;
    assets::write_atomic(&path, overwrite, cancel, |file| {
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(io::Error::other)?;
        let mut stream = writer.stream_writer().map_err(io::Error::other)?;
        let mut scanline = vec![0u8; width as usize * 4];
        for y in min_y..=max_y {
            check(cancel)?;
            let mut row = vec![None; wide as usize];
            for &tile in tiles.iter().filter(|t| t.x == y) {
                check(cancel)?;
                match tile_image(tile, map.source.as_deref(), false, &mut read, &mut resolve) {
                    Ok(image) => {
                        row[(tile.y - min_x) as usize] =
                            Some(resize(&image, SIZE, SIZE, FilterType::Triangle));
                        count += 1;
                    }
                    Err(_) => missing += 1,
                }
            }
            for line in 0..SIZE as usize {
                check(cancel)?;
                scanline.fill(0);
                let bytes = SIZE as usize * 4;
                for (x, image) in row.iter().enumerate() {
                    if let Some(image) = image {
                        scanline[x * bytes..(x + 1) * bytes]
                            .copy_from_slice(&image.as_raw()[line * bytes..(line + 1) * bytes]);
                    }
                }
                stream.write_all(&scanline)?;
            }
        }
        if count == 0 {
            return Err(io::Error::other("No minimap textures available"));
        }
        stream.finish().map_err(io::Error::other)?;
        writer.finish().map_err(io::Error::other)
    })?;
    let corner = |x: u8, y: u8| {
        serde_json::json!({
            "world_x": (32. - f64::from(y)) * TILE_SIZE,
            "world_y": (32. - f64::from(x)) * TILE_SIZE
        })
    };
    let metadata = serde_json::json!({
        "map_id": map.map_id, "map_dir": map.directory, "map_name": map.label,
        "tile_size": SIZE, "tiles": {"min_x": min_x, "max_x": max_x, "min_y": min_y, "max_y": max_y, "wide": wide, "high": high},
        "image": {"width": width, "height": height},
        "corners": {"top_left": corner(min_x,min_y), "bottom_right":corner(max_x+1,max_y+1)},
        "modf": null
    });
    assets::write_atomic(&meta_path, overwrite, cancel, |file| {
        serde_json::to_writer_pretty(file, &metadata).map_err(io::Error::other)
    })?;
    Ok((count, missing))
}
impl SourceView {
    pub(super) fn load_more_minimaps(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let Some((map, _)) = asset.map.as_ref() else {
            return;
        };
        let Some(build) = self.active_build.clone() else {
            return;
        };
        let previous = asset.minimap.clone();
        if previous.as_ref().is_some_and(|p| p.next >= map.tiles.len()) {
            return;
        }
        let id = asset.id;
        let tiles = map.tiles.clone();
        let name = asset.display_name.clone();
        let list = self.listfile.clone();
        let locale = self.locale;
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    load_batch(
                        &tiles,
                        name.as_deref(),
                        previous.as_deref(),
                        &token,
                        |id| build.read_file(id, locale, &token),
                        |path| build.resolve_name(path, list.as_deref()),
                    )
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(preview) => {
                        if let Some(asset) = view.inspected.as_mut().filter(|asset| asset.id == id)
                            && let Some(old) = asset.minimap.replace(Arc::new(preview))
                        {
                            view.retired_images.push(old.image.clone());
                        }
                    }
                    Err(error) => view.error = Some(error.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn export_minimap_tiles(&mut self, dir: Option<PathBuf>, cx: &mut Context<Self>) {
        self.export_minimaps(dir, false, cx);
    }
    pub(super) fn export_stitched_minimap(&mut self, dir: Option<PathBuf>, cx: &mut Context<Self>) {
        self.export_minimaps(dir, true, cx);
    }
    fn export_minimaps(&mut self, dir: Option<PathBuf>, stitched: bool, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let Some((map, _)) = asset.map.as_ref() else {
            return;
        };
        let tiles: Vec<_> = map
            .tiles
            .iter()
            .copied()
            .filter(|t| self.map_selected.contains(&t.root_adt))
            .collect();
        if tiles.is_empty() {
            return;
        }
        let Some(build) = self.active_build.clone() else {
            return;
        };
        let entry = self
            .map_entries
            .as_ref()
            .and_then(|entries| entries.get(&asset.id));
        let name = entry
            .map(|e| e.path.clone())
            .or_else(|| asset.display_name.clone());
        let directory = name
            .as_deref()
            .and_then(|n| n.rsplit_once('/'))
            .and_then(|(p, _)| p.rsplit_once('/'))
            .map(|(_, d)| d)
            .filter(|d| {
                !d.is_empty()
                    && d.len() <= 128
                    && d.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            })
            .map(str::to_owned)
            .unwrap_or_else(|| format!("file_{}", asset.id));
        let map_id = entry.and_then(|e| e.map_id);
        let label = entry
            .and_then(|e| {
                map_id
                    .and_then(|id| e.label.strip_prefix(&format!("[{id}] ")))
                    .and_then(|s| s.strip_suffix(&format!(" ({directory})")))
            })
            .unwrap_or(&directory)
            .to_owned();
        let map = MapIdentity {
            map_id,
            directory,
            label,
            source: name,
        };
        let list = self.listfile.clone();
        let locale = self.locale;
        let overwrite = self.overwrite;
        let dir = dir.or_else(|| self.prefs.configured_export_directory());
        let receiver = dir.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(self.t("Select minimap export directory").into()),
            })
        });
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        self.export_status = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(r) => match r.await {
                    Ok(Ok(paths)) => Ok(paths.and_then(|p| p.into_iter().next())),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(e) => Err(e.to_string()),
                },
                None => Ok(dir),
            };
            let result = match picked {
                Ok(Some(dir)) => cx
                    .background_spawn(async move {
                        if stitched {
                            export_stitched(
                                &dir,
                                &tiles,
                                &map,
                                overwrite,
                                &token,
                                |id| build.read_file(id, locale, &token),
                                |path| build.resolve_name(path, list.as_deref()),
                            )
                        } else {
                            export_tiles(
                                &dir,
                                &tiles,
                                map.source.as_deref(),
                                overwrite,
                                &token,
                                |id| build.read_file(id, locale, &token),
                                |path| build.resolve_name(path, list.as_deref()),
                            )
                        }
                    })
                    .await
                    .map(Some)
                    .map_err(|e| e.to_string()),
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(Some((count, missing))) => {
                        view.export_status = Some(crate::i18n::Notice::new(
                            if stitched {
                                "Exported map PNG ({0} tiles) | Missing {1}"
                            } else {
                                "Exported {0} minimaps | Failed {1}"
                            },
                            &[&count, &missing],
                        ))
                    }
                    Ok(None) => {}
                    Err(e) => view.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        }));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stitched_minimap_preserves_holes_and_coordinates() {
        let tile = |x, y, id| Tile {
            x,
            y,
            flags: 1,
            root_adt: id,
            obj0_adt: 0,
            obj1_adt: 0,
            tex0_adt: 0,
            lod_adt: 0,
            map_texture: 0,
            map_texture_normal: 0,
            minimap_texture: id,
        };
        let tiles = [tile(2, 3, 1), tile(2, 5, 2), tile(3, 5, 3)];
        let map = MapIdentity {
            map_id: Some(100),
            directory: "Test".into(),
            label: "Test Map".into(),
            source: None,
        };
        let read = |id| -> io::Result<Vec<u8>> {
            let color = match id {
                1 => [10, 20, 230, 255],
                2 => [200, 40, 5, 255],
                _ => return Err(io::Error::other("missing")),
            };
            let mut bytes = vec![0; 148];
            bytes[..4].copy_from_slice(b"BLP2");
            bytes[4] = 1;
            bytes[8..11].copy_from_slice(&[3, 8, 0]);
            for (pos, value) in [(12, 1u32), (16, 1), (20, 148), (84, 4)] {
                bytes[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
            }
            bytes.extend(color);
            Ok(bytes)
        };
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        assert_eq!(
            export_stitched(dir.path(), &tiles, &map, false, &cancel, read, |_| None).unwrap(),
            (2, 1)
        );
        let hash = format!("{:x}", md5::compute("194,322,323"));
        let stem = format!("Test_{}", &hash[..8]);
        let image = image::open(dir.path().join(format!("{stem}.png")))
            .unwrap()
            .into_rgba8();
        assert_eq!(image.dimensions(), (1536, 1024));
        assert_eq!(image.get_pixel(0, 0).0, [230, 20, 10, 255]);
        assert_eq!(image.get_pixel(600, 0).0, [0; 4]);
        assert_eq!(image.get_pixel(1024, 511).0, [5, 40, 200, 255]);
        assert_eq!(image.get_pixel(1024, 512).0, [0; 4]);
        let meta: serde_json::Value = serde_json::from_slice(
            &std::fs::read(dir.path().join(format!("{stem}.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(meta["map_id"], 100);
        assert_eq!(
            meta["tiles"],
            serde_json::json!({"min_x":3,"max_x":5,"min_y":2,"max_y":3,"wide":3,"high":2})
        );
        assert!((meta["corners"]["top_left"]["world_x"].as_f64().unwrap() - 16000.).abs() < 0.001);
        assert!(
            (meta["corners"]["bottom_right"]["world_y"].as_f64().unwrap() - 13866.666666666666)
                .abs()
                < 0.001
        );
        assert_eq!(
            export_stitched(dir.path(), &tiles, &map, false, &cancel, read, |_| None)
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        let cancelled_dir = tempfile::tempdir().unwrap();
        let cancelled = AtomicBool::new(true);
        assert_eq!(
            export_stitched(
                cancelled_dir.path(),
                &tiles,
                &map,
                false,
                &cancelled,
                read,
                |_| None
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::Interrupted
        );
        assert_eq!(std::fs::read_dir(cancelled_dir.path()).unwrap().count(), 0);
    }
    #[test]
    fn named_minimap_uses_original_transposed_xy() {
        let tile = Tile {
            x: 2,
            y: 3,
            flags: 1,
            root_adt: 42,
            obj0_adt: 0,
            obj1_adt: 0,
            tex0_adt: 0,
            lod_adt: 0,
            map_texture: 0,
            map_texture_normal: 0,
            minimap_texture: 0,
        };
        assert_eq!(
            named_path(Some("world/maps/Test/Test.wdt"), tile).as_deref(),
            Some("world/minimaps/Test/map03_02.blp")
        );
        assert!(named_path(Some("synthetic/asset.wdt"), tile).is_none());
        let preview = load_batch(
            &[tile],
            None,
            None,
            &AtomicBool::new(false),
            |_| unreachable!(),
            |_| unreachable!(),
        )
        .unwrap();
        assert_eq!((preview.loaded, preview.missing, preview.next), (0, 1, 1));
        assert!(!preview.has_tile(tile));
    }
}

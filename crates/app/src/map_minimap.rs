//! Bounded original minimap loading: MAID IDs first, original named path fallback.
use crate::{SourceView, assets};
use gpui::{AppContext, Context, PathPromptOptions, RenderImage};
use image::{
    Frame, RgbaImage,
    imageops::{FilterType, replace, resize},
};
use std::{
    io,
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
        let name = asset.display_name.clone();
        let list = self.listfile.clone();
        let locale = self.locale;
        let overwrite = self.overwrite;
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
                        export_tiles(
                            &dir,
                            &tiles,
                            name.as_deref(),
                            overwrite,
                            &token,
                            |id| build.read_file(id, locale, &token),
                            |path| build.resolve_name(path, list.as_deref()),
                        )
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
                            "Exported {0} minimaps | Failed {1}",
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

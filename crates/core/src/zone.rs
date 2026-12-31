//! Zone catalog, phased map art and bounded tile compositing.
use crate::{blp::Blp, catalog::Table};
use image::{RgbaImage, imageops::overlay};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Debug)]
pub struct Phase {
    pub id: u32,
    pub arts: Vec<u32>,
}
#[derive(Clone, Debug)]
pub struct Zone {
    pub id: u32,
    pub ui_map: u32,
    pub label: String,
    pub name: String,
    pub internal_name: String,
    pub expansion: u32,
    pub phases: Vec<Phase>,
}
fn num(row: &[String], i: usize) -> Option<u32> {
    row.get(i)?.parse().ok()
}
fn check(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Zone map cancelled",
        ))
    } else {
        Ok(())
    }
}

/// Match original AreaTable, Map and UiMapAssignment, then the available phases.
pub fn load_catalog(
    mut read: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Vec<Zone>> {
    let maps = read("Map", &["ExpansionID"]).unwrap_or_default();
    let assignments = read("UiMapAssignment", &["AreaID", "UiMapID"])?;
    let areas = read("AreaTable", &["AreaName_lang", "ZoneName", "ContinentID"])?;
    let links = match read("UiMapXMapArt", &["UiMapID", "UiMapArtID", "PhaseID"]) {
        Err(e) if e.to_string().contains("missing column PhaseID") => {
            read("UiMapXMapArt", &["UiMapID", "UiMapArtID"])?
        }
        result => result?,
    };
    let mut by_area = BTreeMap::new();
    for row in assignments.values() {
        if let (Some(area), Some(ui)) = (num(row, 0), num(row, 1))
            && ui != 0
        {
            by_area.entry(area).or_insert(ui);
        }
    }
    let mut phase_links: BTreeMap<u32, BTreeMap<u32, BTreeSet<u32>>> = BTreeMap::new();
    for row in links.values() {
        if let (Some(ui), Some(art)) = (num(row, 0), num(row, 1))
            && art != 0
        {
            phase_links
                .entry(ui)
                .or_default()
                .entry(num(row, 2).unwrap_or(0))
                .or_default()
                .insert(art);
        }
    }
    let mut zones = Vec::new();
    for (id, row) in areas {
        let Some(&ui_map) = by_area.get(&id) else {
            continue;
        };
        let name = row.first().map_or("", String::as_str);
        let area = row.get(1).map_or("", String::as_str);
        let expansion = num(&row, 2)
            .and_then(|id| maps.get(&id))
            .and_then(|row| num(row, 0))
            .unwrap_or(0);
        let phases = phase_links
            .get(&ui_map)
            .into_iter()
            .flat_map(|p| p.iter())
            .map(|(&id, arts)| Phase {
                id,
                arts: arts.iter().copied().collect(),
            })
            .collect();
        zones.push(Zone {
            id,
            ui_map,
            label: format!("[{id}] {name} ({area})"),
            name: name.to_owned(),
            internal_name: area.to_owned(),
            expansion,
            phases,
        });
    }
    zones.sort_by_cached_key(|z| z.label.to_lowercase());
    Ok(zones)
}
#[derive(Clone, Copy)]
struct Style {
    width: u32,
    height: u32,
    tile_width: u32,
    tile_height: u32,
}
#[derive(Clone, Copy)]
pub struct ArtTile {
    pub file: u32,
    pub x: i64,
    pub y: i64,
    layer: u32,
    row: u32,
    col: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub base: bool,
    pub overlays: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            base: true,
            overlays: true,
        }
    }
}
pub struct Plan {
    pub width: u32,
    pub height: u32,
    pub tiles: Vec<ArtTile>,
    pub overlay_unavailable: bool,
    empty_allowed: bool,
}
const MAX_CANVAS_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_DECODED_PIXELS: u64 = 64 * 1024 * 1024;

/// Match UiMapArt styles and relationship-projected tile records for one phase.
pub fn load_plan(
    ui_map: u32,
    phase: &Phase,
    options: Options,
    mut read: impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Plan> {
    if !read("UiMap", &[])?.contains_key(&ui_map) {
        return Err(io::Error::other("UiMap entry not found"));
    }
    let arts = read("UiMapArt", &["UiMapArtStyleID"])?;
    let layers = read(
        "UiMapArtStyleLayer",
        &[
            "UiMapArtStyleID",
            "LayerIndex",
            "LayerWidth",
            "LayerHeight",
            "TileWidth",
            "TileHeight",
        ],
    )?;
    let tiles = if options.base {
        match read(
            "UiMapArtTile",
            &[
                "UiMapArtID",
                "LayerIndex",
                "RowIndex",
                "ColIndex",
                "FileDataID",
                "OffsetX",
                "OffsetY",
            ],
        ) {
            Err(e) if e.to_string().contains("missing column Offset") => read(
                "UiMapArtTile",
                &[
                    "UiMapArtID",
                    "LayerIndex",
                    "RowIndex",
                    "ColIndex",
                    "FileDataID",
                ],
            )?,
            result => result?,
        }
    } else {
        Table::new()
    };
    let styles: BTreeMap<_, _> = layers
        .values()
        .filter_map(|row| {
            let (style, layer, width, height, tile_width, tile_height) = (
                num(row, 0)?,
                num(row, 1)?,
                num(row, 2)?,
                num(row, 3)?,
                num(row, 4)?,
                num(row, 5)?,
            );
            (width > 0
                && height > 0
                && tile_width > 0
                && tile_height > 0
                && u64::from(width) * u64::from(height) <= MAX_CANVAS_PIXELS)
                .then_some((
                    (style, layer),
                    Style {
                        width,
                        height,
                        tile_width,
                        tile_height,
                    },
                ))
        })
        .collect();
    let art_styles: BTreeMap<u32, u32> = phase
        .arts
        .iter()
        .filter_map(|&id| {
            arts.get(&id)
                .and_then(|row| num(row, 0))
                .map(|style| (id, style))
        })
        .collect();
    let mut width = 0;
    let mut height = 0;
    for style in art_styles.values().filter_map(|id| styles.get(&(*id, 0))) {
        width = width.max(style.width);
        height = height.max(style.height);
    }
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_CANVAS_PIXELS {
        return Err(io::Error::other(
            "Zone base map dimensions unavailable or exceed pixel budget",
        ));
    }
    let mut plan = Vec::new();
    for row in tiles.values() {
        let (Some(art), Some(layer), Some(r), Some(c), Some(file)) = (
            num(row, 0),
            num(row, 1),
            num(row, 2),
            num(row, 3),
            num(row, 4),
        ) else {
            continue;
        };
        let Some(&style_id) = art_styles.get(&art) else {
            continue;
        };
        let Some(style) = styles
            .get(&(style_id, layer))
            .or_else(|| styles.get(&(style_id, 0)))
        else {
            continue;
        };
        let offset = |i| {
            row.get(i)
                .and_then(|s: &String| s.parse::<i32>().ok())
                .map(i64::from)
                .unwrap_or(0)
        };
        let (Some(x), Some(y)) = (
            i64::from(c)
                .checked_mul(i64::from(style.tile_width))
                .and_then(|x| x.checked_add(offset(5))),
            i64::from(r)
                .checked_mul(i64::from(style.tile_height))
                .and_then(|y| y.checked_add(offset(6))),
        ) else {
            continue;
        };
        if file == 0
            || x >= i64::from(width)
            || y >= i64::from(height)
            || x < -i64::from(u32::MAX)
            || y < -i64::from(u32::MAX)
        {
            continue;
        }
        if plan.len() >= 1024 {
            return Err(io::Error::other("Zone art tile budget exceeded"));
        }
        plan.push(ArtTile {
            file,
            x,
            y,
            layer,
            row: r,
            col: c,
        });
    }
    plan.sort_by_key(|tile| (tile.layer, tile.row, tile.col, tile.file));
    let mut overlay_unavailable = false;
    if options.overlays {
        match overlay_tiles(&art_styles, &styles, width, height, &mut read)? {
            Some(tiles) => {
                if plan.len() + tiles.len() > 1024 {
                    return Err(io::Error::other("Zone art tile budget exceeded"));
                }
                plan.extend(tiles);
            }
            None => overlay_unavailable = true,
        }
    }
    if plan.is_empty() && options.base {
        return Err(io::Error::other("No zone map art tiles available"));
    }
    Ok(Plan {
        width,
        height,
        tiles: plan,
        overlay_unavailable,
        empty_allowed: !options.base,
    })
}
fn overlay_tiles(
    art_styles: &BTreeMap<u32, u32>,
    styles: &BTreeMap<(u32, u32), Style>,
    width: u32,
    height: u32,
    read: &mut impl FnMut(&str, &[&str]) -> io::Result<Table>,
) -> io::Result<Option<Vec<ArtTile>>> {
    let overlays = match read("WorldMapOverlay", &["UiMapArtID", "OffsetX", "OffsetY"]) {
        Ok(rows) => rows,
        Err(e) if e.kind() == io::ErrorKind::Interrupted => return Err(e),
        Err(_) => return Ok(None),
    };
    let rows = match read(
        "WorldMapOverlayTile",
        &["WorldMapOverlayID", "RowIndex", "ColIndex", "FileDataID"],
    ) {
        Ok(rows) => rows,
        Err(e) if e.kind() == io::ErrorKind::Interrupted => return Err(e),
        Err(_) => return Ok(None),
    };
    let mut plan = Vec::new();
    for tile in rows.values() {
        let (Some(overlay_id), Some(row), Some(col), Some(file)) =
            (num(tile, 0), num(tile, 1), num(tile, 2), num(tile, 3))
        else {
            continue;
        };
        let Some(o) = overlays.get(&overlay_id) else {
            continue;
        };
        let Some(&style_id) = num(o, 0).and_then(|art| art_styles.get(&art)) else {
            continue;
        };
        let Some(style) = styles.get(&(style_id, 0)) else {
            continue;
        };
        let offset = |i| {
            o.get(i)
                .and_then(|s: &String| s.parse::<i32>().ok())
                .map(i64::from)
                .unwrap_or(0)
        };
        let (Some(x), Some(y)) = (
            i64::from(col)
                .checked_mul(i64::from(style.tile_width))
                .and_then(|x| x.checked_add(offset(1))),
            i64::from(row)
                .checked_mul(i64::from(style.tile_height))
                .and_then(|y| y.checked_add(offset(2))),
        ) else {
            continue;
        };
        if file == 0
            || x >= i64::from(width)
            || y >= i64::from(height)
            || x < -i64::from(u32::MAX)
            || y < -i64::from(u32::MAX)
        {
            continue;
        }
        if plan.len() >= 1024 {
            return Err(io::Error::other("Zone overlay tile budget exceeded"));
        }
        plan.push(ArtTile {
            file,
            x,
            y,
            layer: overlay_id,
            row,
            col,
        });
    }
    plan.sort_by_key(|tile| (tile.layer, tile.row, tile.col, tile.file));
    Ok(Some(plan))
}
pub struct RenderedZone {
    pub image: RgbaImage,
    pub loaded: usize,
    pub missing: usize,
}
pub fn render(
    plan: &Plan,
    cancel: &AtomicBool,
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> io::Result<RenderedZone> {
    if plan.width == 0
        || plan.height == 0
        || u64::from(plan.width) * u64::from(plan.height) > MAX_CANVAS_PIXELS
        || plan.tiles.len() > 1024
    {
        return Err(io::Error::other("Zone pixel or tile budget exceeded"));
    }
    let mut image = RgbaImage::new(plan.width, plan.height);
    let mut loaded = 0;
    let mut missing = 0;
    let mut decoded_pixels = 0u64;
    for tile in &plan.tiles {
        check(cancel)?;
        let result = read(tile.file).and_then(|bytes| {
            let blp = Blp::parse(&bytes)?;
            let pixels = u64::from(blp.width) * u64::from(blp.height);
            decoded_pixels = decoded_pixels.saturating_add(pixels);
            if decoded_pixels > MAX_DECODED_PIXELS {
                return Err(io::Error::other("Zone decoded pixel budget exceeded"));
            }
            blp.decode(0, 15)
        });
        match result {
            Ok(bitmap)
                if tile.x < i64::from(plan.width)
                    && tile.y < i64::from(plan.height)
                    && tile.x + i64::from(bitmap.width()) > 0
                    && tile.y + i64::from(bitmap.height()) > 0 =>
            {
                overlay(&mut image, &bitmap, tile.x, tile.y);
                loaded += 1;
            }
            _ => missing += 1,
        }
    }
    check(cancel)?;
    if loaded == 0 && !(plan.empty_allowed && plan.tiles.is_empty()) {
        return Err(io::Error::other("No zone map art tiles could be rendered"));
    }
    Ok(RenderedZone {
        image,
        loaded,
        missing,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phases_resolve_map_art_and_compose_exact_rgba() {
        fn table(rows: &[(u32, &[&str])]) -> Table {
            rows.iter()
                .map(|(id, row)| (*id, row.iter().map(|s| s.to_string()).collect()))
                .collect()
        }
        let sources = BTreeMap::from([
            ("Map", table(&[(1, &["0"])])),
            ("UiMapAssignment", table(&[(1, &["100", "200"])])),
            (
                "AreaTable",
                table(&[
                    (100, &["Valley", "Test", "1"]),
                    (101, &["Missing", "Other", "1"]),
                ]),
            ),
            (
                "UiMapXMapArt",
                table(&[(1, &["200", "300", "0"]), (2, &["200", "301", "7"])]),
            ),
            ("UiMap", table(&[(200, &[])])),
            ("UiMapArt", table(&[(300, &["400"]), (301, &["400"])])),
            (
                "WorldMapOverlay",
                table(&[(500, &["300", "1", "0"]), (501, &["301", "0", "0"])]),
            ),
            (
                "WorldMapOverlayTile",
                table(&[(1, &["500", "0", "0", "44"]), (2, &["501", "0", "0", "44"])]),
            ),
            (
                "UiMapArtStyleLayer",
                table(&[(1, &["400", "0", "2", "1", "1", "1"])]),
            ),
            (
                "UiMapArtTile",
                table(&[
                    (1, &["300", "0", "0", "0", "42", "0", "0"]),
                    (2, &["300", "0", "0", "1", "43", "0", "0"]),
                    (3, &["301", "0", "0", "0", "43", "0", "0"]),
                    (4, &["301", "0", "0", "1", "42", "0", "0"]),
                ]),
            ),
        ]);
        let mut read = |name: &str, _: &[&str]| Ok(sources[name].clone());
        let zones = load_catalog(&mut read).unwrap();
        assert_eq!(zones.len(), 1);
        assert_eq!(
            zones[0].phases.iter().map(|p| p.id).collect::<Vec<_>>(),
            [0, 7]
        );
        let read_blp = |id| {
            let mut b = vec![0; 152];
            b[0..4].copy_from_slice(b"BLP2");
            for (i, x) in [(4, 1u32), (12, 1), (16, 1), (20, 148), (84, 4)] {
                b[i..i + 4].copy_from_slice(&x.to_le_bytes());
            }
            b[8] = 3;
            b[9] = 8;
            b[148..152].copy_from_slice(if id == 42 {
                &[10, 20, 230, 255]
            } else if id == 43 {
                &[230, 20, 10, 255]
            } else {
                &[0, 255, 0, 128]
            });
            Ok(b)
        };
        let a = render(
            &load_plan(
                200,
                &zones[0].phases[0],
                Options {
                    base: true,
                    overlays: false,
                },
                &mut read,
            )
            .unwrap(),
            &AtomicBool::new(false),
            read_blp,
        )
        .unwrap();
        let b = render(
            &load_plan(
                200,
                &zones[0].phases[1],
                Options {
                    base: true,
                    overlays: false,
                },
                &mut read,
            )
            .unwrap(),
            &AtomicBool::new(false),
            read_blp,
        )
        .unwrap();
        assert_eq!(a.image.as_raw(), &[230, 20, 10, 255, 10, 20, 230, 255]);
        assert_eq!(b.image.as_raw(), &[10, 20, 230, 255, 230, 20, 10, 255]);
        let both = render(
            &load_plan(200, &zones[0].phases[0], Options::default(), &mut read).unwrap(),
            &AtomicBool::new(false),
            read_blp,
        )
        .unwrap();
        assert_eq!(both.loaded, 3);
        assert_eq!(both.image.get_pixel(0, 0).0, [230, 20, 10, 255]);
        let mixed = both.image.get_pixel(1, 0).0;
        assert!(
            mixed[0] <= 5
                && (136..=139).contains(&mixed[1])
                && (113..=116).contains(&mixed[2])
                && mixed[3] >= 254,
            "blended pixel {:?}",
            mixed
        );
        let overlays = render(
            &load_plan(
                200,
                &zones[0].phases[0],
                Options {
                    base: false,
                    overlays: true,
                },
                &mut read,
            )
            .unwrap(),
            &AtomicBool::new(false),
            read_blp,
        )
        .unwrap();
        assert_eq!(overlays.image.as_raw(), &[0, 0, 0, 0, 0, 255, 0, 128]);
        let hidden = render(
            &load_plan(
                200,
                &zones[0].phases[0],
                Options {
                    base: false,
                    overlays: false,
                },
                &mut read,
            )
            .unwrap(),
            &AtomicBool::new(false),
            read_blp,
        )
        .unwrap();
        assert!(hidden.image.pixels().all(|p| p.0 == [0, 0, 0, 0]));
    }
}

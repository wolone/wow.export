//! Original WMO minimap layout: DB2 blocks anchored against MOGI group bounds.
use super::{chunks, float, get, invalid, u32_at};
use crate::{blp::Blp, catalog::Table};
use image::{RgbaImage, imageops::overlay};
use std::io;

const BLOCK: i64 = 256;
pub struct Root {
    pub id: u32,
    groups: Vec<([f64; 3], [f64; 3])>,
}
impl Root {
    pub fn parse(bytes: &[u8]) -> io::Result<Option<Self>> {
        let parts = chunks(bytes)?;
        let (Some(header), Some(groups)) = (get(&parts, b"DHOM"), get(&parts, b"IGOM")) else {
            return Ok(None);
        };
        if header.len() < 64 {
            return Err(invalid("invalid WMO minimap root"));
        }
        let id = u32_at(header, 32);
        let (records, tail) = groups.as_chunks::<32>();
        if !tail.is_empty() || records.len() > 4096 || records.len() != u32_at(header, 4) as usize {
            return Err(invalid("invalid WMO minimap groups"));
        }
        if id == 0 || records.is_empty() {
            return Ok(None);
        }
        let mut groups = Vec::with_capacity(records.len());
        for row in records {
            let coords = |at| {
                Ok::<_, io::Error>([
                    f64::from(float(row, at)?),
                    f64::from(float(row, at + 4)?),
                    f64::from(float(row, at + 8)?),
                ])
            };
            let a = coords(4)?;
            let b = coords(16)?;
            groups.push((
                std::array::from_fn(|i| a[i].min(b[i])),
                std::array::from_fn(|i| a[i].max(b[i])),
            ));
        }
        Ok(Some(Self { id, groups }))
    }
    pub fn layout(&self, table: &Table) -> io::Result<Option<Layout>> {
        let mut positions = Vec::new();
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for row in table.values() {
            let Some(id) = row.first().and_then(|v| v.parse::<u32>().ok()) else {
                continue;
            };
            if id != self.id {
                continue;
            }
            let Some(group) = row
                .get(1)
                .and_then(|v| v.parse::<usize>().ok())
                .and_then(|i| self.groups.get(i))
            else {
                continue;
            };
            let Some(x) = row.get(2).and_then(|v| v.parse::<i32>().ok()) else {
                continue;
            };
            let Some(y) = row.get(3).and_then(|v| v.parse::<i32>().ok()) else {
                continue;
            };
            let Some(file) = row
                .get(4)
                .and_then(|v| v.parse::<u32>().ok())
                .filter(|&id| id != 0)
            else {
                continue;
            };
            if positions.len() >= 16_384 {
                return Err(invalid("WMO minimap block budget exceeded"));
            }
            let a = group.0;
            let b = group.1;
            let px = a[0] * 2. + f64::from(x) * 256.;
            let py = a[1] * 2. + f64::from(y) * 256.;
            min[0] = min[0].min(px);
            min[1] = min[1].min(py);
            min[2] = min[2].min(a[2]);
            max[0] = max[0].max(px + 256.);
            max[1] = max[1].max(py + 256.);
            max[2] = max[2].max(b[2]);
            positions.push((px, py, a[2], file));
        }
        if positions.is_empty() {
            return Ok(None);
        }
        let width = (max[0] - min[0]).ceil() as u32;
        let height = (max[1] - min[1]).ceil() as u32;
        if width == 0
            || height == 0
            || width > 8192
            || height > 8192
            || u64::from(width) * u64::from(height) > 64 * 1024 * 1024
        {
            return Err(invalid("WMO minimap canvas budget exceeded"));
        }
        positions.sort_by(|a, b| a.2.total_cmp(&b.2));
        let tiles = positions
            .into_iter()
            .map(|(x, y, _, file)| Tile {
                x: (x - min[0]).round() as i64,
                y: (max[1] - 256. - y).round() as i64,
                file,
            })
            .collect();
        Ok(Some(Layout {
            id: self.id,
            width,
            height,
            min,
            max,
            tiles,
        }))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub x: i64,
    pub y: i64,
    pub file: u32,
}
pub struct Layout {
    pub id: u32,
    pub width: u32,
    pub height: u32,
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub tiles: Vec<Tile>,
}
impl Layout {
    /// True-size cropped textures are bottom-left anchored within 256 px
    /// blocks. Lower group floors compose before higher ones.
    pub fn compose(
        &self,
        mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
    ) -> io::Result<(RgbaImage, usize)> {
        let mut image = RgbaImage::new(self.width, self.height);
        let mut loaded = 0;
        for tile in &self.tiles {
            let bytes = match read(tile.file) {
                Ok(b) => b,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => return Err(e),
                Err(_) => continue,
            };
            let Ok(blp) = Blp::parse(&bytes) else {
                continue;
            };
            if blp.width > BLOCK as u32 || blp.height > BLOCK as u32 {
                continue;
            }
            let Ok(block) = blp.decode(0, 15) else {
                continue;
            };
            overlay(
                &mut image,
                &block,
                tile.x,
                tile.y + BLOCK - i64::from(block.height()),
            );
            loaded += 1;
        }
        Ok((image, loaded))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    #[test]
    fn layout_inverts_y_bottom_anchors_crops_and_draws_upper_floor_last() {
        let root = Root {
            id: 77,
            groups: vec![
                ([-10., -20., 5.], [0., 0., 6.]),
                ([-10., -20., 7.], [0., 0., 8.]),
            ],
        };
        let rows = Table::from([
            (
                1,
                vec!["77", "1", "0", "0", "49"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
            ),
            (
                2,
                vec!["77", "0", "0", "0", "48"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
            ),
            (
                3,
                vec!["77", "0", "1", "1", "50"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
            ),
        ]);
        let layout = root.layout(&rows).unwrap().unwrap();
        assert_eq!((layout.width, layout.height), (512, 512));
        assert_eq!(layout.min, [-20., -40., 5.]);
        assert_eq!(layout.max, [492., 472., 8.]);
        assert_eq!(
            layout.tiles[0],
            Tile {
                x: 0,
                y: 256,
                file: 48
            }
        );
        assert_eq!(
            layout.tiles[1],
            Tile {
                x: 256,
                y: 0,
                file: 50
            }
        );
        assert_eq!(
            layout.tiles[2],
            Tile {
                x: 0,
                y: 256,
                file: 49
            }
        );
        let (image, loaded) = layout
            .compose(|id| match id {
                48 => crate::character_skin::generated_blp(&RgbaImage::from_pixel(
                    1,
                    1,
                    Rgba([10, 20, 30, 255]),
                )),
                49 => crate::character_skin::generated_blp(&RgbaImage::from_pixel(
                    1,
                    1,
                    Rgba([80, 90, 100, 255]),
                )),
                _ => Err(io::Error::other("missing block")),
            })
            .unwrap();
        assert_eq!(loaded, 2);
        assert_eq!(image.get_pixel(0, 511).0, [80, 90, 100, 255]);
        assert_eq!(image.get_pixel(0, 256).0, [0, 0, 0, 0]);
        assert_eq!(image.get_pixel(256, 255).0, [0, 0, 0, 0]);
    }
}

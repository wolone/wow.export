//! Modern WDT tile catalog and ADT terrain geometry/heightfields.
use crate::model::{
    Mesh, Primitive, Vertex, chunks, float, get, invalid, required, u16_at, u32_at,
};
use image::{ImageEncoder, codecs::png::PngEncoder};
use std::io::{self, Write};

pub const MAP_SIDE: usize = 64;
pub const TILE_SIZE: f32 = (51200.0 / 3.0) / 32.0;
const CHUNK_SIDE: usize = 16;

const UNIT: f32 = TILE_SIZE / 16.0 / 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub x: u8,
    pub y: u8,
    pub flags: u32,
    pub root_adt: u32,
    pub obj0_adt: u32,
    pub obj1_adt: u32,
    pub tex0_adt: u32,
    pub lod_adt: u32,
    pub map_texture: u32,
    pub map_texture_normal: u32,
    pub minimap_texture: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GlobalWmo {
    pub file_id: u32,
    pub name: Option<String>,
    pub unique_id: u32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub upper_extents: [f32; 3],
    pub lower_extents: [f32; 3],
    pub doodad_set: u16,
    pub name_set: u16,
    pub flags: u16,
    pub scale: u16,
}

pub struct Wdt {
    pub flags: u32,
    pub tiles: Vec<Tile>,
    pub global_wmo: Option<GlobalWmo>,
    pub auxiliary: [u32; 7],
}

impl Wdt {
    pub fn parse(bytes: &[u8]) -> io::Result<Self> {
        let chunks = chunks(bytes)?;
        version(&chunks)?;
        let header = required(&chunks, b"DHPM")?;
        let global_wmo = if let Some(row) = get(&chunks, b"FDOM") {
            if row.len() != 64 {
                return Err(invalid("invalid WDT global WMO placement"));
            }
            let name = get(&chunks, b"OMWM")
                .and_then(|bytes| bytes.split(|&b| b == 0).next())
                .filter(|s| !s.is_empty())
                .map(|s| std::str::from_utf8(s).map(str::to_owned))
                .transpose()
                .map_err(io::Error::other)?;
            Some(GlobalWmo {
                file_id: u32_at(row, 0),
                name,
                unique_id: u32_at(row, 4),
                position: [float(row, 8)?, float(row, 12)?, float(row, 16)?],
                rotation: [float(row, 20)?, float(row, 24)?, float(row, 28)?],
                upper_extents: [float(row, 32)?, float(row, 36)?, float(row, 40)?],
                lower_extents: [float(row, 44)?, float(row, 48)?, float(row, 52)?],
                flags: u16_at(row, 56),
                doodad_set: u16_at(row, 58),
                name_set: u16_at(row, 60),
                scale: u16_at(row, 62),
            })
        } else {
            None
        };
        let (main, tail) = get(&chunks, b"NIAM").unwrap_or(&[]).as_chunks::<8>();
        if header.len() < 32
            || !tail.is_empty()
            || (main.len() != MAP_SIDE * MAP_SIDE && !(main.is_empty() && global_wmo.is_some()))
        {
            return Err(invalid("invalid WDT tile header"));
        }
        let ids = match get(&chunks, b"DIAM") {
            Some(bytes) => {
                let (ids, tail) = bytes.as_chunks::<32>();
                if !tail.is_empty() || ids.len() != main.len() {
                    return Err(invalid("invalid WDT MAID table"));
                }
                Some(ids)
            }
            None => None,
        };
        let mut tiles = Vec::new();
        for (index, entry) in main.iter().enumerate() {
            let flags = u32_at(entry, 0);
            if flags & 1 == 0 {
                continue;
            }
            let fields = ids.map_or([0; 32], |ids| ids[index]);
            tiles.push(Tile {
                x: (index / MAP_SIDE) as u8,
                y: (index % MAP_SIDE) as u8,
                flags,
                root_adt: u32_at(&fields, 0),
                obj0_adt: u32_at(&fields, 4),
                obj1_adt: u32_at(&fields, 8),
                tex0_adt: u32_at(&fields, 12),
                lod_adt: u32_at(&fields, 16),
                map_texture: u32_at(&fields, 20),
                map_texture_normal: u32_at(&fields, 24),
                minimap_texture: u32_at(&fields, 28),
            });
        }
        Ok(Self {
            flags: u32_at(header, 0),
            tiles,
            global_wmo,
            auxiliary: std::array::from_fn(|i| u32_at(header, 4 + i * 4)),
        })
    }
}

struct TerrainChunk {
    x: usize,
    y: usize,
    base: [f32; 3],
    heights: [f32; 145],
    normals: [[f32; 3]; 145],
    holes: [u8; 8],
    flags: u32,
    vertex_shading: Option<Vec<i32>>,
}

impl TerrainChunk {
    fn parse(data: &[u8]) -> io::Result<Self> {
        if data.len() < 128 {
            return Err(invalid("truncated ADT MCNK header"));
        }
        let x = u32_at(data, 4) as usize;
        let y = u32_at(data, 8) as usize;
        if x >= CHUNK_SIDE || y >= CHUNK_SIDE {
            return Err(invalid("ADT chunk coordinates out of range"));
        }
        let base = [float(data, 104)?, float(data, 108)?, float(data, 112)?];
        let sub = chunks(&data[128..])?;
        let (heights, tail) = required(&sub, b"TVCM")?.as_chunks::<4>();
        let normals = required(&sub, b"RNCM")?;
        if !tail.is_empty() || heights.len() != 145 || !matches!(normals.len(), 435 | 448) {
            return Err(invalid("invalid ADT vertex/normal count"));
        }
        let mut height_values = [0.; 145];
        let mut normal_values = [[0.; 3]; 145];
        for (i, h) in heights.iter().enumerate() {
            let value = f32::from_le_bytes(*h) + base[2];
            if !value.is_finite() {
                return Err(invalid("non-finite terrain height"));
            }
            height_values[i] = value;
            let n = &normals[3 * i..3 * i + 3];
            normal_values[i] = [
                f32::from(n[0] as i8) / 127.,
                f32::from(n[2] as i8) / 127.,
                f32::from(n[1] as i8) / 127.,
            ];
        }
        let holes = if u32_at(data, 0) & 0x10000 != 0 {
            data[20..28].try_into().unwrap()
        } else {
            let low = u16_at(data, 60);
            std::array::from_fn(|row| {
                let mut bits = 0;
                for col in 0..8 {
                    if low & (1 << (col / 2 + (row / 2) * 4)) != 0 {
                        bits |= 1 << col;
                    }
                }
                bits
            })
        };
        let vertex_shading = if let Some(bytes) = get(&sub, b"VCCM") {
            let (colors, tail) = bytes.as_chunks::<4>();
            if !tail.is_empty() || colors.len() != 145 {
                return Err(invalid("invalid ADT vertex shading"));
            }
            Some(colors.iter().map(|v| i32::from_be_bytes(*v)).collect())
        } else {
            None
        };
        Ok(Self {
            x,
            y,
            base,
            heights: height_values,
            normals: normal_values,
            holes,
            flags: u32_at(data, 0),
            vertex_shading,
        })
    }

    fn vertex_index(row: usize, col: usize) -> usize {
        row / 2 * 17 + if row.is_multiple_of(2) { col } else { 9 + col }
    }

    fn interpolation(x: f32, y: f32) -> ([usize; 3], [f32; 3]) {
        let col = (x.floor() as usize).min(7);
        let row = (y.floor() as usize).min(7);
        let (fx, fy) = (x - col as f32, y - row as f32);
        let i = row * 17 + col;
        let tl = (0., 0., i);
        let tr = (1., 0., i + 1);
        let bl = (0., 1., i + 17);
        let br = (1., 1., i + 18);
        let (dx, dy) = (fx - 0.5, fy - 0.5);
        let (a, b) = if dy <= -dx.abs() {
            (tl, tr)
        } else if dx >= dy.abs() {
            (tr, br)
        } else if dy >= dx.abs() {
            (br, bl)
        } else {
            (bl, tl)
        };
        let (ax, ay, ai) = a;
        let (bx, by, bi) = b;
        let determinant = (ay - by) * (0.5 - bx) + (bx - ax) * (0.5 - by);
        let w = ((ay - by) * (fx - bx) + (bx - ax) * (fy - by)) / determinant;
        let u = ((by - 0.5) * (fx - bx) + (0.5 - bx) * (fy - by)) / determinant;
        ([i + 9, ai, bi], [w, u, 1. - w - u])
    }
    fn sample(&self, x: f32, y: f32) -> f32 {
        let (indices, weights) = Self::interpolation(x, y);
        indices
            .into_iter()
            .zip(weights)
            .map(|(i, w)| self.heights[i] * w)
            .sum()
    }
}

pub struct Terrain {
    chunks: Vec<Option<TerrainChunk>>,
}

impl Terrain {
    pub fn parse(bytes: &[u8]) -> io::Result<Self> {
        let entries = chunks(bytes)?;
        version(&entries)?;
        let mut chunks: Vec<_> = (0..256).map(|_| None).collect();
        for (_, data) in entries.iter().filter(|(name, _)| name == b"KNCM") {
            let chunk = TerrainChunk::parse(data)?;
            let index = chunk.x * CHUNK_SIDE + chunk.y;
            if chunks[index].replace(chunk).is_some() {
                return Err(invalid("duplicate ADT MCNK coordinates"));
            }
        }
        if chunks.iter().all(Option::is_none) {
            return Err(invalid("ADT contains no terrain chunks"));
        }
        Ok(Self { chunks })
    }

    pub(crate) fn chunk_position(&self, index: usize) -> Option<[f32; 3]> {
        self.chunks.get(index)?.as_ref().map(|ch| ch.base)
    }

    pub fn chunk_count(&self) -> usize {
        self.chunks.iter().flatten().count()
    }

    /// Original renderer treats MCCV bytes as BGRA and interpolates shading
    /// over the same triangles as terrain heights. Absent colors are neutral.
    pub fn shade_at(&self, index: usize, u: f32, v: f32) -> [f32; 3] {
        let Some(colors) = self
            .chunks
            .get(index)
            .and_then(Option::as_ref)
            .and_then(|ch| ch.vertex_shading.as_ref())
        else {
            return [0.5; 3];
        };
        let (indices, weights) =
            TerrainChunk::interpolation(u.clamp(0., 1.) * 8., v.clamp(0., 1.) * 8.);
        let mut rgb = [0.; 3];
        for (i, w) in indices.into_iter().zip(weights) {
            let [b, g, r, _] = colors[i].to_be_bytes();
            for (c, sample) in [r, g, b].into_iter().enumerate() {
                rgb[c] += w * f32::from(sample) / 255.;
            }
        }
        rgb
    }
    pub fn chunk_alpha_info(&self, index: usize) -> Option<(bool, Option<&[i32]>)> {
        self.chunks.get(index)?.as_ref().map(|chunk| {
            (
                chunk.flags & (1 << 15) == 0,
                chunk.vertex_shading.as_deref(),
            )
        })
    }
    pub fn mesh(&self, include_holes: bool) -> io::Result<Mesh> {
        let mut vertices = Vec::new();
        let mut primitives = Vec::new();
        for chunk in self.chunks.iter().flatten() {
            let offset = vertices.len() as u32;
            for row in 0..17 {
                let short = row % 2 != 0;
                for col in 0..if short { 8 } else { 9 } {
                    let i = TerrainChunk::vertex_index(row, col);
                    let x = col as f32 + if short { 0.5 } else { 0. };
                    let y = row as f32 * 0.5;
                    vertices.push(Vertex {
                        position: [
                            chunk.base[1] - x * UNIT,
                            chunk.heights[i],
                            chunk.base[0] - y * UNIT,
                        ],
                        normal: chunk.normals[i],
                        uv: [
                            (chunk.y as f32 * 8. + x) / 128.,
                            (chunk.x as f32 * 8. + y) / 128.,
                        ],
                        uv2: [x / 8., y / 8.],
                        weights: [0; 4],
                        joints: [0; 4],
                    });
                }
            }
            let mut indices = Vec::new();
            for (y, &holes) in chunk.holes.iter().enumerate() {
                for x in 0..8 {
                    if include_holes && holes & (1 << x) != 0 {
                        continue;
                    }
                    let center = offset + (y * 17 + x + 9) as u32;
                    indices.extend([
                        center,
                        center - 9,
                        center + 8,
                        center,
                        center - 8,
                        center - 9,
                        center,
                        center + 9,
                        center - 8,
                        center,
                        center + 8,
                        center + 9,
                    ]);
                }
            }
            if !indices.is_empty() {
                primitives.push(Primitive {
                    name: format!("chunk_{}_{}", chunk.x, chunk.y),
                    indices,
                    materials: Vec::new(),
                });
            }
        }
        if primitives.is_empty() {
            return Err(invalid("terrain has no renderable triangles"));
        }
        Ok(Mesh {
            vertices,
            primitives,
            rig: Default::default(),
        })
    }

    pub fn height_range(&self) -> (f32, f32) {
        self.chunks
            .iter()
            .flatten()
            .flat_map(|chunk| chunk.heights)
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(min, max), h| {
                (min.min(h), max.max(h))
            })
    }

    /// Sample a shared tile heightfield in the same orientation as the terrain UV.
    pub fn height_at(&self, u: f32, v: f32) -> io::Result<f32> {
        if !u.is_finite()
            || !v.is_finite()
            || !(0.0..=1.0).contains(&u)
            || !(0.0..=1.0).contains(&v)
        {
            return Err(invalid("heightmap coordinate outside tile"));
        }
        let (x, y) = (u * 128., v * 128.);
        let (cx, cy) = (
            (y / 8.).floor().min(15.) as usize,
            (x / 8.).floor().min(15.) as usize,
        );
        let chunk = self.chunks[cx * 16 + cy]
            .as_ref()
            .ok_or_else(|| invalid("missing ADT heightmap chunk"))?;
        Ok(chunk.sample(x - cy as f32 * 8., y - cx as f32 * 8.))
    }

    pub fn write_heightmap(
        &self,
        resolution: u32,
        format: HeightFormat,
        range: (f32, f32),
        output: impl Write,
    ) -> io::Result<()> {
        self.write_heightmap_with_cancel(resolution, format, range, output, || false)
    }
    pub fn write_heightmap_with_cancel(
        &self,
        resolution: u32,
        format: HeightFormat,
        range: (f32, f32),
        output: impl Write,
        mut cancelled: impl FnMut() -> bool,
    ) -> io::Result<()> {
        if !(2..=4096).contains(&resolution)
            || self.chunk_count() != 256
            || !range.0.is_finite()
            || !range.1.is_finite()
            || range.0 > range.1
        {
            return Err(invalid("invalid full-tile heightmap resolution/range"));
        }
        let channels = match format {
            HeightFormat::Gray8 => 1,
            HeightFormat::Gray16 => 2,
            HeightFormat::FloatRgba => 4,
        };
        let mut bytes = Vec::with_capacity(resolution as usize * resolution as usize * channels);
        for y in 0..resolution {
            if cancelled() {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "heightmap cancelled",
                ));
            }
            for x in 0..resolution {
                let height = self.height_at(
                    x as f32 / (resolution - 1) as f32,
                    y as f32 / (resolution - 1) as f32,
                )?;
                let normalized = if range.0 == range.1 {
                    0.5
                } else {
                    ((f64::from(height) - f64::from(range.0))
                        / (f64::from(range.1) - f64::from(range.0)))
                    .clamp(0., 1.)
                };
                match format {
                    HeightFormat::Gray8 => bytes.push((normalized * 255.).round() as u8),
                    HeightFormat::Gray16 => {
                        bytes.extend(((normalized * 65535.).round() as u16).to_ne_bytes())
                    }
                    HeightFormat::FloatRgba => bytes.extend(height.to_le_bytes()),
                }
            }
        }
        let color = match format {
            HeightFormat::Gray8 => image::ExtendedColorType::L8,
            HeightFormat::Gray16 => image::ExtendedColorType::L16,
            HeightFormat::FloatRgba => image::ExtendedColorType::Rgba8,
        };
        PngEncoder::new(output)
            .write_image(&bytes, resolution, resolution, color)
            .map_err(io::Error::other)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeightFormat {
    Gray8,
    Gray16,
    FloatRgba,
}

fn version(entries: &crate::model::Chunks<'_>) -> io::Result<()> {
    if required(entries, b"REVM")? != 18u32.to_le_bytes() {
        return Err(invalid("unsupported WDT/ADT version"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn chunk(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut bytes = name.to_vec();
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
        bytes
    }
    fn put32(data: &mut [u8], offset: usize, value: u32) {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn terrain_chunk(x: usize, y: usize, height: f32, holes: u16) -> Vec<u8> {
        let mut bytes = vec![0; 128];
        put32(&mut bytes, 4, x as u32);
        put32(&mut bytes, 8, y as u32);
        put32(&mut bytes, 104, (-(x as f32) * UNIT * 8.).to_bits());
        put32(&mut bytes, 108, (-(y as f32) * UNIT * 8.).to_bits());
        put32(&mut bytes, 112, height.to_bits());
        bytes[60..62].copy_from_slice(&holes.to_le_bytes());
        bytes.extend(chunk(b"TVCM", &[0u8; 580]));
        bytes.extend(chunk(b"RNCM", &[0, 0, 127].repeat(145)));
        chunk(b"KNCM", &bytes)
    }
    fn tile(height: f32) -> Terrain {
        let mut bytes = chunk(b"REVM", &18u32.to_le_bytes());
        for x in 0..16 {
            for y in 0..16 {
                bytes.extend(terrain_chunk(x, y, height, 0));
            }
        }
        Terrain::parse(&bytes).unwrap()
    }
    #[test]
    fn global_wmo_map_without_terrain_keeps_native_placement() {
        let mut root = Vec::new();
        let push = |root: &mut Vec<u8>, tag: &[u8; 4], bytes: &[u8]| {
            root.extend(tag);
            root.extend((bytes.len() as u32).to_le_bytes());
            root.extend(bytes);
        };
        push(&mut root, b"REVM", &18u32.to_le_bytes());
        push(&mut root, b"DHPM", &[0; 32]);
        let mut row = [0; 64];
        row[..4].copy_from_slice(&43u32.to_le_bytes());
        row[4..8].copy_from_slice(&100u32.to_le_bytes());
        row[8..12].copy_from_slice(&12.5f32.to_le_bytes());
        row[58..60].copy_from_slice(&1u16.to_le_bytes());
        row[62..64].copy_from_slice(&1024u16.to_le_bytes());
        push(&mut root, b"FDOM", &row);
        let wdt = Wdt::parse(&root).unwrap();
        assert!(wdt.tiles.is_empty());
        let world = wdt.global_wmo.unwrap();
        assert_eq!(world.file_id, 43);
        assert_eq!(world.unique_id, 100);
        assert_eq!(world.position, [12.5, 0., 0.]);
        assert_eq!(world.doodad_set, 1);
        assert_eq!(world.scale, 1024);
        push(&mut root, b"OMWM", b"World/Test.wmo\0");
        assert_eq!(
            Wdt::parse(&root)
                .unwrap()
                .global_wmo
                .unwrap()
                .name
                .as_deref(),
            Some("World/Test.wmo")
        );
    }
    #[test]
    fn wdt_selects_correct_transposed_tile_and_file_ids() {
        let mut bytes = chunk(b"REVM", &18u32.to_le_bytes());
        bytes.extend(chunk(b"DHPM", &[0; 32]));
        let i = 2 * 64 + 3;
        let mut main = vec![0; 4096 * 8];
        put32(&mut main, i * 8, 1);
        bytes.extend(chunk(b"NIAM", &main));
        let mut maid = vec![0; 4096 * 32];
        put32(&mut maid, i * 32, 42);
        put32(&mut maid, i * 32 + 12, 43);
        bytes.extend(chunk(b"DIAM", &maid));
        let wdt = Wdt::parse(&bytes).unwrap();
        assert_eq!(wdt.tiles.len(), 1);
        assert_eq!(
            (
                wdt.tiles[0].x,
                wdt.tiles[0].y,
                wdt.tiles[0].root_adt,
                wdt.tiles[0].tex0_adt
            ),
            (2, 3, 42, 43)
        );
    }
    #[test]
    fn adjacent_tiles_share_edge_with_asymmetric_heights() {
        let gradient = |offset: f32| {
            let mut terrain = tile(0.);
            for ch in terrain.chunks.iter_mut().flatten() {
                for row in 0..17 {
                    for col in 0..if row % 2 == 0 { 9 } else { 8 } {
                        let u = ch.y as f32 * 8. + col as f32 + if row % 2 == 0 { 0. } else { 0.5 };
                        let v = ch.x as f32 * 8. + row as f32 * 0.5;
                        ch.heights[TerrainChunk::vertex_index(row, col)] = offset + u + 2. * v;
                    }
                }
            }
            terrain
        };
        let left = gradient(0.);
        let right = gradient(128.);
        let range = (left.height_range().0, right.height_range().1);
        let encode = |tile: &Terrain| {
            let mut bytes = Vec::new();
            tile.write_heightmap(17, HeightFormat::Gray16, range, &mut bytes)
                .unwrap();
            image::load_from_memory(&bytes).unwrap().to_luma16()
        };
        let a = encode(&left);
        let b = encode(&right);
        for y in 0..17 {
            assert_eq!(a.get_pixel(16, y), b.get_pixel(0, y));
        }
        assert!(a.get_pixel(0, 16).0[0] > a.get_pixel(16, 0).0[0]);
        assert_eq!(b.get_pixel(16, 16).0, [65535]);
    }
    #[test]
    fn mh2o_flat_and_height_depth_layers() {
        let mut root = chunk(b"REVM", &18u32.to_le_bytes());
        root.extend(terrain_chunk(0, 0, 7., 0));
        let terrain = Terrain::parse(&root).unwrap();
        let mut data = vec![0; 3072 + 48 + 5 * 4];
        put32(&mut data, 0, 3072);
        put32(&mut data, 4, 2);
        for i in [3072usize, 3096] {
            data[i..i + 2].copy_from_slice(&2u16.to_le_bytes());
            data[i + 2..i + 4].copy_from_slice(&42u16.to_le_bytes());
            put32(&mut data, i + 4, 5f32.to_bits());
            put32(&mut data, i + 8, 5f32.to_bits());
            data[i + 14..i + 16].copy_from_slice(&[1, 1]);
        }
        put32(&mut data, 3096 + 20, 3120);
        for j in 0..4 {
            put32(&mut data, 3120 + j * 4, (j as f32 + 5.).to_bits());
        }
        data[3136..3140].copy_from_slice(&[1, 2, 3, 4]);
        root.extend(chunk(b"O2HM", &data));
        let value = crate::terrain_liquid::liquids(&root, &terrain)
            .unwrap()
            .unwrap();
        assert_eq!(
            value["liquidChunks"][0]["instances"][0]["vertexData"]["height"][0],
            5.
        );
        assert_eq!(
            value["liquidChunks"][0]["instances"][1]["vertexData"]["height"][3],
            8.
        );
        assert_eq!(
            value["liquidChunks"][0]["instances"][1]["vertexData"]["depth"][3],
            4
        );
        assert!(crate::terrain_liquid::liquids(&root[..root.len() - 1], &terrain).is_err());
    }
    #[test]
    fn adt_mesh_holes_and_shared_heightfield() {
        let mut bytes = chunk(b"REVM", &18u32.to_le_bytes());
        bytes.extend(terrain_chunk(0, 0, 7., 1));
        let terrain = Terrain::parse(&bytes).unwrap();
        assert_eq!(terrain.chunk_count(), 1);
        let mesh = terrain.mesh(true).unwrap();
        assert_eq!(mesh.vertices.len(), 145);
        assert_eq!(mesh.triangle_count(), 240);
        assert_eq!(terrain.mesh(false).unwrap().triangle_count(), 256);
        assert_eq!(mesh.vertices[0].position, [0., 7., 0.]);
        assert_eq!(terrain.height_at(0.02, 0.02).unwrap(), 7.);
        assert!(terrain.height_at(1., 1.).is_err());
        let low = tile(10.);
        let high = tile(20.);
        let range = (low.height_range().0, high.height_range().1);
        let mut png = Vec::new();
        high.write_heightmap(3, HeightFormat::Gray16, range, &mut png)
            .unwrap();
        assert!(
            image::load_from_memory(&png)
                .unwrap()
                .to_luma16()
                .pixels()
                .all(|p| p.0 == [65535])
        );
        let mut png = Vec::new();
        low.write_heightmap(3, HeightFormat::Gray16, range, &mut png)
            .unwrap();
        assert!(
            image::load_from_memory(&png)
                .unwrap()
                .to_luma16()
                .pixels()
                .all(|p| p.0 == [0])
        );
        let mut png = Vec::new();
        low.write_heightmap(2, HeightFormat::FloatRgba, range, &mut png)
            .unwrap();
        assert_eq!(
            image::load_from_memory(&png)
                .unwrap()
                .to_rgba8()
                .get_pixel(0, 0)
                .0,
            10f32.to_le_bytes()
        );
    }
}

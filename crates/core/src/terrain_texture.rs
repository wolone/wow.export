//! Split modern ADT texture layers and basic CPU diffuse atlas.
use crate::model::{chunks, float, get, invalid, required, u32_at};
use image::{Rgba, RgbaImage};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

pub struct TextureLayer {
    pub diffuse_id: u32,
    pub height_id: u32,
    pub flags: u32,
    pub effect_id: u32,
    pub scale: f32,
    pub height_scale: f32,
    pub height_offset: f32,
    pub alpha: Vec<u8>,
}

pub struct TerrainTextures {
    pub chunks: Vec<Vec<TextureLayer>>,
}

impl TerrainTextures {
    pub fn parse(bytes: &[u8], wdt_flags: Option<u32>) -> io::Result<Self> {
        let entries = chunks(bytes)?;
        if required(&entries, b"REVM")? != 18u32.to_le_bytes() {
            return Err(invalid("unsupported ADT texture version"));
        }
        let (diffuse, tail) = required(&entries, b"DIDM")?.as_chunks::<4>();
        let (height, height_tail) = get(&entries, b"DIHM").unwrap_or_default().as_chunks::<4>();
        if !tail.is_empty() || !height_tail.is_empty() {
            return Err(invalid("invalid ADT texture IDs"));
        }
        let (params, param_tail) = get(&entries, b"PXTM").unwrap_or_default().as_chunks::<16>();
        if !param_tail.is_empty() {
            return Err(invalid("invalid ADT MTXP parameters"));
        }
        let mut tiles = Vec::new();
        for (_, data) in entries.iter().filter(|(name, _)| name == b"KNCM") {
            if tiles.len() == 256 {
                return Err(invalid("too many ADT texture chunks"));
            }
            let sub = chunks(data)?;
            let (layers, tail) = get(&sub, b"YLCM").unwrap_or_default().as_chunks::<16>();
            let alpha = get(&sub, b"LACM").unwrap_or_default();
            if !tail.is_empty() || layers.len() > 16 {
                return Err(invalid("invalid ADT texture layer table"));
            }
            let mut chunk = Vec::new();
            for (i, layer) in layers.iter().enumerate() {
                let index = u32_at(layer, 0) as usize;
                let flags = u32_at(layer, 4);
                let mask = if i == 0 {
                    vec![255; 4096]
                } else {
                    let start = u32_at(layer, 8) as usize;
                    let end = layers[i + 1..]
                        .first()
                        .map_or(alpha.len(), |l| u32_at(l, 8) as usize);
                    decode_alpha(
                        alpha
                            .get(start..end)
                            .ok_or_else(|| invalid("invalid MCAL offset"))?,
                        flags,
                        wdt_flags,
                    )?
                };
                let (scale, height_scale, height_offset) = if let Some(p) = params.get(index) {
                    (
                        2f32.powi(((u32_at(p, 0) & 0xf0) >> 4) as i32),
                        float(p, 4)?,
                        float(p, 8)?,
                    )
                } else {
                    (1., 0., 1.)
                };
                chunk.push(TextureLayer {
                    diffuse_id: u32::from_le_bytes(
                        *diffuse
                            .get(index)
                            .ok_or_else(|| invalid("ADT texture index out of range"))?,
                    ),
                    height_id: height.get(index).map_or(0, |id| u32::from_le_bytes(*id)),
                    flags,
                    effect_id: u32_at(layer, 12),
                    scale,
                    height_scale,
                    height_offset,
                    alpha: mask,
                });
            }
            tiles.push(chunk);
        }
        if tiles.is_empty() {
            return Err(invalid("ADT contains no texture chunks"));
        }
        Ok(Self { chunks: tiles })
    }

    pub fn diffuse_ids(&self) -> BTreeSet<u32> {
        self.chunks
            .iter()
            .flatten()
            .map(|layer| layer.diffuse_id)
            .filter(|&id| id != 0)
            .collect()
    }

    /// Four non-base layer weight masks per RGBA image, with the original
    /// 63x63 edge fill rule for chunks lacking MCNK flag 15.
    pub fn alpha_chunk(&self, index: usize, fix_edges: bool) -> io::Result<Vec<RgbaImage>> {
        let layers = self
            .chunks
            .get(index)
            .ok_or_else(|| invalid("missing ADT texture chunk"))?;
        if layers.is_empty() {
            return Ok(Vec::new());
        }
        let mut images = vec![
            RgbaImage::from_pixel(64, 64, Rgba([0, 0, 0, 255]));
            layers.len().saturating_sub(1).div_ceil(4).max(1)
        ];
        for (i, layer) in layers.iter().enumerate().skip(1) {
            if layer.alpha.len() != 4096 {
                return Err(invalid("invalid ADT alpha mask"));
            }
            let image = &mut images[(i - 1) / 4];
            let channel = (i - 1) % 4;
            for (j, pixel) in image.pixels_mut().enumerate() {
                let at = if fix_edges && j >= 63 * 64 {
                    j - 64
                } else if fix_edges && j % 64 == 63 {
                    j - 1
                } else {
                    j
                };
                pixel.0[channel] = layer.alpha[at];
            }
        }
        Ok(images)
    }

    /// Legacy TEX0-style nearest-neighbor diffuse blending. Missing chunks stay transparent.
    pub fn bake(&self, images: &BTreeMap<u32, RgbaImage>, res: u32) -> io::Result<RgbaImage> {
        self.bake_with_cancel(images, res, || false)
    }
    pub fn bake_with_cancel(
        &self,
        images: &BTreeMap<u32, RgbaImage>,
        res: u32,
        mut cancelled: impl FnMut() -> bool,
    ) -> io::Result<RgbaImage> {
        if !(2..=4096).contains(&res) {
            return Err(invalid("invalid terrain atlas resolution"));
        }
        let mut output = RgbaImage::new(res, res);
        for (x, y, pixel) in output.enumerate_pixels_mut() {
            if x == 0 && cancelled() {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "terrain atlas cancelled",
                ));
            }
            let u = x as f32 * 16. / res as f32;
            let v = y as f32 * 16. / res as f32;
            let Some(layers) = self.chunks.get(v as usize * 16 + u as usize) else {
                continue;
            };
            if layers.is_empty() {
                continue;
            }
            let (u, v) = (u.fract(), v.fract());
            let index = (v * 64.) as usize * 64 + (u * 64.) as usize;
            let mut color = [0.; 3];
            for layer in layers {
                let sample = images
                    .get(&layer.diffuse_id)
                    .filter(|img| img.width() > 0 && img.height() > 0)
                    .map_or([128, 128, 128, 255], |img| {
                        img.get_pixel(
                            ((u * 8. / layer.scale).fract() * img.width() as f32) as u32,
                            ((v * 8. / layer.scale).fract() * img.height() as f32) as u32,
                        )
                        .0
                    });
                let amount = f32::from(
                    *layer
                        .alpha
                        .get(index)
                        .ok_or_else(|| invalid("invalid terrain alpha mask"))?,
                ) / 255.;
                for c in 0..3 {
                    color[c] = color[c] * (1. - amount) + f32::from(sample[c]) * amount;
                }
            }
            *pixel = Rgba([
                color[0].round() as u8,
                color[1].round() as u8,
                color[2].round() as u8,
                255,
            ]);
        }
        Ok(output)
    }
}

fn decode_alpha(data: &[u8], layer_flags: u32, wdt_flags: Option<u32>) -> io::Result<Vec<u8>> {
    if layer_flags & 0x200 != 0 {
        let mut decoded = Vec::with_capacity(4096);
        let mut pos = 0;
        while decoded.len() < 4096 {
            let code = *data.get(pos).ok_or_else(|| invalid("truncated MCAL RLE"))?;
            pos += 1;
            let count = usize::from(code & 127);
            if count == 0 || decoded.len() + count > 4096 {
                return Err(invalid("invalid MCAL RLE count"));
            }
            if code & 128 != 0 {
                let value = *data
                    .get(pos)
                    .ok_or_else(|| invalid("truncated MCAL repeat"))?;
                pos += 1;
                decoded.resize(decoded.len() + count, value);
            } else {
                decoded.extend_from_slice(
                    data.get(pos..pos + count)
                        .ok_or_else(|| invalid("truncated MCAL literal"))?,
                );
                pos += count;
            }
        }
        Ok(decoded)
    } else if wdt_flags.map_or(data.len() >= 4096, |f| f & 0x84 != 0) {
        Ok(data
            .get(..4096)
            .ok_or_else(|| invalid("truncated MCAL bytes"))?
            .to_vec())
    } else {
        Ok(data
            .get(..2048)
            .ok_or_else(|| invalid("truncated MCAL nibbles"))?
            .iter()
            .flat_map(|&n| [(n & 15) * 17, (n >> 4) * 17])
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atlas_cancellation_does_not_return_partial_image() {
        let data = TerrainTextures { chunks: vec![] };
        let error = data
            .bake_with_cancel(&BTreeMap::new(), 64, || true)
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    }
    #[test]
    fn alpha_packing_and_legacy_edge_fill() {
        let layer = |id, alpha| TextureLayer {
            diffuse_id: id,
            height_id: 0,
            flags: 0,
            effect_id: 0,
            scale: 1.,
            height_scale: 0.,
            height_offset: 1.,
            alpha,
        };
        let mut mask = vec![10; 4096];
        mask[62] = 77;
        mask[63] = 255;
        mask[4031] = 99;
        let textures = TerrainTextures {
            chunks: vec![vec![
                layer(1, vec![255; 4096]),
                layer(2, mask),
                layer(3, vec![20; 4096]),
                layer(4, vec![30; 4096]),
                layer(5, vec![40; 4096]),
                layer(6, vec![50; 4096]),
            ]],
        };
        let images = textures.alpha_chunk(0, true).unwrap();
        assert_eq!(images.len(), 2);
        assert_eq!(images[0].get_pixel(0, 0).0, [10, 20, 30, 40]);
        assert_eq!(images[0].get_pixel(63, 0).0, [77, 20, 30, 40]);
        assert_eq!(images[0].get_pixel(63, 63).0, [99, 20, 30, 40]);
        assert_eq!(images[1].get_pixel(0, 0).0, [50, 0, 0, 255]);
        assert_eq!(
            textures.alpha_chunk(0, false).unwrap()[0]
                .get_pixel(63, 0)
                .0[0],
            255
        );
    }
    #[test]
    fn alpha_and_atlas_orientation() {
        assert_eq!(
            &decode_alpha(&[0xf0; 2048], 0, Some(0)).unwrap()[..2],
            &[0, 255]
        );
        assert_eq!(
            decode_alpha(&[128; 4096], 0, Some(4)).unwrap(),
            vec![128; 4096]
        );
        let mut encoded = [255, 77].repeat(32);
        encoded.extend([160, 77]);
        assert_eq!(decode_alpha(&encoded, 0x200, None).unwrap(), vec![77; 4096]);
        assert!(decode_alpha(&[0], 0x200, None).is_err());
        let mut mask = vec![0; 4096];
        mask[67] = 128;
        mask[68] = 255;
        let layer = |id, alpha| TextureLayer {
            diffuse_id: id,
            height_id: 0,
            flags: 0,
            effect_id: 0,
            scale: 1.,
            height_scale: 0.,
            height_offset: 1.,
            alpha,
        };
        let textures = TerrainTextures {
            chunks: vec![vec![], vec![layer(1, vec![255; 4096]), layer(2, mask)]],
        };
        let images = BTreeMap::from([
            (1, RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 255]))),
            (2, RgbaImage::from_pixel(1, 1, Rgba([0, 0, 255, 255]))),
        ]);
        let atlas = textures.bake(&images, 1024).unwrap();
        assert_eq!(atlas.get_pixel(66, 1).0, [255, 0, 0, 255]);
        assert_eq!(atlas.get_pixel(67, 1).0, [127, 0, 128, 255]);
        assert_eq!(atlas.get_pixel(68, 1).0, [0, 0, 255, 255]);
        assert_eq!(atlas.get_pixel(1, 66).0, [0; 4]);
    }
}

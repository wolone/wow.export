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

    pub fn shaded_ids(&self) -> BTreeSet<u32> {
        self.chunks
            .iter()
            .flatten()
            .flat_map(|l| [l.diffuse_id, l.height_id])
            .filter(|&id| id != 0)
            .collect()
    }
    /// CPU approximation of the original old/height-textured shader. Use
    /// bilinear samples, eight-layer normalized weights and MCCV shading.
    pub fn bake_shaded(
        &self,
        images: &BTreeMap<u32, RgbaImage>,
        res: u32,
        height_texturing: bool,
        mut shade: impl FnMut(usize, f32, f32) -> [f32; 3],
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
                    "terrain shader bake cancelled",
                ));
            }
            let u = (x as f32 + 0.5) * 16. / res as f32;
            let v = (y as f32 + 0.5) * 16. / res as f32;
            let index = v as usize * 16 + u as usize;
            let Some(layers) = self.chunks.get(index).filter(|l| !l.is_empty()) else {
                continue;
            };
            let (u, v) = (u.fract(), v.fract());
            *pixel = shaded_pixel(layers, images, u, v, height_texturing, shade(index, u, v))?;
        }
        Ok(output)
    }

    /// Bake one terrain chunk without allocating the full high-resolution tile.
    pub fn bake_shaded_chunk(
        &self,
        index: usize,
        images: &BTreeMap<u32, RgbaImage>,
        res: u32,
        height_texturing: bool,
        mut shade: impl FnMut(f32, f32) -> [f32; 3],
        mut cancelled: impl FnMut() -> bool,
    ) -> io::Result<Option<RgbaImage>> {
        if !(2..=1024).contains(&res) {
            return Err(invalid("invalid terrain chunk resolution"));
        }
        let Some(layers) = self.chunks.get(index).filter(|l| !l.is_empty()) else {
            return Ok(None);
        };
        let mut output = RgbaImage::new(res, res);
        for (x, y, pixel) in output.enumerate_pixels_mut() {
            if x == 0 && cancelled() {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "terrain shader bake cancelled",
                ));
            }
            let u = (x as f32 + 0.5) / res as f32;
            let v = (y as f32 + 0.5) / res as f32;
            *pixel = shaded_pixel(layers, images, u, v, height_texturing, shade(u, v))?;
        }
        Ok(Some(output))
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

fn bilinear(
    u: f32,
    v: f32,
    width: u32,
    height: u32,
    repeat: bool,
    mut get: impl FnMut(u32, u32) -> [f32; 4],
) -> [f32; 4] {
    let x = u * width as f32 - 0.5;
    let y = v * height as f32 - 0.5;
    let (x0, y0) = (x.floor() as i64, y.floor() as i64);
    let (tx, ty) = (x - x0 as f32, y - y0 as f32);
    let bound = |v: i64, size: u32| {
        if repeat {
            v.rem_euclid(i64::from(size)) as u32
        } else {
            v.clamp(0, i64::from(size) - 1) as u32
        }
    };
    let a = get(bound(x0, width), bound(y0, height));
    let b = get(bound(x0 + 1, width), bound(y0, height));
    let c = get(bound(x0, width), bound(y0 + 1, height));
    let d = get(bound(x0 + 1, width), bound(y0 + 1, height));
    std::array::from_fn(|i| {
        (a[i] * (1. - tx) + b[i] * tx) * (1. - ty) + (c[i] * (1. - tx) + d[i] * tx) * ty
    })
}
fn shaded_pixel(
    layers: &[TextureLayer],
    images: &BTreeMap<u32, RgbaImage>,
    u: f32,
    v: f32,
    height_texturing: bool,
    shading: [f32; 3],
) -> io::Result<Rgba<u8>> {
    let layers = &layers[..layers.len().min(8)];
    let mut weights = [0.; 8];
    let mut colors = [[0.; 3]; 8];
    for (i, layer) in layers.iter().enumerate() {
        let scale = 8. / layer.scale;
        let sample = images
            .get(&layer.diffuse_id)
            .map_or([128., 128., 128., 255.], |img| {
                sample_texture(img, u * scale, v * scale)
            });
        colors[i] = [sample[0], sample[1], sample[2]];
        if i != 0 {
            if layer.alpha.len() != 4096 {
                return Err(invalid("invalid terrain alpha mask"));
            }
            weights[i] = sample_alpha(&layer.alpha, u, v) / 255.;
        }
    }
    weights[0] = 1. - weights[1..].iter().sum::<f32>().clamp(0., 1.);
    if height_texturing {
        let base = weights;
        for (i, layer) in layers.iter().enumerate() {
            let scale = 8. / layer.scale;
            let height = images
                .get(&layer.height_id)
                .or_else(|| images.get(&layer.diffuse_id))
                .map_or(255., |img| sample_texture(img, u * scale, v * scale)[3])
                / 255.;
            weights[i] = (weights[i] * (height * layer.height_scale + layer.height_offset)).max(0.);
        }
        let max = weights.iter().copied().fold(0., f32::max);
        for weight in &mut weights {
            *weight *= 1. - (max - *weight).clamp(0., 1.);
        }
        if weights.iter().sum::<f32>() <= f32::EPSILON {
            weights = base;
        }
    }
    let total = weights.iter().sum::<f32>();
    let rgb: [u8; 3] = std::array::from_fn(|c| {
        let blended = colors
            .iter()
            .zip(weights)
            .map(|(color, w)| color[c] * w)
            .sum::<f32>()
            / total;
        (blended * shading[c] * 2.).round().clamp(0., 255.) as u8
    });
    Ok(Rgba([rgb[0], rgb[1], rgb[2], 255]))
}
fn sample_texture(image: &RgbaImage, u: f32, v: f32) -> [f32; 4] {
    if image.width() == 0 || image.height() == 0 {
        return [128., 128., 128., 255.];
    }
    if image.width() == 1 && image.height() == 1 {
        return image.get_pixel(0, 0).0.map(f32::from);
    }
    bilinear(u, v, image.width(), image.height(), true, |x, y| {
        image.get_pixel(x, y).0.map(f32::from)
    })
}
fn sample_alpha(alpha: &[u8], u: f32, v: f32) -> f32 {
    bilinear(u, v, 64, 64, false, |x, y| {
        [f32::from(alpha[(y * 64 + x) as usize]); 4]
    })[0]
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
    fn shader_height_weights_and_shading_match_original_formula() {
        let layer = |id, height_id, alpha, height_scale| TextureLayer {
            diffuse_id: id,
            height_id,
            flags: 0,
            effect_id: 0,
            scale: 1.,
            height_scale,
            height_offset: 1.,
            alpha: vec![alpha; 4096],
        };
        let textures = TerrainTextures {
            chunks: vec![vec![layer(1, 0, 255, 0.), layer(2, 3, 128, 1.)]],
        };
        let images = BTreeMap::from([
            (1, RgbaImage::from_pixel(1, 1, Rgba([230, 20, 10, 255]))),
            (2, RgbaImage::from_pixel(1, 1, Rgba([0, 0, 255, 255]))),
            (3, RgbaImage::from_pixel(1, 1, Rgba([0, 0, 0, 255]))),
        ]);
        let colored = textures
            .bake_shaded(
                &images,
                32,
                true,
                |_, _, _| [64. / 255., 128. / 255., 128. / 255.],
                || false,
            )
            .unwrap();
        assert_eq!(colored.get_pixel(0, 0).0, [23, 4, 208, 255]);
        let split = textures
            .bake_shaded_chunk(
                0,
                &images,
                2,
                true,
                |_, _| [64. / 255., 128. / 255., 128. / 255.],
                || false,
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            split,
            image::imageops::crop_imm(&colored, 0, 0, 2, 2).to_image()
        );
        assert!(
            textures
                .bake_shaded_chunk(1, &images, 2, true, |_, _| [0.5; 3], || false)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            textures
                .bake_shaded_chunk(0, &images, 2, true, |_, _| [0.5; 3], || true)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
        assert!(
            textures
                .bake_shaded_chunk(0, &images, 2048, true, |_, _| [0.5; 3], || false)
                .is_err()
        );
        let no_height = textures
            .bake_shaded(&images, 32, false, |_, _, _| [0.5; 3], || false)
            .unwrap();
        assert_eq!(no_height.get_pixel(0, 0).0, [115, 10, 133, 255]);
        let cancelled = textures
            .bake_shaded(&images, 32, true, |_, _, _| [0.5; 3], || true)
            .unwrap_err();
        assert_eq!(cancelled.kind(), io::ErrorKind::Interrupted);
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

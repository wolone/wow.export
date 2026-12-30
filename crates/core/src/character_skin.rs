//! Bounded CPU compositing for the original character skin texture layers.
use crate::blp::Blp;
use image::{Rgba, RgbaImage, imageops::FilterType};
use std::{collections::BTreeMap, io};

const MAX_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_DECODED_PIXELS: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkinLayer {
    pub related_choice: u32,
    pub target: u32,
    pub texture_type: u32,
    pub file_id: u32,
    pub canvas: [u32; 2],
    pub rect: [u32; 4],
    pub blend: u32,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// The original renderer sorts the targets by ID and starts with opaque black.
/// Preserve its actual blend equations for the known shader modes.
pub fn compose(
    layers: &[SkinLayer],
    mut read: impl FnMut(u32) -> io::Result<Vec<u8>>,
) -> io::Result<BTreeMap<u32, RgbaImage>> {
    if layers.len() > 256 {
        return Err(invalid("skin layer budget exceeded"));
    }
    let mut layers = layers.to_vec();
    layers.sort_by_key(|layer| (layer.texture_type, layer.target));
    let mut result = BTreeMap::<u32, RgbaImage>::new();
    let mut decoded = 0u64;
    for layer in layers {
        let [width, height] = layer.canvas;
        let [x, y, w, h] = layer.rect;
        if !matches!(layer.texture_type, 1 | 8)
            || !matches!(layer.blend, 0 | 1 | 4 | 6 | 7 | 9 | 15)
            || width == 0
            || height == 0
            || u64::from(width) * u64::from(height) > MAX_PIXELS
            || w == 0
            || h == 0
            || x.checked_add(w).is_none_or(|end| end > width)
            || y.checked_add(h).is_none_or(|end| end > height)
        {
            return Err(invalid("unsupported skin layer or invalid section bounds"));
        }
        let canvas = result
            .entry(layer.texture_type)
            .or_insert_with(|| RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 255])));
        if canvas.dimensions() != (width, height) {
            return Err(invalid("inconsistent skin canvas dimensions"));
        }
        let bytes = read(layer.file_id)?;
        let blp = Blp::parse(&bytes)?;
        decoded = decoded
            .checked_add(u64::from(blp.width) * u64::from(blp.height) + u64::from(w) * u64::from(h))
            .filter(|&total| total <= MAX_DECODED_PIXELS)
            .ok_or_else(|| invalid("skin decoded pixel budget exceeded"))?;
        let source = blp.decode(0, 15)?;
        let source = if source.dimensions() == (w, h) {
            source
        } else {
            let filter = if source.width() < w || source.height() < h {
                FilterType::Triangle
            } else {
                FilterType::Nearest
            };
            image::imageops::resize(&source, w, h, filter)
        };
        for (sx, sy, pixel) in source.enumerate_pixels() {
            let dst = canvas.get_pixel_mut(x + sx, y + sy);
            *dst = blend(*dst, *pixel, layer.blend);
        }
    }
    Ok(result)
}

fn blend(base: Rgba<u8>, source: Rgba<u8>, mode: u32) -> Rgba<u8> {
    if matches!(mode, 0 | 1) {
        return source;
    }
    let b = base.0.map(|x| f32::from(x) / 255.);
    let mut s = source.0.map(|x| f32::from(x) / 255.);
    match mode {
        4 => {
            for (channel, b) in s.iter_mut().zip(b) {
                *channel *= b;
            }
        }
        6 => {
            for (channel, b) in s[..3].iter_mut().zip(b) {
                *channel = if *channel < 0.5 {
                    2. * b * *channel
                } else {
                    1. - 2. * (1. - b) * (1. - *channel)
                };
            }
        }
        7 => {
            for (channel, b) in s[..3].iter_mut().zip(b) {
                *channel = 1. - (1. - b) * (1. - *channel);
            }
        }
        _ => {}
    }
    let alpha = s[3];
    let mut out = std::array::from_fn(|i| s[i] * alpha + b[i] * (1. - alpha));
    if mode == 9 {
        out[3] = alpha + b[3] * (1. - alpha);
    }
    Rgba(out.map(|v| (v.clamp(0., 1.) * 255.).round() as u8))
}

/// Lossless generated BLP2 BGRA for the app's existing in-memory texture and
/// export pipeline. These bytes are not represented as a game resource.
pub fn generated_blp(image: &RgbaImage) -> io::Result<Vec<u8>> {
    let (w, h) = image.dimensions();
    let pixels = u64::from(w) * u64::from(h);
    if pixels == 0 || pixels > MAX_PIXELS {
        return Err(invalid("generated skin exceeds pixel budget"));
    }
    let mut bytes = vec![0; 148];
    bytes[..4].copy_from_slice(b"BLP2");
    for (offset, value) in [
        (4, 1),
        (12, w),
        (16, h),
        (20, 148),
        (84, (pixels * 4) as u32),
    ] {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes[8] = 3;
    bytes[9] = 8;
    bytes.reserve(pixels as usize * 4);
    for pixel in image.pixels() {
        let [r, g, b, a] = pixel.0;
        bytes.extend([b, g, r, a]);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skin_layers_sort_clip_and_preserve_original_blend_modes() {
        let base = RgbaImage::from_pixel(2, 1, Rgba([100, 20, 10, 255]));
        let tint = RgbaImage::from_pixel(1, 1, Rgba([0, 200, 0, 128]));
        let whole = SkinLayer {
            related_choice: 0,
            target: 1,
            texture_type: 1,
            file_id: 10,
            canvas: [2, 1],
            rect: [0, 0, 2, 1],
            blend: 1,
        };
        let patch = SkinLayer {
            target: 2,
            file_id: 11,
            rect: [1, 0, 1, 1],
            blend: 9,
            ..whole
        };
        let read = |id| generated_blp(if id == 10 { &base } else { &tint });
        let output = compose(&[patch, whole], read).unwrap().remove(&1).unwrap();
        assert_eq!(output.get_pixel(0, 0).0, [100, 20, 10, 255]);
        assert_eq!(output.get_pixel(1, 0).0, [50, 110, 5, 255]);
        assert_eq!(
            Blp::parse(&generated_blp(&output).unwrap())
                .unwrap()
                .decode(0, 15)
                .unwrap(),
            output
        );
        assert!(
            compose(
                &[SkinLayer {
                    rect: [2, 0, 1, 1],
                    ..patch
                }],
                read
            )
            .is_err()
        );
        assert!(compose(&[SkinLayer { blend: 16, ..patch }], read).is_err());
        assert_eq!(
            blend(Rgba([255, 0, 0, 255]), Rgba([0, 255, 0, 128]), 15).0,
            [127, 128, 0, 191]
        );
        assert_eq!(
            blend(Rgba([50, 100, 200, 255]), Rgba([255, 255, 255, 255]), 4).0,
            [50, 100, 200, 255]
        );
        assert_eq!(
            blend(Rgba([50, 100, 200, 255]), Rgba([255, 255, 255, 255]), 7).0,
            [255; 4]
        );
    }
}

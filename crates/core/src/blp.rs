//! BLP2 and legacy BLP1 paletted/JPEG textures.

use image::{
    ImageEncoder, RgbaImage,
    codecs::{png::PngEncoder, webp::WebPEncoder},
};
use std::io::{self, Write};

type BlockDecoder = fn(&[u8], &mut [u8], usize);

const HEADER: usize = 148;
const LEGACY_HEADER: usize = 156;
const PALETTE: usize = 1024;
const MAX_PIXELS: u64 = 16 * 1024 * 1024;

/// Validated BLP header and borrowed mipmap data.
pub struct Blp<'a> {
    bytes: &'a [u8],
    pub width: u32,
    pub height: u32,
    encoding: u8,
    alpha_depth: u8,
    alpha_encoding: u8,
    palette_offset: usize,
    jpeg_header: &'a [u8],
    mips: Vec<(usize, usize)>,
}

impl<'a> Blp<'a> {
    pub fn parse(bytes: &'a [u8]) -> io::Result<Self> {
        let legacy = bytes.starts_with(b"BLP1");
        let (header, offset_table, length_table, encoding, alpha_depth, alpha_encoding) = if legacy
        {
            if bytes.len() < LEGACY_HEADER {
                return Err(invalid("truncated BLP1 header"));
            }
            let content = match number(bytes, 4) {
                0 => 0,
                1 => 1,
                _ => return Err(invalid("unsupported BLP1 content")),
            };
            let depth = u8::try_from(number(bytes, 8))
                .map_err(|_| invalid("unsupported BLP1 alpha depth"))?;
            (LEGACY_HEADER, 28, 92, content, depth, 0)
        } else {
            if bytes.len() < HEADER || !bytes.starts_with(b"BLP2") || number(bytes, 4) != 1 {
                return Err(invalid("expected BLP1 or type-1 BLP2 header"));
            }
            (HEADER, 20, 84, bytes[8], bytes[9], bytes[10])
        };
        if (!legacy && !matches!(encoding, 1..=3))
            || !matches!(alpha_depth, 0 | 1 | 4 | 8)
            || (encoding == 0 && !matches!(alpha_depth, 0 | 8))
        {
            return Err(invalid("unsupported BLP encoding or alpha depth"));
        }
        let width = number(bytes, 12);
        let height = number(bytes, 16);
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
            return Err(invalid("BLP dimensions exceed pixel budget"));
        }
        let jpeg_header = if encoding == 0 {
            let size = bytes
                .get(header..header + 4)
                .ok_or_else(|| invalid("truncated BLP1 JPEG header size"))?;
            let size = u32::from_le_bytes(size.try_into().unwrap()) as usize;
            if size > 1024 * 1024 {
                return Err(invalid("BLP1 JPEG shared header exceeds budget"));
            }
            bytes
                .get(header + 4..header + 4 + size)
                .ok_or_else(|| invalid("truncated BLP1 JPEG shared header"))?
        } else {
            &[]
        };
        let minimum = header
            + if encoding == 1 {
                PALETTE
            } else if encoding == 0 {
                4 + jpeg_header.len()
            } else {
                0
            };
        if bytes.len() < minimum {
            return Err(invalid("truncated BLP palette"));
        }
        let mut mips = Vec::new();
        let mut ended = false;
        for level in 0..16 {
            let offset = number(bytes, offset_table + 4 * level) as usize;
            let length = number(bytes, length_table + 4 * level) as usize;
            if offset == 0 && length == 0 {
                ended = true;
                continue;
            }
            if ended
                || offset < minimum
                || length == 0
                || offset
                    .checked_add(length)
                    .is_none_or(|end| end > bytes.len())
            {
                return Err(invalid("invalid BLP mipmap range"));
            }
            mips.push((offset, length));
        }
        if mips.is_empty() {
            return Err(invalid("BLP contains no mipmaps"));
        }
        Ok(Self {
            bytes,
            width,
            height,
            encoding,
            alpha_depth,
            alpha_encoding,
            palette_offset: header,
            jpeg_header,
            mips,
        })
    }

    pub fn encoding_name(&self) -> &'static str {
        match self.encoding {
            0 => "JPEG",
            1 => "Palette",
            2 if self.alpha_depth <= 1 => "DXT1",
            2 if self.alpha_encoding == 7 => "DXT5",
            2 => "DXT3",
            3 => "ARGB",
            _ => "Unsupported",
        }
    }
    pub fn mip_count(&self) -> usize {
        self.mips.len()
    }

    /// Decode one mip into RGBA8; mask bits are R, G, B, A, as in the JS exporter.
    pub fn decode(&self, level: usize, mask: u8) -> io::Result<RgbaImage> {
        let &(offset, length) = self
            .mips
            .get(level)
            .ok_or_else(|| invalid("BLP mipmap does not exist"))?;
        let width = (self.width >> level).max(1);
        let height = (self.height >> level).max(1);
        let count = width as usize * height as usize;
        let raw = &self.bytes[offset..offset + length];
        let mut rgba = vec![0; count * 4];
        match self.encoding {
            0 => decode_legacy_jpeg(
                self.jpeg_header,
                raw,
                width,
                height,
                self.alpha_depth,
                &mut rgba,
            )?,
            1 => {
                let alpha_bytes = (count * self.alpha_depth as usize).div_ceil(8);
                if raw.len() != count + alpha_bytes {
                    return Err(invalid("invalid paletted BLP mip size"));
                }
                let palette = &self.bytes[self.palette_offset..self.palette_offset + PALETTE];
                let alpha = &raw[count..];
                for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let p = raw[i] as usize * 4;
                    let a = match self.alpha_depth {
                        1 => ((alpha[i / 8] >> (i % 8)) & 1) * 255,
                        4 => ((alpha[i / 2] >> ((i % 2) * 4)) & 15) * 17,
                        8 => alpha[i],
                        _ => 255,
                    };
                    pixel.copy_from_slice(&[palette[p + 2], palette[p + 1], palette[p], a]);
                }
            }
            2 => {
                let (block_size, decode): (usize, BlockDecoder) = if self.alpha_depth <= 1 {
                    (8, bcdec_rs::bc1)
                } else if self.alpha_encoding == 7 {
                    (16, bcdec_rs::bc3)
                } else {
                    (16, bcdec_rs::bc2)
                };
                let w = width as usize;
                let h = height as usize;
                let columns = w.div_ceil(4);
                if raw.len() != columns * h.div_ceil(4) * block_size {
                    return Err(invalid("invalid compressed BLP2 mip size"));
                }
                let mut block = [0; 64];
                for (i, compressed) in raw.chunks_exact(block_size).enumerate() {
                    decode(compressed, &mut block, 16);
                    let x = (i % columns) * 4;
                    let y = (i / columns) * 4;
                    let row_size = (w - x).min(4) * 4;
                    for row in 0..(h - y).min(4) {
                        let start = ((y + row) * w + x) * 4;
                        rgba[start..start + row_size]
                            .copy_from_slice(&block[row * 16..row * 16 + row_size]);
                    }
                }
            }
            3 => {
                if raw.len() != count * 4 {
                    return Err(invalid("invalid BGRA BLP2 mip size"));
                }
                for (pixel, bgra) in rgba
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(raw.as_chunks::<4>().0)
                {
                    pixel.copy_from_slice(&[bgra[2], bgra[1], bgra[0], bgra[3]]);
                }
            }
            _ => unreachable!(),
        }
        for pixel in rgba.as_chunks_mut::<4>().0 {
            for (channel, value) in pixel.iter_mut().enumerate() {
                if mask & (1 << channel) == 0 {
                    *value = if channel == 3 { 255 } else { 0 };
                }
            }
        }
        RgbaImage::from_raw(width, height, rgba).ok_or_else(|| invalid("invalid RGBA image size"))
    }
}

// BLP1 JPEG stores a shared JPEG prefix followed by each level's stream.
// Four-component streams contain literal B,G,R,A planes rather than CMYK
// colors. Request the decoder's input color space to preserve those samples.
fn decode_legacy_jpeg(
    header: &[u8],
    raw: &[u8],
    width: u32,
    height: u32,
    alpha: u8,
    rgba: &mut [u8],
) -> io::Result<()> {
    use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    use zune_jpeg::JpegDecoder;
    if header
        .len()
        .checked_add(raw.len())
        .is_none_or(|n| n > 64 * 1024 * 1024)
    {
        return Err(invalid("BLP1 JPEG mip exceeds byte budget"));
    }
    let mut jpeg = Vec::with_capacity(header.len() + raw.len());
    jpeg.extend_from_slice(header);
    jpeg.extend_from_slice(raw);
    let options = DecoderOptions::default()
        .set_max_width(width as usize)
        .set_max_height(height as usize);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg.as_slice()), options);
    decoder
        .decode_headers()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("BLP1 JPEG: {e:?}")))?;
    let info = decoder
        .info()
        .ok_or_else(|| invalid("missing BLP1 JPEG dimensions"))?;
    let (w, h) = (usize::from(info.width), usize::from(info.height));
    if w == 0 || h == 0 || w > width as usize || h > height as usize {
        return Err(invalid("BLP1 JPEG frame exceeds mip dimensions"));
    }
    let input = decoder
        .input_colorspace()
        .ok_or_else(|| invalid("BLP1 JPEG color space unavailable"))?;
    let four = input.num_components() == 4;
    decoder.set_options(options.jpeg_set_out_colorspace(if four {
        input
    } else {
        ColorSpace::RGB
    }));
    let pixels = decoder
        .decode()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("BLP1 JPEG: {e:?}")))?;
    let channels = if four { 4 } else { 3 };
    if pixels.len() != w * h * channels {
        return Err(invalid("BLP1 JPEG decoded pixel count mismatch"));
    }
    for (index, pixel) in pixels.chunks_exact(channels).enumerate() {
        let at = ((index / w) * width as usize + index % w) * 4;
        if four {
            rgba[at..at + 4].copy_from_slice(&[
                pixel[2],
                pixel[1],
                pixel[0],
                if alpha == 0 { 255 } else { pixel[3] },
            ]);
        } else {
            rgba[at..at + 4].copy_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    Ok(())
}

pub fn write_png(image: &RgbaImage, output: impl Write) -> image::ImageResult<()> {
    PngEncoder::new(output).write_image(
        image.as_raw(),
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgba8,
    )
}

pub fn write_webp(image: &RgbaImage, output: impl Write) -> image::ImageResult<()> {
    WebPEncoder::new_lossless(output).write_image(
        image.as_raw(),
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgba8,
    )
}

fn number(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(
        encoding: u8,
        depth: u8,
        alpha_encoding: u8,
        width: u32,
        height: u32,
        mip: &[u8],
    ) -> Vec<u8> {
        let offset = HEADER + if encoding == 1 { PALETTE } else { 0 };
        let mut bytes = vec![0; offset];
        bytes[..4].copy_from_slice(b"BLP2");
        bytes[4] = 1;
        bytes[8..11].copy_from_slice(&[encoding, depth, alpha_encoding]);
        for (pos, value) in [
            (12, width),
            (16, height),
            (20, offset as u32),
            (84, mip.len() as u32),
        ] {
            bytes[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes.extend(mip);
        bytes
    }

    #[test]
    fn bgra_mips_masks_and_image_exports() {
        let mut bytes = fixture(3, 8, 0, 2, 1, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let next = bytes.len() as u32;
        bytes[24..28].copy_from_slice(&next.to_le_bytes());
        bytes[88..92].copy_from_slice(&4u32.to_le_bytes());
        bytes.extend([9, 10, 11, 12]);
        let blp = Blp::parse(&bytes).unwrap();
        assert_eq!(blp.mip_count(), 2);
        assert_eq!(
            blp.decode(0, 15).unwrap().as_raw(),
            &[3, 2, 1, 4, 7, 6, 5, 8]
        );
        let image = blp.decode(1, 1).unwrap();
        assert_eq!(image.as_raw(), &[11, 0, 0, 255]);
        let mut png = Vec::new();
        write_png(&image, &mut png).unwrap();
        assert_eq!(image::load_from_memory(&png).unwrap().to_rgba8(), image);
        let mut webp = Vec::new();
        write_webp(&image, &mut webp).unwrap();
        assert_eq!(image::load_from_memory(&webp).unwrap().to_rgba8(), image);
        assert!(blp.decode(2, 15).is_err());
    }

    #[test]
    fn legacy_blp1_jpeg_preserves_four_raw_components_and_bounds() {
        // Synthetic baseline 8x8 JPEG with four independently constant
        // components. Unit quantizer, one DC category and an EOB code.
        fn marker(data: &mut Vec<u8>, tag: u8, payload: &[u8]) {
            data.extend([0xff, tag]);
            data.extend(((payload.len() + 2) as u16).to_be_bytes());
            data.extend(payload);
        }
        let mut jpeg = vec![0xff, 0xd8];
        let mut quant = vec![0];
        quant.extend([1; 64]);
        marker(&mut jpeg, 0xdb, &quant);
        let mut sof = vec![8, 0, 8, 0, 8, 4];
        for i in 1..=4 {
            sof.extend([i, 0x11, 0]);
        }
        marker(&mut jpeg, 0xc0, &sof);
        let mut dc = vec![0, 1];
        dc.extend([0; 15]);
        dc.push(10);
        let mut ac = vec![0x10, 1];
        ac.extend([0; 15]);
        ac.push(0);
        marker(&mut jpeg, 0xc4, &dc);
        marker(&mut jpeg, 0xc4, &ac);
        let shared = jpeg.len();
        let mut sos = vec![4];
        for i in 1..=4 {
            sos.extend([i, 0]);
        }
        sos.extend([0, 63, 0]);
        marker(&mut jpeg, 0xda, &sos);
        let mut entropy = 0u64;
        for v in [-896i32, -512, 512, 768] {
            let n = if v < 0 { v + 1023 } else { v };
            entropy = (entropy << 12) | ((n as u64) << 1);
        }
        for byte in &entropy.to_be_bytes()[2..] {
            jpeg.push(*byte);
            if *byte == 255 {
                jpeg.push(0);
            }
        }
        jpeg.extend([0xff, 0xd9]);
        let mut blp = vec![0; LEGACY_HEADER + 4];
        blp[..4].copy_from_slice(b"BLP1");
        let offset = blp.len() + shared;
        for (pos, value) in [
            (8, 8u32),
            (12, 8),
            (16, 8),
            (28, offset as u32),
            (92, (jpeg.len() - shared) as u32),
            (156, shared as u32),
        ] {
            blp[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
        }
        blp.extend(jpeg);
        let img = Blp::parse(&blp).unwrap().decode(0, 15).unwrap();
        assert_eq!((img.width(), img.height()), (8, 8));
        assert!(img.pixels().all(|p| p.0 == [192, 64, 16, 224]));
        blp[8..12].copy_from_slice(&0u32.to_le_bytes());
        assert!(
            Blp::parse(&blp)
                .unwrap()
                .decode(0, 15)
                .unwrap()
                .pixels()
                .all(|p| p.0 == [192, 64, 16, 255])
        );
        blp[12..16].copy_from_slice(&4u32.to_le_bytes());
        assert!(Blp::parse(&blp).unwrap().decode(0, 15).is_err());
    }
    #[test]
    fn legacy_blp1_palette_alpha_mips_and_malformed_ranges() {
        for (depth, alpha, expected) in [
            (0, vec![], [255, 255, 255]),
            (1, vec![5], [255, 0, 255]),
            (4, vec![0xf1, 7], [17, 255, 119]),
            (8, vec![1, 2, 3], [1, 2, 3]),
        ] {
            let mut mip = vec![1, 1, 1];
            mip.extend(alpha);
            let offset = LEGACY_HEADER + PALETTE;
            let mut bytes = vec![0; offset];
            bytes[..4].copy_from_slice(b"BLP1");
            for (pos, value) in [
                (4, 1u32),
                (8, depth),
                (12, 3),
                (16, 1),
                (20, 5),
                (24, 1),
                (28, offset as u32),
                (92, mip.len() as u32),
            ] {
                bytes[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
            }
            bytes[LEGACY_HEADER + 4..LEGACY_HEADER + 8].copy_from_slice(&[4, 5, 6, 0]);
            bytes.extend(mip);
            let decoded = Blp::parse(&bytes).unwrap().decode(0, 15).unwrap();
            for (pixel, alpha) in decoded.pixels().zip(expected) {
                assert_eq!(pixel.0, [6, 5, 4, alpha]);
            }
            let mut truncated = bytes.clone();
            truncated.pop();
            assert!(Blp::parse(&truncated).is_err());
            bytes[28..32].copy_from_slice(&0u32.to_le_bytes());
            assert!(Blp::parse(&bytes).is_err());
        }
    }
    #[test]
    fn palette_alpha_depths_and_odd_pixel_count() {
        for (depth, alpha, expected) in [
            (0, vec![], [255, 255, 255]),
            (1, vec![5], [255, 0, 255]),
            (4, vec![0xf1, 0x07], [17, 255, 119]),
            (8, vec![1, 2, 3], [1, 2, 3]),
        ] {
            let mut mip = vec![1, 1, 1];
            mip.extend(alpha);
            let mut bytes = fixture(1, depth, 0, 3, 1, &mip);
            bytes[HEADER + 4..HEADER + 8].copy_from_slice(&[4, 5, 6, 0]);
            let image = Blp::parse(&bytes).unwrap().decode(0, 15).unwrap();
            for (pixel, alpha) in image.pixels().zip(expected) {
                assert_eq!(pixel.0, [6, 5, 4, alpha]);
            }
        }
    }

    #[test]
    fn dxt_variants_crop_partial_blocks_and_keep_alpha() {
        let red = [0, 248, 0, 0, 0, 0, 0, 0];
        let bc1 = fixture(2, 1, 0, 3, 1, &red);
        assert_eq!(
            Blp::parse(&bc1).unwrap().decode(0, 15).unwrap().as_raw(),
            &[255, 0, 0, 255].repeat(3)
        );
        let transparent = fixture(2, 1, 0, 1, 1, &[0, 0, 0, 248, 255, 255, 255, 255]);
        assert_eq!(
            Blp::parse(&transparent)
                .unwrap()
                .decode(0, 15)
                .unwrap()
                .as_raw(),
            &[0, 0, 0, 0]
        );
        for (alpha_encoding, alpha, expected) in
            [(1, [0x55; 8], 85), (7, [123, 0, 0, 0, 0, 0, 0, 0], 123)]
        {
            let mut block = alpha.to_vec();
            block.extend(red);
            let bytes = fixture(2, 8, alpha_encoding, 2, 2, &block);
            assert_eq!(
                Blp::parse(&bytes).unwrap().decode(0, 15).unwrap().as_raw(),
                &[255, 0, 0, expected].repeat(4)
            );
        }
    }

    #[test]
    fn rejects_incomplete_and_oversized_data() {
        let mut bytes = fixture(3, 8, 0, 1, 1, &[1, 2, 3]);
        assert!(Blp::parse(&bytes).unwrap().decode(0, 15).is_err());
        bytes[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Blp::parse(&bytes).is_err());
        assert!(Blp::parse(&bytes[..147]).is_err());
        let mut bytes = fixture(1, 8, 0, 1, 1, &[0, 255]);
        bytes.truncate(HEADER);
        assert!(Blp::parse(&bytes).is_err());
    }
}

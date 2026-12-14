// BLP2 layout follows the legacy wow.export decoder (MIT). BC blocks use bcdec_rs.
use super::{bytes, le32, CascResult};

pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn decode(data: &[u8]) -> CascResult<Texture> {
    if !data.starts_with(b"BLP2") || le32(data, 4)? != 1 {
        return Err("casc_unsupported");
    }
    let format = bytes(data, 8, 3)?;
    let base_width = le32(data, 12)?;
    let base_height = le32(data, 16)?;
    if base_width == 0 || base_height == 0 {
        return Err("casc_corrupt");
    }
    for level in 0..16 {
        let width = (base_width >> level).max(1);
        let height = (base_height >> level).max(1);
        let offset = le32(data, 20 + level * 4)? as usize;
        let size = le32(data, 84 + level * 4)? as usize;
        if width > 1024 || height > 1024 || offset == 0 || size == 0 {
            continue;
        }
        if offset < if format[0] == 1 { 1172 } else { 148 } {
            return Err("casc_corrupt");
        }
        let mip = bytes(data, offset, size)?;
        let pixels = (width * height) as usize;
        let mut rgba = vec![0; pixels * 4];
        match format[0] {
            1 => palette(data, mip, format[1], &mut rgba)?,
            2 => blocks(
                mip,
                width as usize,
                height as usize,
                format[1],
                format[2],
                &mut rgba,
            )?,
            3 => {
                for (dst, bgra) in rgba
                    .chunks_exact_mut(4)
                    .zip(bytes(mip, 0, pixels * 4)?.chunks_exact(4))
                {
                    dst.copy_from_slice(&[
                        bgra[2],
                        bgra[1],
                        bgra[0],
                        if format[1] == 0 { 255 } else { bgra[3] },
                    ]);
                }
            }
            _ => return Err("casc_unsupported"),
        }
        return Ok(Texture {
            width,
            height,
            rgba,
        });
    }
    Err("casc_limit")
}

fn palette(data: &[u8], mip: &[u8], depth: u8, output: &mut [u8]) -> CascResult<()> {
    let pixels = output.len() / 4;
    if !matches!(depth, 0 | 1 | 4 | 8) {
        return Err("casc_unsupported");
    }
    let table = bytes(data, 148, 1024)?;
    let colors = bytes(mip, 0, pixels)?;
    let alpha = bytes(mip, pixels, (pixels * depth as usize).div_ceil(8))?;
    for (i, dst) in output.chunks_exact_mut(4).enumerate() {
        let color = &table[usize::from(colors[i]) * 4..];
        let opacity = match depth {
            1 => {
                if (alpha[i / 8] >> (i % 8)) & 1 != 0 {
                    255
                } else {
                    0
                }
            }
            4 => ((alpha[i / 2] >> (i % 2 * 4)) & 15) * 17,
            8 => alpha[i],
            _ => 255,
        };
        dst.copy_from_slice(&[color[2], color[1], color[0], opacity]);
    }
    Ok(())
}

fn blocks(
    data: &[u8],
    width: usize,
    height: usize,
    depth: u8,
    encoding: u8,
    output: &mut [u8],
) -> CascResult<()> {
    let (len, decode): (usize, fn(&[u8], &mut [u8], usize)) = match (depth, encoding) {
        (0 | 1, 0) => (8, bcdec_rs::bc1),
        (4 | 8, 0 | 1) => (16, bcdec_rs::bc2),
        (4 | 8, 7) => (16, bcdec_rs::bc3),
        _ => return Err("casc_unsupported"),
    };
    let columns = width.div_ceil(4);
    let rows = height.div_ceil(4);
    let data = bytes(data, 0, columns * rows * len)?;
    let mut rgba = [0; 64];
    for (index, block) in data.chunks_exact(len).enumerate() {
        decode(block, &mut rgba, 16);
        let x = index % columns * 4;
        let y = index / columns * 4;
        let row_len = (width - x).min(4) * 4;
        for dy in 0..(height - y).min(4) {
            let start = ((y + dy) * width + x) * 4;
            output[start..start + row_len].copy_from_slice(&rgba[dy * 16..dy * 16 + row_len]);
        }
    }
    if depth == 0 {
        for pixel in output.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
    }
    Ok(())
}

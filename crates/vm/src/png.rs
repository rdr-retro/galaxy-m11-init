//! PNG decoder for APK drawables and BitmapFactory: every bit depth
//! (1/2/4/8/16), every colour type (gray, RGB, palette, gray+alpha,
//! RGBA), tRNS transparency and Adam7 interlacing. Uses the crate's
//! own inflate for the zlib IDAT stream. Also reads aapt's `npTc`
//! chunk: compiled nine-patches have no 1px marker border, their
//! stretch regions and padding live in that chunk. Unsupported or
//! corrupt files are errors with the exact cause, never guessed pixels.

use crate::inflate;

/// Nine-patch data from an `npTc` chunk (Res_png_9patch): stretch
/// segments as [start, end) pairs in pixels and content padding.
#[derive(Debug, Clone, PartialEq)]
pub struct NinePatchChunk {
    pub x_divs: Vec<u32>,
    pub y_divs: Vec<u32>,
    /// left, right, top, bottom (Res_png_9patch order).
    pub padding: [i32; 4],
}

#[derive(Debug, Clone, PartialEq)]
pub struct PngImage {
    pub width: usize,
    pub height: usize,
    /// ARGB pixels, row-major.
    pub pixels: Vec<u32>,
    /// Compiled nine-patch information, when the file has `npTc`.
    pub nine_patch: Option<NinePatchChunk>,
}

fn be32(d: &[u8], off: usize) -> Result<u32, String> {
    let b = d.get(off..off + 4).ok_or_else(|| "PNG truncado".to_string())?;
    Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// Parse an `npTc` chunk body (big-endian Res_png_9patch).
pub fn parse_nptc(chunk: &[u8]) -> Option<NinePatchChunk> {
    if chunk.len() < 32 {
        return None;
    }
    let (nx, ny) = (chunk[1] as usize, chunk[2] as usize);
    let nc = chunk[3] as usize;
    let need = 32 + 4 * (nx + ny + nc);
    if chunk.len() < need {
        return None;
    }
    let rd = |at: usize| u32::from_be_bytes([chunk[at], chunk[at + 1], chunk[at + 2], chunk[at + 3]]);
    let padding = [rd(12) as i32, rd(16) as i32, rd(20) as i32, rd(24) as i32];
    let x_divs = (0..nx).map(|i| rd(32 + 4 * i)).collect();
    let y_divs = (0..ny).map(|i| rd(32 + 4 * (nx + i))).collect();
    Some(NinePatchChunk { x_divs, y_divs, padding })
}

pub fn decode_png(data: &[u8]) -> Result<PngImage, String> {
    if data.get(..8) != Some(&[137, 80, 78, 71, 13, 10, 26, 10][..]) {
        return Err("no es PNG (firma)".into());
    }
    let mut pos = 8usize;
    let (mut width, mut height) = (0usize, 0usize);
    let (mut bit_depth, mut color_type, mut interlace) = (0u8, 0u8, 0u8);
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut transparency: Vec<u8> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();
    let mut nine_patch = None;
    while pos + 8 <= data.len() {
        let len = be32(data, pos)? as usize;
        let kind = data.get(pos + 4..pos + 8).ok_or("PNG truncado en chunk")?;
        let body = data
            .get(pos + 8..pos + 8 + len)
            .ok_or("PNG truncado en cuerpo de chunk")?;
        match kind {
            b"IHDR" => {
                width = be32(body, 0)? as usize;
                height = be32(body, 4)? as usize;
                bit_depth = *body.get(8).ok_or("IHDR corto")?;
                color_type = *body.get(9).ok_or("IHDR corto")?;
                interlace = *body.get(12).ok_or("IHDR corto")?;
            }
            b"PLTE" => {
                for rgb in body.chunks_exact(3) {
                    palette.push([rgb[0], rgb[1], rgb[2]]);
                }
            }
            b"tRNS" => transparency = body.to_vec(),
            b"npTc" => nine_patch = parse_nptc(body),
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        pos += 8 + len + 4; // length + type + body + CRC
    }
    if width == 0 || height == 0 {
        return Err("PNG sin IHDR".into());
    }
    if width > 16384 || height > 16384 {
        return Err(format!("PNG {width}x{height} demasiado grande"));
    }
    let channels = match color_type {
        0 => 1, // gray
        2 => 3, // RGB
        3 => 1, // palette
        4 => 2, // gray+alpha
        6 => 4, // RGBA
        other => return Err(format!("PNG color_type {other} no soportado")),
    };
    let valid_depth = match color_type {
        0 => matches!(bit_depth, 1 | 2 | 4 | 8 | 16),
        3 => matches!(bit_depth, 1 | 2 | 4 | 8),
        _ => matches!(bit_depth, 8 | 16),
    };
    if !valid_depth {
        return Err(format!("PNG bit_depth {bit_depth} inválido para color_type {color_type}"));
    }
    if interlace > 1 {
        return Err(format!("PNG entrelazado {interlace} desconocido"));
    }
    if idat.len() < 2 {
        return Err("PNG sin IDAT".into());
    }
    let bits_pp = channels * bit_depth as usize;
    let bpp = bits_pp.div_ceil(8); // filter unit, >= 1
    let row_bytes = |w: usize| (w * bits_pp).div_ceil(8);
    // Passes: (x0, y0, dx, dy) — one pass covering everything when
    // not interlaced, the 7 Adam7 passes otherwise.
    let passes: &[(usize, usize, usize, usize)] = if interlace == 1 {
        &[(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)]
    } else {
        &[(0, 0, 1, 1)]
    };
    let pass_dims: Vec<(usize, usize)> = passes
        .iter()
        .map(|&(x0, y0, dx, dy)| {
            let pw = if width > x0 { (width - x0).div_ceil(dx) } else { 0 };
            let ph = if height > y0 { (height - y0).div_ceil(dy) } else { 0 };
            (pw, ph)
        })
        .collect();
    let expected: usize = pass_dims
        .iter()
        .map(|&(pw, ph)| if pw == 0 || ph == 0 { 0 } else { (row_bytes(pw) + 1) * ph })
        .sum();
    let raw = inflate::inflate(&idat[2..], expected).map_err(|e| format!("PNG IDAT inflate: {e}"))?;
    if raw.len() < expected {
        return Err(format!("PNG datos cortos: {} de {expected} bytes", raw.len()));
    }
    let max_sample = ((1u32 << bit_depth.min(16)) - 1) as u32;
    // Sample `i` of a defiltered row, scaled to 0..=255 (palette
    // indices are returned raw).
    let sample = |row: &[u8], i: usize, raw_index: bool| -> u32 {
        match bit_depth {
            16 => row[i * 2] as u32, // high byte
            8 => row[i] as u32,
            d => {
                let d = d as usize;
                let bit = i * d;
                let byte = row[bit / 8];
                let shift = 8 - d - (bit % 8);
                let v = ((byte >> shift) as u32) & max_sample;
                if raw_index { v } else { v * 255 / max_sample }
            }
        }
    };
    // 16-bit grey/RGB transparent colour key compares full samples.
    let key16 = |row: &[u8], i: usize| -> u32 { ((row[i * 2] as u32) << 8) | row[i * 2 + 1] as u32 };
    let trns_u16 = |k: usize| -> Option<u32> {
        transparency.get(k * 2..k * 2 + 2).map(|b| ((b[0] as u32) << 8) | b[1] as u32)
    };
    let mut pixels = vec![0u32; width * height];
    let mut offset = 0usize;
    for (p, &(x0, y0, dx, dy)) in passes.iter().enumerate() {
        let (pw, ph) = pass_dims[p];
        if pw == 0 || ph == 0 {
            continue;
        }
        let stride = row_bytes(pw);
        let mut prev = vec![0u8; stride];
        let mut cur = vec![0u8; stride];
        for py in 0..ph {
            let base = offset + py * (stride + 1);
            let filter = raw[base];
            let line = &raw[base + 1..base + 1 + stride];
            for x in 0..stride {
                let left = if x >= bpp { cur[x - bpp] } else { 0 };
                let up = prev[x];
                let up_left = if x >= bpp { prev[x - bpp] } else { 0 };
                cur[x] = match filter {
                    0 => line[x],
                    1 => line[x].wrapping_add(left),
                    2 => line[x].wrapping_add(up),
                    3 => line[x].wrapping_add(((left as u16 + up as u16) / 2) as u8),
                    4 => line[x].wrapping_add(paeth(left, up, up_left)),
                    other => return Err(format!("PNG filtro {other} desconocido")),
                };
            }
            let y = y0 + py * dy;
            for px in 0..pw {
                let x = x0 + px * dx;
                let s = |c: usize| sample(&cur, px * channels + c, false);
                let argb = match color_type {
                    0 => {
                        let g = s(0);
                        let transparent = if bit_depth == 16 {
                            trns_u16(0) == Some(key16(&cur, px))
                        } else {
                            trns_u16(0).is_some_and(|k| k == sample(&cur, px, true))
                        };
                        let a = if transparent { 0 } else { 255 };
                        (a << 24) | (g << 16) | (g << 8) | g
                    }
                    2 => {
                        let (r, g, b) = (s(0), s(1), s(2));
                        let transparent = if transparency.len() >= 6 {
                            if bit_depth == 16 {
                                (0..3).all(|c| trns_u16(c) == Some(key16(&cur, px * 3 + c)))
                            } else {
                                (0..3).all(|c| trns_u16(c) == Some(sample(&cur, px * 3 + c, true)))
                            }
                        } else {
                            false
                        };
                        let a = if transparent { 0 } else { 255 };
                        (a << 24) | (r << 16) | (g << 8) | b
                    }
                    3 => {
                        let idx = sample(&cur, px, true) as usize;
                        let rgb = palette.get(idx).copied().unwrap_or([0, 0, 0]);
                        let alpha = transparency.get(idx).copied().unwrap_or(255) as u32;
                        (alpha << 24) | (rgb[0] as u32) << 16 | (rgb[1] as u32) << 8 | rgb[2] as u32
                    }
                    4 => {
                        let (g, a) = (s(0), s(1));
                        (a << 24) | (g << 16) | (g << 8) | g
                    }
                    _ => (s(3) << 24) | (s(0) << 16) | (s(1) << 8) | s(2),
                };
                pixels[y * width + x] = argb;
            }
            std::mem::swap(&mut prev, &mut cur);
        }
        offset += (stride + 1) * ph;
    }
    Ok(PngImage { width, height, pixels, nine_patch })
}

/// Raw nine-patch (1px marker border, what `GuiImage::nine_patch`
/// expects) from a compiled one: black marks on the top/left border
/// for the stretch segments and on the bottom/right border for the
/// content padding.
pub fn with_nine_patch_border(img: &PngImage, np: &NinePatchChunk) -> (usize, usize, Vec<u32>) {
    let (w, h) = (img.width + 2, img.height + 2);
    let mut px = vec![0u32; w * h];
    for y in 0..img.height {
        px[(y + 1) * w + 1..(y + 1) * w + 1 + img.width]
            .copy_from_slice(&img.pixels[y * img.width..(y + 1) * img.width]);
    }
    const MARK: u32 = 0xff00_0000;
    for pair in np.x_divs.chunks_exact(2) {
        for x in pair[0].min(img.width as u32)..pair[1].min(img.width as u32) {
            px[1 + x as usize] = MARK;
        }
    }
    for pair in np.y_divs.chunks_exact(2) {
        for y in pair[0].min(img.height as u32)..pair[1].min(img.height as u32) {
            px[(1 + y as usize) * w] = MARK;
        }
    }
    let [pl, pr, pt, pb] = np.padding;
    // Padding marks only when the chunk declares one (-1 = none).
    if pl >= 0 && pr >= 0 && pt >= 0 && pb >= 0 {
        let (x0, x1) = (pl.max(0) as usize, img.width.saturating_sub(pr.max(0) as usize));
        for x in x0..x1.max(x0) {
            px[(h - 1) * w + 1 + x] = MARK;
        }
        let (y0, y1) = (pt.max(0) as usize, img.height.saturating_sub(pb.max(0) as usize));
        for y in y0..y1.max(y0) {
            px[(1 + y) * w + w - 1] = MARK;
        }
    }
    (w, h, px)
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (a, b, c) = (a as i32, b as i32, c as i32);
    let p = a + b - c;
    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(kind: &[u8], body: &[u8]) -> Vec<u8> {
        let mut c = (body.len() as u32).to_be_bytes().to_vec();
        c.extend_from_slice(kind);
        c.extend_from_slice(body);
        c.extend_from_slice(&[0, 0, 0, 0]); // CRC not checked
        c
    }

    fn zlib_stored(data: &[u8]) -> Vec<u8> {
        let mut z = vec![0x78, 0x01];
        for (i, block) in data.chunks(65535).enumerate() {
            let last = (i + 1) * 65535 >= data.len();
            z.push(last as u8);
            let len = block.len() as u16;
            z.extend_from_slice(&len.to_le_bytes());
            z.extend_from_slice(&(!len).to_le_bytes());
            z.extend_from_slice(block);
        }
        z.extend_from_slice(&[0, 0, 0, 0]);
        z
    }

    fn png(w: u32, h: u32, depth: u8, ctype: u8, interlace: u8, raw: &[u8], extra: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![137, 80, 78, 71, 13, 10, 26, 10];
        let mut ihdr = w.to_be_bytes().to_vec();
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[depth, ctype, 0, 0, interlace]);
        out.extend(chunk(b"IHDR", &ihdr));
        for e in extra {
            out.extend_from_slice(e);
        }
        out.extend(chunk(b"IDAT", &zlib_stored(raw)));
        out.extend(chunk(b"IEND", &[]));
        out
    }

    #[test]
    fn one_bit_palette_with_transparency() {
        // 4x1, palette [red, blue], index 0 transparent: 1,0,1,1 -> 0b1011_0000
        let plte = chunk(b"PLTE", &[255, 0, 0, 0, 0, 255]);
        let trns = chunk(b"tRNS", &[0]);
        let img = decode_png(&png(4, 1, 1, 3, 0, &[0, 0b1011_0000], &[plte, trns])).unwrap();
        assert_eq!(img.pixels, vec![0xff00_00ff, 0x00ff_0000, 0xff00_00ff, 0xff00_00ff]);
    }

    #[test]
    fn four_bit_gray_scales_to_full_range() {
        let img = decode_png(&png(2, 1, 4, 0, 0, &[0, 0xf0], &[])).unwrap();
        assert_eq!(img.pixels, vec![0xffff_ffff, 0xff00_0000]);
    }

    #[test]
    fn sixteen_bit_rgba() {
        let raw = [0, 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xff, 0xff];
        let img = decode_png(&png(1, 1, 16, 6, 0, &raw, &[])).unwrap();
        assert_eq!(img.pixels, vec![0xff12_569a]);
    }

    #[test]
    fn adam7_interlaced_matches_plain() {
        // 3x3 gray 8-bit, values 0..9 placed by Adam7 passes.
        let vals: Vec<u8> = (0..9).map(|v| v * 20).collect();
        let mut plain = Vec::new();
        for y in 0..3 {
            plain.push(0);
            plain.extend_from_slice(&vals[y * 3..y * 3 + 3]);
        }
        let a = decode_png(&png(3, 3, 8, 0, 0, &plain, &[])).unwrap();
        // Adam7 passes for 3x3: p1 (0,0); p2 none; p3 none (y0=4);
        // p4 (2,0); p5 (0,2),(2,2); p6 (1,0),(1,2); p7 row 1: (0,1),(1,1),(2,1).
        let at = |x: usize, y: usize| vals[y * 3 + x];
        let mut inter = Vec::new();
        inter.extend_from_slice(&[0, at(0, 0)]);
        inter.extend_from_slice(&[0, at(2, 0)]);
        inter.extend_from_slice(&[0, at(0, 2), at(2, 2)]);
        inter.extend_from_slice(&[0, at(1, 0)]);
        inter.extend_from_slice(&[0, at(1, 2)]);
        inter.extend_from_slice(&[0, at(0, 1), at(1, 1), at(2, 1)]);
        let b = decode_png(&png(3, 3, 8, 0, 1, &inter, &[])).unwrap();
        assert_eq!(a.pixels, b.pixels);
    }

    #[test]
    fn nptc_becomes_marker_border() {
        let mut np = vec![0u8, 2, 2, 0];
        np.extend_from_slice(&[0; 8]);
        for v in [1i32, 1, 1, 1] {
            np.extend_from_slice(&v.to_be_bytes());
        }
        np.extend_from_slice(&[0; 4]);
        for v in [1u32, 3, 0, 4] {
            np.extend_from_slice(&v.to_be_bytes());
        }
        let raw: Vec<u8> = (0..4).flat_map(|_| [0u8, 9, 9, 9, 9]).collect();
        let img = decode_png(&png(4, 4, 8, 0, 0, &raw, &[chunk(b"npTc", &np)])).unwrap();
        let info = img.nine_patch.clone().unwrap();
        assert_eq!(info.x_divs, vec![1, 3]);
        let (w, h, px) = with_nine_patch_border(&img, &info);
        assert_eq!((w, h), (6, 6));
        assert_eq!(px[1], 0); // x=0 not stretchable
        assert_eq!(px[2], 0xff00_0000); // x=1 stretch
        assert_eq!(px[6], 0xff00_0000); // left border, y=0 stretch
        assert_eq!(px[5 * 6 + 2], 0xff00_0000); // bottom padding mark
    }
}

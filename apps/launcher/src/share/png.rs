//! A small PNG writer: the card as 8-bit RGB (it is opaque), each row
//! filtered the way that leaves it smallest, the whole compressed with
//! `miniz_oxide`'s zlib, every chunk with its CRC-32.

use super::raster::Canvas;

/// The CRC-32 (IEEE, reflected) PNG puts after every chunk.
pub fn crc32(parts: &[&[u8]]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0u32; 256];
        let mut n = 0;
        while n < 256 {
            let mut c = n as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
                k += 1;
            }
            table[n] = c;
            n += 1;
        }
        table
    };
    let mut c = 0xFFFF_FFFFu32;
    for part in parts {
        for &b in *part {
            c = TABLE[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
        }
    }
    c ^ 0xFFFF_FFFF
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32(&[kind, data]).to_be_bytes());
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i16::from(a) + i16::from(b) - i16::from(c);
    let (pa, pb, pc) = (
        (p - i16::from(a)).abs(),
        (p - i16::from(b)).abs(),
        (p - i16::from(c)).abs(),
    );
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// `row` filtered by `kind` against the row above (`prev`), `bpp` bytes a
/// pixel.
fn filter(kind: u8, row: &[u8], prev: &[u8], bpp: usize, out: &mut Vec<u8>) {
    out.push(kind);
    for i in 0..row.len() {
        let a = if i >= bpp { row[i - bpp] } else { 0 };
        let b = prev[i];
        let c = if i >= bpp { prev[i - bpp] } else { 0 };
        let pred = match kind {
            0 => 0,
            1 => a,
            2 => b,
            3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
            _ => paeth(a, b, c),
        };
        out.push(row[i].wrapping_sub(pred));
    }
}

/// The canvas as a PNG file's bytes (RGB, alpha left out: the card is
/// opaque).
pub fn encode(canvas: &Canvas) -> Vec<u8> {
    let (w, h) = (canvas.width as usize, canvas.height as usize);
    let stride = w * 3;
    let rgb: Vec<u8> = canvas
        .rgba
        .chunks_exact(4)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    let zero = vec![0u8; stride];
    let mut raw = Vec::with_capacity((stride + 1) * h);
    let mut trial = Vec::with_capacity(stride + 1);
    for y in 0..h {
        let row = &rgb[y * stride..(y + 1) * stride];
        let prev = if y > 0 {
            &rgb[(y - 1) * stride..y * stride]
        } else {
            &zero[..]
        };
        // The filter whose bytes, read as signed, sum smallest (the
        // heuristic the PNG specification suggests).
        let mut best: Option<(u64, u8)> = None;
        for kind in 0..5u8 {
            trial.clear();
            filter(kind, row, prev, 3, &mut trial);
            let cost: u64 = trial[1..]
                .iter()
                .map(|&b| u64::from((b as i8).unsigned_abs()))
                .sum();
            if best.is_none_or(|(c, _)| cost < c) {
                best = Some((cost, kind));
            }
        }
        filter(best.map_or(0, |b| b.1), row, prev, 3, &mut raw);
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&canvas.width.to_be_bytes());
    ihdr.extend_from_slice(&canvas.height.to_be_bytes());
    // 8 bits, RGB, deflate, adaptive filters, not interlaced.
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    // sRGB, perceptual: the card's colours are the launcher's sRGB ones.
    chunk(&mut out, b"sRGB", &[0]);
    let mut text = b"Software\0".to_vec();
    text.extend_from_slice(b"LarpCity V2 launcher");
    chunk(&mut out, b"tEXt", &text);
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
    chunk(&mut out, b"IDAT", &packed);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A PNG read back the long way: its signature, every chunk's CRC, the
    /// header, the inflated rows unfiltered. Gives the size and RGB bytes.
    pub fn decode(png: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
        if png.get(..8) != Some(b"\x89PNG\r\n\x1a\n") {
            return Err("no PNG signature".into());
        }
        let mut at = 8;
        let (mut w, mut h) = (0u32, 0u32);
        let mut idat = Vec::new();
        let mut kinds = Vec::new();
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            let kind: [u8; 4] = png[at + 4..at + 8].try_into().unwrap();
            let data = &png[at + 8..at + 8 + len];
            let crc = u32::from_be_bytes(png[at + 8 + len..at + 12 + len].try_into().unwrap());
            if crc != crc32(&[&kind, data]) {
                return Err(format!("bad CRC on {}", String::from_utf8_lossy(&kind)));
            }
            match &kind {
                b"IHDR" => {
                    w = u32::from_be_bytes(data[0..4].try_into().unwrap());
                    h = u32::from_be_bytes(data[4..8].try_into().unwrap());
                    if data[8..13] != [8, 2, 0, 0, 0] {
                        return Err("not 8-bit RGB".into());
                    }
                }
                b"IDAT" => idat.extend_from_slice(data),
                _ => {}
            }
            kinds.push(kind);
            at += 12 + len;
        }
        if kinds.first() != Some(b"IHDR") || kinds.last() != Some(b"IEND") {
            return Err("chunks out of order".into());
        }
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&idat)
            .map_err(|e| format!("inflate: {e:?}"))?;
        let stride = w as usize * 3;
        if raw.len() != (stride + 1) * h as usize {
            return Err(format!("{} bytes inflated", raw.len()));
        }
        let mut rgb = vec![0u8; stride * h as usize];
        for y in 0..h as usize {
            let kind = raw[y * (stride + 1)];
            let line = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
            for i in 0..stride {
                let a = if i >= 3 { rgb[y * stride + i - 3] } else { 0 };
                let b = if y > 0 { rgb[(y - 1) * stride + i] } else { 0 };
                let c = if i >= 3 && y > 0 {
                    rgb[(y - 1) * stride + i - 3]
                } else {
                    0
                };
                let pred = match kind {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                    4 => paeth(a, b, c),
                    k => return Err(format!("filter {k}")),
                };
                rgb[y * stride + i] = line[i].wrapping_add(pred);
            }
        }
        Ok((w, h, rgb))
    }

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(&[b"123456789"]), 0xCBF4_3926);
        assert_eq!(crc32(&[b"1234", b"56789"]), 0xCBF4_3926);
        assert_eq!(crc32(&[b"IEND"]), 0xAE42_6082);
    }

    #[test]
    fn a_picture_survives_its_png() {
        // Rows that favour each filter: flat, a ramp across, a ramp down,
        // and noise.
        let (w, h) = (37u32, 23u32);
        let mut c = Canvas::new(w, h, [14, 13, 12]);
        let mut seed = 0x1234_5678u32;
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let px = match y % 4 {
                    0 => [14, 13, 12],
                    1 => [(x * 6) as u8, 100, 200],
                    2 => [(y * 9) as u8, (x * 3) as u8, 7],
                    _ => [(seed >> 24) as u8, (seed >> 16) as u8, (seed >> 8) as u8],
                };
                c.rgba[i..i + 3].copy_from_slice(&px);
            }
        }
        let png = encode(&c);
        let (dw, dh, rgb) = decode(&png).unwrap();
        assert_eq!((dw, dh), (w, h));
        let want: Vec<u8> = c
            .rgba
            .chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        assert_eq!(rgb, want);
    }

    #[test]
    fn a_damaged_chunk_is_caught() {
        let png = encode(&Canvas::new(4, 4, [1, 2, 3]));
        let mut bad = png.clone();
        let at = bad.len() - 20;
        bad[at] ^= 0xFF;
        assert!(decode(&bad).is_err());
        assert!(decode(&png).is_ok());
    }
}

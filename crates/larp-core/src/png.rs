//! A small PNG writer: 8-bit RGB, each row filtered by the filter that
//! leaves it smallest (PNG's own rule of thumb, the least sum of the
//! filtered bytes read as signed), compressed with zlib-rs (pure Rust, in
//! the workspace already), chunks closed with their CRC-32.
//!
//! And the back buffer's texels as 8-bit sRGB: 8-bit colour as it is,
//! 10-bit colour rounded to 8, and HDR (HDR10's PQ in BT.2020, or scRGB's
//! linear half floats) brought back to SDR with the paper white at white,
//! highlights above it rolled off rather than cut (so paper white itself lands a
//! shade under 255), then sRGB-encoded.

/// PNG's signature.
const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// The CRC-32 PNG closes each chunk with (ISO 3309, reflected 0xEDB88320).
pub fn crc32(bytes: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (n, slot) in t.iter_mut().enumerate() {
            let mut c = n as u32;
            for _ in 0..8 {
                c = (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg());
            }
            *slot = c;
        }
        t
    });
    let mut crc = !0u32;
    for &b in bytes {
        crc = table[((crc ^ u32::from(b)) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

/// Appends a chunk: its length, kind, data and CRC (of kind and data).
fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend((data.len() as u32).to_be_bytes());
    let start = png.len();
    png.extend(kind);
    png.extend(data);
    let crc = crc32(&png[start..]);
    png.extend(crc.to_be_bytes());
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (ia, ib, ic) = (i16::from(a), i16::from(b), i16::from(c));
    let p = ia + ib - ic;
    let (pa, pb, pc) = ((p - ia).abs(), (p - ib).abs(), (p - ic).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Row `row` filtered by filter `kind` (0 none, 1 sub, 2 up, 3 average,
/// 4 Paeth) against the row above, `bpp` bytes a pixel, into `out`.
fn filter_row(kind: u8, row: &[u8], above: &[u8], bpp: usize, out: &mut Vec<u8>) {
    out.clear();
    out.push(kind);
    for i in 0..row.len() {
        let a = if i >= bpp { row[i - bpp] } else { 0 };
        let b = above[i];
        let c = if i >= bpp { above[i - bpp] } else { 0 };
        let x = row[i];
        out.push(match kind {
            0 => x,
            1 => x.wrapping_sub(a),
            2 => x.wrapping_sub(b),
            3 => x.wrapping_sub(((u16::from(a) + u16::from(b)) / 2) as u8),
            _ => x.wrapping_sub(paeth(a, b, c)),
        });
    }
}

/// PNG's heuristic: the filtered row whose bytes, read as signed, sum
/// smallest in magnitude.
fn cost(filtered: &[u8]) -> u64 {
    filtered[1..].iter().map(|&v| u64::from((v as i8).unsigned_abs())).sum()
}

/// An 8-bit RGB PNG of `width` x `height` from rows of `rgb` packed tight
/// (3 bytes a pixel, `width * 3` a row). `None` if the sizes disagree or
/// the compressor fails.
pub fn encode_rgb8(width: u32, height: u32, rgb: &[u8]) -> Option<Vec<u8>> {
    let stride = width as usize * 3;
    if width == 0 || height == 0 || rgb.len() != stride * height as usize {
        return None;
    }
    let mut raw = Vec::with_capacity((stride + 1) * height as usize);
    let zero = vec![0u8; stride];
    let (mut best, mut trial) = (Vec::with_capacity(stride + 1), Vec::with_capacity(stride + 1));
    for y in 0..height as usize {
        let row = &rgb[y * stride..][..stride];
        let above = if y == 0 { &zero[..] } else { &rgb[(y - 1) * stride..][..stride] };
        filter_row(0, row, above, 3, &mut best);
        let mut best_cost = cost(&best);
        for kind in 1..=4 {
            filter_row(kind, row, above, 3, &mut trial);
            let c = cost(&trial);
            if c < best_cost {
                best_cost = c;
                std::mem::swap(&mut best, &mut trial);
            }
        }
        raw.extend_from_slice(&best);
    }
    let mut compressed = vec![0u8; zlib_rs::compress_bound(raw.len())];
    let (idat, rc) = zlib_rs::compress_slice(&mut compressed, &raw, zlib_rs::DeflateConfig::new(6));
    if rc != zlib_rs::ReturnCode::Ok {
        return None;
    }
    let mut png = Vec::with_capacity(idat.len() + 64);
    png.extend(SIGNATURE);
    let mut header = Vec::with_capacity(13);
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]); // 8 bits, RGB, deflate, adaptive filters, no interlace
    chunk(&mut png, b"IHDR", &header);
    // sRGB, perceptual: the pixels are sRGB already.
    chunk(&mut png, b"sRGB", &[0]);
    chunk(&mut png, b"IDAT", idat);
    chunk(&mut png, b"IEND", &[]);
    Some(png)
}

/// How a back buffer's texels are laid out and what their values mean.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Texels {
    /// 8-bit RGBA, display values (UNORM or UNORM_SRGB alike).
    Rgba8,
    /// 8-bit BGRA, display values.
    Bgra8,
    /// 10-bit RGB, 2-bit alpha, SDR display values.
    Rgb10a2,
    /// 10-bit RGB in HDR10: PQ-encoded nits in BT.2020; `paper_white` nits
    /// is SDR's white.
    Rgb10a2Pq { paper_white: f32 },
    /// Half-float RGBA in scRGB: linear BT.709, 1.0 = 80 nits.
    Rgba16fScRgb { paper_white: f32 },
}

impl Texels {
    pub fn bytes(self) -> usize {
        match self {
            Texels::Rgba16fScRgb { .. } => 8,
            _ => 4,
        }
    }
}

/// An IEEE half float's value.
pub fn half(h: u16) -> f32 {
    let (sign, exp, man) = (h >> 15, i32::from((h >> 10) & 0x1f), f32::from(h & 0x3ff));
    let v = match exp {
        0 => man * 2f32.powi(-24),
        31 if man == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        e => (1.0 + man / 1024.0) * 2f32.powi(e - 15),
    };
    if sign == 1 { -v } else { v }
}

/// SMPTE ST 2084: a PQ-encoded value (0 to 1) as nits.
pub fn pq_to_nits(e: f32) -> f32 {
    const M1: f32 = 2610.0 / 16384.0;
    const M2: f32 = 2523.0 / 4096.0 * 128.0;
    const C1: f32 = 3424.0 / 4096.0;
    const C2: f32 = 2413.0 / 4096.0 * 32.0;
    const C3: f32 = 2392.0 / 4096.0 * 32.0;
    let p = e.clamp(0.0, 1.0).powf(1.0 / M2);
    let num = (p - C1).max(0.0);
    let den = C2 - C3 * p;
    10_000.0 * (num / den).powf(1.0 / M1)
}

/// BT.2020 linear RGB to BT.709 linear RGB (both D65).
pub fn bt2020_to_bt709([r, g, b]: [f32; 3]) -> [f32; 3] {
    [
        1.660_491 * r - 0.587_641_1 * g - 0.072_849_9 * b,
        -0.124_550_5 * r + 1.132_899_9 * g - 0.008_349_4 * b,
        -0.018_150_8 * r - 0.100_578_9 * g + 1.118_729_7 * b,
    ]
}

/// SDR's range from a linear value relative to white: as it is up to
/// [`KNEE`], then rolled off towards 1 (the same slope at the knee), so
/// highlights keep some shape instead of clipping.
pub fn roll_off(v: f32) -> f32 {
    const KNEE: f32 = 0.9;
    if !v.is_finite() {
        return if v > 0.0 { 1.0 } else { 0.0 };
    }
    if v <= KNEE {
        return v.max(0.0);
    }
    let room = 1.0 - KNEE;
    KNEE + room * (1.0 - (-(v - KNEE) / room).exp())
}

/// A linear value (0 to 1) sRGB-encoded to 8 bits.
pub fn srgb8(linear: f32) -> u8 {
    let v = linear.clamp(0.0, 1.0);
    let e = if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (e * 255.0 + 0.5) as u8
}

/// A linear BT.709 colour relative to SDR white as 8-bit sRGB.
fn hdr_pixel(rgb: [f32; 3]) -> [u8; 3] {
    rgb.map(|c| srgb8(roll_off(c)))
}

/// `width` x `height` texels of `rows` (`pitch` bytes apart) as 8-bit sRGB
/// RGB packed tight; `None` if `rows` is short.
pub fn to_rgb8(texels: Texels, width: u32, height: u32, pitch: usize, rows: &[u8]) -> Option<Vec<u8>> {
    let (w, h) = (width as usize, height as usize);
    let bytes = texels.bytes();
    if w * bytes > pitch || h == 0 || rows.len() < pitch * (h - 1) + w * bytes {
        return None;
    }
    let mut out = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        let row = &rows[y * pitch..][..w * bytes];
        match texels {
            Texels::Rgba8 => row.chunks_exact(4).for_each(|p| out.extend_from_slice(&p[..3])),
            Texels::Bgra8 => row.chunks_exact(4).for_each(|p| out.extend([p[2], p[1], p[0]])),
            Texels::Rgb10a2 => {
                for p in row.chunks_exact(4) {
                    let v = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                    out.extend([0, 10, 20].map(|s| (((v >> s) & 0x3ff) * 255 + 511) / 1023).map(|c| c as u8));
                }
            }
            Texels::Rgb10a2Pq { paper_white } => {
                let white = paper_white.max(1.0);
                for p in row.chunks_exact(4) {
                    let v = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                    let nits = [0, 10, 20].map(|s| pq_to_nits(((v >> s) & 0x3ff) as f32 / 1023.0));
                    out.extend(hdr_pixel(bt2020_to_bt709(nits.map(|n| n / white))));
                }
            }
            Texels::Rgba16fScRgb { paper_white } => {
                let scale = 80.0 / paper_white.max(1.0);
                for p in row.chunks_exact(8) {
                    let c = [0, 2, 4].map(|i| half(u16::from_le_bytes([p[i], p[i + 1]])) * scale);
                    out.extend(hdr_pixel(c));
                }
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The chunks of a PNG, each's CRC checked: (kind, data).
    fn chunks(png: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
        assert_eq!(&png[..8], SIGNATURE);
        let mut at = 8;
        let mut out = Vec::new();
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            let kind: [u8; 4] = png[at + 4..at + 8].try_into().unwrap();
            let data = png[at + 8..at + 8 + len].to_vec();
            let crc = u32::from_be_bytes(png[at + 8 + len..at + 12 + len].try_into().unwrap());
            assert_eq!(crc, crc32(&png[at + 4..at + 8 + len]), "chunk {:?}'s CRC", std::str::from_utf8(&kind));
            out.push((kind, data));
            at += 12 + len;
        }
        out
    }

    /// Undoes the row filters: the picture's RGB rows again.
    fn unfilter(raw: &[u8], width: usize, height: usize) -> Vec<u8> {
        let stride = width * 3;
        let mut out = vec![0u8; stride * height];
        for y in 0..height {
            let line = &raw[y * (stride + 1)..][..stride + 1];
            for i in 0..stride {
                let a = if i >= 3 { out[y * stride + i - 3] } else { 0 };
                let b = if y > 0 { out[(y - 1) * stride + i] } else { 0 };
                let c = if y > 0 && i >= 3 { out[(y - 1) * stride + i - 3] } else { 0 };
                let x = line[1 + i];
                out[y * stride + i] = match line[0] {
                    0 => x,
                    1 => x.wrapping_add(a),
                    2 => x.wrapping_add(b),
                    3 => x.wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                    4 => x.wrapping_add(paeth(a, b, c)),
                    f => panic!("filter {f}"),
                };
            }
        }
        out
    }

    #[test]
    fn crc_matches_the_standards_check_values() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b"IEND"), 0xae42_6082);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn a_picture_decodes_back_to_its_pixels() {
        let (w, h) = (37usize, 23usize);
        // A gradient, some noise and flat parts: every filter gets a turn.
        let mut rgb = Vec::with_capacity(w * h * 3);
        let mut seed = 0x1234_5678u32;
        for y in 0..h {
            for x in 0..w {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (seed >> 24) as u8;
                rgb.extend([(x * 7) as u8, (y * 11) as u8, if y % 3 == 0 { 200 } else { noise }]);
            }
        }
        let png = encode_rgb8(w as u32, h as u32, &rgb).unwrap();
        let chunks = chunks(&png);
        let kinds: Vec<&[u8; 4]> = chunks.iter().map(|(k, _)| k).collect();
        assert_eq!(kinds, [b"IHDR", b"sRGB", b"IDAT", b"IEND"]);
        let ihdr = &chunks[0].1;
        assert_eq!(u32::from_be_bytes(ihdr[0..4].try_into().unwrap()), w as u32);
        assert_eq!(u32::from_be_bytes(ihdr[4..8].try_into().unwrap()), h as u32);
        assert_eq!(&ihdr[8..], &[8, 2, 0, 0, 0]);
        let idat = &chunks[2].1;
        // A zlib stream: CMF 0x78 and a header check that divides by 31.
        assert_eq!(idat[0], 0x78);
        assert_eq!((u16::from(idat[0]) << 8 | u16::from(idat[1])) % 31, 0);
        let mut raw = vec![0u8; (w * 3 + 1) * h];
        let (got, rc) = zlib_rs::decompress_slice(&mut raw, idat, zlib_rs::InflateConfig::default());
        assert_eq!(rc, zlib_rs::ReturnCode::Ok);
        assert_eq!(got.len(), (w * 3 + 1) * h);
        assert_eq!(unfilter(&raw, w, h), rgb);
    }

    #[test]
    fn sizes_that_disagree_give_nothing() {
        assert_eq!(encode_rgb8(2, 2, &[0; 11]), None);
        assert_eq!(encode_rgb8(0, 2, &[]), None);
    }

    #[test]
    fn half_floats_read_as_ieee_says() {
        assert_eq!(half(0x3c00), 1.0);
        assert_eq!(half(0xc000), -2.0);
        assert_eq!(half(0x7bff), 65_504.0);
        assert_eq!(half(0x0001), 2f32.powi(-24));
        assert_eq!(half(0x3800), 0.5);
        assert!(half(0x7c00).is_infinite());
        assert!(half(0x7e00).is_nan());
    }

    #[test]
    fn pq_reads_its_ends_and_a_known_level() {
        assert_eq!(pq_to_nits(0.0), 0.0);
        assert!((pq_to_nits(1.0) - 10_000.0).abs() < 0.5);
        // 100 nits is PQ 0.5081 (ITU-R BT.2100's tables).
        assert!((pq_to_nits(0.508_08) - 100.0).abs() < 0.1, "{}", pq_to_nits(0.508_08));
    }

    #[test]
    fn white_and_black_stay_white_and_black() {
        assert_eq!(srgb8(0.0), 0);
        assert_eq!(srgb8(1.0), 255);
        // sRGB's 128 is linear 0.2159.
        assert_eq!(srgb8(0.2159), 128);
        // The roll-off keeps what is below its knee and never reaches 1.
        assert_eq!(roll_off(0.5), 0.5);
        assert!(roll_off(4.0) <= 1.0 && roll_off(4.0) > 0.99);
        assert!(roll_off(0.95) > 0.93 && roll_off(0.95) < 0.95);
        // Paper white itself lands a little under white: room for highlights.
        assert_eq!(srgb8(roll_off(1.0)), 251);
        assert_eq!(roll_off(-1.0), 0.0);
        assert_eq!(roll_off(f32::NAN), 0.0);
    }

    #[test]
    fn eight_and_ten_bit_texels_convert_as_they_are() {
        let rgba = [10u8, 20, 30, 255, 40, 50, 60, 255];
        assert_eq!(to_rgb8(Texels::Rgba8, 2, 1, 8, &rgba).unwrap(), [10, 20, 30, 40, 50, 60]);
        assert_eq!(to_rgb8(Texels::Bgra8, 2, 1, 8, &rgba).unwrap(), [30, 20, 10, 60, 50, 40]);
        // 10-bit: 1023 is 255, 0 is 0, 512 rounds to 128.
        let v: u32 = 1023 | (512 << 10) | (3 << 30);
        assert_eq!(to_rgb8(Texels::Rgb10a2, 1, 1, 4, &v.to_le_bytes()).unwrap(), [255, 128, 0]);
        // Rows `pitch` apart, the padding skipped.
        let rows = [1u8, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8];
        assert_eq!(to_rgb8(Texels::Rgba8, 1, 2, 8, &rows).unwrap(), [1, 2, 3, 5, 6, 7]);
        assert_eq!(to_rgb8(Texels::Rgba8, 1, 3, 8, &rows), None);
    }

    #[test]
    fn hdr_texels_put_paper_white_at_white() {
        // scRGB: paper white 160 nits is 2.0 (0x4000); black is 0.
        let mut px = Vec::new();
        for h in [0x4000u16, 0x4000, 0x4000, 0x3c00, 0, 0, 0, 0] {
            px.extend(h.to_le_bytes());
        }
        let got = to_rgb8(Texels::Rgba16fScRgb { paper_white: 160.0 }, 1, 1, 8, &px).unwrap();
        // White, rolled off a little short of 1.
        assert_eq!(got, [251, 251, 251]);
        px[..8].copy_from_slice(&[0; 8]);
        assert_eq!(to_rgb8(Texels::Rgba16fScRgb { paper_white: 160.0 }, 1, 1, 8, &px).unwrap(), [0, 0, 0]);
        // PQ: a grey at 100 nits with paper white 100 is white; black is black;
        // a pure BT.2020 red stays red (no green or blue).
        let code = (0.508_08f32 * 1023.0).round() as u32;
        let grey = code | (code << 10) | (code << 20);
        let got = to_rgb8(Texels::Rgb10a2Pq { paper_white: 100.0 }, 1, 1, 4, &grey.to_le_bytes()).unwrap();
        assert!(got.iter().all(|&c| (250..=252).contains(&c)), "{got:?}");
        assert_eq!(to_rgb8(Texels::Rgb10a2Pq { paper_white: 100.0 }, 1, 1, 4, &0u32.to_le_bytes()).unwrap(), [0, 0, 0]);
        let red = to_rgb8(Texels::Rgb10a2Pq { paper_white: 100.0 }, 1, 1, 4, &code.to_le_bytes()).unwrap();
        assert!(red[0] > 200 && red[1] == 0 && red[2] == 0, "{red:?}");
    }
}

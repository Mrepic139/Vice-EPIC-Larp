//! A QR code encoder (ISO/IEC 18004), as small as the phone-map link needs:
//! byte mode, error correction L or M, versions 1 to 10. The tests check it
//! module for module against codes made by an independent encoder.

/// How much of the code may be damaged and still read: L about 7%, M about
/// 15%.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ecc {
    L,
    M,
}

impl Ecc {
    fn index(self) -> usize {
        match self {
            Ecc::L => 0,
            Ecc::M => 1,
        }
    }

    /// The two bits the format information gives the level.
    fn format_bits(self) -> u32 {
        match self {
            Ecc::L => 1,
            Ecc::M => 0,
        }
    }
}

pub const MAX_VERSION: usize = 10;

/// Per version, per level (L, M): error-correction codewords per block, then
/// the two groups of blocks as (count, data codewords per block).
const BLOCKS: [[(usize, usize, usize, usize, usize); 2]; MAX_VERSION] = [
    [(7, 1, 19, 0, 0), (10, 1, 16, 0, 0)],
    [(10, 1, 34, 0, 0), (16, 1, 28, 0, 0)],
    [(15, 1, 55, 0, 0), (26, 1, 44, 0, 0)],
    [(20, 1, 80, 0, 0), (18, 2, 32, 0, 0)],
    [(26, 1, 108, 0, 0), (24, 2, 43, 0, 0)],
    [(18, 2, 68, 0, 0), (16, 4, 27, 0, 0)],
    [(20, 2, 78, 0, 0), (18, 4, 31, 0, 0)],
    [(24, 2, 97, 0, 0), (22, 2, 38, 2, 39)],
    [(30, 2, 116, 0, 0), (22, 3, 36, 2, 37)],
    [(18, 2, 68, 2, 69), (26, 4, 43, 1, 44)],
];

/// The centres of the alignment patterns, by version (rows and columns alike).
const ALIGN: [&[usize]; MAX_VERSION] = [
    &[],
    &[6, 18],
    &[6, 22],
    &[6, 26],
    &[6, 30],
    &[6, 34],
    &[6, 22, 38],
    &[6, 24, 42],
    &[6, 26, 46],
    &[6, 28, 50],
];

fn data_codewords(version: usize, ecc: Ecc) -> usize {
    let (_, n1, d1, n2, d2) = BLOCKS[version - 1][ecc.index()];
    n1 * d1 + n2 * d2
}

/// How many bytes fit in `version` at `ecc` (byte mode).
pub fn capacity(version: usize, ecc: Ecc) -> usize {
    let count_bits = if version < 10 { 8 } else { 16 };
    (data_codewords(version, ecc) * 8 - 4 - count_bits) / 8
}

/// A finished code: `size` x `size` modules, dark or light. Draw it with a
/// light margin of four modules around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Qr {
    size: usize,
    #[cfg(test)]
    version: usize,
    #[cfg(test)]
    mask: u8,
    dark: Vec<bool>,
}

impl Qr {
    /// `data` in the smallest version that holds it, with the mask that scores
    /// best; None when it is longer than version 10 holds.
    pub fn encode(data: &[u8], ecc: Ecc) -> Option<Qr> {
        let version = (1..=MAX_VERSION).find(|&v| capacity(v, ecc) >= data.len())?;
        Self::encode_with(data, ecc, version, None)
    }

    /// `data` in `version`, with `mask` (0 to 7) or the best one.
    pub fn encode_with(data: &[u8], ecc: Ecc, version: usize, mask: Option<u8>) -> Option<Qr> {
        if !(1..=MAX_VERSION).contains(&version)
            || data.len() > capacity(version, ecc)
            || mask.is_some_and(|m| m > 7)
        {
            return None;
        }
        let codewords = interleave(&data_bits(data, version, ecc), version, ecc);
        let mut m = Matrix::new(version);
        m.function_patterns(ecc);
        m.place(&codewords);
        let mask = mask.unwrap_or_else(|| {
            (0..8u8)
                .min_by_key(|&k| {
                    let mut trial = m.clone();
                    trial.apply_mask(k);
                    trial.format(ecc, k);
                    penalty(trial.size, &trial.dark)
                })
                .unwrap_or(0)
        });
        m.apply_mask(mask);
        m.format(ecc, mask);
        Some(Qr {
            size: m.size,
            #[cfg(test)]
            version,
            #[cfg(test)]
            mask,
            dark: m.dark,
        })
    }

    pub fn size(&self) -> usize {
        self.size
    }

    #[cfg(test)]
    pub fn version(&self) -> usize {
        self.version
    }

    #[cfg(test)]
    pub fn mask(&self) -> u8 {
        self.mask
    }

    /// Whether the module at column `x`, row `y` is dark (outside: light).
    pub fn dark(&self, x: usize, y: usize) -> bool {
        x < self.size && y < self.size && self.dark[y * self.size + x]
    }
}

/// The data codewords: byte mode, the count, the bytes, the terminator and
/// the pad bytes.
fn data_bits(data: &[u8], version: usize, ecc: Ecc) -> Vec<u8> {
    let mut bits = Bits::default();
    bits.push(0b0100, 4);
    bits.push(data.len() as u32, if version < 10 { 8 } else { 16 });
    for &b in data {
        bits.push(u32::from(b), 8);
    }
    let room = data_codewords(version, ecc) * 8;
    let terminator = (room - bits.len).min(4);
    bits.push(0, terminator);
    let to_byte = (8 - bits.len % 8) % 8;
    bits.push(0, to_byte);
    let mut out = bits.bytes;
    for pad in [0xEC, 0x11].into_iter().cycle() {
        if out.len() >= data_codewords(version, ecc) {
            break;
        }
        out.push(pad);
    }
    out
}

#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    len: usize,
}

impl Bits {
    fn push(&mut self, value: u32, count: usize) {
        for i in (0..count).rev() {
            if self.len.is_multiple_of(8) {
                self.bytes.push(0);
            }
            if (value >> i) & 1 == 1 {
                let last = self.bytes.len() - 1;
                self.bytes[last] |= 0x80 >> (self.len % 8);
            }
            self.len += 1;
        }
    }
}

/// Multiplication in GF(256) modulo x^8 + x^4 + x^3 + x^2 + 1.
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut out = 0u8;
    while b != 0 {
        if b & 1 == 1 {
            out ^= a;
        }
        let carry = a & 0x80 != 0;
        a <<= 1;
        if carry {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    out
}

/// The Reed-Solomon generator polynomial of `degree`, highest term left off
/// (it is 1), from the next-highest down.
fn rs_generator(degree: usize) -> Vec<u8> {
    let mut g = vec![0u8; degree];
    g[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            g[j] = gf_mul(g[j], root);
            if j + 1 < degree {
                g[j] ^= g[j + 1];
            }
        }
        root = gf_mul(root, 2);
    }
    g
}

fn rs_remainder(data: &[u8], generator: &[u8]) -> Vec<u8> {
    let mut rem = vec![0u8; generator.len()];
    for &b in data {
        let factor = b ^ rem[0];
        rem.remove(0);
        rem.push(0);
        for (r, &g) in rem.iter_mut().zip(generator) {
            *r ^= gf_mul(g, factor);
        }
    }
    rem
}

/// The data split into blocks, each with its error correction, then read
/// across the blocks: every block's first codeword, then every second...
fn interleave(data: &[u8], version: usize, ecc: Ecc) -> Vec<u8> {
    let (ec, n1, d1, n2, d2) = BLOCKS[version - 1][ecc.index()];
    let generator = rs_generator(ec);
    let mut blocks: Vec<(&[u8], Vec<u8>)> = Vec::with_capacity(n1 + n2);
    let mut at = 0;
    for len in std::iter::repeat_n(d1, n1).chain(std::iter::repeat_n(d2, n2)) {
        let block = &data[at..at + len];
        at += len;
        blocks.push((block, rs_remainder(block, &generator)));
    }
    let mut out = Vec::with_capacity(data.len() + ec * blocks.len());
    for i in 0..d1.max(d2) {
        for (block, _) in &blocks {
            if let Some(&b) = block.get(i) {
                out.push(b);
            }
        }
    }
    for i in 0..ec {
        for (_, ecw) in &blocks {
            out.push(ecw[i]);
        }
    }
    out
}

#[derive(Clone)]
struct Matrix {
    size: usize,
    version: usize,
    dark: Vec<bool>,
    function: Vec<bool>,
}

impl Matrix {
    fn new(version: usize) -> Self {
        let size = 17 + 4 * version;
        Self {
            size,
            version,
            dark: vec![false; size * size],
            function: vec![false; size * size],
        }
    }

    fn set_function(&mut self, x: usize, y: usize, dark: bool) {
        let i = y * self.size + x;
        self.dark[i] = dark;
        self.function[i] = true;
    }

    fn function_patterns(&mut self, ecc: Ecc) {
        let size = self.size;
        for i in 0..size {
            self.set_function(6, i, i % 2 == 0);
            self.set_function(i, 6, i % 2 == 0);
        }
        for (cx, cy) in [(3, 3), (size - 4, 3), (3, size - 4)] {
            for dy in -4i32..=4 {
                for dx in -4i32..=4 {
                    let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                    if (0..size as i32).contains(&x) && (0..size as i32).contains(&y) {
                        let d = dx.abs().max(dy.abs());
                        self.set_function(x as usize, y as usize, d != 2 && d != 4);
                    }
                }
            }
        }
        let centres = ALIGN[self.version - 1];
        let last = centres.len().saturating_sub(1);
        for (i, &cy) in centres.iter().enumerate() {
            for (j, &cx) in centres.iter().enumerate() {
                let on_finder =
                    (i == 0 && j == 0) || (i == 0 && j == last) || (i == last && j == 0);
                if on_finder {
                    continue;
                }
                for dy in -2i32..=2 {
                    for dx in -2i32..=2 {
                        let d = dx.abs().max(dy.abs());
                        let (x, y) = ((cx as i32 + dx) as usize, (cy as i32 + dy) as usize);
                        self.set_function(x, y, d != 1);
                    }
                }
            }
        }
        // Reserved now, written once the mask is known.
        self.format(ecc, 0);
        if self.version >= 7 {
            let mut rem = self.version as u32;
            for _ in 0..12 {
                rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
            }
            let bits = ((self.version as u32) << 12) | rem;
            for i in 0..18 {
                let dark = (bits >> i) & 1 == 1;
                let (a, b) = (size - 11 + i % 3, i / 3);
                self.set_function(a, b, dark);
                self.set_function(b, a, dark);
            }
        }
    }

    fn format(&mut self, ecc: Ecc, mask: u8) {
        let data = (ecc.format_bits() << 3) | u32::from(mask);
        let mut rem = data;
        for _ in 0..10 {
            rem = (rem << 1) ^ ((rem >> 9) * 0x537);
        }
        let bits = ((data << 10) | rem) ^ 0x5412;
        let bit = |i: usize| (bits >> i) & 1 == 1;
        let size = self.size;
        for i in 0..6 {
            self.set_function(8, i, bit(i));
        }
        self.set_function(8, 7, bit(6));
        self.set_function(8, 8, bit(7));
        self.set_function(7, 8, bit(8));
        for i in 9..15 {
            self.set_function(14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.set_function(size - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.set_function(8, size - 15 + i, bit(i));
        }
        self.set_function(8, size - 8, true);
    }

    /// The codewords in two-module columns, up and down from the bottom
    /// right, around the function patterns and the timing column.
    fn place(&mut self, codewords: &[u8]) {
        let size = self.size;
        let total = codewords.len() * 8;
        let mut i = 0;
        let mut right = size - 1;
        loop {
            if right == 6 {
                right = 5;
            }
            for vert in 0..size {
                for j in 0..2 {
                    let x = right - j;
                    let upward = (right + 1) & 2 == 0;
                    let y = if upward { size - 1 - vert } else { vert };
                    let at = y * size + x;
                    if !self.function[at] && i < total {
                        self.dark[at] = (codewords[i >> 3] >> (7 - (i & 7))) & 1 == 1;
                        i += 1;
                    }
                }
            }
            if right < 2 {
                break;
            }
            right -= 2;
        }
    }

    fn apply_mask(&mut self, mask: u8) {
        let size = self.size;
        for y in 0..size {
            for x in 0..size {
                let flip = match mask {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => x * y % 2 + x * y % 3 == 0,
                    6 => (x * y % 2 + x * y % 3) % 2 == 0,
                    _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                };
                let at = y * size + x;
                if flip && !self.function[at] {
                    self.dark[at] = !self.dark[at];
                }
            }
        }
    }
}

/// The standard's four penalty rules (format and version bits included, as
/// the code will be read): long runs, 2x2 blocks, patterns
/// that look like a finder, and an uneven share of dark modules.
fn penalty(size: usize, dark: &[bool]) -> u32 {
    let at = |x: usize, y: usize| dark[y * size + x];
    let mut score = 0u32;
    for horizontal in [true, false] {
        for a in 0..size {
            let line: Vec<bool> = (0..size)
                .map(|b| if horizontal { at(b, a) } else { at(a, b) })
                .collect();
            let mut run = 1;
            for b in 1..=size {
                if b < size && line[b] == line[b - 1] {
                    run += 1;
                    continue;
                }
                if run >= 5 {
                    score += 3 + (run as u32 - 5);
                }
                run = 1;
            }
            // 1:1:3:1:1 with four light modules before or after it (past
            // the edge counts as light): once per pattern found.
            const CORE: [bool; 7] = [true, false, true, true, true, false, true];
            let light = |from: usize, to: usize| line[from..to.min(size)].iter().all(|&d| !d);
            let mut b = 0;
            while b + 7 <= size {
                if line[b..b + 7] != CORE {
                    b += 1;
                    continue;
                }
                if light(b.saturating_sub(4), b) || light(b + 7, b + 11) {
                    score += 40;
                    b += 7;
                } else {
                    b += 4;
                }
            }
        }
    }
    for y in 0..size - 1 {
        for x in 0..size - 1 {
            let c = at(x, y);
            if c == at(x + 1, y) && c == at(x, y + 1) && c == at(x + 1, y + 1) {
                score += 3;
            }
        }
    }
    // 10 points for each whole 5% the dark share is away from half.
    let dark = dark.iter().filter(|&&d| d).count() as i64;
    let total = (size * size) as i64;
    score + 10 * ((dark * 20 - total * 10).abs() / total) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows of a code, '#' dark and '.' light.
    fn rows(qr: &Qr) -> Vec<String> {
        (0..qr.size())
            .map(|y| {
                (0..qr.size())
                    .map(|x| if qr.dark(x, y) { '#' } else { '.' })
                    .collect()
            })
            .collect()
    }

    /// Reference codes made by segno 1.6.6 (an independent encoder, BSD
    /// licence): `segno.make(text, error=..., mode='byte', version=...,
    /// mask=..., boost_error=False)`, one string of '#' and '.' a row.
    #[test]
    fn codes_match_an_independent_encoder_module_for_module() {
        for (text, ecc, version, mask, want) in reference::CODES {
            let qr = Qr::encode_with(text.as_bytes(), *ecc, *version, Some(*mask)).expect("fits");
            assert_eq!(rows(&qr), *want, "{text:?} {ecc:?} v{version} mask {mask}");
        }
    }

    #[test]
    fn the_version_is_the_references_and_the_mask_scores_lowest() {
        for (text, ecc, version) in reference::AUTO_VERSIONS {
            let qr = Qr::encode(text.as_bytes(), *ecc).expect("fits");
            assert_eq!(qr.version(), *version, "{text:?} {ecc:?}");
            // Encoders differ in how they score masks (any mask reads); this
            // one takes the lowest score by its own count.
            let score = |q: &Qr| penalty(q.size(), &q.dark);
            for k in 0..8 {
                let other =
                    Qr::encode_with(text.as_bytes(), *ecc, *version, Some(k)).expect("fits");
                assert!(
                    score(&qr) <= score(&other),
                    "{text:?}: mask {} over {k}",
                    qr.mask()
                );
            }
            let same = Qr::encode_with(text.as_bytes(), *ecc, *version, Some(qr.mask()));
            assert_eq!(same.as_ref(), Some(&qr));
        }
    }

    #[test]
    fn capacities_are_the_standards_byte_mode_figures() {
        // ISO/IEC 18004 table 7, byte mode.
        let l = [17, 32, 53, 78, 106, 134, 154, 192, 230, 271];
        let m = [14, 26, 42, 62, 84, 106, 122, 152, 180, 213];
        for v in 1..=MAX_VERSION {
            assert_eq!(capacity(v, Ecc::L), l[v - 1], "v{v} L");
            assert_eq!(capacity(v, Ecc::M), m[v - 1], "v{v} M");
        }
    }

    #[test]
    fn the_smallest_version_that_fits_is_used_and_too_long_is_refused() {
        let link = "http://192.168.178.24:51234/m/0123456789abcdef0123456789abcdef/";
        let qr = Qr::encode(link.as_bytes(), Ecc::M).expect("fits");
        assert_eq!((qr.version(), qr.size()), (5, 37));
        assert_eq!(
            Qr::encode(&[b'a'; 213], Ecc::M).map(|q| q.version()),
            Some(10)
        );
        assert_eq!(Qr::encode(&[b'a'; 214], Ecc::M), None);
        assert_eq!(Qr::encode_with(b"x", Ecc::L, 11, None), None);
        assert_eq!(Qr::encode_with(b"x", Ecc::L, 1, Some(8)), None);
        assert!(!qr.dark(qr.size(), 0), "outside is light");
    }

    #[test]
    fn reed_solomon_matches_the_standards_worked_example() {
        // ISO/IEC 18004 annex I: "01234567" at 1-M, data codewords and the
        // ten error-correction codewords that follow them.
        let data = [
            16, 32, 12, 86, 97, 128, 236, 17, 236, 17, 236, 17, 236, 17, 236, 17,
        ];
        let ec = rs_remainder(&data, &rs_generator(10));
        assert_eq!(ec, [165, 36, 212, 193, 237, 54, 199, 135, 44, 85]);
    }
}

#[cfg(test)]
#[path = "qr_reference.rs"]
mod reference;

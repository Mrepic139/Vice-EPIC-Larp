//! The Arabic pack's own picture of its four fonts (`font_preview.png`,
//! pinned by its SHA-256 in `crate::ready`): the Game text card shows each
//! font's two sample lines, a menu line and a subtitle line, cut out of it,
//! with the picture's card colour taken out so the letters sit on the
//! launcher's own.

use std::path::Path;

pub const FILE: &str = "font_preview.png";

/// The picture's size; any other is not the pinned one.
pub const SIZE: [usize; 2] = [1280, 980];

/// The colour of the picture's cards behind the sample lines.
const CARD: [u8; 3] = [22, 25, 36];

/// Each font's sample lines in the picture, in pixels (x, y, width,
/// height), in the order of `crate::gametext::CHOICES` after English.
pub const SAMPLES: [[usize; 4]; 4] = [
    [596, 238, 624, 76],
    [596, 439, 624, 78],
    [596, 642, 624, 78],
    [596, 843, 624, 76],
];

/// The four samples, cut out, as straight RGBA rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Samples {
    pub each: Vec<Sample>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

/// Reads the picture from the pack's folder.
pub fn load(dir: &Path) -> Result<Samples, String> {
    let bytes = std::fs::read(dir.join(FILE)).map_err(|e| e.to_string())?;
    samples(&bytes)
}

/// The samples of a picture's bytes.
pub fn samples(bytes: &[u8]) -> Result<Samples, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("the picture is too large")?];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (w, h) = (info.width as usize, info.height as usize);
    if [w, h] != SIZE {
        return Err(format!("the picture is {w}x{h}, not the pack's {}x{}", SIZE[0], SIZE[1]));
    }
    let channels = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        other => return Err(format!("the picture is {other:?}, not RGB")),
    };
    let rows = &buf[..info.buffer_size()];
    let each = SAMPLES
        .iter()
        .map(|&[x, y, sw, sh]| {
            let mut rgba = Vec::with_capacity(sw * sh * 4);
            for row in y..y + sh {
                for col in x..x + sw {
                    let at = (row * w + col) * channels;
                    rgba.extend_from_slice(&keyed([rows[at], rows[at + 1], rows[at + 2]]));
                }
            }
            Sample { size: [sw, sh], rgba }
        })
        .collect();
    Ok(Samples { each })
}

/// A pixel drawn over [`CARD`] as the colour and coverage that would draw
/// it over anything: the card's own colour is clear, a letter's middle is
/// its colour whole, and its edges keep their smoothing.
pub fn keyed(px: [u8; 3]) -> [u8; 4] {
    let alpha = (0..3)
        .map(|c| {
            let (p, b) = (f32::from(px[c]), f32::from(CARD[c]));
            if p >= b { (p - b) / (255.0 - b) } else { (b - p) / b }
        })
        .fold(0.0f32, f32::max)
        .clamp(0.0, 1.0);
    if alpha < 1.0 / 255.0 {
        return [0, 0, 0, 0];
    }
    let mut out = [0u8; 4];
    for c in 0..3 {
        let (p, b) = (f32::from(px[c]), f32::from(CARD[c]));
        out[c] = (b + (p - b) / alpha).round().clamp(0.0, 255.0) as u8;
    }
    out[3] = (alpha * 255.0).round() as u8;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_colour_goes_clear_and_letters_keep_theirs() {
        assert_eq!(keyed(CARD), [0, 0, 0, 0]);
        assert_eq!(keyed([255, 255, 255]), [255, 255, 255, 255]);
        // Half way to white: white at half coverage.
        let half = keyed([138, 140, 145]);
        assert!(half[0] > 250 && half[1] > 250 && half[2] > 250, "{half:?}");
        assert!((120..=135).contains(&half[3]), "{half:?}");
        // The subtitles' yellow comes back as yellow.
        let yellow = keyed([255, 214, 102]);
        assert_eq!(yellow[3], 255);
        assert!(yellow[0] > yellow[2] + 100);
    }

    #[test]
    fn the_samples_lie_inside_the_picture() {
        for [x, y, w, h] in SAMPLES {
            assert!(x + w <= SIZE[0] && y + h <= SIZE[1]);
        }
    }

    #[test]
    fn a_picture_of_another_size_or_not_a_png_is_refused() {
        assert!(samples(b"not a png").is_err());
        let mut png = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png, 4, 2);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&[0; 24]).unwrap();
        }
        assert!(samples(&png).unwrap_err().contains("4x2"));
    }

    #[test]
    fn a_picture_of_the_packs_size_gives_four_samples() {
        let mut data = vec![0u8; SIZE[0] * SIZE[1] * 3];
        for px in data.chunks_mut(3) {
            px.copy_from_slice(&CARD);
        }
        let [x, y, ..] = SAMPLES[2];
        let at = (y * SIZE[0] + x) * 3;
        data[at..at + 3].copy_from_slice(&[255, 255, 255]);
        let mut png = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png, SIZE[0] as u32, SIZE[1] as u32);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&data).unwrap();
        }
        let s = samples(&png).unwrap();
        assert_eq!(s.each.len(), 4);
        assert_eq!(s.each[0].size, [624, 76]);
        assert_eq!(&s.each[2].rgba[..4], &[255, 255, 255, 255]);
        assert_eq!(&s.each[1].rgba[..4], &[0, 0, 0, 0]);
    }

    /// The pinned picture itself, where a copy of the pack is at hand.
    #[test]
    fn the_packs_own_picture_has_letters_in_every_sample() {
        let Some(dir) = std::env::var_os("ARABIC_PACK_DIR") else {
            return;
        };
        let s = load(Path::new(&dir)).unwrap();
        for sample in &s.each {
            let inked = sample.rgba.chunks(4).filter(|p| p[3] > 200).count();
            assert!(inked > 2000, "{inked}");
        }
    }
}

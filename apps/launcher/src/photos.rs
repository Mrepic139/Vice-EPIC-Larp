//! The newest pictures in `Pictures\LarpCity V2\`: the game's photos (GG
//! photo mode, `larp_gpu::photo`) and the share cards the launcher saves
//! there, newest first, each read into a small picture for the Play page.
//! Only read: nothing in the folder is changed, moved or made.

use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// How many the Play page shows.
pub const SHOWN: usize = 5;
/// A small picture's width at most, in pixels.
pub const THUMB_W: usize = 384;
/// Larger than this (pixels) is not read: no photo of the game is.
const MOST_PIXELS: u64 = 8192 * 8192;
/// What the reader may hold for one picture.
const MOST_BYTES: usize = 512 << 20;

/// One picture in the folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    pub modified: SystemTime,
}

/// The [`SHOWN`] newest `.png` files in `dir`, newest first; none when the
/// folder is not there yet.
pub fn newest(dir: &Path) -> Vec<Found> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<Found> = entries
        .flatten()
        .filter(|e| {
            let p = e.path();
            p.extension().is_some_and(|x| x.eq_ignore_ascii_case("png"))
        })
        .filter_map(|e| {
            let meta = e.metadata().ok().filter(std::fs::Metadata::is_file)?;
            Some(Found { path: e.path(), modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH) })
        })
        .collect();
    // Newest first; for the same second, the later name (`-2` after the first).
    found.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| b.path.cmp(&a.path)));
    found.truncate(SHOWN);
    found
}

/// A picture read small: its width, height and RGBA bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Small {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

/// `path` read and made at most `max_w` wide (its shape kept).
pub fn small(path: &Path, max_w: usize) -> Result<Small, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("could not be opened: {e}"))?;
    let mut decoder = png::Decoder::new_with_limits(BufReader::new(file), png::Limits { bytes: MOST_BYTES });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| format!("is not a picture this reads: {e}"))?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MOST_PIXELS {
        return Err(format!("is {w} by {h}: too large to show"));
    }
    let size = reader.output_buffer_size().ok_or("is too large to show")?;
    let mut buf = vec![0; size];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("could not be read: {e}"))?;
    let rgba = to_rgba(&buf[..info.buffer_size()], info.color_type).ok_or("has colours this does not read")?;
    Ok(shrink(&rgba, info.width as usize, info.height as usize, max_w))
}

/// 8-bit pixels of `kind` as RGBA.
fn to_rgba(px: &[u8], kind: png::ColorType) -> Option<Vec<u8>> {
    use png::ColorType::*;
    Some(match kind {
        Rgba => px.to_vec(),
        Rgb => px.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        GrayscaleAlpha => px.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        // Expanded by `normalize_to_color8`; never here.
        Indexed => return None,
    })
}

/// `rgba` (`w` by `h`) made at most `max_w` wide: each small pixel is the
/// mean of the ones it covers. One already that narrow is kept as it is.
pub fn shrink(rgba: &[u8], w: usize, h: usize, max_w: usize) -> Small {
    if w <= max_w || max_w == 0 {
        return Small { w, h, rgba: rgba.to_vec() };
    }
    let nw = max_w;
    let nh = (h * nw).div_ceil(w).max(1);
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        let (y0, y1) = (y * h / nh, ((y + 1) * h / nh).max(y * h / nh + 1));
        for x in 0..nw {
            let (x0, x1) = (x * w / nw, ((x + 1) * w / nw).max(x * w / nw + 1));
            let mut sum = [0u64; 4];
            for row in y0..y1 {
                let line = &rgba[(row * w + x0) * 4..(row * w + x1) * 4];
                for p in line.chunks_exact(4) {
                    for (s, &v) in sum.iter_mut().zip(p) {
                        *s += u64::from(v);
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            out.extend(sum.map(|s| ((s + n / 2) / n) as u8));
        }
    }
    Small { w: nw, h: nh, rgba: out }
}

/// A picture's time for its hover text: "photo-20261215-203000.png" says
/// it; anything else says nothing.
pub fn taken(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let stamp = stem.strip_prefix("photo-")?;
    let (day, time) = (stamp.get(..8)?, stamp.get(9..15)?);
    (stamp.as_bytes().get(8) == Some(&b'-') && day.bytes().chain(time.bytes()).all(|b| b.is_ascii_digit())).then(|| {
        format!("{}-{}-{} {}:{}", &day[..4], &day[4..6], &day[6..], &time[..2], &time[2..4])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let unique = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("vicelarp-photos-{tag}-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn png_bytes(w: u32, h: u32, kind: png::ColorType, px: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w, h);
            enc.set_color(kind);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(px).unwrap();
        }
        out
    }

    #[test]
    fn the_newest_pngs_come_first_and_only_a_few() {
        let dir = temp("newest");
        assert!(newest(&dir.join("not-there")).is_empty());
        for i in 0..8u64 {
            let p = dir.join(format!("photo-2026121{}-000000.png", i));
            std::fs::write(&p, b"x").unwrap();
            let f = std::fs::File::options().write(true).open(&p).unwrap();
            f.set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000 + i * 60)).unwrap();
        }
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        std::fs::create_dir_all(dir.join("folder.png")).unwrap();
        let found = newest(&dir);
        assert_eq!(found.len(), SHOWN);
        assert!(found.windows(2).all(|w| w[0].modified >= w[1].modified), "newest first");
        assert!(found[0].path.ends_with("photo-20261217-000000.png"), "{:?}", found[0].path);
        assert!(found.iter().all(|f| f.path.extension().unwrap() == "png" && f.path.is_file()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_picture_is_read_small_with_its_shape_kept() {
        let dir = temp("small");
        // 8 by 4, RGB: left half red, right half blue.
        let px: Vec<u8> = (0..32).flat_map(|i| if i % 8 < 4 { [200, 0, 0] } else { [0, 0, 100] }).collect();
        let at = dir.join("a.png");
        std::fs::write(&at, png_bytes(8, 4, png::ColorType::Rgb, &px)).unwrap();
        let s = small(&at, 4).unwrap();
        assert_eq!((s.w, s.h), (4, 2));
        assert_eq!(s.rgba.len(), 4 * 2 * 4);
        assert_eq!(&s.rgba[..4], &[200, 0, 0, 255]);
        assert_eq!(&s.rgba[12..16], &[0, 0, 100, 255]);
        // Narrow already: kept as it is.
        let s = small(&at, THUMB_W).unwrap();
        assert_eq!((s.w, s.h), (8, 4));
        // Grey and alpha read too.
        std::fs::write(&at, png_bytes(2, 1, png::ColorType::GrayscaleAlpha, &[10, 20, 30, 40])).unwrap();
        assert_eq!(small(&at, 8).unwrap().rgba, vec![10, 10, 10, 20, 30, 30, 30, 40]);
        // Not a picture: said, not a panic.
        std::fs::write(&at, b"not a png").unwrap();
        assert!(small(&at, 8).is_err());
        assert!(small(&dir.join("gone.png"), 8).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn shrinking_averages_and_never_makes_an_empty_picture() {
        // 4 by 1: two pixels of 0 and two of 255 become two pixels.
        let px = [0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255];
        let s = shrink(&px, 4, 1, 2);
        assert_eq!((s.w, s.h), (2, 1));
        assert_eq!(s.rgba, vec![0, 0, 0, 255, 255, 255, 255, 255]);
        // A wide, flat picture keeps one row at least.
        let wide = vec![9u8; 1000 * 4];
        let s = shrink(&wide, 1000, 1, 10);
        assert_eq!((s.w, s.h), (10, 1));
        assert!(s.rgba.iter().all(|&v| v == 9));
        // 3840 by 2160 to 384: 216 high.
        let s = shrink(&vec![1u8; 3840 * 2160 * 4], 3840, 2160, THUMB_W);
        assert_eq!((s.w, s.h), (384, 216));
    }

    #[test]
    fn a_photo_name_says_when() {
        assert_eq!(taken(Path::new("photo-20261215-203045.png")).as_deref(), Some("2026-12-15 20:30"));
        assert_eq!(taken(Path::new("photo-20261215-203045-2.png")).as_deref(), Some("2026-12-15 20:30"));
        assert_eq!(taken(Path::new("ViceLarp-benchmark-20261211-201503.png")), None);
        assert_eq!(taken(Path::new("photo-2026x215-203045.png")), None);
    }
}

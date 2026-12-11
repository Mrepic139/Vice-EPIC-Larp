//! The share card: one click turns a benchmark result or a kept run into a
//! picture of its real figures (the card it ran on, the average large, the
//! 1% low, the longest freeze, V2's mark), drawn by the launcher itself in
//! software so the same run gives the same picture on any machine.
//!
//! * [`card`]: what the card says and where it goes.
//! * [`font`]: the launcher's faces, measured and drawn.
//! * [`raster`]: the anti-aliased canvas they are drawn on.
//! * [`png`]: the picture as a PNG file.
//! * [`export`]: saved to Pictures, copied to the clipboard.

pub mod card;
pub mod export;
pub mod font;
pub mod png;
pub mod raster;

use crate::bench::Bench;
use crate::runs::Run;

/// What a card is made of.
#[derive(Debug, Clone, PartialEq)]
pub enum Subject {
    Bench(Box<Bench>),
    /// A kept run, with the graphics card the launcher finds (a run does not
    /// keep its own).
    Run(Run, Option<String>),
}

impl Subject {
    pub fn content(&self) -> card::Content {
        match self {
            Subject::Bench(b) => card::Content::from_bench(b),
            Subject::Run(r, card) => card::Content::from_run(r, card.as_deref()),
        }
    }

    /// The picture's file name.
    pub fn file_name(&self) -> String {
        match self {
            Subject::Bench(b) => {
                export::file_name("benchmark", b.started.unwrap_or_else(crate::fmt::now))
            }
            Subject::Run(r, _) => {
                let what = match r.number {
                    0 => "run".to_owned(),
                    n => format!("run-{n}"),
                };
                export::file_name(
                    &what,
                    if r.ended > 0 {
                        r.ended
                    } else {
                        crate::fmt::now()
                    },
                )
            }
        }
    }

    /// Its name on the page: `Benchmark · auto-drive, clear, 12:00`, `Run 41`.
    pub fn title(&self) -> String {
        match self {
            Subject::Bench(b) => b.title(),
            Subject::Run(r, _) => match r.number {
                0 => "An earlier run".into(),
                n => format!("Run {n}"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The card for `subject` at full size (2400 x 1260) as PNG bytes.
    fn png(subject: &Subject, fonts: &font::Fonts) -> Vec<u8> {
        png::encode(&card::render(&subject.content(), fonts, card::EXPORT_SCALE))
    }

    /// The shared format's example values: a SAMPLE, not a measurement.
    const SAMPLE: &str = "# SAMPLE values (the format's example), not a measurement\nversion=1\n\
                          started=2026-12-11T20:15:03Z\nbuild=1054c9e9\ngpu=AMD Radeon RX 9070\n\
                          resolution=2560x1440\nupscaler=FSR balanced\nframe_generation=FSR 2x\nframe_cap=120\n\
                          scene=auto-drive, clear, 12:00\nseconds=60.0\ngame_frames=7080\nshown_frames=14160\n\
                          avg_fps=236.0\ngame_fps=118.0\nlow1_fps=96.4\np99_ms=10.37\nlongest_ms=41.2\nover_50ms=0\n";

    #[test]
    fn a_card_file_is_a_png_of_the_cards_size() {
        let subject = Subject::Bench(Box::new(Bench::parse(SAMPLE)));
        assert_eq!(
            subject.file_name(),
            "LarpCity-V2-benchmark-20261211-201503.png"
        );
        let bytes = png(&subject, &font::Fonts::bundled_only());
        let (w, h, _) = png::tests::decode(&bytes).unwrap();
        assert_eq!((w, h), (2400, 1260));
    }

    /// The sample card drawn with this machine's launcher faces, written to
    /// the path in `LARPCITY_PREVIEW_SHARE_OUT`, to look at it:
    /// `cargo test -p larpcity-launcher -- --ignored sample_card`.
    #[test]
    #[ignore = "writes a picture to look at"]
    fn sample_card() {
        let Some(out) = std::env::var_os("LARPCITY_PREVIEW_SHARE_OUT") else {
            return;
        };
        let fonts = font::Fonts::launcher();
        let out = std::path::PathBuf::from(out);
        std::fs::write(
            &out,
            png(&Subject::Bench(Box::new(Bench::parse(SAMPLE))), &fonts),
        )
        .unwrap();
        // The same SAMPLE with frame generation off: one rate, the meter.
        let off = SAMPLE
            .replace("frame_generation=FSR 2x", "frame_generation=off")
            .replace("avg_fps=236.0", "avg_fps=118.0");
        std::fs::write(
            out.with_extension("off.png"),
            png(&Subject::Bench(Box::new(Bench::parse(&off))), &fonts),
        )
        .unwrap();
    }
}

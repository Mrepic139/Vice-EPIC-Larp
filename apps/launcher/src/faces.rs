//! The launcher's faces and where they are read from, for the window
//! (`ui::theme::install_fonts`) and for the share card (`share::font`), so
//! both draw with the same type.
//!
//! The faces Windows ships, read from its Fonts folder so none are bundled:
//! Segoe UI for text, Bahnschrift (a variable font, at three weights) for
//! figures and labels, Cascadia Mono or Consolas for output. Elsewhere (the
//! preview) Inter, Inter Display and JetBrains Mono stand in when
//! installed.

use std::path::PathBuf;

/// Body text.
pub const UI_REGULAR: &str = "ui-regular";
/// Setting names and titles.
pub const UI_SEMIBOLD: &str = "ui-semibold";
/// Output and hashes.
pub const UI_MONO: &str = "ui-mono";
/// Figures and labels (Bahnschrift).
pub const DISP_REGULAR: &str = "disp-regular";
/// Large figures (Bahnschrift Light).
pub const DISP_LIGHT: &str = "disp-light";
/// Labels in capitals (Bahnschrift SemiBold).
pub const DISP_STRONG: &str = "disp-strong";

/// One face: the first of `files` that is there, at a weight when the file
/// is a variable font (`wght` is ignored by a static one).
pub struct Face {
    pub name: &'static str,
    pub files: Vec<(PathBuf, Option<f32>)>,
}

/// The Windows Fonts folder.
fn windows_fonts() -> PathBuf {
    std::env::var_os("WINDIR")
        .map(|w| PathBuf::from(w).join("Fonts"))
        .unwrap_or_else(|| PathBuf::from("C:\\Windows\\Fonts"))
}

/// Every face the launcher draws with, each with the files that can give it
/// in the order they are tried.
pub fn launcher_faces() -> Vec<Face> {
    let windows = windows_fonts();
    let win = |name: &str, weight: Option<f32>| (windows.join(name), weight);
    let inter = |name: &str| {
        (
            PathBuf::from("/usr/share/fonts/opentype/inter").join(name),
            None,
        )
    };
    vec![
        Face {
            name: UI_REGULAR,
            files: vec![win("segoeui.ttf", None), inter("Inter-Regular.otf")],
        },
        Face {
            name: UI_SEMIBOLD,
            files: vec![win("seguisb.ttf", None), inter("Inter-SemiBold.otf")],
        },
        Face {
            name: UI_MONO,
            files: vec![
                win("CascadiaMono.ttf", None),
                win("consola.ttf", None),
                (
                    "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf".into(),
                    None,
                ),
            ],
        },
        Face {
            name: DISP_REGULAR,
            files: vec![
                win("bahnschrift.ttf", Some(400.0)),
                inter("InterDisplay-Regular.otf"),
            ],
        },
        Face {
            name: DISP_LIGHT,
            files: vec![
                win("bahnschrift.ttf", Some(300.0)),
                inter("InterDisplay-Light.otf"),
            ],
        },
        Face {
            name: DISP_STRONG,
            files: vec![
                win("bahnschrift.ttf", Some(600.0)),
                inter("InterDisplay-SemiBold.otf"),
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_face_has_a_windows_file_first() {
        let faces = launcher_faces();
        assert_eq!(faces.len(), 6);
        for face in &faces {
            let (first, _) = &face.files[0];
            assert!(
                first.starts_with(windows_fonts()),
                "{}: {}",
                face.name,
                first.display()
            );
        }
        // Bahnschrift is one variable file cut at three weights.
        let weights: Vec<Option<f32>> = faces
            .iter()
            .filter(|f| f.name.starts_with("disp-"))
            .map(|f| f.files[0].1)
            .collect();
        assert_eq!(weights, [Some(400.0), Some(300.0), Some(600.0)]);
    }
}

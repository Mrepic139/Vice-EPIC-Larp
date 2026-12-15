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

/// Glass's text, regular and semibold, and its large titles
/// (`ui::glass::install_fonts`).
pub const GLASS_TEXT: &str = "glass-text";
pub const GLASS_TEXT_SEMIBOLD: &str = "glass-text-semibold";
pub const GLASS_DISPLAY: &str = "glass-display";

/// A face cut from a variable font at a point on its axes (`wght`, `opsz`;
/// a static file ignores them).
pub struct VarFace {
    pub name: &'static str,
    pub files: Vec<(PathBuf, Vec<([u8; 4], f32)>)>,
}

/// The faces the Glass look adds: Segoe UI Variable (one variable file,
/// `SegUIVar.ttf`) at its Text optical size for text and its Display size
/// for large titles; then Segoe UI; then, in the preview, Inter and Inter
/// Display.
pub fn glass_faces() -> Vec<VarFace> {
    let windows = windows_fonts();
    let var = |wght: f32, opsz: f32| {
        (
            windows.join("SegUIVar.ttf"),
            vec![(*b"wght", wght), (*b"opsz", opsz)],
        )
    };
    let win = |name: &str| (windows.join(name), Vec::new());
    let inter = |name: &str| {
        (
            PathBuf::from("/usr/share/fonts/opentype/inter").join(name),
            Vec::new(),
        )
    };
    vec![
        VarFace {
            name: GLASS_TEXT,
            files: vec![var(400.0, 10.5), win("segoeui.ttf"), inter("Inter-Regular.otf")],
        },
        VarFace {
            name: GLASS_TEXT_SEMIBOLD,
            files: vec![var(600.0, 10.5), win("seguisb.ttf"), inter("Inter-SemiBold.otf")],
        },
        VarFace {
            name: GLASS_DISPLAY,
            files: vec![
                var(600.0, 36.0),
                win("seguisb.ttf"),
                inter("InterDisplay-SemiBold.otf"),
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_reads_segoe_ui_variable_first_then_segoe_ui() {
        let faces = glass_faces();
        assert_eq!(faces.len(), 3);
        for face in &faces {
            let (first, coords) = &face.files[0];
            assert!(first.starts_with(windows_fonts()), "{}", face.name);
            assert!(first.ends_with("SegUIVar.ttf"));
            assert!(coords.iter().any(|(tag, _)| tag == b"opsz"));
            let (second, none) = &face.files[1];
            assert!(second.starts_with(windows_fonts()) && none.is_empty());
        }
        // Display's optical size for titles, Text's for the rest.
        let opsz = |f: &VarFace| f.files[0].1.iter().find(|(t, _)| t == b"opsz").map(|(_, v)| *v);
        assert_eq!(opsz(&faces[0]), Some(10.5));
        assert_eq!(opsz(&faces[2]), Some(36.0));
    }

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

//! ViceLarp.exe's own icon and version details: what Explorer, the taskbar,
//! a shortcut, Task Manager and the file's Properties show. The icon is the
//! drawing the window uses (`src/icon_art.rs`), at eight sizes, so no image
//! is kept in the repository. They are written here as a Windows resource
//! file (`vicelarp.res`, no resource compiler needed) and handed to the
//! linker with the exe: MSVC's link.exe and lld-link take a .res as it is;
//! for GNU ld, windres makes an object of it first (where there is no
//! windres, that build has no icon). Builds for other systems (the Linux
//! preview and the tests) get nothing.

#[path = "src/icon_art.rs"]
#[allow(dead_code)]
mod icon_art;

use std::path::{Path, PathBuf};
use std::process::Command;

/// Resource types and the flags rc.exe gives them.
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const MOVEABLE_DISCARDABLE: u16 = 0x1010;
const MOVEABLE_PURE_DISCARDABLE: u16 = 0x1030;
const MOVEABLE_PURE: u16 = 0x0030;
/// English (United States), the language of the version strings.
const LANG: u16 = 0x0409;

/// The icon's sizes: the shell picks the nearest for each place and scale.
const SIZES: [u32; 8] = [16, 20, 24, 32, 48, 64, 128, 256];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon_art.rs");
    println!("cargo:rerun-if-env-changed=LARP_BUILD");
    println!("cargo:rerun-if-env-changed=WINDRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let res = out.join("vicelarp.res");
    std::fs::write(&res, resources()).expect("write vicelarp.res");
    match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => println!("cargo:rustc-link-arg-bins={}", res.display()),
        Ok("gnu") => {
            if let Some(object) = windres(&res, &out) {
                println!("cargo:rustc-link-arg-bins={}", object.display());
            }
        }
        _ => {}
    }
}

/// The whole .res file: the empty entry every one starts with, an icon
/// image per size, the icon group that lists them, and the version.
fn resources() -> Vec<u8> {
    let mut res = Vec::new();
    entry(&mut res, 0, 0, 0, 0, &[]);
    let mut group = Vec::new();
    for v in [0u16, 1, SIZES.len() as u16] {
        group.extend(v.to_le_bytes());
    }
    for (i, &size) in SIZES.iter().enumerate() {
        let id = i as u16 + 1;
        let rgba = icon_art::draw(size);
        // The largest as PNG, as Windows takes it from Vista on; the rest
        // as 32-bit bitmaps, which every icon reader takes.
        let image = if size >= 256 { png(size, &rgba) } else { dib(size, &rgba) };
        // 0 stands for 256 in a byte.
        let side = if size >= 256 { 0 } else { size as u8 };
        group.extend([side, side, 0, 0]);
        group.extend(1u16.to_le_bytes());
        group.extend(32u16.to_le_bytes());
        group.extend((image.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
        entry(&mut res, RT_ICON, id, MOVEABLE_DISCARDABLE, LANG, &image);
    }
    entry(&mut res, RT_GROUP_ICON, 1, MOVEABLE_PURE_DISCARDABLE, LANG, &group);
    entry(&mut res, RT_VERSION, 1, MOVEABLE_PURE, LANG, &version_info());
    res
}

/// One resource: its header (type and name by number) and its data, each
/// starting on four bytes.
fn entry(res: &mut Vec<u8>, kind: u16, id: u16, flags: u16, lang: u16, data: &[u8]) {
    pad4(res);
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(32u32.to_le_bytes());
    for v in [0xFFFF, kind, 0xFFFF, id] {
        res.extend(v.to_le_bytes());
    }
    res.extend(0u32.to_le_bytes());
    res.extend(flags.to_le_bytes());
    res.extend(lang.to_le_bytes());
    res.extend(0u32.to_le_bytes());
    res.extend(0u32.to_le_bytes());
    res.extend(data);
    pad4(res);
}

fn pad4(bytes: &mut Vec<u8>) {
    while !bytes.len().is_multiple_of(4) {
        bytes.push(0);
    }
}

/// An icon image as a bitmap: its header (twice the height, for the colour
/// rows and the mask under them), the rows bottom-up in BGRA, then the
/// one-bit mask (set where the image is clear) for readers without alpha.
fn dib(size: u32, rgba: &[u8]) -> Vec<u8> {
    let n = size as usize;
    let mask_row = n.div_ceil(32) * 4;
    let mut d = Vec::with_capacity(40 + n * n * 4 + mask_row * n);
    d.extend(40u32.to_le_bytes());
    d.extend((size as i32).to_le_bytes());
    d.extend((size as i32 * 2).to_le_bytes());
    d.extend(1u16.to_le_bytes());
    d.extend(32u16.to_le_bytes());
    d.extend(0u32.to_le_bytes());
    d.extend(((n * n * 4 + mask_row * n) as u32).to_le_bytes());
    for _ in 0..4 {
        d.extend(0u32.to_le_bytes());
    }
    for y in (0..n).rev() {
        for x in 0..n {
            let i = (y * n + x) * 4;
            d.extend([rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    for y in (0..n).rev() {
        let mut row = vec![0u8; mask_row];
        for x in 0..n {
            if rgba[(y * n + x) * 4 + 3] == 0 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        d.extend(row);
    }
    d
}

/// An icon image as a PNG: 8-bit RGBA, each row unfiltered.
fn png(size: u32, rgba: &[u8]) -> Vec<u8> {
    let n = size as usize;
    let mut raw = Vec::with_capacity(n * (n * 4 + 1));
    for row in rgba.chunks_exact(n * 4) {
        raw.push(0);
        raw.extend(row);
    }
    let mut p = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = Vec::new();
    head.extend(size.to_be_bytes());
    head.extend(size.to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    chunk(&mut p, b"IHDR", &head);
    chunk(&mut p, b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 9));
    chunk(&mut p, b"IEND", &[]);
    p
}

fn chunk(p: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    p.extend((data.len() as u32).to_be_bytes());
    let start = p.len();
    p.extend(kind);
    p.extend(data);
    let crc = crc32(&p[start..]);
    p.extend(crc.to_be_bytes());
}

/// PNG's CRC-32 (the reflected 0xEDB88320 polynomial).
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// What Properties' Details tab and Task Manager read: the edition's name and
/// the build's version (`LARP_BUILD` where the build sets it, as the
/// launcher's own `VERSION` does; else the crate's), in numbers and words.
fn version_info() -> Vec<u8> {
    let product = std::env::var("LARP_BUILD")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| std::env::var("CARGO_PKG_VERSION").ok())
        .unwrap_or_default();
    let mut parts = product.split(['.', '-']).map(|p| p.parse::<u32>().unwrap_or(0));
    let (major, minor, patch) = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    let (high, low) = ((major << 16) | (minor & 0xFFFF), (patch & 0xFFFF) << 16);
    let mut fixed = Vec::new();
    // Signature, structure version, file and product versions, all flags
    // known and none set, 32-bit Windows, an application.
    for v in [0xFEEF_04BDu32, 0x0001_0000, high, low, high, low, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend(v.to_le_bytes());
    }
    let file_version = format!("{major}.{minor}.{patch}.0");
    let strings = [
        ("FileDescription", "VICE-LARP-EPIC EDITION"),
        ("FileVersion", file_version.as_str()),
        ("InternalName", "ViceLarp"),
        ("LegalCopyright", "GPL-3.0-or-later"),
        ("OriginalFilename", "ViceLarp.exe"),
        ("ProductName", "VICE-LARP-EPIC EDITION"),
        ("ProductVersion", product.as_str()),
    ];
    let table = block(
        "040904B0",
        Value::Nothing,
        strings.iter().map(|(k, v)| block(k, Value::Text(v), Vec::new())).collect(),
    );
    let file_info = block("StringFileInfo", Value::Nothing, vec![table]);
    // English (United States), Unicode.
    let translation = block("Translation", Value::Binary(&[0x09, 0x04, 0xB0, 0x04]), Vec::new());
    let var_info = block("VarFileInfo", Value::Nothing, vec![translation]);
    block("VS_VERSION_INFO", Value::Binary(&fixed), vec![file_info, var_info])
}

enum Value<'a> {
    Nothing,
    Text(&'a str),
    Binary(&'a [u8]),
}

/// One block of a version resource: its length, its value's length (in
/// characters for text), whether the value is text, its key, then the
/// value and the blocks under it, each on four bytes from the block's
/// start (which is itself on four bytes).
fn block(key: &str, value: Value, children: Vec<Vec<u8>>) -> Vec<u8> {
    let mut b = vec![0u8; 6];
    for u in key.encode_utf16().chain([0]) {
        b.extend(u.to_le_bytes());
    }
    pad4(&mut b);
    let (value_length, text) = match value {
        Value::Nothing => (0u16, true),
        Value::Text(t) => {
            let mut count = 0u16;
            for u in t.encode_utf16().chain([0]) {
                b.extend(u.to_le_bytes());
                count += 1;
            }
            (count, true)
        }
        Value::Binary(d) => {
            b.extend(d);
            (d.len() as u16, false)
        }
    };
    for child in children {
        pad4(&mut b);
        b.extend(child);
    }
    let length = b.len() as u16;
    b[0..2].copy_from_slice(&length.to_le_bytes());
    b[2..4].copy_from_slice(&value_length.to_le_bytes());
    b[4..6].copy_from_slice(&u16::from(text).to_le_bytes());
    b
}

/// GNU ld cannot read a .res: windres turns it into an object it can.
fn windres(res: &Path, out: &Path) -> Option<PathBuf> {
    let object = out.join("vicelarp-res.o");
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let mut tools: Vec<String> = std::env::var("WINDRES").ok().filter(|t| !t.is_empty()).into_iter().collect();
    if arch == "x86_64" {
        tools.push("x86_64-w64-mingw32-windres".into());
    }
    tools.push("windres".into());
    tools.into_iter().find_map(|tool| {
        let made = Command::new(&tool)
            .args(["--input-format=res", "--output-format=coff", "-i"])
            .arg(res)
            .arg("-o")
            .arg(&object)
            .status()
            .is_ok_and(|s| s.success());
        made.then(|| object.clone())
    })
}

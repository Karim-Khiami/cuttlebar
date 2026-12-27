//! Puts the manifest, the icon and the version into the program. The linker
//! takes them as they are, so no resource compiler and no extra crate is needed.

use std::path::Path;

/// Sizes of the icon in pixels. Windows picks the one that fits.
const SIZES: [usize; 8] = [16, 20, 24, 32, 40, 48, 64, 128];

fn main() {
    let folder = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets this");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{folder}\\app.manifest");
    // The manifest already says "asInvoker".
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");

    // The name has one place, and this script reads it there.
    let names = Path::new(&folder).join("../core/src/app.rs");
    println!("cargo:rerun-if-changed={}", names.display());
    let names = std::fs::read_to_string(names).expect("the file with the name");
    let name = names.split("APP_NAME: &str = \"").nth(1).and_then(|rest| rest.split('"').next());
    let name = name.expect("APP_NAME in app.rs");

    let out = std::env::var("OUT_DIR").expect("cargo sets this");
    let file = Path::new(&out).join("app.res");
    std::fs::write(&file, resources(name)).expect("writing the resources");
    println!("cargo:rustc-link-arg-bins={}", file.display());
}

/// A resource file: a list of entries, each with a header of 32 bytes.
fn resources(name: &str) -> Vec<u8> {
    const ICON: u16 = 3;
    const ICON_GROUP: u16 = 14;
    const VERSION: u16 = 16;
    // The file begins with an empty entry.
    let mut file = Vec::new();
    entry(&mut file, 0, 0, &[]);
    let mut group = words(&[0, 1, SIZES.len() as u16]);
    for (number, size) in (1u16..).zip(SIZES) {
        let image = image(size);
        group.extend([size as u8, size as u8, 0, 0]);
        group.extend(words(&[1, 32]));
        group.extend((image.len() as u32).to_le_bytes());
        group.extend(words(&[number]));
        entry(&mut file, ICON, number, &image);
    }
    entry(&mut file, ICON_GROUP, 1, &group);
    entry(&mut file, VERSION, 1, &version(name));
    file
}

fn entry(file: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    const HEADER: u32 = 32;
    const ENGLISH: u16 = 0x409;
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(HEADER.to_le_bytes());
    file.extend(words(&[0xFFFF, kind, 0xFFFF, name, 0, 0, 0]));
    file.extend(words(&[if kind == 0 { 0 } else { ENGLISH }, 0, 0, 0, 0]));
    file.extend(data);
    fill_up(file);
}

fn words(words: &[u16]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn fill_up(bytes: &mut Vec<u8>) {
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}

/// The sign of the Start island: a ring with a dot, on a dark pebble.
fn image(size: usize) -> Vec<u8> {
    let mut image = Vec::new();
    image.extend(40u32.to_le_bytes());
    image.extend((size as u32).to_le_bytes());
    // The height counts twice, because a mask follows.
    image.extend((2 * size as u32).to_le_bytes());
    image.extend(words(&[1, 32]));
    image.extend([0; 24]);
    let dot = 1.0 / size as f32;
    for y in (0..size).rev() {
        for x in 0..size {
            let (x, y) = ((x as f32 + 0.5) * dot, (y as f32 + 0.5) * dot);
            let from = |cx: f32, cy: f32| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
            // 1 inside, 0 outside, and something between on the edge.
            let inside = |distance: f32| (0.5 - distance / dot).clamp(0.0, 1.0);
            let corner = 0.3;
            let side = |v: f32| ((v - 0.5).abs() - (0.48 - corner)).max(0.0);
            let pebble = inside((side(x).powi(2) + side(y).powi(2)).sqrt() - corner);
            let gap = inside(from(0.69, 0.31) - 0.15);
            let ring = inside((from(0.5, 0.5) - 0.235).abs() - 0.052) * (1.0 - gap);
            let small = inside(from(0.69, 0.31) - 0.095);
            let mut color = [0x24 as f32, 0x2B as f32, 0x35 as f32];
            for (part, above) in [(ring, [0xF4, 0xF6, 0xF8]), (small, [0x5B, 0xB8, 0xB0])] {
                for (c, a) in color.iter_mut().zip(above) {
                    *c += (a as f32 - *c) * part;
                }
            }
            let [r, g, b] = color.map(|c| c.round() as u8);
            image.extend([b, g, r, (pebble * 255.0).round() as u8]);
        }
    }
    // The old mask is ignored for images with transparency, but it has to exist.
    image.resize(image.len() + size.div_ceil(32) * 4 * size, 0);
    image
}

/// What Task Manager and the file's properties show.
fn version(name: &str) -> Vec<u8> {
    let part = |what: &str| -> u16 {
        std::env::var(format!("CARGO_PKG_VERSION_{what}"))
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    };
    let (major, minor, patch) = (part("MAJOR"), part("MINOR"), part("PATCH"));
    let mut fixed = Vec::new();
    for number in [0xFEEF_04BDu32, 0x0001_0000] {
        fixed.extend(number.to_le_bytes());
    }
    for _ in 0..2 {
        fixed.extend(words(&[minor, major, 0, patch]));
    }
    // Mask, flags, "for Windows NT", "a program", then no subtype and no date.
    for number in [0x3Fu32, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend(number.to_le_bytes());
    }
    let text = format!("{major}.{minor}.{patch}");
    let table: Vec<Vec<u8>> = [
        ("FileDescription", name),
        ("FileVersion", &text),
        ("ProductName", name),
        ("ProductVersion", &text),
    ]
    .map(|(key, value)| {
        let value: Vec<u16> = value.encode_utf16().chain([0]).collect();
        block(key, value.len() as u16, true, &words(&value), &[])
    })
    .into();
    // English, and text as UTF-16.
    let strings = block("StringFileInfo", 0, true, &[], &[block("040904B0", 0, true, &[], &table)]);
    let language = block("Translation", 4, false, &words(&[0x409, 0x4B0]), &[]);
    let info = block("VarFileInfo", 0, true, &[], &[language]);
    block("VS_VERSION_INFO", fixed.len() as u16, false, &fixed, &[strings, info])
}

/// One block of the version: length, length of the value, kind, key, value and
/// the blocks inside it. Every part begins at a multiple of four.
fn block(key: &str, length: u16, is_text: bool, value: &[u8], inside: &[Vec<u8>]) -> Vec<u8> {
    let mut block = words(&[0, length, is_text.into()]);
    block.extend(words(&key.encode_utf16().chain([0]).collect::<Vec<_>>()));
    fill_up(&mut block);
    block.extend(value);
    for inner in inside {
        fill_up(&mut block);
        block.extend(inner);
    }
    let whole = (block.len() as u16).to_le_bytes();
    block[..2].copy_from_slice(&whole);
    block
}

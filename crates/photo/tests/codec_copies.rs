//! M9.183: DiscCraft's copy of craft-image-codecs and PhotoCraft's are two since their revisions differ; while they were
//! one, each had the other's features. Each keeps the pictures it read then.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::Path;

use craft_image_codecs::{DecodeOptions, decode_with};
use disccraft_photo::{import_document, load_image};
use disccraft_test_support::TempDir;

/// PhotoCraft's reader (which takes the pictures DiscCraft's own reader gives up on, and PhotoCraft's documents) reads a
/// HEIC picture: its copy had `heif` from DiscCraft's features; on its own it said "HEIC/HEIF support isn't included in
/// this build".
#[test]
fn photocrafts_reader_reads_heic() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/four_colours.heic");
    let bytes = std::fs::read(&path).unwrap();
    let document = import_document(&path, &bytes).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!((document.size.width, document.size.height), (640, 480));
}

/// DiscCraft's own reader reads a TGA picture: it had TGA from PhotoCraft's features, and gave it to PhotoCraft's
/// reader on its own (which read it alike, more slowly, on a lane of its own).
#[test]
fn disccrafts_reader_reads_tga() {
    // 2 x 2 pixels, uncompressed true colour of 24 bits, the top row first; and the footer of a TGA 2.0 file.
    let mut tga = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0, 24, 0x20];
    for bgr in [[0, 0, 255], [0, 255, 0], [255, 0, 0], [255, 255, 255]] {
        tga.extend(bgr);
    }
    tga.extend([0; 8]);
    tga.extend(b"TRUEVISION-XFILE.\0");
    let image =
        decode_with(&tga, &DecodeOptions::default()).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(image.dimensions(), (2, 2));
    let dir = TempDir::new("photo-tga").unwrap();
    let path = dir.join("four.tga");
    std::fs::write(&path, &tga).unwrap();
    let picture = load_image(&path).unwrap();
    assert_eq!((picture.width, picture.height), (2, 2));
    let red_then_green = [255, 0, 0, 255, 0, 255, 0, 255];
    assert_eq!(picture.rgba[..8], red_then_green);
}

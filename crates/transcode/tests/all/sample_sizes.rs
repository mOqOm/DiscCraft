//! M6.1573: a file that says one of its pictures, or a packet of its sound, is longer than any can be is refused as damaged
//! when it is opened: its bytes were read into memory first (up to 4 GB, several times over for H.264). ffmpeg makes the
//! files; skipped without it.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use disccraft_test_support::{TempDir, ffmpeg};

/// `path` as long as its last sample now is: `longer` bytes more, zeros (of which the system writes none).
fn write(path: &Path, bytes: &[u8], longer: u64) {
    fs::write(path, bytes).unwrap();
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_len(bytes.len() as u64 + longer).unwrap();
}

/// The MP4 or QuickTime file `bytes`, whose `mdat` is its last box, with a last sample of `size` bytes.
fn mp4_with(path: &Path, bytes: &[u8], size: u32) {
    let mut bytes = bytes.to_vec();
    let number =
        |bytes: &[u8], at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    let table = bytes.windows(4).position(|name| name == b"stsz").unwrap();
    assert_eq!(number(&bytes, table + 8), 0, "a length for each sample");
    let last = table + 12 + 4 * number(&bytes, table + 12) as usize;
    let before = number(&bytes, last);
    bytes[last..last + 4].copy_from_slice(&size.to_be_bytes());
    // The mdat, to the end of the file.
    let mut at = 0;
    while &bytes[at + 4..at + 8] != b"mdat" {
        at += number(&bytes, at) as usize;
    }
    bytes[at..at + 4].copy_from_slice(&[0; 4]);
    write(path, &bytes, u64::from(size - before));
}

/// The Matroska file `bytes` with a cluster more, of one block of `size` bytes.
fn matroska_with(path: &Path, bytes: &[u8], size: u32) {
    let mut bytes = bytes.to_vec();
    // The segment, to the end of the file.
    let segment = [0x18, 0x53, 0x80, 0x67];
    let segment = bytes.windows(4).position(|name| name == segment).unwrap();
    bytes[segment + 4..segment + 12].copy_from_slice(&[1, 255, 255, 255, 255, 255, 255, 255]);
    bytes.extend([
        0x1F, 0x43, 0xB6, 0x75, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
    ]);
    bytes.extend([0xE7, 0x82, 0x03, 0xC0, 0xA3, 0x01]);
    bytes.extend(&(u64::from(size) + 4).to_be_bytes()[1..]);
    bytes.extend([0x81, 0, 0, 0x80]);
    write(path, &bytes, u64::from(size));
}

/// The AVI `bytes` with a chunk more of its video, of `size` bytes, and no index.
fn avi_with(path: &Path, bytes: &[u8], size: u32) {
    let index = bytes.windows(4).rposition(|name| name == b"idx1").unwrap();
    let mut bytes = bytes[..index].to_vec();
    let movi = bytes.windows(4).position(|name| name == b"movi").unwrap() - 8;
    bytes.extend(b"00dc");
    bytes.extend(size.to_le_bytes());
    let length = bytes.len() as u32 + size - 8;
    bytes[4..8].copy_from_slice(&length.to_le_bytes());
    bytes[movi + 4..movi + 8].copy_from_slice(&(length - movi as u32).to_le_bytes());
    write(path, &bytes, u64::from(size));
}

#[test]
fn a_file_with_a_sample_no_file_has_is_refused_as_damaged() {
    type With = fn(&Path, &[u8], u32);
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    let dir = TempDir::new("sample-sizes").unwrap();
    let make = |name: &str, args: &[&str]| -> PathBuf {
        let path = dir.join(name);
        let done = Command::new(&ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .args(args)
            .args(if name.contains(".m") && !name.ends_with("mkv") {
                &["-movflags", "+faststart"][..]
            } else {
                &[]
            })
            .arg(&path)
            .status();
        assert!(done.unwrap().success(), "{name}");
        path
    };
    let video = "testsrc=size=320x240:rate=25:duration=1";
    let coded = (64 << 20) + 1;
    let any = (512 << 20) + 1;
    let files: [(&str, &[&str], With, u32); 6] = [
        (
            "h264.mp4",
            &[video, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "5"],
            mp4_with,
            coded,
        ),
        (
            "aac.m4a",
            &["sine=duration=1", "-c:a", "aac"],
            mp4_with,
            coded,
        ),
        ("png.mov", &[video, "-c:v", "png"], mp4_with, any),
        (
            "h264.mkv",
            &[video, "-c:v", "libx264", "-pix_fmt", "yuv420p"],
            matroska_with,
            coded,
        ),
        ("ffv1.mkv", &[video, "-c:v", "ffv1"], matroska_with, any),
        ("mjpeg.avi", &[video, "-c:v", "mjpeg"], avi_with, any),
    ];
    for (name, args, with, size) in files {
        let made = make(name, args);
        let probe = |path: &Path| {
            if name == "aac.m4a" {
                disccraft_transcode::probe_audio_seconds(path).map(|_| ())
            } else {
                disccraft_transcode::first_frame(path).map(|_| ())
            }
        };
        probe(&made).unwrap_or_else(|error| panic!("{name}: {error}"));
        let bytes = fs::read(&made).unwrap();
        let path = dir.join(format!("long-{name}"));
        // One byte less is a length there may be.
        for (size, damaged) in [(size, true), (size - 1, false)] {
            with(&path, &bytes, size);
            let said = probe(&path).err().map(|error| error.to_string());
            let said = said.unwrap_or_default();
            let refused = said.contains(": cannot be read as media, the file is damaged")
                && said.contains(&format!(" has {size} bytes (at most {})", size - 1));
            assert_eq!(refused, damaged, "{name}, {size}: {said:?}");
        }
        fs::remove_file(&path).unwrap();
    }
}

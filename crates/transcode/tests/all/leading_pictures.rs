//! M6.1239: the leading pictures of an open GOP (B pictures shown before the I picture that comes before them in
//! coding order, and that refer to the GOP before it) are the same picture however they are reached: decoded on from
//! the start, asked for alone (decoded from a key picture), going backwards (after the I picture they come before), or
//! with the reader everything shares after a later picture was shown (a thumbnail, a jump in the monitor), as a
//! conversion that shares it reads them. MPEG-2, H.264 and HEVC, in the containers that take the media reader's paths
//! and DiscCraft's own. Before, the media reader decoded the leading pictures of an H.264 I picture that it had started
//! at without the pictures they refer to, kept them, and gave them for them afterwards. Needs ffmpeg (with libx264 and
//! libx265 for those); a codec it cannot make is skipped.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::{FrameReader, Standard, TranscodeOptions, transcode_pictures};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Frames a second, and in each file: four GOPs of MPEG-2, two of H.264 and HEVC.
const RATE: usize = 25;
const FRAMES: usize = 60;
/// A frame after the second GOP's I picture of every file (frame 30).
const LATER: usize = 45;

/// The files: name, codec options, container options. A GOP every 15 frames (MPEG-2) or 30 (H.264, HEVC), open, with
/// B pictures before each I picture but the first; no scene cut adds one.
const FILES: [(&str, &[&str], &[&str]); 10] = [
    ("mpeg2.m2v", MPEG2, &["-f", "mpeg2video"]),
    ("mpeg2.ts", MPEG2, &["-f", "mpegts"]),
    ("mpeg2.mpg", MPEG2, &["-f", "vob"]),
    ("mpeg2.mkv", MPEG2, &["-f", "matroska"]),
    ("h264.ts", H264, &["-f", "mpegts"]),
    ("h264.mp4", H264, &["-f", "mp4"]),
    ("h264.mkv", H264, &["-f", "matroska"]),
    ("hevc.ts", HEVC, &["-f", "mpegts"]),
    ("hevc.mp4", HEVC, &["-f", "mp4", "-tag:v", "hvc1"]),
    ("hevc.mkv", HEVC, &["-f", "matroska"]),
];
const MPEG2: &[&str] = &[
    "-c:v",
    "mpeg2video",
    "-g",
    "15",
    "-bf",
    "2",
    "-b:v",
    "1M",
    "-sc_threshold",
    "1000000000",
];
const H264: &[&str] = &[
    "-c:v",
    "libx264",
    "-preset",
    "veryfast",
    "-x264-params",
    "open-gop=1:keyint=30:min-keyint=30:scenecut=0:bframes=3:b-adapt=0",
];
const HEVC: &[&str] = &[
    "-c:v",
    "libx265",
    "-preset",
    "veryfast",
    "-x265-params",
    "keyint=30:min-keyint=30:open-gop=1:scenecut=0:bframes=3:b-adapt=0:log-level=error",
];

/// `name` made in `dir` with `codec` and `container`; `None` when ffmpeg cannot (no such encoder).
fn made(
    ffmpeg: &Path,
    dir: &Path,
    (name, codec, container): (&str, &[&str], &[&str]),
) -> Option<PathBuf> {
    let path = dir.join(name);
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size=176x144:rate={RATE},format=yuv420p"))
        .args(["-frames:v", &FRAMES.to_string()])
        .args(codec)
        .args(container)
        .arg(&path)
        .status();
    status.is_ok_and(|status| status.success()).then_some(path)
}

/// The files ffmpeg can make, in `dir`.
fn all_made(dir: &TempDir) -> Option<Vec<PathBuf>> {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return None;
    };
    Some(
        FILES
            .iter()
            .filter_map(|file| {
                let made = made(&ffmpeg, dir.path(), *file);
                if made.is_none() {
                    eprintln!("ffmpeg cannot make {}; skipping it", file.0);
                }
                made
            })
            .collect(),
    )
}

fn name(file: &Path) -> String {
    file.file_name().unwrap().to_string_lossy().into_owned()
}

/// The picture of `reader` in the middle of frame `frame`.
fn picture(reader: &FrameReader, frame: usize) -> Vec<u8> {
    reader.frame((frame as f64 + 0.4) / RATE as f64).unwrap().2
}

/// The frames of `file` whose picture `read` gives otherwise than `reference` (decoded on from the start).
fn others(
    reference: &[Vec<u8>],
    read: impl Fn(usize) -> Vec<u8>,
    frames: impl Iterator<Item = usize>,
) -> Vec<usize> {
    let mut wrong: Vec<usize> = frames
        .filter(|frame| read(*frame) != reference[*frame])
        .collect();
    wrong.sort_unstable();
    wrong
}

#[test]
fn the_leading_pictures_of_an_open_gop_are_the_same_however_they_are_reached() {
    let dir = TempDir::new("leading-pictures").unwrap();
    let Some(files) = all_made(&dir) else {
        return;
    };
    let mut problems = Vec::new();
    for file in &files {
        let name = name(file);
        // Decoded on from the start, with a decoder of its own.
        let own = FrameReader::open_own(file).unwrap();
        let reference: Vec<Vec<u8>> = (0..FRAMES).map(|frame| picture(&own, frame)).collect();
        drop(own);
        assert!(
            reference.windows(2).all(|pair| pair[0] != pair[1]),
            "{name}: each frame shows a picture of its own"
        );
        // Each frame alone: decoded from a key picture.
        let alone = others(
            &reference,
            |frame| picture(&FrameReader::open_own(file).unwrap(), frame),
            0..FRAMES,
        );
        // Backwards: each frame before the one read last.
        let backwards = FrameReader::open_own(file).unwrap();
        let back = others(
            &reference,
            |frame| picture(&backwards, frame),
            (0..FRAMES).rev(),
        );
        drop(backwards);
        // The reader everything shares: a later picture first, then all of them in order.
        let shared = FrameReader::open(file).unwrap();
        let _ = picture(&shared, LATER);
        let after = others(&reference, |frame| picture(&shared, frame), 0..FRAMES);
        for (how, wrong) in [
            ("alone", alone),
            ("backwards", back),
            ("after a later one", after),
        ] {
            if !wrong.is_empty() {
                problems.push(format!("{name}, {how}: frames {wrong:?}"));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A conversion of the pictures from a leading picture on, with the reader that showed a later picture (a thumbnail),
/// is the same as one with a reader of its own.
#[test]
fn a_conversion_from_a_leading_picture_on_has_its_own_pictures_after_a_later_one_was_shown() {
    let dir = TempDir::new("leading-conversion").unwrap();
    let Some(files) = all_made(&dir) else {
        return;
    };
    let options = TranscodeOptions {
        standard: Standard::Pal,
        video_bitrate: 4_000_000,
        max_bitrate: 8_000_000,
        ..TranscodeOptions::default()
    };
    // From frame 29 on: a leading picture of the I picture at frame 30 in every file.
    let range = 29..FRAMES as u64;
    let mut problems = Vec::new();
    for file in &files {
        let name = name(file);
        let copy = |to: &str| {
            let path = dir.join(format!("{to}-{name}"));
            std::fs::copy(file, &path).unwrap();
            path
        };
        let (fresh, again, shown) = (copy("fresh"), copy("again"), copy("shown"));
        let first = transcode_pictures(&fresh, range.clone(), &options, None).unwrap();
        let second = transcode_pictures(&again, range.clone(), &options, None).unwrap();
        assert!(first == second, "{name}: two conversions are the same");
        let reader = FrameReader::open(&shown).unwrap();
        let _ = picture(&reader, LATER);
        let after = transcode_pictures(&shown, range.clone(), &options, None).unwrap();
        drop(reader);
        if after != first {
            problems.push(name);
        }
    }
    assert!(
        problems.is_empty(),
        "converted otherwise after a later picture was shown: {problems:?}"
    );
}

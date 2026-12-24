//! M6.756 check: one-pass VBR keeps its scan of the frames where it is told ([`TranscodeOptions::scan_file`]), and a
//! transcode at another bit rate reads it instead of decoding the source once more: the stream is the one a fresh scan
//! gives, byte for byte. A kept scan is really read (another clip's of as many frames changes the stream), and a file
//! that is not a scan is measured again and written over. M6.760: an HD Blu-ray's MPEG-2 in the same way
//! ([`transcode_h264_range`]'s scan file). ffmpeg makes the clips (skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::hd::{HdCodec, HdOptions, transcode_h264_range};
use disccraft_transcode::{RateMode, Standard, TranscodeOptions, transcode};
use filmcraft_time::Tick;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Sixty frames at 29.97 of the lavfi graph `graph`, 320 x 240 H.264.
fn clip(ffmpeg: &Path, graph: &str, path: &Path) {
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", graph])
        .args(["-frames:v", "60", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(path)
        .status()
        .unwrap();
    assert!(made.success(), "{graph}");
}

/// The MPEG-2 video of `input` at `bitrate` (one-pass VBR), its scan kept at `scan` when given.
fn video(input: &Path, dir: &Path, bitrate: u32, scan: Option<&Path>) -> Vec<u8> {
    let out = dir.join("video.m2v");
    let options = TranscodeOptions {
        standard: Standard::Ntsc,
        video_bitrate: bitrate,
        scan_file: scan.map(Path::to_path_buf),
        ..TranscodeOptions::default()
    };
    transcode(input, &out, &dir.join("audio.wav"), &options, &mut |_| {}).unwrap();
    std::fs::read(&out).unwrap()
}

#[test]
fn a_kept_scan_makes_the_same_stream_at_another_rate() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("kept-scan").unwrap();
    let (calm, busy) = (dir.join("calm.mp4"), dir.join("busy.mp4"));
    clip(&ffmpeg, "testsrc2=size=320x240:rate=30000/1001", &calm);
    clip(
        &ffmpeg,
        "testsrc2=size=320x240:rate=30000/1001,noise=alls=40:allf=t",
        &busy,
    );
    let scan: PathBuf = dir.join("calm.scan");

    // Kept at one rate, read at another: the stream of a fresh scan.
    let first = video(&calm, &dir, 4_000_000, Some(&scan));
    assert_eq!(first, video(&calm, &dir, 4_000_000, None));
    let kept = std::fs::read(&scan).unwrap();
    assert_eq!(kept.len(), 40 + 60 * 8, "sixty frames kept");
    let fresh = video(&calm, &dir, 3_000_000, None);
    assert_eq!(video(&calm, &dir, 3_000_000, Some(&scan)), fresh);
    assert_eq!(std::fs::read(&scan).unwrap(), kept, "read, not made again");

    // Another clip's scan of as many frames is read too (and changes the stream): it is not measured again.
    let busy_fresh = video(&busy, &dir, 3_000_000, None);
    assert_ne!(video(&busy, &dir, 3_000_000, Some(&scan)), busy_fresh);

    // What is not a scan is measured again and written over.
    let other = dir.join("busy.scan");
    std::fs::write(&other, b"not a scan").unwrap();
    assert_eq!(video(&busy, &dir, 3_000_000, Some(&other)), busy_fresh);
    assert_eq!(std::fs::read(&other).unwrap().len(), 40 + 60 * 8);
    let parts = std::fs::read_dir(&*dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".part"))
        .count();
    assert_eq!(parts, 0, "no part file left");
}

/// The HD MPEG-2 video (720p59.94, one-pass VBR) of `input` at `kbps`, its scan kept at `scan` when given.
fn hd_video(input: &Path, dir: &Path, kbps: u32, scan: Option<&Path>) -> Vec<u8> {
    let (es, index) = (dir.join("video.es"), dir.join("video.idx"));
    let options = HdOptions {
        width: 1280,
        height: 720,
        fps_num: 60_000,
        fps_den: 1001,
        target_kbps: kbps,
        max_kbps: 20_000,
        codec: HdCodec::Mpeg2,
        quality: disccraft_transcode::BEST_QUALITY,
        rendering: disccraft_transcode::Rendering::default(),
        mode: RateMode::Vbr,
        interlaced: false,
        wide: false,
        preset: Default::default(),
    };
    transcode_h264_range(
        input,
        (&es, &index),
        &options,
        (Tick(0), None),
        scan,
        &mut |_| {},
    )
    .unwrap();
    std::fs::read(&es).unwrap()
}

#[test]
fn a_kept_scan_makes_the_same_hd_mpeg2_stream_at_another_rate() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("kept-hd-scan").unwrap();
    let (calm, busy) = (dir.join("calm.mp4"), dir.join("busy.mp4"));
    clip(&ffmpeg, "testsrc2=size=1280x720:rate=60000/1001", &calm);
    clip(
        &ffmpeg,
        "testsrc2=size=1280x720:rate=60000/1001,noise=alls=40:allf=t",
        &busy,
    );
    let scan = dir.join("calm.scan");
    let first = hd_video(&calm, &dir, 8_000, Some(&scan));
    assert_eq!(first, hd_video(&calm, &dir, 8_000, None));
    let kept = std::fs::read(&scan).unwrap();
    assert_eq!(kept.len(), 40 + 60 * 8, "sixty frames kept");
    let fresh = hd_video(&calm, &dir, 6_000, None);
    assert_eq!(hd_video(&calm, &dir, 6_000, Some(&scan)), fresh);
    assert_eq!(std::fs::read(&scan).unwrap(), kept, "read, not made again");
    // Really read: another clip's scan changes the stream.
    assert_ne!(
        hd_video(&busy, &dir, 6_000, Some(&scan)),
        hd_video(&busy, &dir, 6_000, None)
    );
}

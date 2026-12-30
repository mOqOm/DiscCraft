//! M6.1671: an HD encode that came out over its target is made again only when its drive has room for the stream once
//! more (the stream it came out as stays until the new one is whole). The room a build asks for before it begins counts
//! one copy of each (Not Enough Free Space): without room for a second, the stream is kept as it came out, without an
//! error and without a part file left, where before it was made again into the room the rest of the build needed. With
//! room, it is made again as before. ffmpeg makes the source (skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::RateMode;
use disccraft_transcode::hd::{HdCodec, HdOptions, set_free_room, transcode_h264};

/// The room the drive has, as this test says (the platform's tells the drive's).
static FREE: AtomicU64 = AtomicU64::new(0);

fn free(_: &Path) -> Option<u64> {
    Some(FREE.load(Ordering::Relaxed))
}

/// Three seconds of 720p 59.94 noise that changes every picture (1.41 times 3.5 Mbit/s in the encoder's usual decisions).
fn noise(ffmpeg: &Path, dir: &TempDir) -> PathBuf {
    let path = dir.join("noise.mp4");
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=1280x720:rate=60000/1001,noise=alls=40:allf=t,format=yuv420p")
        .args([
            "-t",
            "3",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "16",
        ])
        .arg(&path)
        .status();
    assert!(made.is_ok_and(|status| status.success()));
    path
}

#[test]
fn a_stream_over_its_target_is_made_again_only_where_there_is_room_for_it() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    set_free_room(free);
    let dir = TempDir::new("hd-room").unwrap();
    let source = noise(&ffmpeg, &dir);
    let options = HdOptions {
        width: 1280,
        height: 720,
        fps_num: 60_000,
        fps_den: 1001,
        target_kbps: 3_500,
        max_kbps: 24_000,
        codec: HdCodec::H264,
        quality: disccraft_transcode::BEST_QUALITY,
        rendering: disccraft_transcode::Rendering::default(),
        mode: RateMode::Vbr,
        interlaced: false,
        wide: false,
        preset: Default::default(),
    };
    let mut over = Vec::new();
    // (A megabyte: less than the stream, about 1.3 MB at the target.)
    for (room, name) in [(1 << 20, "short"), (u64::MAX, "ample")] {
        FREE.store(room, Ordering::Relaxed);
        let (es, index) = (
            dir.join(format!("{name}.h264")),
            dir.join(format!("{name}.idx")),
        );
        let frames = transcode_h264(&source, &es, &index, &options, &mut |_| {}).unwrap();
        let target = frames as f64 * 3_500_000.0 * 1001.0 / 60_000.0 / 8.0;
        let made = std::fs::metadata(&es).unwrap().len() as f64 / target;
        eprintln!("{name}: {made:.4} times the target");
        over.push(made);
        let left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|file| file.ends_with(".part") || file.ends_with(".second"))
            .collect();
        assert!(left.is_empty(), "{name}: {left:?}");
    }
    // Kept as it came out without the room (before: made again into it, 1.0 times); made again with it.
    assert!(over[0] > 1.3, "{over:?}");
    assert!(over[1] < 1.02, "{over:?}");
}

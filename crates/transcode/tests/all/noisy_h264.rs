//! M6.1665: the processor's H.264 keeps to its target with pictures too noisy for the encoder's usual decisions at
//! that rate. 720p 59.94 and 1080i of full-frame noise that changes every picture came out at 1.41 and 1.75 times their
//! 3.5 Mbit/s, and SD at 1.13 times its 600 kbit/s (craft-video's Balanced preset does not go under about 5.2 and
//! 6.6 Mbit/s in 720p and 1080i with such pictures, whatever the target); they are now made again with its Quality
//! decisions, and lower while they are still over. Checked with ffmpeg as the oracle (skipped without it). M6.1671: and
//! the passes made again are told as such, after the first pass's nine tenths, as part files.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::Command;

use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::RateMode;
use disccraft_transcode::hd::{
    HdCodec, HdOptions, HdPart, HdStep, fits_the_buffer, read_h264_index, transcode_h264_part_told,
};

/// `seconds` of noise that changes every picture, over ffmpeg's test pictures, of `size` at `rate` (its frames).
fn noise(ffmpeg: &Path, dir: &TempDir, (size, rate): (&str, &str), seconds: u32) -> PathBuf {
    let path = dir.join(format!("noise-{size}.mp4"));
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!(
            "testsrc2=size={size}:rate={rate},noise=alls=40:allf=t,format=yuv420p"
        ))
        .args(["-t", &seconds.to_string(), "-c:v", "libx264"])
        .args(["-preset", "ultrafast", "-crf", "16"])
        .arg(&path)
        .status();
    assert!(made.is_ok_and(|status| status.success()));
    path
}

/// How many pictures ffmpeg makes of `stream`, without an error.
fn decoded(ffmpeg: &Path, stream: &Path) -> u64 {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-xerror", "-f", "h264", "-i"])
        .arg(stream)
        .args(["-f", "framecrc", "-"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && said.is_empty(), "{said}");
    let lines = String::from_utf8_lossy(&output.stdout).into_owned();
    lines.lines().filter(|line| !line.starts_with('#')).count() as u64
}

/// The files in `dir` of the stream `name` but for the stream and its index.
fn beside(dir: &Path, name: &str) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|file| {
            file.starts_with(&format!("{name}."))
                && *file != format!("{name}.h264")
                && *file != format!("{name}.idx")
        })
        .collect()
}

/// M6.1671: an encode made again for coming out over its target told its first pass in nine tenths of the work, without
/// going back, then the passes made again as such, up to the end (before, the first pass went to the end, and the bar
/// stood at 100 % while it was made again), and wrote them as part files (before, `.second` files, which a build that
/// ended before it was done left in the cache).
fn assert_told_again(name: &str, told: &[(f32, HdStep)], again_files: &[String]) {
    let went_back = told.windows(2).any(|two| two[1].0 + 1e-6 < two[0].0);
    assert!(!went_back, "{name}: went back: {told:?}");
    let Some(again) = told.iter().position(|(_, step)| *step == HdStep::Again) else {
        panic!("{name}: no pass made again was told");
    };
    let first = told[..again]
        .iter()
        .map(|(fraction, _)| *fraction)
        .fold(0.0, f32::max);
    assert!(
        first <= 0.9 + 1e-6,
        "{name}: the first pass went to {first}"
    );
    assert_eq!(
        told.last().map(|(fraction, _)| *fraction),
        Some(1.0),
        "{name}"
    );
    assert!(
        !again_files.is_empty() && again_files.iter().all(|file| file.ends_with(".part")),
        "{name}: {again_files:?}"
    );
}

#[test]
fn pictures_too_noisy_for_the_rate_are_made_again_to_keep_to_it() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("noisy-h264").unwrap();
    let mut over_the_rate = Vec::new();
    // (The last, of 21 groups of pictures, is encoded in two stretches at a time where the computer has room for two.)
    for (name, (width, height), (fps_num, fps_den), interlaced, seconds, kbps) in [
        ("720p", (1280, 720), (60_000, 1001), false, 3, 3_500),
        ("1080i", (1920, 1080), (30_000, 1001), true, 3, 3_500),
        ("480p", (720, 480), (30_000, 1001), false, 21, 600),
    ] {
        let size = format!("{width}x{height}");
        let source = noise(
            &ffmpeg,
            &dir,
            (&size, &format!("{fps_num}/{fps_den}")),
            seconds,
        );
        let options = HdOptions {
            width,
            height,
            fps_num,
            fps_den,
            target_kbps: kbps,
            max_kbps: 24_000,
            codec: HdCodec::H264,
            quality: disccraft_transcode::BEST_QUALITY,
            rendering: disccraft_transcode::Rendering::default(),
            mode: RateMode::Vbr,
            interlaced,
            wide: false,
            preset: Default::default(),
        };
        let (es, index) = (
            dir.join(format!("{name}.h264")),
            dir.join(format!("{name}.idx")),
        );
        // M6.1671: what it told as it went, and the files beside the stream while it was made again.
        let (mut told, mut again_files) = (Vec::new(), Vec::new());
        let frames = transcode_h264_part_told(
            &source,
            (&es, &index),
            &options,
            &HdPart::default(),
            None,
            &mut |fraction, step| {
                if step == HdStep::Again && again_files.is_empty() {
                    again_files = beside(dir.path(), name);
                }
                told.push((fraction, step));
            },
        )
        .unwrap();
        assert_told_again(name, &told, &again_files);
        let target = frames as f64 * f64::from(kbps) * 1000.0 * f64::from(fps_den)
            / f64::from(fps_num)
            / 8.0;
        let made = std::fs::metadata(&es).unwrap().len();
        // (Before: 1.4055, 1.7511 and 1.1269 times.)
        let over = made as f64 / target;
        eprintln!("{name}: {made} bytes, {over:.4} times the target");
        if over > 1.02 {
            over_the_rate.push(format!("{name}: {made} bytes, {over:.4} times the target"));
        }
        let units = read_h264_index(&index).unwrap();
        assert_eq!(units.len() as u64, frames, "{name}");
        assert!(fits_the_buffer(&units, &options), "{name}");
        assert_eq!(decoded(&ffmpeg, &es), frames, "{name}");
        // What was made first is gone.
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|file| file.ends_with(".part") || file.ends_with(".second"))
            .collect();
        assert!(names.is_empty(), "{names:?}");
    }
    assert!(over_the_rate.is_empty(), "{over_the_rate:#?}");
}

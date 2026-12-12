//! M6.777 (GitHub #68): transport streams with pictures missing in the middle: packets lost (a broadcast), and a pause
//! while the clock ran on. They are read at their own rate with each picture at its time; before, the rate was the
//! pictures' count over the time, so H.264 ran slow up to the gap, and it stopped at the damaged picture. Needs ffmpeg
//! with libx264 (and libx265 for HEVC); skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_test_support::{TempDir, ffmpeg};
use std::path::{Path, PathBuf};
use std::process::Command;

const RATE: usize = 25;
/// A transport stream packet.
const PACKET: usize = 188;

/// Five seconds of SD, whose clock starts at `clock` seconds; `name` its file.
fn recording(
    ffmpeg: &Path,
    dir: &TempDir,
    name: &str,
    clock: u32,
    options: &[&str],
) -> Option<PathBuf> {
    let out = dir.join(name);
    Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size=720x576:rate={RATE},format=yuv420p"))
        .args(["-f", "lavfi", "-i", "sine=frequency=400:sample_rate=48000"])
        .args(["-t", "5", "-g", "12", "-bf", "2"])
        .args(options)
        .args(["-c:a", "ac3", "-output_ts_offset", &clock.to_string()])
        .args(["-f", "mpegts"])
        .arg(&out)
        .status()
        .is_ok_and(|status| status.success())
        .then_some(out)
}

/// The picture of `file` in the middle of frame `frame`.
fn picture(file: &Path, frame: usize) -> Vec<u8> {
    disccraft_transcode::frame_at(file, (frame as f64 + 0.4) / RATE as f64)
        .unwrap()
        .2
}

fn length_and_rate(file: &Path) -> (f64, f64) {
    let probe = disccraft_transcode::probe_video(file).unwrap();
    (probe.seconds, probe.fps)
}

#[test]
fn a_stream_with_pictures_missing_keeps_its_rate_and_each_picture_its_time() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("lost").unwrap();
    let x264 = "keyint=12:min-keyint=12:scenecut=0";
    let x265 = "keyint=12:min-keyint=12:scenecut=0:open-gop=0:log-level=error";
    let codecs: [(&str, &[&str]); 3] = [
        (
            "h264",
            &["-c:v", "libx264", "-b:v", "3M", "-x264-params", x264],
        ),
        (
            "hevc",
            &["-c:v", "libx265", "-b:v", "3M", "-x265-params", x265],
        ),
        ("mpeg2", &["-c:v", "mpeg2video", "-b:v", "6M"]),
    ];
    for (codec, options) in codecs {
        let file = |name: &str, clock| {
            recording(&ffmpeg, &dir, &format!("{codec}-{name}.ts"), clock, options)
        };
        let (Some(whole), Some(later)) = (file("whole", 1), file("later", 9)) else {
            eprintln!("ffmpeg cannot make {codec}; skipping it");
            continue;
        };
        assert!(!disccraft_transcode::has_lost_pictures(&whole), "{codec}");
        let bytes = std::fs::read(&whole).unwrap();

        // About half a second of packets lost from 1.9 seconds on.
        let packets = bytes.len() / PACKET;
        let (from, to) = (packets * 3 / 8 * PACKET, packets / 2 * PACKET);
        let lost = dir.join(format!("{codec}-lost.ts"));
        std::fs::write(&lost, [&bytes[..from], &bytes[to..]].concat()).unwrap();
        assert!(disccraft_transcode::has_lost_pictures(&lost), "{codec}");
        let (seconds, fps) = length_and_rate(&lost);
        assert!((seconds - 5.0).abs() < 0.02, "{codec}: {seconds}");
        assert!((fps - 25.0).abs() < 1e-6, "{codec}: {fps}");
        // Every frame shows something, and those away from the gap (a GOP after it) their own picture.
        for frame in 0..125 {
            let shown = picture(&lost, frame);
            if !(40..80).contains(&frame) {
                assert!(
                    shown == picture(&whole, frame),
                    "{codec}: lost: frame {frame}"
                );
            }
        }

        // Five seconds, three without anything, and five more, by one clock.
        let paused = dir.join(format!("{codec}-paused.ts"));
        std::fs::write(&paused, [bytes, std::fs::read(&later).unwrap()].concat()).unwrap();
        assert!(disccraft_transcode::has_lost_pictures(&paused), "{codec}");
        assert!(
            !disccraft_transcode::ts_index::is_joined(&paused),
            "{codec}"
        );
        let (seconds, fps) = length_and_rate(&paused);
        assert!((seconds - 13.0).abs() < 0.02, "{codec}: {seconds}");
        assert!((fps - 25.0).abs() < 1e-6, "{codec}: {fps}");
        for frame in [0, 60, 124, 125, 160, 199, 200, 201, 260, 324, 130, 10] {
            let own = match frame {
                0..125 => frame,
                125..200 => 124,
                _ => frame - 200,
            };
            assert!(
                picture(&paused, frame) == picture(&whole, own),
                "{codec}: paused: frame {frame}"
            );
        }
    }
}

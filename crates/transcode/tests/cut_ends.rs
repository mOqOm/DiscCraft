//! M6.783 (GitHub #68): transport streams that stop in the middle of a picture (a file split by its size, a copy or a
//! recording that stopped). They are read up to the last picture before which none is missing. Before, the conversion
//! stopped at the picture that is cut ("CABAC read past end of slice data"). Needs ffmpeg with libx264 (and libx265 for
//! HEVC); skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_test_support::{TempDir, ffmpeg};
use std::path::Path;
use std::process::Command;

const RATE: usize = 25;
/// A transport stream packet.
const PACKET: usize = 188;

/// The picture of `file` in the middle of frame `frame`.
fn picture(file: &Path, frame: usize) -> Vec<u8> {
    disccraft_transcode::frame_at(file, (frame as f64 + 0.4) / RATE as f64)
        .unwrap()
        .2
}

/// How many pictures `file` is long.
fn length(file: &Path) -> usize {
    let probe = disccraft_transcode::probe_video(file).unwrap();
    assert!((probe.fps - RATE as f64).abs() < 1e-6, "{}", probe.fps);
    (probe.seconds * RATE as f64).round() as usize
}

#[test]
fn a_stream_cut_in_a_picture_ends_with_the_last_whole_one() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("cut-ends").unwrap();
    let x264 = "keyint=12:min-keyint=12:scenecut=0:bframes=3:b-pyramid=normal";
    let x265 = "keyint=12:min-keyint=12:scenecut=0:bframes=3:log-level=error";
    let codecs: [(&str, &[&str]); 3] = [
        ("cabac", &["-c:v", "libx264", "-x264-params", x264]),
        (
            "cavlc",
            &["-c:v", "libx264", "-coder", "0", "-x264-params", x264],
        ),
        ("hevc", &["-c:v", "libx265", "-x265-params", x265]),
    ];
    for (codec, options) in codecs {
        let whole = dir.join(format!("{codec}.ts"));
        let made = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=size=720x576:rate={RATE},format=yuv420p"))
            .args(["-f", "lavfi", "-i", "sine=frequency=400:sample_rate=48000"])
            .args(["-t", "4"])
            .args(options)
            .args(["-c:a", "ac3", "-f", "mpegts"])
            .arg(&whole)
            .status();
        if !made.is_ok_and(|status| status.success()) {
            eprintln!("ffmpeg cannot make {codec}; skipping it");
            continue;
        }
        let pictures = length(&whole);
        assert_eq!(pictures, 100, "{codec}");
        assert!(!disccraft_transcode::ends_in_a_picture(&whole), "{codec}");
        let bytes = std::fs::read(&whole).unwrap();
        for part in [43, 61, 87] {
            let name = format!("{codec} {part}");
            let cut = dir.join(format!("{codec}-{part}.ts"));
            let at = bytes.len() / PACKET * part / 100 * PACKET;
            std::fs::write(&cut, bytes.get(..at).unwrap()).unwrap();
            assert!(disccraft_transcode::ends_in_a_picture(&cut), "{name}");
            let length = length(&cut);
            assert!(length.abs_diff(part) <= 12, "{name}: {length}");
            for frame in [0, length / 2, length - 2, length - 1] {
                assert!(
                    picture(&cut, frame) == picture(&whole, frame),
                    "{name}: {frame} of {length}"
                );
            }
        }
    }
}

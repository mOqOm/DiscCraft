//! M6.774 (GitHub #68): H.264 in a transport stream whose GOPs open with an I picture that is no IDR picture and says
//! no more than its parameter sets, as a camcorder's AVCHD has them. The whole recording (one IDR picture, the first)
//! shows the same pictures wherever one jumps to, and a piece cut out of its middle, which has no IDR picture, opens:
//! it did not before ("no random-access picture"), with its pictures and its sound where the recording has them.
//! Needs ffmpeg with libx264; skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_test_support::{TempDir, ffmpeg};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Frames a second, and in the recording.
const RATE: usize = 25;
const FRAMES: usize = 200;
/// A transport stream packet.
const PACKET: usize = 188;

/// Eight seconds of SD: a GOP every 12 frames with two B pictures before its I picture, the recovery point messages
/// taken out, and AC-3 whose tone rises.
fn recording(ffmpeg: &Path, dir: &TempDir) -> Option<PathBuf> {
    let video = dir.join("recording.ts");
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size=720x576:rate={RATE},format=yuv420p"))
        .args(["-f", "lavfi", "-i"])
        .arg("aevalsrc=0.4*sin(2*PI*(200+60*t)*t):s=48000")
        .args([
            "-frames:v",
            &FRAMES.to_string(),
            "-t",
            "8",
            "-c:v",
            "libx264",
        ])
        .args(["-preset", "veryfast", "-b:v", "4M", "-bf", "2"])
        .args([
            "-x264-params",
            "open-gop=1:keyint=12:min-keyint=12:scenecut=0:b-adapt=0",
        ])
        .args(["-bsf:v", "filter_units=remove_types=6"])
        .args(["-c:a", "ac3", "-b:a", "192k", "-f", "mpegts"])
        .arg(&video)
        .status();
    made.is_ok_and(|status| status.success()).then_some(video)
}

/// The transport stream `file`'s video and its index: each frame's time (90 kHz), and how many are IDR pictures.
fn times(file: &Path) -> (Vec<i64>, usize) {
    let (_, index) = disccraft_transcode::ts_index::open(file).unwrap();
    let stream = index
        .streams
        .iter()
        .find(|stream| {
            stream
                .units
                .iter()
                .any(|unit| unit.dts.is_some() && unit.pts != unit.dts)
        })
        .unwrap();
    let keys = stream.units.iter().filter(|unit| unit.key).count();
    (
        stream.units.iter().filter_map(|unit| unit.pts).collect(),
        keys,
    )
}

/// The picture of `file` in the middle of frame `frame`.
fn picture(file: &Path, frame: usize) -> Vec<u8> {
    disccraft_transcode::frame_at(file, (frame as f64 + 0.4) / RATE as f64)
        .unwrap()
        .2
}

/// A second of `file`'s sound from sample frame `start` on.
fn sound(file: &Path, start: i64) -> Vec<f32> {
    disccraft_transcode::AudioReader::open(file)
        .unwrap()
        .read_stereo(u64::try_from(start).unwrap(), 48_000, 48_000)
        .unwrap()
}

/// How far `one` is from `other` at most.
fn furthest(one: &[f32], other: &[f32]) -> f32 {
    assert!(!one.is_empty() && one.len() == other.len());
    one.iter()
        .zip(other)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max)
}

#[test]
fn a_recording_without_idr_pictures_opens_and_jumps_from_its_i_pictures() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("open-gops").unwrap();
    let Some(whole) = recording(&ffmpeg, &dir) else {
        eprintln!("ffmpeg has no libx264; skipping");
        return;
    };
    let (shown, keys) = times(&whole);
    assert_eq!((shown.len(), keys), (FRAMES, 1));
    let probe = disccraft_transcode::probe_video(&whole).unwrap();
    assert!((probe.seconds - 8.0).abs() < 1e-6, "{probe:?}");

    // The same pictures in order and jumped to, back and forth, the ones shown before a GOP's I picture among them
    // (the I pictures are frames 12 x n, the two before them decoded after them).
    let looked = [0, 1, 11, 12, 13, 70, 71, 72, 73, 130, 131, 132, 143, 199];
    let reader = disccraft_transcode::FrameReader::open(&whole).unwrap();
    let in_order: Vec<Vec<u8>> = (0..FRAMES)
        .map(|frame| reader.frame((frame as f64 + 0.4) / RATE as f64).unwrap().2)
        .enumerate()
        .filter_map(|(frame, picture)| looked.contains(&frame).then_some(picture))
        .collect();
    for (at, frame) in looked.into_iter().enumerate().rev() {
        assert!(picture(&whole, frame) == in_order[at], "frame {frame}");
    }

    // The last five eighths of it, cut between two packets: in the middle of a GOP.
    let bytes = std::fs::read(&whole).unwrap();
    let from = bytes.len() / PACKET * 3 / 8 * PACKET;
    let cut = dir.join("cut.ts");
    std::fs::write(&cut, &bytes[from..]).unwrap();
    let (kept, keys) = times(&cut);
    assert_eq!(keys, 0);
    // It starts at its earliest picture, so many frames into the recording.
    let start = kept.iter().min().unwrap() - shown.iter().min().unwrap();
    let skipped = usize::try_from(start / 3600).unwrap();
    assert!(skipped > 60 && skipped % 12 != 0, "{skipped}");
    let probe = disccraft_transcode::probe_video(&cut).unwrap();
    let seconds = (FRAMES - skipped) as f64 / RATE as f64;
    assert!(
        (probe.seconds - seconds).abs() < 1e-6,
        "{probe:?}, {seconds}"
    );
    // The first I picture from the start up to its own time, then the recording's pictures.
    let first = skipped.next_multiple_of(12);
    for frame in [0, first - skipped, 40, 13, 77, FRAMES - skipped - 1] {
        let wanted = picture(&whole, first.max(skipped + frame));
        assert!(picture(&cut, frame) == wanted, "frame {frame} of the cut");
    }
    // The sound, a second and more into it, is the recording's at the same time (AC-3 decoded from another frame on).
    let offset = start * 48_000 / 90_000;
    for at in [60_000, 150_000] {
        let off = furthest(&sound(&cut, at), &sound(&whole, at + offset));
        assert!(off < 1e-3, "sound {at}: {off}");
        // A hundredth of a second away it is not.
        let off = furthest(&sound(&cut, at), &sound(&whole, at + offset + 480));
        assert!(off > 0.1, "sound {at}: {off}");
    }
}

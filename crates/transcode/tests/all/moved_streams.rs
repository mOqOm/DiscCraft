//! M6.1433: a recording whose programme moves its streams on the way (a programme map table of another version gives them
//! other PIDs) is read as its first video stream, which ends at the move, and the reader counts the sound of the moved streams
//! as another stream: that one starts after the pictures, and none of it is heard with them. A stream that comes in beside
//! pictures that go on is heard. ffmpeg makes the recordings; skipped without it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::starts_after_the_pictures;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A second of pictures and of a tone of each of `pitches` (a stream each) in a transport stream, made with `more` options.
fn part(ffmpeg: &Path, path: &Path, pitches: &[u32], more: &[&str]) -> Vec<u8> {
    let mut command = Command::new(ffmpeg);
    command.args(["-v", "error", "-y", "-f", "lavfi", "-i"]);
    command.arg("testsrc2=s=720x480:r=30000/1001:d=1");
    for pitch in pitches {
        command.args(["-f", "lavfi", "-i"]);
        command.arg(format!("sine=f={pitch}:r=48000:d=1"));
    }
    command.args(["-map", "0:v"]);
    for number in 1..=pitches.len() {
        command.args(["-map".to_owned(), format!("{number}:a")]);
    }
    command.args(["-c:v", "mpeg2video", "-b:v", "6M", "-g", "12", "-bf", "0"]);
    command.args(["-c:a", "ac3", "-b:a", "192k"]);
    let status = command.args(more).args(["-f", "mpegts"]).arg(path).status();
    assert!(status.unwrap().success(), "{}", path.display());
    std::fs::read(path).unwrap()
}

/// A recording of two parts: the first second with a tone of 400 Hz, then one of `second`, whose tables are of the next
/// version, with `more` options (its times go on from the first's).
fn recording(ffmpeg: &Path, dir: &Path, name: &str, second: &[u32], more: &[&str]) -> PathBuf {
    let first = part(ffmpeg, &dir.join("first.ts"), &[400], &[]);
    let mut options = vec!["-output_ts_offset", "1", "-tables_version", "1"];
    options.extend(more);
    let then = part(ffmpeg, &dir.join("then.ts"), second, &options);
    let path = dir.join(name);
    std::fs::write(&path, [first, then].concat()).unwrap();
    path
}

#[test]
fn the_sound_of_streams_that_moved_starts_after_the_pictures() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    let dir = TempDir::new("moved-streams").unwrap();
    // Its streams on the PIDs from 0x200 on in the second part.
    let moved = recording(
        &ffmpeg,
        &dir,
        "moved.ts",
        &[700],
        &["-mpegts_start_pid", "0x200"],
    );
    let probe = disccraft_transcode::probe_video(&moved).unwrap();
    assert!((probe.seconds - 1.0).abs() < 0.1, "{probe:?}");
    assert_eq!(disccraft_transcode::audio_stream_count(&moved), 2);
    assert!(!starts_after_the_pictures(&moved, 0));
    assert!(starts_after_the_pictures(&moved, 1));
    // A second sound beside the same pictures and sound, which go on.
    let added = recording(&ffmpeg, &dir, "added.ts", &[400, 700], &[]);
    let probe = disccraft_transcode::probe_video(&added).unwrap();
    assert!((probe.seconds - 2.0).abs() < 0.1, "{probe:?}");
    assert_eq!(disccraft_transcode::audio_stream_count(&added), 2);
    assert!(!starts_after_the_pictures(&added, 0));
    assert!(!starts_after_the_pictures(&added, 1));
    // Two sounds from the start.
    let two = dir.join("two.ts");
    let _ = part(&ffmpeg, &two, &[400, 700], &[]);
    assert_eq!(disccraft_transcode::audio_stream_count(&two), 2);
    assert!(!starts_after_the_pictures(&two, 1));
    // (No stream that is not there.)
    assert!(!starts_after_the_pictures(&moved, 2));
}

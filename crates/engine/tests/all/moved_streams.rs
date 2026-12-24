//! M6.1433: of a recording whose programme moves its streams on the way (a programme map table of another version gives them
//! other PIDs), DiscCraft reads the pictures up to the move, and the sound of the moved streams comes after them. A timeline
//! made of it has a track of its sound only, as Encore CS6 makes it (docs/encore-behavior.md 9.111); before, a second track
//! played the moved sound, silent all through the title. Joined to a timeline, it gives no track for that sound either, and a
//! file joined after it gets a track for its second stream. A stream that comes in beside pictures that go on keeps its
//! track. ffmpeg makes the recordings; skipped without it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_engine::Session;
use disccraft_project::TimelineId;
use disccraft_test_support::{TempDir, ffmpeg};
use serde_json::{Value, json};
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

fn import(session: &mut Session, path: &Path) -> Value {
    let answer = session.execute("asset.import", &json!({ "path": path.to_string_lossy() }));
    answer.unwrap()["asset"].clone()
}

/// The streams of the audio tracks of a timeline made of `path`, and the timeline.
fn made_of(session: &mut Session, path: &Path) -> (Vec<u32>, Value) {
    let asset = import(session, path);
    let made = session.execute("timeline.create", &json!({ "asset": asset }));
    let timeline = made.unwrap()["timeline"].clone();
    (streams(session, &timeline), timeline)
}

/// The streams of the audio tracks of `timeline`.
fn streams(session: &Session, timeline: &Value) -> Vec<u32> {
    let found = session
        .project
        .timeline(TimelineId(timeline.as_u64().unwrap()));
    let found = found.unwrap();
    found.audio.iter().map(|track| track.stream).collect()
}

/// `path` put at the end of `timeline`; the streams of its audio tracks then.
fn joined(session: &mut Session, timeline: &Value, path: &Path) -> Vec<u32> {
    let asset = import(session, path);
    let params = json!({ "timeline": timeline, "asset": asset });
    session.execute("timeline.appendVideo", &params).unwrap();
    streams(session, timeline)
}

#[test]
fn the_sound_of_streams_that_moved_gets_no_track() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    let dir = TempDir::new("engine-moved-streams").unwrap();
    let moved = recording(
        &ffmpeg,
        &dir,
        "moved.ts",
        &[700],
        &["-mpegts_start_pid", "0x200"],
    );
    let added = recording(&ffmpeg, &dir, "added.ts", &[400, 700], &[]);
    let (one, two) = (dir.join("one.ts"), dir.join("two.ts"));
    let _ = part(&ffmpeg, &one, &[400], &[]);
    let _ = part(&ffmpeg, &two, &[400, 700], &[]);
    let mut session = Session::new();
    // (The file has two sound streams; a track can still be set to play the second.)
    let asset = import(&mut session, &moved);
    let probe = session
        .execute("asset.probe", &json!({ "asset": asset }))
        .unwrap();
    assert_eq!(probe["audioStreams"], json!(2), "{probe}");
    let (tracks, of_moved) = made_of(&mut session, &moved);
    assert_eq!(tracks, [0], "a track of the sound heard with the pictures");
    let (tracks, _) = made_of(&mut session, &added);
    assert_eq!(
        tracks,
        [0, 1],
        "a track of each sound heard with the pictures"
    );
    // Joined to a timeline of one sound, it gives it no second track.
    let (tracks, of_one) = made_of(&mut session, &one);
    assert_eq!(tracks, [0]);
    assert_eq!(joined(&mut session, &of_one, &moved), [0]);
    // A file of two sounds joined after it gets a track for its second.
    assert_eq!(joined(&mut session, &of_moved, &two), [0, 1]);
}

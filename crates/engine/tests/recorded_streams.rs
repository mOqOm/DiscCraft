//! M6.780: the timeline of a recording in a transport stream whose MPEG-2 goes on a DVD as it is: its chapters go to
//! its GOPs, and its ends are trimmed to them, as an elementary or a program stream's are; also when the recording
//! starts in the middle of a GOP. ffmpeg makes the recording; skipped without it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use disccraft_engine::Session;
use disccraft_test_support::{TempDir, ffmpeg};
use serde_json::{Value, json};
use std::process::Command;

/// A frame of 25 a second, in ticks.
const FRAME: i64 = 254_016_000_000 / 25;

#[test]
fn a_recordings_chapters_and_trims_are_on_its_gops() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("recorded-streams").unwrap();
    let whole = dir.join("whole.ts");
    let args = "-v error -y -f lavfi -i testsrc2=size=720x576:rate=25 -t 6 -c:v mpeg2video -b:v 4M -maxrate 8M \
                -bufsize 1835k -aspect 4:3 -g 12 -bf 2 -sc_threshold 1000000000 -f mpegts";
    let made = Command::new(&ffmpeg)
        .args(args.split_whitespace())
        .arg(&whole)
        .status()
        .unwrap();
    assert!(made.success());
    // Its first GOP is a closed one of 10 pictures, the others are 12 long: 10, 22, 34, ...
    let packets = std::fs::read(&whole).unwrap();
    let split = dir.join("split.ts");
    std::fs::write(&split, &packets[packets.len() / 188 / 9 * 188..]).unwrap();

    for video in [&whole, &split] {
        let (starts, pictures) =
            disccraft_dvd::container_gop_starts(video, disccraft_project::VideoStandard::Pal)
                .unwrap();
        if video == &whole {
            assert_eq!(starts[..4], [0, 10, 22, 34]);
            assert_eq!(pictures, 150);
        }
        let mut session = Session::new();
        let mut run = |command: &str, params: Value| session.execute(command, &params).unwrap();
        let _ = run("file.new", json!({"kind": "dvd", "standard": "pal"}));
        let asset = run("asset.import", json!({"path": video.to_string_lossy()}))["asset"].clone();
        let timeline = run("timeline.create", json!({ "asset": asset }))["timeline"].clone();
        // A chapter goes to the GOP it is in.
        let (gop, next, last) = (starts[2], starts[3], starts[starts.len() - 2]);
        let chapter = run(
            "timeline.addChapter",
            json!({"timeline": timeline, "time": (gop + 5) * FRAME}),
        );
        assert_eq!(chapter["time"], json!(gop * FRAME), "{}", video.display());
        // An end goes to the GOP start nearest to it.
        let trimmed = run(
            "timeline.trimVideo",
            json!({"timeline": timeline, "clip": 0, "edge": "out", "time": (last + 2) * FRAME}),
        );
        assert_eq!(trimmed, json!({"start": 0, "end": last}));
        let trimmed = run(
            "timeline.trimVideo",
            json!({"timeline": timeline, "clip": 0, "edge": "in", "time": (next - 2) * FRAME}),
        );
        assert_eq!(trimmed, json!({"start": next, "end": last}));
    }
}

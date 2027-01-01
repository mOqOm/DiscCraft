//! M6.1787: the Timeline Viewer draws the last clip's last frame at its end: the picture at the end of its trim, in its own
//! file. It drew the first clip's file at the timeline's length: after another clip, the first clip's picture (a still
//! first clip's picture, too); after a trimmed start, the picture as far into the file as the clip is long; and after a
//! gap, or with sound past the video, the picture past the trimmed end (the file's last, where it was not trimmed).
//!
//! ffmpeg makes the files (the test is skipped without it).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use disccraft_test_support::{LONGEST_WAIT, TempDir, ffmpeg};
use serde_json::{Value, json};

use crate::ui_test::Window;

/// What ffmpeg makes with `args` (its lavfi sources and filters, then the output's options) at `path`.
fn made(ffmpeg: &Path, args: &[&str], path: PathBuf) -> PathBuf {
    let done = Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y"])
        .args(args)
        .arg(&path)
        .status()
        .unwrap();
    assert!(done.success(), "ffmpeg made no {}", path.display());
    path
}

/// A colour of the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Colour {
    Red,
    Lime,
    White,
    Blue,
    Yellow,
    Other([u8; 3]),
}

fn colour([r, g, b]: [u8; 3]) -> Colour {
    match (r > 180, g > 180, b > 180, r < 80, g < 80, b < 80) {
        (true, _, _, _, true, true) => Colour::Red,
        (_, true, _, true, _, true) => Colour::Lime,
        (true, true, true, _, _, _) => Colour::White,
        (_, _, true, true, true, _) => Colour::Blue,
        (true, true, _, _, _, true) => Colour::Yellow,
        _ => Colour::Other([r, g, b]),
    }
}

/// The files of a project: their asset ids.
struct Assets {
    /// Six seconds: red for two, lime for two, white for two (29.97 frames a second, a GOP of 15 frames).
    colours: Value,
    /// Two seconds of blue.
    blue: Value,
    /// A yellow picture.
    yellow: Value,
    /// Nine seconds of silence.
    sound: Value,
}

/// An edit of a timeline.
type Edit = fn(&mut Window, &Value, &Assets);

/// The file a timeline is made of.
type First = fn(&Assets) -> &Value;

fn trim(window: &mut Window, timeline: &Value, clip: u64, edge: &str, timecode: &str) {
    let trim = json!({ "timeline": timeline, "clip": clip, "edge": edge, "timecode": timecode });
    let _ = window.run("timeline.trimVideo", trim);
}

fn put(window: &mut Window, timeline: &Value, clip: u64, timecode: &str) {
    let moved = json!({ "timeline": timeline, "clip": clip, "timecode": timecode });
    let _ = window.run("timeline.moveVideo", moved);
}

fn append(window: &mut Window, timeline: &Value, asset: &Value) {
    let clip = json!({ "timeline": timeline, "asset": asset });
    let _ = window.run("timeline.appendVideo", clip);
}

/// The last clip's picture at the end of the last clip, with each of these edits: the colour of the picture the Timeline
/// Viewer puts there, and the colour wanted.
#[test]
fn the_last_frame_is_the_last_clips_at_the_end_of_its_trim() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("last-frame-of-clips").unwrap();
    let solid = |colour: &str, seconds: u32| {
        format!("color=c={colour}:size=640x360:rate=30000/1001:duration={seconds}")
    };
    let mpeg2 = [
        "-c:v",
        "mpeg2video",
        "-q:v",
        "2",
        "-g",
        "15",
        "-aspect",
        "16:9",
    ];
    let (red, lime, white) = (solid("red", 2), solid("0x00ff00", 2), solid("white", 2));
    let mut args = vec![
        "-f", "lavfi", "-i", &red, "-f", "lavfi", "-i", &lime, "-f", "lavfi", "-i", &white,
    ];
    args.extend(["-filter_complex", "[0][1][2]concat=n=3:v=1:a=0"]);
    args.extend(mpeg2);
    let colours = made(&ffmpeg, &args, dir.join("colours.mpg"));
    let blue = solid("blue", 2);
    let mut args = vec!["-f", "lavfi", "-i", &blue];
    args.extend(mpeg2);
    let blue = made(&ffmpeg, &args, dir.join("blue.mpg"));
    let yellow = "color=c=yellow:size=640x480";
    let yellow = made(
        &ffmpeg,
        &["-f", "lavfi", "-i", yellow, "-frames:v", "1"],
        dir.join("yellow.png"),
    );
    let silence = "anullsrc=r=48000:cl=stereo";
    let sound = made(
        &ffmpeg,
        &["-f", "lavfi", "-i", silence, "-t", "9"],
        dir.join("silence.wav"),
    );

    let colours_first: First = |assets| &assets.colours;
    let cases: [(&str, First, Edit, Colour); 9] = [
        ("one clip", colours_first, |_, _, _| {}, Colour::White),
        (
            "a clip after it",
            colours_first,
            |window, timeline, assets| append(window, timeline, &assets.blue),
            Colour::Blue,
        ),
        (
            "its start and end trimmed, at the start",
            colours_first,
            |window, timeline, _| {
                trim(window, timeline, 0, "out", "00:00:03;15");
                trim(window, timeline, 0, "in", "00:00:02;15");
                put(window, timeline, 0, "00:00:00;00");
            },
            Colour::Lime,
        ),
        (
            "its end trimmed, after a gap",
            colours_first,
            |window, timeline, _| {
                trim(window, timeline, 0, "out", "00:00:03;15");
                put(window, timeline, 0, "00:00:02;00");
            },
            Colour::Lime,
        ),
        (
            "a clip after a gap",
            colours_first,
            |window, timeline, assets| {
                append(window, timeline, &assets.blue);
                put(window, timeline, 1, "00:00:07;00");
            },
            Colour::Blue,
        ),
        (
            "its end trimmed, with sound going on",
            colours_first,
            |window, timeline, assets| {
                trim(window, timeline, 0, "out", "00:00:03;15");
                let track = json!({ "timeline": timeline, "asset": assets.sound });
                let _ = window.run("timeline.addAudioTrack", track);
            },
            Colour::Lime,
        ),
        (
            "its end trimmed, after a clip",
            colours_first,
            |window, timeline, assets| {
                append(window, timeline, &assets.colours);
                trim(window, timeline, 1, "out", "00:00:09;15");
            },
            Colour::Lime,
        ),
        (
            "a still clip after it",
            colours_first,
            |window, timeline, assets| append(window, timeline, &assets.yellow),
            Colour::Yellow,
        ),
        (
            "after a still clip",
            |assets| &assets.yellow,
            |window, timeline, assets| append(window, timeline, &assets.colours),
            Colour::White,
        ),
    ];
    let mut window = Window::new();
    window.keep_pictures();
    window.app.language = crate::i18n::Language::En;
    let mut found = Vec::new();
    let mut wanted = Vec::new();
    for (name, first, edit, expected) in cases {
        let _ = window.run("file.new", json!({ "kind": "dvd", "discardChanges": true }));
        let import = |window: &mut Window, path: &Path| {
            window.run("asset.import", json!({ "path": path }))["asset"].clone()
        };
        let assets = Assets {
            colours: import(&mut window, &colours),
            blue: import(&mut window, &blue),
            yellow: import(&mut window, &yellow),
            sound: import(&mut window, &sound),
        };
        let timeline =
            window.run("timeline.create", json!({ "asset": first(&assets) }))["timeline"].clone();
        edit(&mut window, &timeline, &assets);
        let id = timeline.as_u64().unwrap();
        window.app.select(crate::app::Selection::Timeline(
            disccraft_project::TimelineId(id),
        ));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        window.app.end_picture = None;
        let _ = window.settle_media();
        assert!(window.settle_timeline(id), "{name}");
        let started = std::time::Instant::now();
        let picture = loop {
            let _ = window.pass(Vec::new());
            if let Some(picture) = window.app.end_picture.clone() {
                break picture;
            }
            assert!(
                started.elapsed() < LONGEST_WAIT,
                "{name}: no picture at the end"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let clips = window.run("timeline.clips", json!({ "timeline": timeline }));
        found.push((name, colour(window.middle_of(&picture)), clips.to_string()));
        wanted.push((name, expected, clips.to_string()));
    }
    assert_eq!(found, wanted);
}

/// No more than `LAST_FRAMES_KEPT` last frames are kept (each trim of a last clip makes another), the newest among them.
#[test]
fn the_last_frames_kept_are_bounded() {
    let mut window = Window::new();
    for time in 0..100 {
        window.app.keep_last_frame((1, time), None);
    }
    let kept = &window.app.last_frames;
    assert_eq!(kept.len(), crate::timeline_view::LAST_FRAMES_KEPT);
    assert!(kept.contains_key(&(1, 99)));
}

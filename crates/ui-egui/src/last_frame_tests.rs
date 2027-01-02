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

/// M6.1788: the last frame of a timeline of two clips waits while the file of its audio track is still to be opened (a project
/// opened, whose sound is new to DiscCraft, on a busy machine). It asked the engine for the timeline's clips at once, whose
/// answer has the title's length, to the end of its sound: the window's thread opened the FLAC file for that, decoding all of
/// it twice (3 MB of a file of 1.4 MB, the DVD's in `crate::window_reads_tests` when the tests ran all together, or on one
/// processor), or waited for the thread that opened it. Once the file is open, the picture comes, the last clip's.
#[test]
fn the_last_frame_waits_for_the_sound_still_to_be_opened() {
    use disccraft_project::TimelineId;
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("last-frame-sound-opened").unwrap();
    let mpeg2 = ["-c:v", "mpeg2video", "-q:v", "2", "-g", "15"];
    let clip = |colour: &str| {
        let solid = format!("color=c={colour}:size=640x360:rate=30000/1001:duration=2");
        let mut args = vec!["-f", "lavfi", "-i", &solid];
        args.extend(mpeg2);
        made(&ffmpeg, &args, dir.join(format!("{colour}.mpg")))
    };
    let (red, blue) = (clip("red"), clip("blue"));
    // (Noise: some 1.7 MB of FLAC.)
    let noise = "anoisesrc=r=48000:a=0.5:d=10";
    let sound = made(
        &ffmpeg,
        &["-f", "lavfi", "-i", noise, "-ac", "2", "-c:a", "flac"],
        dir.join("noise.flac"),
    );
    let mut window = Window::new();
    window.keep_pictures();
    let _ = window.run("file.new", json!({ "kind": "dvd", "discardChanges": true }));
    let import = |window: &mut Window, path: &Path| {
        window.run("asset.import", json!({ "path": path }))["asset"].clone()
    };
    let (first, second) = (import(&mut window, &red), import(&mut window, &blue));
    let heard = import(&mut window, &sound);
    let timeline = window.run("timeline.create", json!({ "asset": first }))["timeline"].clone();
    append(&mut window, &timeline, &second);
    let track = json!({ "timeline": timeline, "asset": heard });
    let _ = window.run("timeline.addAudioTrack", track);
    let saved = dir.join("saved.dcproj");
    let _ = window.run("file.saveAs", json!({ "path": saved }));
    // Its sound copied to another folder: a file new to the process.
    let again = dir.join("m1788-again");
    std::fs::create_dir_all(&again).unwrap();
    let moved = again.join("noise.flac");
    let _ = std::fs::copy(&sound, &moved).unwrap();
    let escaped = |path: &Path| {
        let text = serde_json::to_string(&path.display().to_string()).unwrap();
        text.trim_matches('"').to_owned()
    };
    let text = std::fs::read_to_string(&saved).unwrap();
    assert!(text.contains(&escaped(&sound)), "{text}");
    let reopened = dir.join("reopened.dcproj");
    std::fs::write(&reopened, text.replace(&escaped(&sound), &escaped(&moved))).unwrap();
    let _ = window.run("file.new", json!({ "kind": "dvd", "discardChanges": true }));
    // Opened as on screen, the sound not opened meanwhile by the thread that is to open it; the clips' files open.
    disccraft_transcode::slow_opens_for_tests("m1788-again", LONGEST_WAIT);
    window.app.wait_reads = false;
    window.app.wait_refresh = false;
    {
        let _photos = disccraft_photo::NoWait::begin(true);
        let _media = disccraft_build::NoWait::begin(true);
        window.app.open_or_tell(&reopened);
    }
    let started = std::time::Instant::now();
    for path in [&red, &blue] {
        while !disccraft_build::media_open(path) {
            disccraft_transcode::warm(path);
            assert!(
                started.elapsed() < LONGEST_WAIT,
                "{} not opened",
                path.display()
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    let id = TimelineId(timeline.as_u64().unwrap());
    let ctx = window.ctx.clone();
    disccraft_transcode::count_reads_for_tests();
    let before = disccraft_transcode::reads_here_for_tests().bytes;
    let mut pictures = Vec::new();
    for _ in 0..5 {
        let _photos = disccraft_photo::NoWait::begin(true);
        let _media = disccraft_build::NoWait::begin(true);
        pictures.push(
            window
                .app
                .clip_last_frame(&ctx, id, (30000, 1001))
                .is_some(),
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let read = disccraft_transcode::reads_here_for_tests().bytes - before;
    let size = std::fs::metadata(&moved).unwrap().len();
    let opened = disccraft_build::media_open(&moved);
    disccraft_transcode::slow_opens_for_tests("m1788-again", std::time::Duration::ZERO);
    assert!(size > 1 << 20, "{size}");
    assert_eq!(
        (read < 256 << 10, opened, pictures),
        (true, false, vec![false; 5]),
        "the window's thread read {read} bytes, the sound's file is {size}"
    );
    // Once it is open: the last clip's last frame.
    window.app.select(crate::app::Selection::Timeline(id));
    window
        .app
        .show_panel(crate::workspace::Panel::TimelineViewer);
    window.app.end_picture = None;
    let started = std::time::Instant::now();
    let picture = loop {
        let _ = window.pass(Vec::new());
        if let Some(picture) = window.app.end_picture.clone() {
            break picture;
        }
        assert!(started.elapsed() < LONGEST_WAIT, "no picture at the end");
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert_eq!(colour(window.middle_of(&picture)), Colour::Blue);
}

/// M6.1788: and of a timeline whose sound is not there, or cannot be opened (a project opened): the last frame and the
/// timeline's length come, not waited for while nothing is opened.
#[test]
fn the_last_frame_and_the_length_come_without_the_sound() {
    use disccraft_project::TimelineId;
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("last-frame-no-sound").unwrap();
    let mpeg2 = ["-c:v", "mpeg2video", "-q:v", "2", "-g", "15"];
    let clip = |colour: &str| {
        let solid = format!("color=c={colour}:size=640x360:rate=30000/1001:duration=2");
        let mut args = vec!["-f", "lavfi", "-i", &solid];
        args.extend(mpeg2);
        made(&ffmpeg, &args, dir.join(format!("{colour}.mpg")))
    };
    let (red, blue) = (clip("red"), clip("blue"));
    let tone = "sine=frequency=440:sample_rate=48000:duration=6";
    let sound = made(
        &ffmpeg,
        &["-f", "lavfi", "-i", tone, "-ac", "2", "-c:a", "flac"],
        dir.join("tone.flac"),
    );
    let mut window = Window::new();
    window.keep_pictures();
    let _ = window.run("file.new", json!({ "kind": "dvd", "discardChanges": true }));
    let import = |window: &mut Window, path: &Path| {
        window.run("asset.import", json!({ "path": path }))["asset"].clone()
    };
    let (first, second) = (import(&mut window, &red), import(&mut window, &blue));
    let heard = import(&mut window, &sound);
    let timeline = window.run("timeline.create", json!({ "asset": first }))["timeline"].clone();
    append(&mut window, &timeline, &second);
    let track = json!({ "timeline": timeline, "asset": heard });
    let _ = window.run("timeline.addAudioTrack", track);
    let saved = dir.join("saved.dcproj");
    let _ = window.run("file.saveAs", json!({ "path": saved }));
    let escaped = |path: &Path| {
        let text = serde_json::to_string(&path.display().to_string()).unwrap();
        text.trim_matches('"').to_owned()
    };
    let text = std::fs::read_to_string(&saved).unwrap();
    assert!(text.contains(&escaped(&sound)), "{text}");
    let id = TimelineId(timeline.as_u64().unwrap());
    for case in ["not there", "not sound"] {
        let folder = dir.join(case);
        std::fs::create_dir_all(&folder).unwrap();
        let moved = folder.join("tone.flac");
        if case == "not sound" {
            std::fs::write(&moved, vec![0x5a_u8; 64 << 10]).unwrap();
        }
        let reopened = folder.join("reopened.dcproj");
        std::fs::write(&reopened, text.replace(&escaped(&sound), &escaped(&moved))).unwrap();
        window.app.wait_reads = true;
        let _ = window.run("file.new", json!({ "kind": "dvd", "discardChanges": true }));
        window.app.wait_reads = false;
        window.app.wait_refresh = false;
        {
            let _photos = disccraft_photo::NoWait::begin(true);
            let _media = disccraft_build::NoWait::begin(true);
            window.app.open_or_tell(&reopened);
        }
        window.app.select(crate::app::Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        window.app.end_picture = None;
        let started = std::time::Instant::now();
        let (picture, seconds) = loop {
            let _ = window.pass(Vec::new());
            let length = window.app.timeline_lengths.get(&id.0);
            let seconds = length.and_then(crate::timeline_view::DurationProbe::found_seconds);
            if let (Some(picture), Some(seconds)) = (window.app.end_picture.clone(), seconds) {
                break (picture, seconds);
            }
            assert!(
                started.elapsed() < LONGEST_WAIT,
                "{case}: the picture at the end {}, the length {seconds:?}",
                window.app.end_picture.is_some()
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(colour(window.middle_of(&picture)), Colour::Blue, "{case}");
        // (Its two clips.)
        assert!((seconds - 4.0).abs() < 0.1, "{case}: {seconds}");
    }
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

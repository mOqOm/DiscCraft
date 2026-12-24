//! M6.1353: projects that put alpha.31's changes together, as the check before the release put them (a timeline of
//! sound alone, a still clip, sound past the video with a chapter past the end, subtitles, a slideshow with
//! transitions, a PSD menu with a layer moved and new text, a pop-up menu, a chapter's end action and an override):
//! each change was tested alone, and a timeline of sound alone beside the others was left out of the disc's estimate
//! on every format, and made the check of an HD Blu-ray Disc fail. Needs no ffmpeg.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use disccraft_engine::Session;
use disccraft_project::{Link, MenuId, TimelineId};
use disccraft_test_support::TempDir;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A second in the project's ticks.
const SECOND: i64 = 254_016_000_000;

fn timeline_link(id: &Value, chapter: u32) -> Value {
    let id: TimelineId = serde_json::from_value(id.clone()).unwrap();
    serde_json::to_value(Link::Timeline { id, chapter }).unwrap()
}

fn menu_link(id: &Value) -> Value {
    let id: MenuId = serde_json::from_value(id.clone()).unwrap();
    serde_json::to_value(Link::Menu { id, button: None }).unwrap()
}

fn run(session: &mut Session, command: &str, params: Value) -> Value {
    session
        .execute(command, &params)
        .unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

/// The project's two timelines: the main one and the sound's.
struct Made {
    main: Value,
    sound: Value,
}

/// A new project of `kind` and `standard` (and Blu-ray `video`) with all of it, of the files in `dir`.
fn combined(
    session: &mut Session,
    (kind, standard, video): (&str, &str, Option<&str>),
    dir: &Path,
) -> Made {
    let file = |name: &str| dir.join(name);
    run(
        session,
        "file.new",
        json!({"kind": kind, "standard": standard}),
    );
    if let Some(video) = video {
        run(session, "disc.setBlurayVideo", json!({"video": video}));
    }
    // The main timeline: a video with its sound, a still clip after it, a longer sound, subtitles, a chapter.
    let made = run(
        session,
        "timeline.import",
        json!({"paths": [file("talk.vob")]}),
    );
    let main = made["timelines"][0].clone();
    let still = run(session, "asset.import", json!({"path": file("wide.png")}))["asset"].clone();
    run(
        session,
        "timeline.appendVideo",
        json!({"timeline": main, "asset": still, "stillSeconds": 2}),
    );
    let long = run(session, "asset.import", json!({"path": file("long.wav")}))["asset"].clone();
    run(
        session,
        "timeline.addAudioTrack",
        json!({"timeline": main, "asset": long}),
    );
    let srt = run(
        session,
        "asset.import",
        json!({"path": file("subtitles.srt")}),
    )["asset"]
        .clone();
    run(
        session,
        "timeline.addSubtitleTrack",
        json!({"timeline": main, "asset": srt}),
    );
    run(
        session,
        "timeline.addChapter",
        json!({"timeline": main, "time": SECOND}),
    );
    // A chapter in the black after the video, then the sound trimmed to before it: the chapter stays past the end.
    run(
        session,
        "timeline.addChapter",
        json!({"timeline": main, "time": 5 * SECOND}),
    );
    run(
        session,
        "timeline.trimAudio",
        json!({"timeline": main, "track": 1, "edge": "out", "time": 9 * SECOND / 2}),
    );
    // A timeline of sound alone, the disc's main one.
    let sound = run(
        session,
        "timeline.import",
        json!({"paths": [file("music.wav")]}),
    )["timelines"][0]
        .clone();
    // A slideshow with transitions.
    let show = run(session, "slideshow.create", json!({}))["slideshow"].clone();
    let pictures: Vec<Value> = ["wide.png", "tall.png"]
        .iter()
        .map(|name| run(session, "asset.import", json!({"path": file(name)}))["asset"].clone())
        .collect();
    run(
        session,
        "slideshow.addSlides",
        json!({"slideshow": show, "assets": pictures, "seconds": 2}),
    );
    run(
        session,
        "slideshow.setTransition",
        json!({"slideshow": show, "kind": "crossDissolve", "seconds": 1}),
    );
    run(
        session,
        "slideshow.setSlideTransition",
        json!({"slideshow": show, "slide": 1, "kind": "cubeSpin", "seconds": 1}),
    );
    // A menu of the PSD, a layer moved, new text, a button for each timeline.
    let menu = run(session, "menu.create", json!({"name": "Top"}))["menu"].clone();
    let psd = file("menu.psd");
    run(session, "menu.applyPsd", json!({"menu": menu, "path": psd}));
    let boxes = disccraft_photo::psd_layer_boxes(&psd, &[], &[]).unwrap();
    let last = boxes.last().unwrap();
    let [x, y, width, height] = last.own;
    run(
        session,
        "menu.movePsdLayers",
        json!({"menu": menu, "layers": [{"layer": last.id, "x": x + 30, "y": y + 20, "width": width, "height": height}]}),
    );
    run(
        session,
        "menu.addText",
        json!({"menu": menu, "text": "Combined", "x": 120, "y": 60, "size": 36}),
    );
    for (n, title) in [&main, &sound].into_iter().enumerate() {
        run(
            session,
            "menu.addButton",
            json!({"menu": menu, "label": format!("Title {n}"), "target": timeline_link(title, 0),
                "rect": {"x": 420, "y": 80 + 50 * n, "w": 200, "h": 40}}),
        );
    }
    run(
        session,
        "nav.setFirstPlay",
        json!({"target": menu_link(&menu)}),
    );
    // The PSD's two buttons: the slideshow and the main timeline's second chapter.
    let show_link = serde_json::to_value(Link::Slideshow {
        id: show.as_u64().unwrap(),
    })
    .unwrap();
    run(
        session,
        "button.setLink",
        json!({"menu": menu, "button": 0, "target": show_link}),
    );
    run(
        session,
        "button.setLink",
        json!({"menu": menu, "button": 1, "target": timeline_link(&main, 1)}),
    );
    run(
        session,
        "slideshow.setEndAction",
        json!({"slideshow": show, "target": menu_link(&menu)}),
    );
    run(
        session,
        "timeline.setChapterEndAction",
        json!({"timeline": main, "chapter": 0, "target": timeline_link(&sound, 0)}),
    );
    for title in [&main, &sound] {
        run(
            session,
            "timeline.setEndAction",
            json!({"timeline": title, "target": menu_link(&menu)}),
        );
    }
    // A pop-up menu (a DVD leaves it out, as Encore's does), the sound's timeline the main one, an override.
    let popup = run(session, "menu.create", json!({"name": "Pop"}))["menu"].clone();
    run(
        session,
        "menu.addButton",
        json!({"menu": popup, "label": "Back", "target": menu_link(&menu)}),
    );
    run(session, "menu.setPopup", json!({"menu": popup, "on": true}));
    run(
        session,
        "timeline.setPopupMenu",
        json!({"timeline": main, "menu": popup}),
    );
    run(
        session,
        "nav.setMainTimeline",
        json!({"target": timeline_link(&sound, 0)}),
    );
    run(
        session,
        "timeline.setChapterOverride",
        json!({"timeline": main, "chapter": 1, "target": menu_link(&menu)}),
    );
    Made { main, sound }
}

/// The test's files in `dir`: the editing tests' and 6 s of sound, longer than the main timeline's video.
fn files(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    crate::editing::files::write(dir);
    std::fs::write(dir.join("long.wav"), crate::editing::files::sound(6)).unwrap();
    dir.to_path_buf()
}

/// On every format, the project checks without an error and the estimate counts every timeline: the sound's was left
/// out (and an HD Blu-ray Disc's check said "video duration must be positive" of it).
#[test]
fn alpha_31s_changes_together_check_and_are_counted() {
    let dir = TempDir::new("combined-check").unwrap();
    let files = files(dir.path());
    for format in [
        ("dvd", "ntsc", None),
        ("dvd", "pal", None),
        ("bluRay", "ntsc", Some("sd")),
        ("bluRay", "ntsc", Some("1080i59.94")),
        ("bluRay", "ntsc", Some("1080p23.976")),
    ] {
        let mut session = Session::new();
        let made = combined(&mut session, format, &files);
        let check = run(&mut session, "project.check", json!({}));
        assert_eq!(check["errors"], 0, "{format:?}: {check}");
        let usage = run(&mut session, "disc.usage", json!({}));
        let counted = |timeline: &Value| {
            usage["timelines"]
                .as_array()
                .unwrap()
                .iter()
                .find(|counted| counted["timeline"] == *timeline)
                .map_or(0, |counted| counted["bytes"].as_u64().unwrap())
        };
        // (3 s of sound: some hundred kB however it is coded.)
        assert!(
            counted(&made.sound) > 100_000,
            "{format:?}: the sound's timeline: {usage}"
        );
        assert!(
            counted(&made.main) > counted(&made.sound),
            "{format:?}: {usage}"
        );
        assert_eq!(usage["fits"], true, "{format:?}: {usage}");
    }
}

/// A DVD of it all: its streams without an error, every title and chapter reached from the menu with no dead end;
/// built again, and saved, opened and built, the same disc; every edit undone, the new project again.
#[test]
fn a_dvd_of_alpha_31s_changes_together_plays_and_builds_again() {
    let dir = TempDir::new("combined-dvd").unwrap();
    let files = files(&dir.path().join("files"));
    let mut session = Session::new();
    run(
        &mut session,
        "file.new",
        json!({"kind": "dvd", "standard": "ntsc"}),
    );
    let new = dir.path().join("new.dcproj");
    run(&mut session, "file.saveAs", json!({"path": new}));
    let mut session = Session::new();
    combined(&mut session, ("dvd", "ntsc", None), &files);
    run(
        &mut session,
        "file.saveAs",
        json!({"path": dir.path().join("p.dcproj")}),
    );
    let first = dir.path().join("first");
    run(
        &mut session,
        "build.start",
        json!({"output": "folder", "path": first}),
    );
    let report = disccraft_vm::verify_streams(&first);
    let errors: Vec<_> = report
        .problems
        .iter()
        .filter(|problem| problem.severity.name() == "error")
        .map(|problem| format!("{}: {}", problem.object, problem.message))
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let model = disccraft_vm::load_video_ts(&first.join("VIDEO_TS")).unwrap();
    let explored = disccraft_vm::explore(&model);
    assert!(explored.dead_ends.is_empty(), "{:?}", explored.dead_ends);
    // The main timeline's two chapters (the one past the end is linked from nowhere), the sound's, the slideshow's.
    for reached in [(1, 1), (2, 1), (2, 2), (3, 1)] {
        assert!(
            explored.chapters_reached.contains(&reached),
            "{reached:?}: {:?}",
            explored.chapters_reached
        );
    }
    // Built again, and opened again and built: the same disc.
    let again = dir.path().join("again");
    run(
        &mut session,
        "build.start",
        json!({"output": "folder", "path": again}),
    );
    assert!(tree(&first) == tree(&again), "built again, another disc");
    let mut opened = Session::new();
    run(
        &mut opened,
        "file.open",
        json!({"path": dir.path().join("p.dcproj")}),
    );
    let reopened = dir.path().join("reopened");
    run(
        &mut opened,
        "build.start",
        json!({"output": "folder", "path": reopened}),
    );
    assert!(
        tree(&first) == tree(&reopened),
        "opened again, another disc"
    );
    // Every edit undone.
    while session.execute("edit.undo", &json!({})).is_ok() {}
    let back = dir.path().join("back.dcproj");
    run(&mut session, "file.saveAs", json!({"path": back}));
    let text = |path: &Path| {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .filter(|line| !line.contains("dcproj") && !line.contains("\"name\""))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(text(&back), text(&new));
}

/// Every file under `dir` but the cache, with its bytes.
fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(at) = stack.pop() {
        for entry in std::fs::read_dir(&at).unwrap().flatten() {
            let path = entry.path();
            let name = path
                .strip_prefix(dir)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if name.contains("cache") {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else {
                found.push((name, std::fs::read(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}

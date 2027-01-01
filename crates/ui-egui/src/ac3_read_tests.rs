//! M6.1769: the window's thread reads no AC-3 file through to find where its frames change their form. Of a DVD whose title's
//! audio track is an AC-3 file of stereo, then 5.1, that is found on a thread of its own (held so here): meanwhile the window
//! goes on, the usage worked out on its thread and the project's check asked (which waits for it, "Reading …"); it finds
//! nothing itself, and once the file is found, the usage it shows is the disc's (the sound converted, in 5.1) with no edit
//! between, the file's status is Untranscoded, and its Properties say why. ffmpeg makes the sources (skipped without it).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::i18n::tlf;
use crate::project_panel::TranscodeState;
use crate::ui_test::Window;
use disccraft_project::AssetId;
use disccraft_test_support::{LONGEST_WAIT, TempDir, ffmpeg};
use serde_json::json;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

fn run(ffmpeg: &Path, args: &[&str]) -> bool {
    Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y"])
        .args(args)
        .status()
        .is_ok_and(|status| status.success())
}

/// Two seconds of stereo, then two of 5.1, at 384 kbit/s, in the AC-3 file `path`.
fn sound(ffmpeg: &Path, dir: &Path, path: &Path) -> bool {
    let mut bytes = Vec::new();
    for channels in ["2", "6"] {
        let part = dir.join(format!("part{channels}.ac3"));
        let made = run(
            ffmpeg,
            &[
                "-f",
                "lavfi",
                "-i",
                "sine=f=400:r=48000:d=2",
                "-ac",
                channels,
                "-b:a",
                "384k",
                "-c:a",
                "ac3",
                "-f",
                "ac3",
                part.to_str().unwrap(),
            ],
        );
        if !made {
            return false;
        }
        bytes.extend(std::fs::read(&part).unwrap());
    }
    std::fs::write(path, bytes).is_ok()
}

/// The AC-3 files marked `mark` are found later, until this goes (also when the test fails before it lets them).
struct Held(&'static str);

impl Held {
    fn on(mark: &'static str) -> Self {
        let _ = disccraft_transcode::ac3_runs_found_for_tests(mark);
        disccraft_transcode::slow_ac3_runs_for_tests(mark, LONGEST_WAIT);
        Self(mark)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        disccraft_transcode::slow_ac3_runs_for_tests(self.0, Duration::ZERO);
    }
}

fn import(window: &mut Window, path: &Path) -> AssetId {
    AssetId(
        window.run("asset.import", json!({ "path": path }))["asset"]
            .as_u64()
            .unwrap(),
    )
}

/// Passes until `done` (`LONGEST_WAIT` at the most); whether it came.
fn passes_until(window: &mut Window, mut done: impl FnMut(&Window) -> bool) -> bool {
    let started = Instant::now();
    while !done(window) {
        if started.elapsed() > LONGEST_WAIT {
            return false;
        }
        let _ = window.pass(Vec::new());
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

/// The disc's estimate as a thread that waits works it out (this one, once the file is found: the command line's).
fn usage_waited(window: &mut Window) -> Option<u64> {
    let value = window.app.session.execute("disc.usage", &json!({})).ok()?;
    crate::build_panel::parse_usage(&value).map(|usage| usage.estimated_bytes)
}

#[test]
fn the_window_reads_no_ac3_file_through() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("m1769-ac3-window").unwrap();
    let ac3 = dir.join("m1769-ac3-window.ac3");
    let video = dir.join("pictures.mpg");
    let pictures = run(
        &ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=720x576:r=25:d=4",
            "-c:v",
            "mpeg2video",
            "-b:v",
            "5M",
            "-g",
            "12",
            "-aspect",
            "4:3",
            "-f",
            "dvd",
            video.to_str().unwrap(),
        ],
    );
    if !pictures || !sound(&ffmpeg, &dir, &ac3) {
        eprintln!("ffmpeg cannot make the sources; skipping");
        return;
    }
    let held = Held::on("m1769-ac3-window");
    let mut window = Window::new();
    for _ in 0..3 {
        let _ = window.pass(Vec::new());
    }
    window.app.wait_reads = false;
    window.app.wait_refresh = false;
    window.app.build_path = dir.join("disc").display().to_string();
    let (timeline, sound) = {
        let _no_wait = disccraft_build::NoWait::begin(true);
        let _ = window.run("disc.setStandard", json!({ "standard": "pal" }));
        let asset = import(&mut window, &video);
        let made = window.run("timeline.create", json!({ "asset": asset.0 }));
        let timeline = made["timeline"].as_u64().unwrap();
        let sound = import(&mut window, &ac3);
        let _ = window.run(
            "timeline.addAudioTrack",
            json!({ "timeline": timeline, "asset": sound.0 }),
        );
        let _ = window.run(
            "nav.setFirstPlay",
            json!({ "target": { "timeline": timeline, "chapter": 0 } }),
        );
        (timeline, sound)
    };
    // (What is worked out of the video on threads of their own first: the check waits for the AC-3 file alone.)
    let video_known = passes_until(&mut window, |window| {
        disccraft_build::still_looked_at(&window.app.session.project)
            .iter()
            .all(|path| *path == ac3)
    });
    let dirty = {
        let _no_wait = disccraft_build::NoWait::begin(true);
        let _ = window.app.refresh_usage();
        window.app.usage_dirty
    };
    let ctx = window.ctx.clone();
    window.app.check_project(&ctx);
    let meanwhile = (
        disccraft_transcode::looking_at_ac3_runs(&ac3),
        dirty,
        window.app.status.clone(),
        window.app.check_asked,
        disccraft_transcode::ac3_runs_found_for_tests("m1769-ac3-window"),
    );
    drop(held);
    let found = passes_until(&mut window, |window| {
        !disccraft_transcode::looking_at_ac3_runs(&ac3) && window.app.pending_reads.is_empty()
    });
    let wanted = usage_waited(&mut window);
    let shown = passes_until(&mut window, |window| {
        window.app.refresh_job.is_none()
            && !window.app.usage_dirty
            && !window.app.check_dirty
            && !window.app.transcode_dirty
            && window.app.usage.as_ref().map(|usage| usage.estimated_bytes) == wanted
            && window.app.sound_reasons.contains_key(&sound.0)
    });
    assert_eq!(
        (
            video_known,
            meanwhile,
            found,
            shown,
            window.app.check_asked,
            window.app.transcode_state(sound),
            disccraft_transcode::ac3_runs_found_for_tests("m1769-ac3-window")
        ),
        (
            true,
            (
                true,
                true,
                tlf!("Reading {name}…", name = "m1769-ac3-window.ac3"),
                false,
                0
            ),
            true,
            true,
            false,
            Some(TranscodeState::Untranscoded),
            1
        ),
        "the disc's estimate {wanted:?}, the window's {:?}, timeline {timeline}",
        window.app.usage.as_ref().map(|usage| usage.estimated_bytes)
    );
}

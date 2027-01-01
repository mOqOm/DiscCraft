//! M6.1723: the window's thread decodes no FLAC file. Whether a FLAC file that a Blu-ray's title plays whole goes on the
//! disc as LPCM as it is (`disccraft_transcode::BluRayFlac::probe`) was found by decoding all of the file, at each estimate
//! the window worked out and at the start of the Project Preview, and it was not kept (also not by the media cache): the
//! measuring test of the window's reads ([`crate::window_reads_tests`]) saw 7.6 times a FLAC file in one pass of the
//! window, 23 times in one edit. Now it is found once, on a thread of its own; the usage worked out meanwhile is worked out
//! again without an edit, and a check asked meanwhile waits for it (the check says whether the FLAC file would be
//! converted, which Require LPCM for FLAC stops). ffmpeg makes the sources (skipped without it).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::i18n::tlf;
use crate::ui_test::Window;
use disccraft_project::{AssetId, BdCodec, BdVideo, TimelineId};
use disccraft_test_support::{LONGEST_WAIT, TempDir, ffmpeg, fixtures, make_fixture};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Four seconds of pink noise, 16-bit stereo at 48 kHz, which a Blu-ray takes as LPCM as it is, in the FLAC file `path`
/// made by `ffmpeg`; whether it could be made.
fn sound(ffmpeg: &Path, path: &Path) -> bool {
    Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("anoisesrc=d=4:c=pink:r=48000:a=0.5")
        .args(["-ac", "2", "-c:a", "flac", "-sample_fmt", "s16"])
        .arg(path)
        .status()
        .is_ok_and(|status| status.success())
}

/// Two seconds of 640 x 480 video at 29.97 (H.264 in an MP4), which a Blu-ray of 1080p23.976 converts.
fn video(ffmpeg: &Path) -> PathBuf {
    let video = fixtures().join("m1723_flac_window.mp4");
    make_fixture(&video, |part| {
        Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=640x480:rate=30000/1001")
            .args(["-t", "2", "-c:v", "libx264", "-preset", "ultrafast"])
            .args(["-crf", "20", "-pix_fmt", "yuv420p", "-f", "mp4"])
            .arg(part)
            .status()
            .is_ok_and(|status| status.success())
    })
    .unwrap();
    video
}

/// The FLAC files marked `mark` are found later, until this goes (also when the test fails before it lets them).
struct Held(&'static str);

impl Held {
    fn on(mark: &'static str) -> Self {
        let _ = disccraft_transcode::flac_probes_for_tests(mark);
        disccraft_transcode::slow_flac_probes_for_tests(mark, LONGEST_WAIT);
        Self(mark)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        disccraft_transcode::slow_flac_probes_for_tests(self.0, Duration::ZERO);
    }
}

fn import(window: &mut Window, path: &Path) -> AssetId {
    AssetId(
        window.run("asset.import", json!({ "path": path }))["asset"]
            .as_u64()
            .unwrap(),
    )
}

/// A window that does not wait for what is read on threads of their own (as on screen), with an HD Blu-ray (1080p23.976,
/// H.264, Require LPCM for FLAC on) built in `dir` of a title of `video` whose audio track is the FLAC file `flac`, set up as
/// from its menus.
fn window_of(dir: &Path, video: &Path, flac: &Path) -> (Window, TimelineId) {
    let mut window = Window::new();
    // (The first passes set it up.)
    for _ in 0..3 {
        let _ = window.pass(Vec::new());
    }
    window.app.wait_reads = false;
    window.app.wait_refresh = false;
    window.app.build_path = dir.join("disc").display().to_string();
    let _no_wait = disccraft_build::NoWait::begin(true);
    let _ = window.run("disc.setKind", json!({ "kind": "bluRay" }));
    let settings = &mut window.app.session.project.settings;
    settings.bd_video = BdVideo::Hd1080p23;
    settings.bd_codec = BdCodec::H264;
    settings.bd_require_flac_lpcm = true;
    let asset = import(&mut window, video);
    let made = window.run("timeline.create", json!({ "asset": asset.0 }));
    let timeline = TimelineId(made["timeline"].as_u64().unwrap());
    let sound = import(&mut window, flac);
    let _ = window.run(
        "timeline.addAudioTrack",
        json!({ "timeline": timeline.0, "asset": sound.0 }),
    );
    let _ = window.run(
        "nav.setFirstPlay",
        json!({ "target": { "timeline": timeline.0, "chapter": 0 } }),
    );
    (window, timeline)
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

/// While the FLAC file of a title is found (held so), the window goes on: passes, the Project Preview of the title begun,
/// the usage worked out on its thread, the project's check asked (which waits for it, "Reading …"); it finds nothing itself,
/// the usage it shows is the disc's once the file is found, with no edit between, and the check does not take the FLAC file
/// for one that would be converted.
#[test]
fn the_window_decodes_no_flac_file() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("m1723-flac-window").unwrap();
    let flac = dir.join("m1723-flac-window.flac");
    if !sound(&ffmpeg, &flac) {
        eprintln!("ffmpeg cannot make FLAC; skipping");
        return;
    }
    let video = video(&ffmpeg);
    let held = Held::on("m1723-flac-window");
    let (mut window, timeline) = window_of(&dir, &video, &flac);
    // (What is worked out of the video on threads of their own first: the check waits for the FLAC file alone.)
    let video_known = passes_until(&mut window, |window| {
        disccraft_build::still_looked_at(&window.app.session.project)
            .iter()
            .all(|path| *path == flac)
    });
    let dirty = {
        let _no_wait = disccraft_build::NoWait::begin(true);
        window
            .app
            .open_project_preview(json!({ "from": { "timeline": timeline.0 } }));
        let _ = window.app.refresh_usage();
        window.app.usage_dirty
    };
    let ctx = window.ctx.clone();
    window.app.check_project(&ctx);
    let meanwhile = (
        disccraft_transcode::looking_at_flac(&flac),
        dirty,
        window.app.status.clone(),
        window.app.check_asked,
        disccraft_transcode::flac_probes_for_tests("m1723-flac-window"),
    );
    drop(held);
    let found = passes_until(&mut window, |window| {
        !disccraft_transcode::looking_at_flac(&flac) && window.app.pending_reads.is_empty()
    });
    let wanted = usage_waited(&mut window);
    let shown = passes_until(&mut window, |window| {
        window.app.refresh_job.is_none()
            && !window.app.usage_dirty
            && !window.app.check_dirty
            && window.app.usage.as_ref().map(|usage| usage.estimated_bytes) == wanted
    });
    let flac_problems: Vec<&str> = (window.app.problems.iter())
        .filter(|problem| problem.code == "flacLpcm")
        .map(|problem| problem.message.as_str())
        .collect();
    assert_eq!(
        (
            video_known,
            meanwhile,
            found,
            shown,
            window.app.check_asked,
            flac_problems,
            disccraft_transcode::flac_probes_for_tests("m1723-flac-window")
        ),
        (
            true,
            (
                true,
                true,
                tlf!("Reading {name}…", name = "m1723-flac-window.flac"),
                false,
                0
            ),
            true,
            true,
            false,
            Vec::<&str>::new(),
            1
        ),
        "the disc's estimate {wanted:?}, the window's {:?}",
        window.app.usage.as_ref().map(|usage| usage.estimated_bytes)
    );
}

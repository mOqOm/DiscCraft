//! M6.1798: the transcode status of a project's video in the Project panel and the Properties after its disc is built: in
//! the same window, in a window that opens the saved project again, and of the disc's other kind. ffmpeg makes the source
//! (skipped without it).

#![allow(clippy::unwrap_used, clippy::panic)]

use crate::i18n::Language;
use crate::project_panel::TranscodeState::{self, Transcoded, Untranscoded};
use crate::ui_test::Window;
use disccraft_project::AssetId;
use disccraft_test_support::{TempDir, ffmpeg};
use serde_json::json;
use std::path::Path;

/// The (DVD, Blu-ray) statuses of the project's one video, once the window has worked them out.
fn statuses(window: &mut Window) -> (TranscodeState, TranscodeState) {
    let _ = window.settle_media();
    let _ = window.settle();
    window.app.transcode_columns(AssetId(1)).unwrap()
}

/// Builds the disc as the Build button does.
fn build(window: &mut Window) {
    window.app.start_build();
    assert!(window.app.build_job.is_running(), "{}", window.app.status);
    while window.app.build_job.is_running() {
        let _ = window.pass(Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let _ = window.settle();
    let status = &window.app.status;
    assert!(status.starts_with("Build finished"), "{status}");
    window.app.build_done = None;
}

/// A window with the saved project `path` opened in it.
fn opened(path: &Path) -> Window {
    let mut window = Window::new();
    window.app.language = Language::En;
    window.app.open_path(path).unwrap();
    let _ = window.settle();
    window
}

#[test]
fn a_built_video_is_transcoded_in_the_window_that_opens_its_project_again() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("built-status").unwrap();
    let film = dir.join("film.mp4");
    let made = std::process::Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .args(["testsrc2=size=640x480:rate=30000/1001", "-f", "lavfi", "-i"])
        .args(["sine=frequency=440:sample_rate=48000", "-t", "1"])
        .args(["-pix_fmt", "yuv420p"])
        .arg(&film)
        .status();
    assert!(made.is_ok_and(|status| status.success()));
    let project = dir.join("Trip.dcproj");
    let mut said = Vec::new();

    let mut window = Window::new();
    window.app.language = Language::En;
    let _ = crate::evening_tests::film(&mut window, &film, 0);
    let _ = window.run("file.saveAs", json!({ "path": project }));
    said.push(("before", statuses(&mut window)));
    build(&mut window);
    said.push(("DVD built", statuses(&mut window)));
    drop(window);

    let mut window = opened(&project);
    said.push(("DVD opened again", statuses(&mut window)));
    // (A transcoded file located for a Blu-ray, and taken back.)
    let locate = |video: serde_json::Value| json!({ "asset": 1, "disc": "bluray", "video": video });
    let _ = window.run("asset.locateTranscoded", locate(json!(film)));
    said.push(("located for a Blu-ray", statuses(&mut window)));
    let _ = window.run("asset.locateTranscoded", locate(json!(null)));
    let _ = window.run("disc.setKind", json!({ "kind": "bluRay" }));
    said.push(("made a Blu-ray", statuses(&mut window)));
    build(&mut window);
    said.push(("Blu-ray built", statuses(&mut window)));
    drop(window);

    let mut window = opened(&project);
    said.push(("Blu-ray opened again", statuses(&mut window)));
    let _ = window.run("disc.setKind", json!({ "kind": "dvd" }));
    said.push(("made a DVD again", statuses(&mut window)));
    assert_eq!(
        said,
        [
            ("before", (Untranscoded, Untranscoded)),
            ("DVD built", (Transcoded, Untranscoded)),
            ("DVD opened again", (Transcoded, Untranscoded)),
            ("located for a Blu-ray", (Transcoded, Transcoded)),
            ("made a Blu-ray", (Transcoded, Untranscoded)),
            ("Blu-ray built", (Transcoded, Transcoded)),
            ("Blu-ray opened again", (Transcoded, Transcoded)),
            ("made a DVD again", (Transcoded, Transcoded)),
        ]
    );
}

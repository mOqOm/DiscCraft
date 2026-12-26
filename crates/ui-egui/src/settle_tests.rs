//! M6.1419: a window of a project of many media files settles once they are read: its flag of files being read
//! (`media_pending`) comes down, and a pass then asks the system nothing about the files.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::app::Selection;
use crate::ui_test::Window;
use disccraft_project::TimelineId;
use serde_json::json;
use std::time::{Duration, Instant};

/// A few pictures of MPEG-2 video: SD NTSC, or 720p 59.94 when `hd`.
fn pictures(hd: bool) -> Vec<u8> {
    use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format, FrameRate};
    let format = if hd { Format::Hd720 } else { Format::Sd };
    let mut encoder = Encoder::new(EncoderConfig {
        standard: disccraft_mpeg2venc::Standard::Ntsc,
        gop_size: 6,
        bitrate: 4_000_000,
        max_bitrate: 8_000_000,
        wide: true,
        format,
        pulldown: false,
    })
    .unwrap();
    let (width, height) = if hd {
        encoder.set_progressive(FrameRate::Fps59_94).unwrap();
        (1280_u16, 720_u16)
    } else {
        (720, 480)
    };
    let samples = usize::from(width) * usize::from(height);
    let frame = disccraft_mpeg2venc::Frame420 {
        width,
        height,
        y: vec![90; samples],
        cb: vec![128; samples / 4],
        cr: vec![128; samples / 4],
    };
    let mut video = Vec::new();
    for _ in 0..6 {
        video.extend(encoder.encode_frame(&frame).unwrap());
    }
    video.extend(encoder.finish());
    video
}

/// A window of `count` timelines, each of an MPEG-2 file of its own (`hd`: on an HD Blu-ray), the first chosen.
fn many_files(dir: &std::path::Path, count: usize, hd: bool) -> (Window, Vec<TimelineId>) {
    // (As if their pictures had been read: files only asked what they are stay open, up to 64. M6.1486)
    disccraft_transcode::few_files_stay_open_for_tests();
    let bytes = pictures(hd);
    let mut window = Window::new();
    window.app.language = crate::i18n::Language::En;
    if hd {
        let _ = window.run("file.new", json!({ "kind": "bluRay" }));
        let _ = window.run("disc.setBlurayVideo", json!({ "video": "720p59.94" }));
    }
    let mut timelines = Vec::new();
    for n in 0..count {
        let file = dir.join(format!("clip{n:04}.m2v"));
        std::fs::write(&file, &bytes).unwrap();
        let project = &mut window.app.session.project;
        let video = project.add_asset(&file).unwrap();
        timelines.push(project.add_timeline(video, None).unwrap());
    }
    window.app.select(Selection::Timeline(timelines[0]));
    (window, timelines)
}

/// How long a window is to ask nothing about its files, no check or transcode status being made either, to count as
/// settled.
const QUIET: Duration = Duration::from_secs(2);

/// Passes as the window has them (one each `gap`) until it has settled: for [`QUIET`], its flag of files being read is
/// down, no check or transcode status is being made, and no pass asks the system about a file. How long it took until
/// then and how many passes, or `None` within `longest`.
fn settle(window: &mut Window, gap: Duration, longest: Duration) -> Option<(Duration, u32)> {
    let began = Instant::now();
    let mut passes = 0_u32;
    let mut quiet: Option<(Duration, u32)> = None;
    loop {
        let stats = disccraft_transcode::file_stats();
        let _ = window.pass(Vec::new());
        passes += 1;
        let asked = disccraft_transcode::file_stats() - stats;
        if window.app.media_pending || window.app.refresh_job.is_some() || asked > 0 {
            quiet = None;
        } else if let Some((since, _)) = quiet {
            if began.elapsed() - since >= QUIET {
                return quiet;
            }
        } else {
            quiet = Some((began.elapsed(), passes));
        }
        if began.elapsed() > longest {
            return None;
        }
        std::thread::sleep(gap);
    }
}

/// What the engine says is being read (`asset.pending`'s two lists).
fn being_read(window: &mut Window) -> (usize, usize) {
    let answer = window
        .app
        .session
        .execute("asset.pending", &json!({}))
        .unwrap();
    let count = |list: &str| {
        answer
            .get(list)
            .and_then(serde_json::Value::as_array)
            .map_or(0, Vec::len)
    };
    (count("pending"), count("opening"))
}

/// M6.1419: a window of more media files than stay open (`disccraft_transcode`'s `MAX_OPEN`) settles once they are read:
/// the Project panel's picture of the chosen timeline's video is made, the flag of files being read comes down and stays
/// down, and a pass then asks the system nothing about the files. The picture was made only by a pass that found its file
/// still open, and the check made again once the files were read opened all of them: the window asked about every file in
/// every pass, and went on doing so.
#[test]
fn a_window_of_many_files_settles() {
    let dir = disccraft_test_support::TempDir::new("settle-many").unwrap();
    let (mut window, timelines) = many_files(dir.path(), 12, false);
    let first = window
        .app
        .session
        .project
        .timeline(timelines[0])
        .unwrap()
        .video;
    let settled = settle(
        &mut window,
        Duration::from_millis(10),
        disccraft_test_support::LONGEST_WAIT,
    );
    assert!(
        settled.is_some(),
        "still reading: {:?}",
        being_read(&mut window)
    );
    assert!(
        window
            .app
            .thumbnails
            .get(&first.0)
            .is_some_and(Option::is_some),
        "the picture is made"
    );
    let stats = disccraft_transcode::file_stats();
    for _ in 0..20 {
        let _ = window.pass(Vec::new());
    }
    assert_eq!(disccraft_transcode::file_stats() - stats, 0);
    assert!(!window.app.media_pending);
}

/// M6.1441: the estimate, the check and the transcode status wait while files whose lengths are known are opened (as
/// those just imported), are made once they are, once, and say what they say when made then: they were made while the
/// files were opened (opening themselves those not opened yet), and the check again once they were. Nothing new is shown
/// of them meanwhile.
#[test]
fn files_being_opened_are_checked_once_they_are() {
    let dir = disccraft_test_support::TempDir::new("checked-once-opened").unwrap();
    let (mut window, _) = many_files(dir.path(), 12, false);
    assert!(
        settle(
            &mut window,
            Duration::from_millis(10),
            disccraft_test_support::LONGEST_WAIT
        )
        .is_some()
    );
    // Opened again, their opening waiting until the test lets it go on; and something to check again.
    let mark = dir.path().to_string_lossy().into_owned();
    disccraft_transcode::slow_opens_for_tests(&mark, Duration::from_secs(3600));
    let files: Vec<_> = window
        .app
        .session
        .project
        .assets
        .values()
        .map(|asset| asset.media_file().into_owned())
        .collect();
    for file in &files {
        disccraft_transcode::close_media(file);
        disccraft_transcode::warm(file);
    }
    let _ = window.run("timeline.create", json!({ "name": "Empty" }));
    let shown = (
        format!("{:?}", window.app.usage),
        format!("{:?}", window.app.problems),
    );
    let started = crate::refresh::started();
    for _ in 0..20 {
        let _ = window.pass(Vec::new());
        std::thread::sleep(Duration::from_millis(5));
    }
    let lists = window
        .app
        .session
        .execute("asset.pending", &json!({}))
        .unwrap();
    disccraft_transcode::slow_opens_for_tests(&mark, Duration::ZERO);
    let count = |list: &str| lists[list].as_array().map_or(0, Vec::len);
    assert_eq!(
        (count("pending"), count("warming")),
        (0, 12),
        "being opened: {lists}"
    );
    assert_eq!(
        crate::refresh::started() - started,
        0,
        "made while they are opened"
    );
    assert_eq!(
        (
            format!("{:?}", window.app.usage),
            format!("{:?}", window.app.problems)
        ),
        shown
    );
    let settled = settle(
        &mut window,
        Duration::from_millis(10),
        disccraft_test_support::LONGEST_WAIT,
    );
    assert!(
        settled.is_some(),
        "still reading: {:?}",
        being_read(&mut window)
    );
    assert_eq!(crate::refresh::started() - started, 1, "made once");
    let usage = window
        .app
        .session
        .execute("disc.usage", &json!({}))
        .unwrap();
    let check = window
        .app
        .session
        .execute("project.check", &json!({}))
        .unwrap();
    let shown = window.app.usage.as_ref().map(|usage| format!("{usage:?}"));
    assert_eq!(
        shown,
        crate::build_panel::parse_usage(&usage).map(|usage| format!("{usage:?}"))
    );
    let problems = |problems: &[crate::build_panel::ProblemView]| format!("{problems:?}");
    assert_eq!(
        problems(&window.app.problems),
        problems(&crate::build_panel::parse_problems(&check))
    );
}

/// M6.1419 (a measurement, by hand: `cargo test -p disccraft-ui-egui --release --lib settling_with_many_files --
/// --ignored --nocapture`): a window of `DISCCRAFT_SETTLE_FILES` files (200 without it; HD when `DISCCRAFT_SETTLE_HD` is
/// set) with the check and the transcode status on a thread of their own, as the application has them
/// (`DISCCRAFT_SETTLE_IN_PASS`: made in the pass, as the other tests' windows have them): how long it takes to settle
/// (at most `DISCCRAFT_SETTLE_SECONDS`, 120 without it), and what a pass then asks the system.
#[test]
#[ignore = "a measurement"]
fn settling_with_many_files() {
    let number = |name: &str, default: u64| {
        std::env::var(name).map_or(default, |number| number.parse().unwrap())
    };
    let count = usize::try_from(number("DISCCRAFT_SETTLE_FILES", 200)).unwrap();
    let hd = std::env::var_os("DISCCRAFT_SETTLE_HD").is_some();
    let dir = disccraft_test_support::TempDir::new("settle-many").unwrap();
    let (mut window, timelines) = many_files(dir.path(), count, hd);
    let first = window
        .app
        .session
        .project
        .timeline(timelines[0])
        .unwrap()
        .video;
    window.app.wait_refresh = std::env::var_os("DISCCRAFT_SETTLE_IN_PASS").is_some();
    let stats = disccraft_transcode::file_stats();
    let longest = Duration::from_secs(number("DISCCRAFT_SETTLE_SECONDS", 120));
    let settled = settle(&mut window, Duration::from_millis(16), longest);
    let spent = disccraft_transcode::file_stats() - stats;
    println!(
        "M6.1419: {count} files (hd {hd}): settled {settled:?}, {spent} stats meanwhile, being read {:?}, picture made {}",
        being_read(&mut window),
        window
            .app
            .thumbnails
            .get(&first.0)
            .is_some_and(Option::is_some)
    );
    let stats = disccraft_transcode::file_stats();
    let passes = 20_u32;
    for _ in 0..passes {
        let _ = window.pass(Vec::new());
    }
    let after = disccraft_transcode::file_stats() - stats;
    println!(
        "M6.1419: then {} stats a pass, media_pending {}",
        f64::from(u32::try_from(after).unwrap_or(u32::MAX)) / f64::from(passes),
        window.app.media_pending
    );
}

//! M6.1711: a Blu-ray's video in the cache that the next build converts again in its place, as it came out over its bit
//! rate (M6.1679: kept over for want of room, where the drive has the room now; M6.1709: as an earlier version kept it,
//! without the mark), is "Untranscoded" in the transcode status, not "Transcoded", so that Transcode Now is offered for
//! it; Transcode Now converts it again as the build does, and it is "Transcoded" after. The room the build asks for before
//! it begins counts none of it (it converts it again only where the drive has the room, and takes away the one there).
//! Where the drive has no room, it is "Transcoded" (the build uses it as it is, and says so). A video that two timelines
//! play with the same settings, one stream in the cache, is told as kept over once (it was told of each title, and the
//! window asked for its room twice). (One test in this file: the room the drive has is the process's.) ffmpeg makes the
//! source (skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{
    BuildOptions, BuildReport, OutputKind, TranscodeStatus, VIDEO_KEPT_OVER, build, transcode_now,
    transcode_states,
};
use disccraft_project::{BdVideo, BlurayTranscode, DiscKind, Link, Project};
use disccraft_test_support::{TempDir, fixtures, make_fixture};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

/// The room the drive has, as this test says (the platform's tells the drive's).
static FREE: AtomicU64 = AtomicU64::new(u64::MAX);

fn free(_: &Path) -> Option<u64> {
    Some(FREE.load(Ordering::Relaxed))
}

#[test]
fn video_the_next_build_makes_again_is_not_said_to_be_transcoded() {
    let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    // Three seconds of 720p 59.94 noise that changes every picture (1.41 times 3.5 Mbit/s as first made: M6.1665), as
    // the tests of M6.1679 and M6.1709 have it.
    let video = fixtures().join("stop_noise_hd_3.mp4");
    make_fixture(&video, |part| {
        Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=1280x720:rate=60000/1001,noise=alls=40:allf=t")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
            .args([
                "-t",
                "3",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-crf",
                "16",
            ])
            .args([
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
                "-f",
                "mp4",
            ])
            .arg(part)
            .status()
            .is_ok_and(|status| status.success())
    })
    .unwrap();
    disccraft_transcode::hd::set_free_room(free);
    let dir = TempDir::new("made-again").unwrap();
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd720p59;
    let asset = project.add_asset(&video).unwrap();
    if let Some(found) = project.assets.get_mut(&asset) {
        found.bluray_transcode = Some(BlurayTranscode {
            kbps: 3_500,
            max_kbps: 24_000,
            preset: String::new(),
            quality: disccraft_project::BEST_QUALITY,
            mode: disccraft_project::TranscodeMode::Vbr,
        });
    }
    // Two titles of the whole video: one stream in the cache.
    let first = project
        .add_timeline(asset, Some("One".to_string()))
        .unwrap();
    project
        .add_timeline(asset, Some("Two".to_string()))
        .unwrap();
    project.settings.first_play = Link::Timeline {
        id: first,
        chapter: 0,
    };
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    };
    let cache = dir.join("cache");
    let told = |report: &BuildReport| -> Vec<String> {
        (report.warnings.iter())
            .filter(|problem| problem.code == VIDEO_KEPT_OVER)
            .map(|problem| problem.message.clone())
            .collect()
    };
    let target = 3.0 * 3_500_000.0 / 8.0;
    // The cache's stream: how large, as a share of its target, and when it was written.
    let stream = || -> (f64, SystemTime) {
        let made = with_extension(&cache, "h264");
        assert_eq!(made.len(), 1, "{made:?}");
        let meta = std::fs::metadata(&made[0]).unwrap();
        (meta.len() as f64 / target, meta.modified().unwrap())
    };
    let marks = || with_extension(&cache, "over");
    // The status of the video, whether it is made again in its place, and what the room asked of the cache's drive counts
    // of it besides what the build takes out there (the same with the stream or without it as it is made again in its
    // place: none of it), with the room the drive has.
    let status = |room: u64| {
        FREE.store(room, Ordering::Relaxed);
        let states = transcode_states(&project, Some(&cache));
        let asked = disccraft_build::room::build_writes(&project, &options)[1].1
            - disccraft_build::room::taken_out(&project, &options);
        FREE.store(u64::MAX, Ordering::Relaxed);
        (
            states.status.get(&asset).copied(),
            states.made_again.contains(&asset),
            asked,
        )
    };
    let (made, kept) = (
        (Some(TranscodeStatus::Untranscoded), true, 0),
        (Some(TranscodeStatus::Transcoded), false, 0),
    );

    // Made without the room to make it again: kept over, told once (of one stream), and so marked.
    FREE.store(1 << 20, Ordering::Relaxed);
    let report = build(&project, &options).unwrap();
    FREE.store(u64::MAX, Ordering::Relaxed);
    let (over, written) = stream();
    assert!(over > 1.3, "{over}");
    let once = (told(&report).len(), marks().len());
    // M6.1679's mark, with the room and without it.
    let marked = (status(u64::MAX), status(1 << 20));
    // As an earlier version kept it (no mark), with the room and without it.
    for mark in marks() {
        std::fs::remove_file(mark).unwrap();
    }
    let unmarked = (status(u64::MAX), status(1 << 20));
    assert_eq!(
        (once, marked, unmarked),
        ((1, 1), (made, kept), (made, kept)),
        "{:?}",
        report.warnings
    );

    // Transcode Now makes it again, as the build does, within its rate: transcoded after it, and the next build uses it.
    transcode_now(&project, &options, Some(asset), &mut |_, _| {}).unwrap();
    let (now, rewritten) = stream();
    eprintln!("as it came out first: {over:.4} times the target; made again: {now:.4}");
    assert!(rewritten != written && now > 0.5 && now < 1.03, "{now}");
    assert!(marks().is_empty());
    assert_eq!(
        status(u64::MAX),
        (Some(TranscodeStatus::Transcoded), false, 0)
    );
    let report = build(&project, &options).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(stream().1, rewritten, "made again by the build");
}

/// The files in `dir` with the extension `extension`.
fn with_extension(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == extension))
        .collect();
    found.sort();
    found
}

//! M6.1709: a Blu-ray's video that 0.1.0-alpha.31 or a version before it converted over its bit rate and kept in the
//! cache as it came out (with no mark beside it: M6.1679's came after it), where this version converts it again to keep
//! to the rate (M6.1665), is converted again by the first build of this version where the cache's drive has the room
//! for that, and told as kept over (`videoKeptOver`) where it has not, as one of this version's is, and converted again
//! by the first build once it has. Before, each build used it as it was, without a word: the disc came out larger than
//! the one this version makes (and larger than its capacity, where that is between them: `discTooLarge`). One within its
//! rate is used as it is. (One test in this file: the room the drive has is the process's.) ffmpeg makes the source
//! (skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{
    BuildOptions, BuildReport, DISC_TOO_LARGE, OutputKind, VIDEO_KEPT_OVER, build,
};
use disccraft_project::{BdVideo, BlurayTranscode, Capacity, DiscKind, Link, Project};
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
fn video_an_earlier_version_kept_over_its_rate_is_made_again_or_told() {
    let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    // Three seconds of 720p 59.94 noise that changes every picture (1.41 times 3.5 Mbit/s as first made: M6.1665), as
    // the test of M6.1679 has it.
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
    let dir = TempDir::new("earlier-over").unwrap();
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    // (A disc of a byte: what the disc takes, as a build holds it against its capacity, is told: [`taken`].)
    project.settings.capacity = Capacity::Custom { bytes: 1 };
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
    let timeline = project
        .add_timeline(asset, Some("Noise".to_string()))
        .unwrap();
    project.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    let options = |name: &str| BuildOptions {
        output: OutputKind::Folder,
        path: dir.join(name).join("disc"),
        cache: Some(dir.join(name).join("cache")),
        audio_language: None,
        project_cache: None,
    };
    let told = |report: &BuildReport, code: &str| -> Vec<String> {
        (report.warnings.iter())
            .filter(|problem| problem.code == code)
            .map(|problem| problem.message.clone())
            .collect()
    };
    let target = 3.0 * 3_500_000.0 / 8.0;
    // The cache's stream: how large, as a share of its target, and when it was written.
    let stream = |name: &str| -> (f64, SystemTime) {
        let made = with_extension(&dir.join(name).join("cache"), "h264");
        assert_eq!(made.len(), 1, "{made:?}");
        let meta = std::fs::metadata(&made[0]).unwrap();
        (meta.len() as f64 / target, meta.modified().unwrap())
    };
    // What the disc takes as it is written, its file system too, as the build holds it against the disc of a byte.
    let taken = |report: &BuildReport| report.over_bytes + 1;
    let marks = |name: &str| with_extension(&dir.join(name).join("cache"), "over");
    let made_over = |name: &str| with_extension(&dir.join(name).join("cache"), "made-over");

    // As this version makes it, with the room: within its rate, and the next build uses it as it is.
    let fresh = build(&project, &options("fresh")).unwrap();
    let (within, written) = stream("fresh");
    eprintln!("as this version makes it: {within:.4} times the target");
    assert!(within > 0.5 && within < 1.03, "{within}");
    assert!(
        told(&fresh, VIDEO_KEPT_OVER).is_empty(),
        "{:?}",
        fresh.warnings
    );
    let again = build(&project, &options("fresh")).unwrap();
    assert!(
        told(&again, VIDEO_KEPT_OVER).is_empty(),
        "{:?}",
        again.warnings
    );
    assert_eq!(stream("fresh").1, written, "one within its rate made again");
    assert!(marks("fresh").is_empty() && made_over("fresh").is_empty());

    // As 0.1.0-alpha.31 kept it: as it came out, over its rate, and no mark beside it (this version's, without the room
    // to make it again, with the mark taken away).
    FREE.store(1 << 20, Ordering::Relaxed);
    let earlier = build(&project, &options("earlier")).unwrap();
    let (over, written) = stream("earlier");
    eprintln!("as 0.1.0-alpha.31 kept it: {over:.4} times the target");
    assert!(over > 1.3, "{over}");
    assert!(
        taken(&earlier) > taken(&fresh),
        "{} {}",
        taken(&earlier),
        taken(&fresh)
    );
    let as_earlier = || {
        for mark in marks("earlier") {
            std::fs::remove_file(mark).unwrap();
        }
    };
    as_earlier();

    // Without the room to make it again: told as kept over, and marked so; the stream as it was.
    let report = build(&project, &options("earlier")).unwrap();
    let without_room = (
        told(&report, VIDEO_KEPT_OVER).len(),
        marks("earlier").len(),
        stream("earlier").1 == written,
    );
    // With the room, on a disc that holds the one this version makes and not the one 0.1.0-alpha.31 did: made again,
    // within its rate; the disc fits, and nothing is told.
    as_earlier();
    FREE.store(u64::MAX, Ordering::Relaxed);
    let between = taken(&fresh) + (taken(&earlier) - taken(&fresh)) / 2;
    project.settings.capacity = Capacity::Custom { bytes: between };
    let report = build(&project, &options("earlier")).unwrap();
    let (now, rewritten) = stream("earlier");
    eprintln!(
        "with the room: {now:.4} times the target, {} bytes over the disc of {between} (as this version makes it: {}, as \
         0.1.0-alpha.31 did: {})",
        report.over_bytes,
        taken(&fresh),
        taken(&earlier)
    );
    let with_room = (
        rewritten != written,
        now > 0.5 && now < 1.03,
        told(&report, DISC_TOO_LARGE).len(),
        told(&report, VIDEO_KEPT_OVER).len(),
        marks("earlier").len(),
    );
    assert_eq!(
        (without_room, with_room),
        ((1, 1, true), (true, true, 0, 0, 0)),
        "{:?}",
        report.warnings
    );
    // And the next build has nothing to make: not made again for its rate.
    let report = build(&project, &options("earlier")).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(
        stream("earlier").1,
        rewritten,
        "made again by a later build"
    );
}

/// The files of `folder` and the folders in it named `….<extension>`.
fn with_extension(folder: &Path, extension: &str) -> Vec<PathBuf> {
    files_in(folder)
        .into_iter()
        .filter(|file| file.extension().is_some_and(|found| found == extension))
        .collect()
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(files_in(&path));
        } else {
            files.push(path);
        }
    }
    files
}

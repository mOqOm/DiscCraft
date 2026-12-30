//! M6.1679: a Blu-ray's video that came out over its bit rate and was not converted again to keep to it, as the cache's
//! drive had no room for another copy of it (M6.1671), is told by the build (a warning `videoKeptOver`, `timeline N "clip"
//! came out at …`, with the bytes the drive needs free for it), by each build that uses it as it is (not made again for
//! nothing), and converted again by the first build once the drive has that room. Before, it was kept in the cache as it
//! came out without a word, and no later build made it again. (One test in this file: the room the drive has is the
//! process's.) ffmpeg makes the source (skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{BuildOptions, BuildReport, OutputKind, VIDEO_KEPT_OVER, build};
use disccraft_project::{BdVideo, BlurayTranscode, Capacity, DiscKind, Link, Project};
use disccraft_test_support::{TempDir, fixtures, make_fixture};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

/// The room the drive has, as this test says (the platform's tells the drive's).
static FREE: AtomicU64 = AtomicU64::new(u64::MAX);

fn free(_: &Path) -> Option<u64> {
    Some(FREE.load(Ordering::Relaxed))
}

#[test]
fn video_kept_over_its_rate_for_want_of_room_is_told_and_made_again_once_there_is_the_room_told() {
    let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    // Three seconds of 720p 59.94 noise that changes every picture (1.41 times 3.5 Mbit/s as first made: M6.1665).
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
    let dir = TempDir::new("kept-over").unwrap();
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.capacity = Capacity::Bd25;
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
    let cache = dir.join("cache");
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: Some(cache.clone()),
        audio_language: None,
        project_cache: None,
    };
    let kept_over = |report: &BuildReport| -> Vec<String> {
        (report.warnings.iter())
            .filter(|problem| problem.code == VIDEO_KEPT_OVER)
            .map(|problem| problem.message.clone())
            .collect()
    };
    let target = 3.0 * 3_500_000.0 / 8.0;
    // The bytes free a warning says the drive needs.
    let room_of = |told: &str| -> u64 {
        let (before, _) = told.rsplit_once(" bytes free needed)").unwrap();
        before.rsplit_once('(').unwrap().1.parse().unwrap()
    };
    let stream = || {
        let made = files_in(&cache)
            .into_iter()
            .filter(|file| {
                file.extension()
                    .is_some_and(|extension| extension == "h264")
            })
            .collect::<Vec<_>>();
        assert_eq!(made.len(), 1, "{made:?}");
        let meta = std::fs::metadata(&made[0]).unwrap();
        (meta.len() as f64 / target, meta.modified().unwrap())
    };
    let marks = || {
        files_in(&cache)
            .into_iter()
            .filter(|file| {
                file.extension()
                    .is_some_and(|extension| extension == "over")
            })
            .count()
    };

    // A megabyte free: less than a stream of the target (1.3 MB).
    FREE.store(1 << 20, Ordering::Relaxed);
    let report = build(&project, &options).unwrap();
    let (over, written) = stream();
    eprintln!("without the room: {over:.4} times the target");
    assert!(over > 1.3, "{over}");
    let told = kept_over(&report);
    assert_eq!(told.len(), 1, "{:?}", report.warnings);
    let said = format!("timeline {} \"stop_noise_hd_3\" came out at ", timeline.0);
    assert!(told[0].starts_with(&said), "{told:?}");
    assert!(
        told[0].contains(" kbit/s, over the 3500 kbit/s it was converted at"),
        "{told:?}"
    );
    assert_eq!(marks(), 1);
    // As large as the stream came out (M6.1682: what a pass made again holds, where that is more than a tenth over the
    // target).
    let room = room_of(&told[0]);
    let made = files_in(&cache)
        .into_iter()
        .find(|file| {
            file.extension()
                .is_some_and(|extension| extension == "h264")
        })
        .unwrap();
    assert_eq!(room, std::fs::metadata(&made).unwrap().len(), "{told:?}");

    // Still without it: the stream is used as it is, and told again.
    let report = build(&project, &options).unwrap();
    assert_eq!(kept_over(&report).len(), 1, "{:?}", report.warnings);
    assert_eq!(stream().1, written, "made again without the room");

    // A byte less than the room said, more than a tenth over the target (where it was made again before M6.1682): the same.
    assert!((room - 1) as f64 > target * 1.1, "{room}");
    FREE.store(room - 1, Ordering::Relaxed);
    let report = build(&project, &options).unwrap();
    let told = kept_over(&report);
    assert_eq!(told.len(), 1, "{:?}", report.warnings);
    assert_eq!(room_of(&told[0]), room, "{told:?}");
    assert_eq!(
        stream().1,
        written,
        "made again with less than the room said"
    );

    // With the room said: made again, within its rate, and nothing more is told.
    FREE.store(room, Ordering::Relaxed);
    let report = build(&project, &options).unwrap();
    let (over, _) = stream();
    eprintln!("with the room: {over:.4} times the target");
    assert!(
        kept_over(&report).is_empty(),
        "told with the room: {:?}",
        report.warnings
    );
    assert!(over > 0.5 && over < 1.03, "{over}");
    assert_eq!(marks(), 0);
    // And the next build has nothing to make.
    let report = build(&project, &options).unwrap();
    assert!(kept_over(&report).is_empty(), "{:?}", report.warnings);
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

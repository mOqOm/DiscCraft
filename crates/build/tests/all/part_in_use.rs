//! M6.1679: while the processor makes a Blu-ray's video again for coming out over its bit rate (M6.1665), the stream and
//! index of the pass before stay in the cache when another build starts on that cache: the part files that builds which
//! ended with their program left go at a build's start (`remove_stale_parts`: on Windows one nobody has open that has
//! not changed for a minute), and those, closed and unchanged for the minutes the pass took, went (a pass that was not kept
//! then had no stream to put in place, and the build failed). ffmpeg makes the source (skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{BuildOptions, OutputKind, build};
use disccraft_project::{BdVideo, BlurayTranscode, Capacity, DiscKind, Link, Project};
use disccraft_test_support::{TempDir, fixtures, make_fixture};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

#[test]
fn the_pass_before_stays_while_another_build_starts_on_the_cache() {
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
            .args(["-t", "3", "-c:v", "libx264", "-preset", "ultrafast"])
            .args(["-crf", "16", "-pix_fmt", "yuv420p", "-c:a", "aac"])
            .args(["-shortest", "-f", "mp4"])
            .arg(part)
            .status()
            .is_ok_and(|status| status.success())
    })
    .unwrap();
    let dir = TempDir::new("part-in-use").unwrap();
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

    // Another build that starts on the cache while the pass is made, the pass before having ended two minutes ago. (The
    // rule on Windows. Elsewhere a part goes when it is a day old, open or not, and the pass makes it changed now as it
    // goes on: there this sees only that the build goes on.)
    let done = Arc::new(AtomicBool::new(false));
    let seen: Arc<Mutex<Option<(Vec<String>, usize)>>> = Arc::new(Mutex::new(None));
    let other = {
        let (cache, done, seen) = (cache.clone(), Arc::clone(&done), Arc::clone(&seen));
        std::thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                if let Some(before) = passes_before(&cache) {
                    let ago = SystemTime::now() - Duration::from_secs(120);
                    for name in &before {
                        let file = std::fs::OpenOptions::new()
                            .write(true)
                            .open(cache.join(name));
                        let _ = file.and_then(|file| file.set_modified(ago));
                    }
                    let removed = disccraft_dvd::cache::remove_stale_parts(&cache);
                    *seen.lock().unwrap() = Some((before, removed.files));
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        })
    };
    let made = build(&project, &options);
    done.store(true, Ordering::Relaxed);
    other.join().unwrap();
    let report = made.unwrap();
    let seen = seen.lock().unwrap().clone();
    let Some((before, removed)) = seen else {
        panic!("no pass made again: {:?}", report.warnings);
    };
    assert_eq!(before.len(), 2, "{before:?}");
    assert_eq!(removed, 0, "the other build took away {before:?}");
    // Made again within its rate, and the cache has no part left.
    let streams: Vec<PathBuf> = files_in(&cache)
        .into_iter()
        .filter(|file| file.to_string_lossy().ends_with(".h264"))
        .collect();
    assert_eq!(streams.len(), 1, "{streams:?}");
    let over = std::fs::metadata(&streams[0]).unwrap().len() as f64 / (3.0 * 3_500_000.0 / 8.0);
    assert!(over > 0.5 && over < 1.03, "{over}");
    let parts: Vec<PathBuf> = files_in(&cache)
        .into_iter()
        .filter(|file| file.to_string_lossy().ends_with(".part"))
        .collect();
    assert!(parts.is_empty(), "{parts:?}");
}

/// The names of the stream and index of the pass before (`hd-<key>.h264.<tag>.part`, `hd-<key>.idx.<tag>.part`) once a
/// pass made again (`hd-<key>.h264.<tag>.part.<tag>.part`) is written beside them.
fn passes_before(cache: &Path) -> Option<Vec<String>> {
    let names: Vec<String> = std::fs::read_dir(cache)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    let parts = |name: &str| name.matches(".part").count();
    let again = names
        .iter()
        .find(|name| name.starts_with("hd-") && name.ends_with(".part") && parts(name) == 2)?;
    let key = again.split('.').next()?;
    let before: Vec<String> = (names.iter())
        .filter(|name| {
            name.split('.').next() == Some(key) && name.ends_with(".part") && parts(name) == 1
        })
        .cloned()
        .collect();
    (before.len() == 2).then_some(before)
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

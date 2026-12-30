//! M6.259 check: a running build's transcodes stop when asked (Encore's Progress panel ▸ Stop): the build ends
//! with an error that says so, leaves no half-made transcode in its cache, and the next build runs as usual.
//! (One test in this file: the request is the process's.) M6.1671: so does a build stopped while a Blu-ray's video is
//! made again for coming out over its bit rate.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{
    BuildOptions, OutputKind, build, build_with_progress, request_stop, was_stopped,
};
use disccraft_project::{BdVideo, BlurayTranscode, Capacity, DiscKind, Link, Project};
use disccraft_test_support::{fixtures, make_fixture};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn a_build_stops_when_asked_and_the_next_one_runs() {
    let fixtures = fixtures();
    let video = fixtures.join("sound_track.mp4");
    if !video.is_file() {
        eprintln!("sound_track.mp4 fixture not found; skipping");
        return;
    }
    let dir = std::env::temp_dir().join(format!("disccraft-stop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut project = Project::default();
    let asset = project.add_asset(&video).unwrap();
    let timeline = project
        .add_timeline(asset, Some("Main".to_string()))
        .unwrap();
    project.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    };

    // Asked to stop once the transcode is a tenth done. (A job's end, stopped or not, is told as 1 (M6.497: so
    // the list of running steps lets it go); how far it got is what came before.)
    let mut furthest = 0.0_f32;
    let stopped = build_with_progress(&project, &options, &mut |_, fraction| {
        if fraction < 1.0 {
            furthest = furthest.max(fraction);
        }
        if fraction > 0.1 {
            request_stop();
        }
    });
    let Err(error) = stopped else {
        panic!("the build was not stopped");
    };
    assert!(was_stopped(&error), "{error}");
    assert!(furthest < 0.9, "it ran on to {furthest}");
    // M6.1631: the request ends with the build (it stayed until the next one began, and stopped what was converted
    // meanwhile without a job: the estimate's menus whose still picture plays under a sound).
    assert!(
        !disccraft_dvd::stop_requested(),
        "still asked after the build"
    );
    // Nothing half-made is left for a later build to take for a transcode.
    let left: Vec<String> = std::fs::read_dir(dir.join("cache"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name.ends_with(".m2v") || name.ends_with(".ok"))
                .collect()
        })
        .unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
    assert!(!was_stopped("io error at movie.mp4: not found"));

    // The next build is not stopped by the old request.
    let report = build(&project, &options).unwrap();
    assert_eq!(report.titles, 1);

    // M6.268: a stop also ends a build between its other steps: here before the image is written.
    let image = BuildOptions {
        output: OutputKind::Iso,
        path: dir.join("stopped.iso"),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    };
    request_stop();
    // A request from before the build does not count: this one runs to its end. (M6.1631: nor is it asked.)
    assert!(!disccraft_dvd::stop_requested(), "asked with no build");
    let whole = build(&project, &image).unwrap();
    assert!(whole.total_bytes > 0 && dir.join("stopped.iso").is_file());
    std::fs::remove_file(dir.join("stopped.iso")).unwrap();
    // Asked as the image step begins: the image is not written.
    let stopped = build_with_progress(&project, &image, &mut |step, _| {
        if step == disccraft_build::STEP_IMAGE {
            request_stop();
        }
    });
    let Err(error) = stopped else {
        panic!("the image build was not stopped");
    };
    assert!(was_stopped(&error), "{error}");
    assert!(!dir.join("stopped.iso").exists());

    // M6.278: asked while the image is being written (from another thread, as the Stop button does), the
    // writer gives up at its next chunk, the build ends as stopped and no half-written image is left. Only
    // checked when the request got in before the (small) image was done.
    let asker = std::thread::spawn(|| {
        for _ in 0..2000 {
            request_stop();
            std::thread::yield_now();
        }
    });
    let raced = build(&project, &image);
    asker.join().unwrap();
    if let Err(error) = raced {
        assert!(was_stopped(&error), "{error}");
        assert!(
            !dir.join("stopped.iso").exists(),
            "a half-written image was left"
        );
    }
    // And the next build is whole again.
    let whole = build(&project, &image).unwrap();
    assert!(whole.total_bytes > 0 && dir.join("stopped.iso").is_file());

    // M6.1631: a build begun while one that was asked to stop has not ended yet waits for it: the request is not taken
    // back from under the first (which went on to its end).
    let (asked, told) = std::sync::mpsc::channel::<()>();
    let (go_on, wait) = std::sync::mpsc::channel::<()>();
    let fresh = |name: &str| BuildOptions {
        output: OutputKind::Folder,
        path: dir.join(format!("{name}-disc")),
        cache: Some(dir.join(format!("{name}-cache"))),
        audio_language: None,
        project_cache: None,
    };
    let first = {
        let (project, options) = (project.clone(), fresh("first"));
        std::thread::spawn(move || {
            let mut once = Some((asked, wait));
            build_with_progress(&project, &options, &mut |_, fraction| {
                if fraction > 0.1
                    && fraction < 1.0
                    && let Some((asked, wait)) = once.take()
                {
                    request_stop();
                    let _ = asked.send(());
                    let _ = wait.recv_timeout(std::time::Duration::from_secs(60));
                }
            })
        })
    };
    told.recv_timeout(std::time::Duration::from_secs(120))
        .unwrap();
    let began = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let second = {
        let (project, options, began) = (project.clone(), fresh("second"), began.clone());
        std::thread::spawn(move || {
            build_with_progress(&project, &options, &mut |_, _| {
                began.store(true, std::sync::atomic::Ordering::Relaxed);
            })
        })
    };
    std::thread::sleep(std::time::Duration::from_secs(1));
    assert!(disccraft_dvd::stop_requested(), "taken back from the first");
    let early = began.load(std::sync::atomic::Ordering::Relaxed);
    go_on.send(()).unwrap();
    let first = first.join().unwrap();
    assert!(
        first.as_ref().is_err_and(|error| was_stopped(error)),
        "the first ran on: {:?}",
        first.map(|report| report.titles)
    );
    assert!(!early, "the second began before the first ended");
    let second = second.join().unwrap();
    assert_eq!(second.map(|report| report.titles), Ok(1));

    if let Some(ffmpeg) = disccraft_test_support::ffmpeg() {
        stopped_while_made_again(&ffmpeg, &dir);
    } else {
        eprintln!("ffmpeg not found; the stop while a video is made again is not checked");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// M6.1671: a stop while a Blu-ray's video is made again for coming out over its bit rate (noise at 3.5 Mbit/s, told as
/// [`disccraft_build::STEP_AGAIN`]) ends the build at once and leaves no part of the video in the cache (before: the
/// first pass's stream and index stayed as part files, the size of the video, until a build a minute later took them
/// away), and the next build makes the video within its rate.
fn stopped_while_made_again(ffmpeg: &Path, dir: &Path) {
    let video = fixtures().join("stop_noise_hd_3.mp4");
    make_fixture(&video, |part| {
        Command::new(ffmpeg)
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
    let cache = dir.join("again-cache");
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("again-disc"),
        cache: Some(cache.clone()),
        audio_language: None,
        project_cache: None,
    };
    let mut asked = None;
    let stopped = build_with_progress(&project, &options, &mut |step, _| {
        if asked.is_none() && step.ends_with(disccraft_build::STEP_AGAIN) {
            asked = Some(Instant::now());
            request_stop();
        }
    });
    let ended = asked.map(|asked| asked.elapsed());
    let Some(ended) = ended else {
        panic!(
            "no step said its video was made again: {:?}",
            stopped.map(|report| report.titles)
        );
    };
    let Err(error) = stopped else {
        panic!("the build was not stopped");
    };
    assert!(was_stopped(&error), "{error}");
    eprintln!("stopped {ended:?} after it was asked");
    assert!(ended < Duration::from_secs(20), "{ended:?}");
    let left: Vec<String> = files_in(&cache)
        .iter()
        .map(|file| file.to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".part") || name.ends_with(".second"))
        .collect();
    assert!(left.is_empty(), "{left:?}");

    let report = build(&project, &options).unwrap();
    assert_eq!(report.titles, 1);
    // The video of three seconds, within its rate (it came out 1.41 times it as first made).
    let target = 3.0 * 3_500_000.0 / 8.0;
    let made = files_in(&cache)
        .iter()
        .filter(|file| {
            file.extension()
                .is_some_and(|extension| extension == "h264")
        })
        .filter_map(|file| std::fs::metadata(file).ok())
        .map(|meta| meta.len())
        .max()
        .unwrap_or(0) as f64;
    assert!(
        made > 0.5 * target && made < 1.03 * target,
        "{made} of {target}"
    );
}

/// Every file under `folder`.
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

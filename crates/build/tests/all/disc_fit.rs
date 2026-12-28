//! M6.1616 check: a disc that comes out larger than the project's capacity is built again at lower rates so that it fits.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{BuildOptions, BuildReport, OutputKind, STEP_IMAGE, build_with_progress};
use disccraft_project::{BdVideo, Capacity, DiscKind, Project};
use disccraft_test_support::{TempDir, ffmpeg, fixtures};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Ten seconds of noise over a moving picture with a tone, `size`, in an MP4 (each picture as busy as the last: the
/// encoder spends the whole rate it is given).
fn noisy(ffmpeg: &Path, name: &str, (size, rate): (&str, &str)) -> PathBuf {
    let fixtures = fixtures();
    let video = fixtures.join(name);
    if video.is_file() {
        return video;
    }
    std::fs::create_dir_all(&fixtures).unwrap();
    let part = disccraft_test_support::temp_path(&video);
    let ok = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!(
            "testsrc2=size={size}:rate={rate},noise=alls=40:allf=t"
        ))
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args([
            "-t", "10", "-c:v", "libx264", "-crf", "16", "-pix_fmt", "yuv420p",
        ])
        .args(["-c:a", "aac", "-shortest"])
        .arg(&part)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg could not create the fixture");
    disccraft_test_support::into_place(&part, &video).unwrap();
    video
}

/// A project of one timeline of `video` for a disc of `kind` that holds `bytes`.
fn project(video: &Path, kind: DiscKind, bytes: u64) -> Project {
    let mut project = Project::default();
    project.settings.kind = kind;
    if kind == DiscKind::BluRay {
        project.settings.bd_video = BdVideo::Hd720p59;
    }
    project.settings.capacity = Capacity::Custom { bytes };
    let asset = project.add_asset(video).unwrap();
    project.add_timeline(asset, None).unwrap();
    project
}

/// The image of `project` made at `path` with its cache in `cache`, and whether a video was converted for it.
fn built(project: &Project, path: &Path, cache: &Path) -> (BuildReport, bool) {
    let options = BuildOptions {
        output: OutputKind::Iso,
        path: path.to_path_buf(),
        cache: Some(cache.to_path_buf()),
        audio_language: None,
        project_cache: None,
    };
    let mut converted = false;
    let report = build_with_progress(project, &options, &mut |step, fraction| {
        if step != STEP_IMAGE && fraction > 0.0 && fraction < 1.0 {
            converted = true;
        }
    })
    .unwrap();
    (report, converted)
}

/// What the estimate of `project` says the disc takes, at what rate, and what its rates are lowered to take off.
fn estimate(project: &Project) -> (u64, u32, u64) {
    let estimate = disccraft_dvd::estimate(project).unwrap();
    (
        estimate.estimated_bytes,
        estimate.video_bitrate,
        estimate.fitted_bytes,
    )
}

/// Whether `report` says that the disc is larger than the project's.
fn too_large(report: &BuildReport) -> bool {
    (report.warnings.iter()).any(|problem| problem.code == disccraft_build::DISC_TOO_LARGE)
}

/// That nothing is taken off for `project` changed: another title, another size or kind of disc, or another file of the
/// same video (copied to `copy`), which has the `usual` estimate.
fn nothing_is_taken_off_when_changed(project: &Project, copy: &Path, usual: (u64, u32, u64)) {
    let asset = *project.assets.keys().next().unwrap();
    let mut more = project.clone();
    more.add_timeline(asset, None).unwrap();
    let mut larger = project.clone();
    let capacity = project.settings.capacity.bytes();
    larger.settings.capacity = Capacity::Custom {
        bytes: capacity + 2_000_000,
    };
    let kind = project.settings.kind;
    let mut other_kind = project.clone();
    other_kind.settings.kind = match kind {
        DiscKind::Dvd => DiscKind::BluRay,
        DiscKind::BluRay => DiscKind::Dvd,
    };
    let video = PathBuf::from(&project.assets[&asset].path);
    std::fs::copy(video, copy).unwrap();
    let copied = self::project(copy, kind, capacity);
    for (changed, what) in [
        (&more, "another title"),
        (&larger, "a larger disc"),
        (&other_kind, "another kind of disc"),
        (&copied, "another file"),
    ] {
        assert_eq!(estimate(changed).2, 0, "{what}");
    }
    assert_eq!(estimate(&copied), usual);
}

/// What a project of `video` for a disc of `kind` that holds `capacity` does from a build that does not fit: (1) it
/// says by how much, and how lower rates make it fit; (2) with them, the estimate says it has them, and the disc made
/// again (its video converted again) fits; (3) the build after it converts nothing again; (4) nothing is taken off for
/// the project changed (another title, another size or kind of disc, another file of the same video), and (5) with the
/// lower rates taken back, the estimate has the usual rate and the build takes the video converted at it before. Returns
/// the plan, and the reports of the builds.
fn built_again_to_fit(
    video: &Path,
    kind: DiscKind,
    capacity: u64,
) -> (disccraft_build::DiscFit, [BuildReport; 4]) {
    let dir = TempDir::new("disc-fit").unwrap();
    let project = project(video, kind, capacity);
    let (iso, cache) = (dir.join("disc.iso"), dir.join("cache"));
    let usual = estimate(&project);
    assert_eq!(usual.2, 0);
    let (first, converted) = built(&project, &iso, &cache);
    assert!(converted && too_large(&first), "{first:?}");
    assert!(first.over_bytes > 0 && first.fitted_bytes == 0, "{first:?}");
    let fit = first.fit.clone().expect("lower rates that fit");
    assert!(fit.taken_off > first.over_bytes, "{fit:?}");
    assert!(fit.bitrate_after < fit.bitrate_before, "{fit:?}");
    assert_eq!(fit.bitrate_before, usual.1);

    fit.remember();
    let lower = estimate(&project);
    assert_eq!((lower.1, lower.2), (fit.bitrate_after, fit.taken_off));
    // (And the check's, of the project as it goes on the disc.)
    let (on_the_disc, _) = disccraft_dvd::of_the_disc(&project).unwrap();
    assert_eq!(estimate(&on_the_disc), lower);
    let (fitted, converted) = built(&project, &iso, &cache);
    assert!(converted, "the video is converted at the lower rate");
    assert!(!too_large(&fitted) && fitted.over_bytes == 0, "{fitted:?}");
    assert!(
        fitted.total_bytes <= capacity && fitted.fit.is_none(),
        "{fitted:?}"
    );
    assert_eq!(fitted.fitted_bytes, fit.taken_off);
    let (again, converted) = built(&project, &iso, &cache);
    assert!(!converted, "converted again");
    assert_eq!(
        (again.total_bytes, again.fitted_bytes),
        (fitted.total_bytes, fit.taken_off)
    );

    nothing_is_taken_off_when_changed(&project, &dir.join("copy.mp4"), usual);
    assert_eq!(estimate(&project), lower, "the same project again");

    assert!(disccraft_dvd::forget_fit(&project));
    assert!(!disccraft_dvd::forget_fit(&project));
    assert_eq!(estimate(&project), usual);
    let (back, converted) = built(&project, &iso, &cache);
    assert!(!converted, "the video converted at the usual rate before");
    assert!(too_large(&back) && back.fitted_bytes == 0, "{back:?}");
    assert_eq!(back.total_bytes, first.total_bytes);
    (fit, [first, fitted, again, back])
}

/// M6.1616: a DVD.
#[test]
fn a_dvd_that_does_not_fit_is_built_again_to_fit() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = noisy(&ffmpeg, "fit_noise_sd.mp4", ("720x480", "30000/1001"));
    // (A disc of 9 MB, whose file system and navigation take more than the estimate leaves them.)
    let _ = built_again_to_fit(&video, DiscKind::Dvd, 9_000_000);
}

/// M6.1616: a Blu-ray in HD.
#[test]
fn a_blu_ray_that_does_not_fit_is_built_again_to_fit() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = noisy(&ffmpeg, "fit_noise_hd.mp4", ("1280x720", "60000/1001"));
    let _ = built_again_to_fit(&video, DiscKind::BluRay, 12_000_000);
}

//! M6.1616 check: a disc that comes out larger than the project's capacity is built again at lower rates so that it fits.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{BuildOptions, BuildReport, OutputKind, STEP_IMAGE, build_with_progress};
use disccraft_project::{
    AudioTrack, BEST_QUALITY, BdVideo, BlurayTranscode, Capacity, DiscKind, Project, Tick,
    TranscodeMode, VideoStandard,
};
use disccraft_test_support::{TempDir, ffmpeg, fixtures};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Ten seconds of noise over a moving picture with a tone, `size`, in an MP4 (each picture as busy as the last: the
/// encoder spends the whole rate it is given).
fn noisy(ffmpeg: &Path, name: &str, (size, rate): (&str, &str)) -> PathBuf {
    noisy_for(ffmpeg, name, (size, rate), 10)
}

/// [`noisy`], of `seconds`.
fn noisy_for(ffmpeg: &Path, name: &str, (size, rate): (&str, &str), seconds: u32) -> PathBuf {
    noisy_as(ffmpeg, name, (size, rate), (seconds, 40))
}

/// [`noisy_for`], of `noise` (ffmpeg's `alls`: 40 is busy, 8 little).
fn noisy_as(
    ffmpeg: &Path,
    name: &str,
    (size, rate): (&str, &str),
    (seconds, noise): (u32, u32),
) -> PathBuf {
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
            "testsrc2=size={size}:rate={rate},noise=alls={noise}:allf=t"
        ))
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-t", &seconds.to_string()])
        .args(["-c:v", "libx264", "-crf", "16", "-pix_fmt", "yuv420p"])
        .args(["-c:a", "aac", "-shortest"])
        .arg(&part)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg could not create the fixture");
    disccraft_test_support::into_place(&part, &video).unwrap();
    video
}

/// A project of one timeline of `video` for a disc of `kind` that holds `bytes`, that keeps `black` frames of black after its
/// clip (M6.1605).
fn project(video: &Path, kind: DiscKind, (bytes, black): (u64, u32)) -> Project {
    let mut project = Project::default();
    project.settings.kind = kind;
    if kind == DiscKind::BluRay {
        project.settings.bd_video = BdVideo::Hd720p59;
    }
    project.settings.capacity = Capacity::Custom { bytes };
    let asset = project.add_asset(video).unwrap();
    let timeline = project.add_timeline(asset, None).unwrap();
    project.timeline_mut(timeline).unwrap().end_gap = black;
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
    let black = project.timelines.values().next().unwrap().end_gap;
    let copied = self::project(copy, kind, (capacity, black));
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
/// the plan, and the reports of the builds. M6.1694: the disc's file system and its navigation files are counted for
/// nothing ([`disccraft_dvd::UncountedFileSystem`]), as before they were counted, so that the disc comes out larger than
/// its estimate: it is the only thing of a disc of a few MB that does (a disc of video converted at the rate DiscCraft
/// works out otherwise fits: [`a_blu_ray_its_estimate_says_fits_fits`]).
fn built_again_to_fit(
    video: &Path,
    kind: DiscKind,
    (capacity, black): (u64, u32),
) -> (disccraft_build::DiscFit, [BuildReport; 4]) {
    let _uncounted = disccraft_dvd::UncountedFileSystem::for_tests();
    let dir = TempDir::new("disc-fit").unwrap();
    let project = project(video, kind, (capacity, black));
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
    let _ = built_again_to_fit(&video, DiscKind::Dvd, (9_000_000, 0));
}

/// M6.1616: a Blu-ray in HD.
#[test]
fn a_blu_ray_that_does_not_fit_is_built_again_to_fit() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = noisy(&ffmpeg, "fit_noise_hd.mp4", ("1280x720", "60000/1001"));
    let _ = built_again_to_fit(&video, DiscKind::BluRay, (12_000_000, 0));
}

/// M6.1694: the Blu-ray in HD of [`a_blu_ray_that_does_not_fit_is_built_again_to_fit`], whose estimate counts its file
/// system and its navigation files, fits from its first build, at the rate its estimate says, and the estimate is no less
/// than its image (and no more than 180 kB more). It came out 1.4 MB larger than the 12 MB its estimate had said it fitted
/// (the tests above have it do so still).
#[test]
fn a_blu_ray_its_estimate_says_fits_fits() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = noisy(&ffmpeg, "fit_noise_hd.mp4", ("1280x720", "60000/1001"));
    let project = project(&video, DiscKind::BluRay, (12_000_000, 0));
    fits_as_estimated(&project, 180_000);
}

/// M6.1703: the DVD of [`a_dvd_that_does_not_fit_is_built_again_to_fit`] fits from its first build, at the rate its
/// estimate says (which counts its file system and its navigation files, M6.1694), and the estimate is no less than its
/// image (and no more than 128 kB more). Its rate was fitted to 96 % of the disc, at which its estimate said 9.50 MB, and
/// it came out at 9.45 MB: nothing lowered the rate to what the estimate counted.
#[test]
fn a_dvd_its_estimate_says_fits_fits() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = noisy(&ffmpeg, "fit_noise_sd.mp4", ("720x480", "30000/1001"));
    let project = project(&video, DiscKind::Dvd, (9_000_000, 0));
    fits_as_estimated(&project, 131_072);
}

/// M6.1703: a DVD of a minute of noise converted at 1.15 Mbit/s (its asset's own rate) comes out no larger than its
/// estimate, and no more than 128 kB smaller: its VOBUs present 0.4 s each (149 in the minute), and their NAV packs and
/// what their last packs leave empty (1 kB) were counted as of a VOBU each half second: it came out 0.18 MB larger than its
/// estimate.
#[test]
fn a_dvd_at_a_low_rate_is_no_larger_than_its_estimate() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = noisy_for(
        &ffmpeg,
        "fit_noise_cif_60.mp4",
        ("352x240", "30000/1001"),
        60,
    );
    let mut project = project(&video, DiscKind::Dvd, (100_000_000, 0));
    let asset = *project.assets.keys().next().unwrap();
    project.set_asset_transcode(asset, Some(1_150)).unwrap();
    fits_as_estimated(&project, 131_072);
}

/// M6.1703: an SD Blu-ray of a minute with two LPCM soundtracks (WAV) fits from its first build at the rate its estimate says,
/// and the estimate is no less than its image (and no more than 180 kB more): the rate was fitted to the disc as if their
/// transport stream carried one soundtrack of Dolby Digital, at which its estimate said 63.50 MB (M6.1694), and it came out
/// at 63.46 MB.
#[test]
fn an_sd_blu_ray_of_lpcm_its_estimate_says_fits_fits() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = noisy_for(
        &ffmpeg,
        "fit_noise_sd_60.mp4",
        ("720x480", "30000/1001"),
        60,
    );
    let mut project = project(&video, DiscKind::BluRay, (60_000_000, 0));
    project.settings.bd_video = BdVideo::Sd;
    let timeline = *project.timelines.keys().next().unwrap();
    for language in ["en", "ja"] {
        let sound = project.add_asset(&tone(&ffmpeg, 60)).unwrap();
        let track = disccraft_project::AudioTrack {
            language: language.to_owned(),
            ..disccraft_project::AudioTrack::of(sound)
        };
        project.timeline_mut(timeline).unwrap().audio.push(track);
    }
    fits_as_estimated(&project, 180_000);
}

/// M6.1712: a Blu-ray of three clips of 1080i59.94 MPEG-2 that goes on the disc as it is, in groups of three pictures (ten a
/// second), is no larger than its estimate, and no more than 180 kB smaller: the multiplexer sends its tables (a PAT, a PMT
/// and a PCR) in front of each group too, and the estimate counted them as of a group a second (H.264's): the disc came out
/// 129 kB larger than it.
#[test]
fn kept_mpeg2_of_short_groups_is_estimated_with_the_tables_in_front_of_them() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = kept_short_groups(&ffmpeg);
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd1080i59;
    project.settings.bd_codec = disccraft_project::BdCodec::Mpeg2;
    project.settings.capacity = Capacity::Bd25;
    let asset = project.add_asset(&video).unwrap();
    let timeline = project.add_timeline(asset, None).unwrap();
    project.timeline_mut(timeline).unwrap().more_video = vec![asset; 2];
    let dir = TempDir::new("disc-fit-groups").unwrap();
    let (counted, ..) = estimate(&project);
    let (report, _) = built(&project, &dir.join("disc.iso"), &dir.join("cache"));
    // (Nothing is converted.)
    assert!(files_in(&dir.join("cache")).iter().all(|file| {
        !file
            .extension()
            .is_some_and(|extension| extension == "m2v" || extension == "h264")
    }));
    eprintln!("the estimate {counted} of the image {}", report.total_bytes);
    assert!(
        (report.total_bytes..report.total_bytes + 180_000).contains(&counted),
        "the estimate {counted} of {report:?}"
    );
}

/// M6.1712: a DVD of a minute of video converted beside two LPCM soundtracks (WAV) and an empty one (silence in Dolby
/// Digital), which leave the video 6.536 Mbit/s at most: the rate that fits the disc is that peak, which the encoder keeps
/// constant and makes more of. Its image is no larger than its estimate, and no more than 1 MiB smaller. The estimate
/// counted the rate alone: the disc came out 220 to 228 kB larger than it, its video 0.8 % more than the rate.
#[test]
fn a_dvd_whose_video_is_converted_at_its_peak_is_no_larger_than_its_estimate() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = noisy_for(
        &ffmpeg,
        "fit_noise_sd_60.mp4",
        ("720x480", "30000/1001"),
        60,
    );
    let mut project = project(&video, DiscKind::Dvd, (100_000_000, 0));
    let timeline = *project.timelines.keys().next().unwrap();
    for language in ["en", "ja"] {
        let sound = project.add_asset(&tone(&ffmpeg, 60)).unwrap();
        let track = disccraft_project::AudioTrack {
            language: language.to_owned(),
            ..disccraft_project::AudioTrack::of(sound)
        };
        project.timeline_mut(timeline).unwrap().audio.push(track);
    }
    let empty = disccraft_project::AudioTrack {
        language: "fr".to_owned(),
        ..disccraft_project::AudioTrack::empty()
    };
    project.timeline_mut(timeline).unwrap().audio.push(empty);
    // (The peak the sound leaves: 9.8 Mbit/s less two of 1.536 and one of 0.192.)
    assert_eq!(estimate(&project).1, 9_800_000 - 2 * 1_536_000 - 192_000);
    fits_as_estimated(&project, 1 << 20);
}

/// M6.1720: a DVD of 20 seconds of video at a constant rate of its own of 8 Mbit/s, beside two LPCM soundtracks (WAV), which
/// leave the video 6.728 Mbit/s at most: the build converts it at that (`timeline_budget`), and its disc of 28 MB, which it
/// fits, is no larger than its estimate and no more than 1 MiB smaller. The estimate counted the rate of its own: it said
/// the disc does not fit.
#[test]
fn a_dvd_whose_own_rate_is_more_than_its_sound_leaves_is_estimated_at_the_rate_it_is_built_at() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = noisy_for(
        &ffmpeg,
        "fit_noise_sd_20.mp4",
        ("720x480", "30000/1001"),
        20,
    );
    let mut project = project(&video, DiscKind::Dvd, (28_000_000, 0));
    let asset = *project.assets.keys().next().unwrap();
    project.set_asset_transcode(asset, Some(8_000)).unwrap();
    project.assets.get_mut(&asset).unwrap().transcode_mode = TranscodeMode::Cbr;
    let timeline = *project.timelines.keys().next().unwrap();
    for language in ["en", "ja"] {
        let sound = project.add_asset(&tone(&ffmpeg, 20)).unwrap();
        let track = disccraft_project::AudioTrack {
            language: language.to_owned(),
            ..disccraft_project::AudioTrack::of(sound)
        };
        project.timeline_mut(timeline).unwrap().audio.push(track);
    }
    fits_as_estimated(&project, 1 << 20);
}

/// M6.1720: a PAL DVD of four titles of the same 6 seconds of NTSC noise (each picture other than the one before) and a tone,
/// which it converts at a constant rate of its own of 6 Mbit/s, is no larger than its estimate, and no more than 1.5 MiB smaller: the
/// encoder makes 86 to 154 kB more than the rate of such noise however short it is (the most its buffer holds is 229 kB),
/// which the estimate counted as 1.5 % of the rate alone (68 kB a title): the disc came out larger than it.
#[test]
fn short_titles_at_a_constant_rate_are_no_larger_than_their_estimate() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("disc-fit-constant-start").unwrap();
    let video = dir.join("noise.m2v");
    std::fs::write(
        &video,
        crate::checked_at_random::noise(&crate::checked_at_random::Noise::SD),
    )
    .unwrap();
    let mut project = project(&video, DiscKind::Dvd, (100_000_000, 0));
    project.settings.standard = VideoStandard::Pal;
    let asset = *project.assets.keys().next().unwrap();
    project.set_asset_transcode(asset, Some(6_000)).unwrap();
    project.assets.get_mut(&asset).unwrap().transcode_mode = TranscodeMode::Cbr;
    for _ in 0..3 {
        project.add_timeline(asset, None).unwrap();
    }
    // (Each with a soundtrack of PCM as long, which the estimate counts as it takes.)
    let sound = project.add_asset(&tone(&ffmpeg, 6)).unwrap();
    for timeline in project.timelines.values_mut() {
        timeline
            .audio
            .push(disccraft_project::AudioTrack::of(sound));
    }
    fits_as_estimated(&project, 3 << 19);
}

/// M6.1755: an HD Blu-ray (720p59.94) of three titles converted at a constant rate of their own, each with three chapters
/// away from the starts of its groups of pictures (6 seconds of SD noise at 8 Mbit/s and 3 of HD at 25 in MPEG-2, the HD at
/// 15 in H.264), is no larger than its estimate, and no more than 2 MiB smaller. Their chapters added nothing to the
/// MPEG-2 and took 61 kB off the H.264 (the encode keeps to its rate, and the groups encoded again around a chapter are
/// given what a player's buffer leaves them); the estimate counted half a second (of MPEG-2, 0.3) of each at its rate, 6.81
/// MB in all, and the disc came out 7.11 MB smaller than it. Now 0.15 seconds (of MPEG-2, 0.05): 1.53 MB, and the disc is
/// 1.83 MB smaller.
#[test]
fn chapters_of_clips_at_a_constant_rate_are_estimated_as_they_are_built() {
    use crate::checked_at_random::{Noise, noise};
    let dir = TempDir::new("disc-fit-constant-chapters").unwrap();
    let file = |name: &str, clip: &Noise| {
        let path = dir.join(name);
        std::fs::write(&path, noise(clip)).unwrap();
        path
    };
    let (sd, hd) = (file("sd.m2v", &Noise::SD), file("hd.m2v", &Noise::HD));
    let mut project = project(&sd, DiscKind::BluRay, (100_000_000, 0));
    project.settings.standard = VideoStandard::Ntsc;
    let mpeg2 = project.add_asset(&hd).unwrap();
    // (The same file again, as another asset: its own codec.)
    let copy = dir.join("hd-h264.m2v");
    std::fs::copy(&hd, &copy).unwrap();
    let h264 = project.add_asset(&copy).unwrap();
    let sd = *project.assets.keys().next().unwrap();
    for (asset, kbps, codec) in [
        (sd, 8_000, None),
        (mpeg2, 25_000, Some(disccraft_project::BdCodec::Mpeg2)),
        (h264, 15_000, Some(disccraft_project::BdCodec::H264)),
    ] {
        let found = project.assets.get_mut(&asset).unwrap();
        found.bluray_codec = codec;
        found.bluray_transcode = Some(BlurayTranscode {
            kbps,
            max_kbps: kbps,
            preset: String::new(),
            quality: BEST_QUALITY,
            mode: TranscodeMode::Cbr,
        });
    }
    let _ = project.add_timeline(mpeg2, None).unwrap();
    let _ = project.add_timeline(h264, None).unwrap();
    let second = 254_016_000_000_i64;
    let timelines: Vec<_> = project.timelines.keys().copied().collect();
    for (timeline, tenths) in timelines
        .into_iter()
        .zip([[11, 23, 37], [7, 13, 21], [7, 13, 21]])
    {
        for tenth in tenths {
            project
                .add_chapter(timeline, Tick(second * tenth / 10), None)
                .unwrap();
        }
    }
    fits_as_estimated(&project, 1 << 21);
}

/// M6.1758: the title of a clip converted at a constant rate of its own in H.264 (3 seconds of HD noise at 15 Mbit/s, on an
/// HD Blu-ray of 720p59.94, without chapters) is no larger on the disc than its estimate, and no more than 128 KiB smaller.
/// The estimate counted the clip at its rate, and the encoder makes a little more: its stream came out 12 kB larger than
/// the estimate of its title (of natural footage in 720p59.94 at 15 and 30 Mbit/s, 91 and 93 kB of 1,000 pictures, and a
/// disc made the size of its estimate came out 79 kB larger than it). Now it is 17 kB smaller.
#[test]
fn a_clip_at_a_constant_rate_of_its_own_in_h264_is_counted_as_its_encoder_makes_it() {
    use crate::checked_at_random::{Noise, noise};
    let dir = TempDir::new("disc-fit-constant-h264").unwrap();
    let video = dir.join("hd.m2v");
    std::fs::write(&video, noise(&Noise::HD)).unwrap();
    let mut project = project(&video, DiscKind::BluRay, (100_000_000, 0));
    project.settings.standard = VideoStandard::Ntsc;
    let asset = *project.assets.keys().next().unwrap();
    let found = project.assets.get_mut(&asset).unwrap();
    found.bluray_codec = Some(disccraft_project::BdCodec::H264);
    found.bluray_transcode = Some(BlurayTranscode {
        kbps: 15_000,
        max_kbps: 15_000,
        preset: String::new(),
        quality: BEST_QUALITY,
        mode: TranscodeMode::Cbr,
    });
    let estimate = disccraft_dvd::estimate(&project).unwrap();
    let title = estimate.timelines.first().map(|(_, bytes)| *bytes).unwrap();
    let folder = dir.join("disc");
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: folder.clone(),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    };
    build_with_progress(&project, &options, &mut |_, _| {}).unwrap();
    let stream = folder.join("BDMV").join("STREAM").join("00001.m2ts");
    let stream = std::fs::metadata(stream).unwrap().len();
    eprintln!("the title's estimate {title}, its stream {stream}");
    assert!(
        stream <= title && title - stream < 1 << 17,
        "the title's estimate {title}, its stream {stream}"
    );
}

/// M6.1720: a DVD and a Blu-ray Disc in SD of a title of 6 seconds of video that goes on as it is and four timelines with
/// nothing on them, which the build makes a moment of black and silence each (M6.1358), are no larger than their estimates,
/// and no more than 128 KiB smaller. The estimate counted only their navigation files: they came out 172 kB and 125 kB
/// larger than it.
#[test]
fn timelines_with_nothing_on_them_are_estimated_as_they_are_built() {
    let dir = TempDir::new("disc-fit-empty").unwrap();
    let video = dir.join("noise.m2v");
    std::fs::write(
        &video,
        crate::checked_at_random::noise(&crate::checked_at_random::Noise::SD),
    )
    .unwrap();
    for kind in [DiscKind::Dvd, DiscKind::BluRay] {
        let mut project = project(&video, kind, (100_000_000, 0));
        project.settings.bd_video = BdVideo::Sd;
        for _ in 0..4 {
            project.add_empty_timeline(None).unwrap();
        }
        let (counted, ..) = estimate(&project);
        // (M6.1800: an image of each kind of its own, as a build does not replace the other kind's.)
        let image = dir.join(format!("{kind:?}.iso"));
        let (report, _) = built(&project, &image, &dir.join("cache"));
        eprintln!(
            "{kind:?}: the estimate {counted} of the image {}",
            report.total_bytes
        );
        assert!(
            (report.total_bytes..report.total_bytes + (128 << 10)).contains(&counted),
            "{kind:?}: the estimate {counted} of {report:?}"
        );
    }
}

/// M6.1720: an HD Blu-ray of a title of 20 seconds of SD video, made in its own format (MPEG-2: M6.1414), at a constant rate
/// of its own of 15 Mbit/s: the encoder keeps SD MPEG-2 at 9.8 Mbit/s at most, and its disc of 30 MB, which it fits, is no
/// larger than its estimate and no more than 1 MiB smaller. The estimate counted the rate of its own: it said the disc does
/// not fit.
#[test]
fn an_sd_title_on_an_hd_blu_ray_is_estimated_at_the_rate_it_is_built_at() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = noisy_for(
        &ffmpeg,
        "fit_noise_sd_20.mp4",
        ("720x480", "30000/1001"),
        20,
    );
    let mut project = project(&video, DiscKind::BluRay, (30_000_000, 0));
    project.settings.bd_video = BdVideo::Hd1080i59;
    let asset = *project.assets.keys().next().unwrap();
    project.assets.get_mut(&asset).unwrap().bluray_transcode = Some(BlurayTranscode {
        kbps: 15_000,
        max_kbps: 15_000,
        preset: String::new(),
        quality: BEST_QUALITY,
        mode: TranscodeMode::Cbr,
    });
    let timeline = project.timelines.values().next().unwrap();
    assert!(disccraft_dvd::title_bd_video(&project, timeline).is_sd());
    fits_as_estimated(&project, 1 << 20);
}

/// M6.1727: titles of video without sound are no larger than their estimates and little smaller: a DVD of a clip and of
/// four joined, converted at a rate of their own (no more than 128 KiB smaller), and an HD Blu-ray of the four joined, an SD
/// title converted at a constant rate of its own (the random test's seed 47; no more than 1.25 MiB, as each conversion at a
/// constant rate may make 229 kB more, M6.1720). The estimate counted 192 kbit/s of Dolby Digital for the sound they do not
/// have: the DVD came out 209 kB smaller than its estimate (now 63 kB), the Blu-ray 1.72 MB (now 1.00 MB).
#[test]
fn titles_whose_video_has_no_sound_are_estimated_without_it() {
    let dir = TempDir::new("disc-fit-no-sound").unwrap();
    let video = dir.join("noise.m2v");
    std::fs::write(
        &video,
        crate::checked_at_random::noise(&crate::checked_at_random::Noise::SD),
    )
    .unwrap();
    let mut dvd = project(&video, DiscKind::Dvd, (100_000_000, 0));
    let asset = *dvd.assets.keys().next().unwrap();
    dvd.set_asset_transcode(asset, Some(4_000)).unwrap();
    let joined = dvd.add_timeline(asset, None).unwrap();
    dvd.timeline_mut(joined).unwrap().more_video = vec![asset; 3];
    fits_as_estimated(&dvd, 128 << 10);
    let mut blu_ray = project(&video, DiscKind::BluRay, (100_000_000, 0));
    blu_ray.settings.bd_video = BdVideo::Hd1080i59;
    let asset = *blu_ray.assets.keys().next().unwrap();
    blu_ray.assets.get_mut(&asset).unwrap().bluray_transcode = Some(BlurayTranscode {
        kbps: 25_000,
        max_kbps: 25_000,
        preset: String::new(),
        quality: BEST_QUALITY,
        mode: TranscodeMode::Cbr,
    });
    let timeline = blu_ray.timelines.values_mut().next().unwrap();
    timeline.more_video = vec![asset; 3];
    fits_as_estimated(&blu_ray, 5 << 18);
}

/// What a title of a Blu-ray in 1080p of [`titles_at_their_highest_rates_are_estimated_as_they_are_built`] is of.
#[derive(Clone, Copy, Debug)]
enum Held {
    /// 6 s of SD (MPEG-2).
    Sd,
    /// 6 s of SD at a constant rate of its own of 15 Mbit/s (9.8 as SD's MPEG-2 takes it at most), with a chapter (M6.1735:
    /// where [`held_project`] puts chapters in).
    SdOwn,
    /// 3 s of 1080i (MPEG-2) of 720p59.94.
    Interlaced,
}

/// M6.1728: Blu-rays in 1080p (H.264) of 3 s of HD and titles of SD and of 1080i that the build encodes at the highest rates
/// of their formats (in MPEG-2, 9 and 32 Mbit/s) before their shares of the disc's target, are no larger than their
/// estimates and little smaller (1.25 MiB, as the random test's). The estimate counted them at their shares (an SD title at
/// 67 % of the target, 1080i at 2.08 times it), more than they take, and the HD title's rate was lower for it. (M6.1737: and
/// less what the estimate counts of the groups of pictures encoded again around their chapters, of which this noise takes
/// less: 1.23 MB of the 3 s of HD at 19 Mbit/s.)
#[test]
fn titles_at_their_highest_rates_are_estimated_as_they_are_built() {
    let dir = TempDir::new("disc-fit-held").unwrap();
    for (name, capacity, titles) in [
        ("SD", 24_000_000, &[Held::Sd, Held::Sd][..]),
        ("1080i", 23_000_000, &[Held::Interlaced][..]),
        (
            "all",
            36_000_000,
            &[Held::Interlaced, Held::Sd, Held::SdOwn][..],
        ),
    ] {
        let project = held_project(&dir, name, (capacity, true), titles);
        let budget = disccraft_dvd::hd_budget(&project).unwrap().unwrap();
        let chapters: u64 = (project.timelines.keys())
            .map(|id| budget.chapter_bytes(*id))
            .sum();
        fits_as_estimated(&project, (5 << 18) + chapters);
    }
}

/// M6.1728: a Blu-ray in 1080p (H.264) of `capacity` with 3 s of HD of its own (a chapter at 1.5 s, where `chapters`) and a
/// title of each of `titles`, their files in `dir` named after `name`.
fn held_project(
    dir: &Path,
    name: &str,
    (capacity, chapters): (u64, bool),
    titles: &[Held],
) -> Project {
    use crate::checked_at_random::{Noise, noise};
    let file = |name: &str, clip: &Noise| {
        let path = dir.join(name);
        std::fs::write(&path, noise(clip)).unwrap();
        path
    };
    let hd = file("hd.m2v", &Noise::HD);
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd1080p23;
    project.settings.capacity = Capacity::Custom { bytes: capacity };
    let asset = project.add_asset(&hd).unwrap();
    // (Made 1080p: encoded at the disc's target.)
    project.assets.get_mut(&asset).unwrap().bluray_video = Some(BdVideo::Hd1080p23);
    let first = project.add_timeline(asset, None).unwrap();
    if chapters {
        project
            .add_chapter(first, Tick(254_016_000_000 * 3 / 2), None)
            .unwrap();
    }
    for (at, title) in titles.iter().enumerate() {
        let path = match title {
            Held::Sd | Held::SdOwn => file(&format!("{name}-{at}.m2v"), &Noise::SD),
            Held::Interlaced => file(&format!("{name}-{at}.m2v"), &Noise::HD),
        };
        let asset = project.add_asset(&path).unwrap();
        let timeline = project.add_timeline(asset, None).unwrap();
        let found = project.assets.get_mut(&asset).unwrap();
        match title {
            Held::Sd => {}
            Held::SdOwn => {
                found.bluray_transcode = Some(BlurayTranscode {
                    kbps: 15_000,
                    max_kbps: 15_000,
                    preset: String::new(),
                    quality: BEST_QUALITY,
                    mode: TranscodeMode::Cbr,
                });
                if chapters {
                    project
                        .add_chapter(timeline, Tick(254_016_000_000 * 3), None)
                        .unwrap();
                }
            }
            Held::Interlaced => found.bluray_video = Some(BdVideo::Hd1080i59),
        }
    }
    project
}

/// M6.1735: Blu-rays in 1080p (H.264) of 3 s of HD and titles of 1080i and SD on discs so small that the build encodes
/// those at the lowest rates of their formats (in MPEG-2, 8 and 2.5 Mbit/s), more than their shares of the disc's target,
/// are no larger than their estimates, which are within the discs, and little smaller (1.25 MiB, as the random test's): two
/// titles of 1080i (on 9.25 and 9.5 MB: the targets 3 and 4 Mbit/s), one of 1080i beside one of SD and one of SD at a
/// rate of its own (16 and 16.5 MB), one of 1080i beside two of SD at a rate of its own (22 and 22.25 MB) and (M6.1736)
/// three of SD (9 and 9.5 MB): 44 to 316 kB smaller. The estimate counted them at their shares (1080i at 2.08 times the
/// target, an SD title at 67 %), less than they take: the first came out 475 kB larger than its estimate (its target 3.5
/// Mbit/s, now 3). (Without chapters: the groups of pictures the build encodes again around them, which M6.1737 counts, are
/// [`the_groups_encoded_again_around_chapters_are_estimated`]'s.) M6.1745: the larger disc of each pair has a target of 4,
/// 4, 3.5 and 4.5 Mbit/s (3.5 each before), as the build encodes 1080i at its lowest, 8 Mbit/s, of a target of 4 too (its
/// share is 8.33) and SD at 2.5 of 4.5 (its share is 3), which the estimate counted at their shares.
#[test]
fn titles_at_their_lowest_rates_are_estimated_as_they_are_built() {
    let dir = TempDir::new("disc-fit-lowest").unwrap();
    let interlaced = [Held::Interlaced, Held::Interlaced];
    let mixed = [Held::Interlaced, Held::Sd, Held::SdOwn];
    let own = [Held::Interlaced, Held::SdOwn, Held::SdOwn];
    // (M6.1736: whose files, 14.1 MB, a DVD would take as they are.)
    let sd = [Held::Sd, Held::Sd, Held::Sd];
    for (name, capacity, titles, target) in [
        ("1080i", 9_250_000, &interlaced[..], 3_000),
        ("1080i", 9_500_000, &interlaced[..], 4_000),
        ("mixed", 16_000_000, &mixed[..], 3_000),
        ("mixed", 16_500_000, &mixed[..], 4_000),
        ("own", 22_000_000, &own[..], 3_000),
        ("own", 22_250_000, &own[..], 3_500),
        ("SD", 9_000_000, &sd[..], 3_000),
        ("SD", 9_500_000, &sd[..], 4_500),
    ] {
        let project = held_project(&dir, name, (capacity, false), titles);
        let budget = disccraft_dvd::hd_budget(&project).unwrap().unwrap();
        eprintln!("{name} on {capacity}: the target {}", budget.target_kbps);
        fits_as_estimated(&project, 5 << 18);
        assert_eq!(budget.target_kbps, target, "{name} on {capacity}");
    }
}

/// M6.1737: Blu-rays in 1080p of 10 seconds of 1080p (H.264; a little noise over a moving picture) with three chapters
/// within the encoder's groups of pictures (at 1.5, 4.5 and 7.5 seconds), which the build encodes again around them, are no
/// larger than their estimates, which are within the discs: on 6.4 MB at 3 Mbit/s, the lowest (493 kB smaller), and on 9.8
/// and 10.3 MB at 5 and 5.5 Mbit/s, where the title and its chapters at 6, the target without them, would not fit (858 and
/// 952 kB smaller: this video takes 0.13 seconds of its rate a chapter, natural footage up to 0.5). The estimate counted
/// nothing for them: the images came out 97 kB (at 3 Mbit/s) and 128 kB (at 6) larger than their estimates, the one of 9.8
/// MB 22 kB larger than its disc.
#[test]
fn the_groups_encoded_again_around_chapters_are_estimated() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = noisy_as(
        &ffmpeg,
        "fit_light_1080p.mp4",
        ("1920x1080", "24000/1001"),
        (10, 8),
    );
    let discs = [
        (6_400_000, 3_000, 3_000),
        (9_800_000, 5_000, 6_000),
        (10_300_000, 5_500, 6_000),
    ];
    for (capacity, target, before) in discs {
        let mut project = project(&video, DiscKind::BluRay, (capacity, 0));
        project.settings.bd_video = BdVideo::Hd1080p23;
        let timeline = *project.timelines.keys().next().unwrap();
        let without = disccraft_dvd::hd_budget(&project).unwrap().unwrap();
        // (Frames 36, 108 and 180 of 24000/1001 a second; the encoder's groups are of 24 pictures.)
        for frame in [36, 108, 180] {
            project
                .add_chapter(timeline, Tick(10_594_584_000 * frame), None)
                .unwrap();
        }
        let budget = disccraft_dvd::hd_budget(&project).unwrap().unwrap();
        eprintln!(
            "on {capacity}: the target {} (without the chapters {})",
            budget.target_kbps, without.target_kbps
        );
        assert_eq!(
            (budget.target_kbps, without.target_kbps),
            (target, before),
            "{capacity}"
        );
        fits_as_estimated(&project, 5 << 18);
    }
}

/// M6.1736: Blu-rays in 1080p (H.264) of 3 s of HD beside two titles of SD that a DVD takes as they are, one of 1080i and
/// one of SD at a rate of its own, on discs of 18.25 and 18.5 MB (the targets 3 and 3.5 Mbit/s), are converted by Transcode
/// Now and built into them as their estimates say. The build (and Transcode Now) worked out an SD Blu-ray's budget too,
/// though it took nothing of it, which counted the two files of SD as they are and the third at its own rate, and stopped
/// them: as what goes on the disc as it is is larger than it (on 18.25 MB), and as the titles it would convert are too long
/// for what that leaves (on 18.5 MB, at 1 Mbit/s at least).
#[test]
fn an_hd_blu_ray_is_not_stopped_by_the_budget_of_an_sd_one() {
    let dir = TempDir::new("disc-fit-sd-files").unwrap();
    let titles = [Held::Sd, Held::Sd, Held::Interlaced, Held::SdOwn];
    for (capacity, target) in [(18_250_000, 3_000), (18_500_000, 3_500)] {
        let project = held_project(&dir, "files", (capacity, false), &titles);
        let budget = disccraft_dvd::hd_budget(&project).unwrap().unwrap();
        assert_eq!(budget.target_kbps, target, "{capacity}");
        let options = BuildOptions {
            output: OutputKind::Iso,
            path: dir.join(format!("now-{capacity}.iso")),
            cache: Some(dir.join(format!("now-{capacity}"))),
            audio_language: None,
            project_cache: None,
        };
        disccraft_build::transcode_now(&project, &options, None, &mut |_, _| {})
            .unwrap_or_else(|error| panic!("Transcode Now on {capacity}: {error}"));
        fits_as_estimated(&project, 5 << 18);
    }
}

/// M6.1732: titles of DTS of 1,411.2 kbit/s (ffmpeg's frames of 1,884 bytes), which goes on the disc as it is, are no larger
/// than their estimate: of a video that goes on as it is with two tracks of it (a DTS file and a Matroska file) on a DVD, an
/// SD Blu-ray and an HD Blu-ray (no more than 128 KiB smaller, and the check tells the same), and of a video converted to
/// fill a DVD beside it, which fits as its estimate says. A DVD's pack holds one of those frames and 132 bytes left empty,
/// a Blu-ray's transport stream 11 packets of each: the estimate counted them as they are (on a Blu-ray as LPCM), and the
/// images came out larger than it, by 213 kB on the DVD (now 38 kB smaller), 86 and 87 kB on the Blu-rays (33 and 32 kB
/// smaller), and the DVD that is filled 150 kB larger than its 14 MB (now 86 kB smaller than its estimate).
#[test]
fn dts_whose_frames_leave_room_is_estimated_as_it_is_built() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("disc-fit-dts").unwrap();
    let sounds = [dts_tone(&ffmpeg, 10, "dts"), dts_tone(&ffmpeg, 10, "mka")];
    let sd = kept_dvd_video(&ffmpeg);
    let hd = kept_film_without_sound(&ffmpeg);
    let mut found = Vec::new();
    for (kind, bd_video, video) in [
        (DiscKind::Dvd, BdVideo::Sd, &sd),
        (DiscKind::BluRay, BdVideo::Sd, &sd),
        (DiscKind::BluRay, BdVideo::Hd720p23, &hd),
    ] {
        let mut project = project(video, kind, (1_000_000_000, 0));
        project.settings.bd_video = bd_video;
        let timeline = *project.timelines.keys().next().unwrap();
        for sound in &sounds {
            let sound = project.add_asset(sound).unwrap();
            let timeline = project.timeline_mut(timeline).unwrap();
            timeline.audio.push(AudioTrack::of(sound));
        }
        let (counted, ..) = estimate(&project);
        let told = disccraft_check::usage(&project).unwrap().estimated_bytes;
        // (M6.1800: an image of each kind of its own.)
        let image = dir.join(format!("{kind:?}.iso"));
        let (report, _) = built(&project, &image, &dir.join("cache"));
        found.push((kind, bd_video, told, counted, report.total_bytes));
    }
    eprintln!("(disc, video, told, estimate, image): {found:?}");
    assert!(
        (found.iter()).all(|&(_, _, told, counted, image)| told == counted
            && (image..image + (128 << 10)).contains(&counted)),
        "(disc, video, told, estimate, image): {found:?}"
    );
    let video = noisy_for(
        &ffmpeg,
        "fit_noise_sd_20.mp4",
        ("720x480", "30000/1001"),
        20,
    );
    let mut dvd = project(&video, DiscKind::Dvd, (14_000_000, 0));
    let sound = dvd.add_asset(&dts_tone(&ffmpeg, 20, "dts")).unwrap();
    let timeline = dvd.timelines.values_mut().next().unwrap();
    timeline.audio = vec![AudioTrack::of(sound)];
    fits_as_estimated(&dvd, 1 << 20);
}

/// M6.1700: a Blu-ray of ten clips of 239 pictures of 720p 23.976 (9.97 s each) whose H.264 goes on the disc as it is is no
/// larger than its estimate, and no more than 180 kB smaller: each clip is 299 frames of the timeline's 29.97, which are
/// 239.2 pictures, and the build encodes a picture after the third and the eighth for the next to start where the timeline
/// has it. The estimate counted the clips' own pictures alone: the disc came out larger than it.
#[test]
fn kept_clips_a_picture_short_of_their_place_are_estimated_with_the_pictures_put_after_them() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = kept_film(&ffmpeg);
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd720p23;
    project.settings.capacity = Capacity::Bd25;
    let asset = project.add_asset(&video).unwrap();
    let timeline = project.add_timeline(asset, None).unwrap();
    project.timeline_mut(timeline).unwrap().more_video = vec![asset; 9];
    let dir = TempDir::new("disc-fit-joins").unwrap();
    let (counted, ..) = estimate(&project);
    let (report, _) = built(&project, &dir.join("disc.iso"), &dir.join("cache"));
    // (Nothing of the clips is converted: what is encoded is the pictures after them.)
    let encoded: u64 = files_in(&dir.join("cache"))
        .iter()
        .filter(|file| {
            file.extension()
                .is_some_and(|extension| extension == "h264")
        })
        .map(|file| std::fs::metadata(file).unwrap().len())
        .sum();
    eprintln!(
        "the estimate {counted} of the image {}, {encoded} bytes encoded",
        report.total_bytes
    );
    assert!(encoded > 0 && encoded < 2_000_000, "{encoded}");
    assert!(
        (report.total_bytes..report.total_bytes + 180_000).contains(&counted),
        "the estimate {counted} of {report:?}"
    );
}

/// M6.1712: a Blu-ray of ten clips of the same H.264 that may go on the disc as it is, five trimmed to end on frame 100 (the
/// 80th picture of 23.976, inside a group of pictures: the build cannot cut it there, and converts the clip) and five on
/// frame 115 (the 92nd, a key picture: they go on as they are), is no larger than its estimate, and no more than 2 % smaller.
/// The estimate counted all ten as their share of the file's bytes: the converted ones at that, at a rate not raised for
/// them, and the others as less than they take, as the file's first pictures take more of it than the rest (it said 42.57
/// MB of a disc of 55.66).
#[test]
fn kept_clips_the_build_cannot_cut_where_they_are_trimmed_are_estimated_as_converted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = kept_film(&ffmpeg);
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd720p23;
    project.settings.capacity = Capacity::Bd25;
    let asset = project.add_asset(&video).unwrap();
    let timeline = project.add_timeline(asset, None).unwrap();
    let timeline = project.timeline_mut(timeline).unwrap();
    timeline.more_video = vec![asset; 9];
    timeline.video_trims = (0..10)
        .map(|clip| disccraft_project::ClipTrim {
            start: 0,
            end: Some(if clip % 2 == 0 { 100 } else { 115 }),
        })
        .collect();
    let dir = TempDir::new("disc-fit-cut-out").unwrap();
    let (counted, ..) = estimate(&project);
    let (report, _) = built(&project, &dir.join("disc.iso"), &dir.join("cache"));
    // (The clips of 100 frames are converted, once for the five: 3.3 s at the raised rate, 25 Mbit/s.)
    let encoded: u64 = files_in(&dir.join("cache"))
        .iter()
        .filter(|file| {
            file.extension()
                .is_some_and(|extension| extension == "h264")
        })
        .map(|file| std::fs::metadata(file).unwrap().len())
        .sum();
    eprintln!(
        "the estimate {counted} of the image {}, {encoded} bytes encoded",
        report.total_bytes
    );
    assert!(encoded > 5_000_000, "{encoded}");
    let most = report.total_bytes + report.total_bytes / 50;
    assert!(
        (report.total_bytes..most).contains(&counted),
        "the estimate {counted} of {report:?}"
    );
}

/// The files in `dir` and the folders in it.
fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_in(&path));
        } else {
            found.push(path);
        }
    }
    found
}

/// 239 pictures of 720p 23.976 noise (9.97 s) coded as a Blu-ray's H.264 (8 Mbit/s), with a tone, in a transport stream:
/// it goes on a Blu-ray as it is.
fn kept_film(ffmpeg: &Path) -> PathBuf {
    let fixtures = fixtures();
    let video = fixtures.join("fit_film_720p23_239.ts");
    if video.is_file() {
        return video;
    }
    std::fs::create_dir_all(&fixtures).unwrap();
    let part = disccraft_test_support::temp_path(&video);
    let ok = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=1280x720:rate=24000/1001,noise=alls=25:allf=t")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-frames:v", "239", "-map", "0:v", "-map", "1:a"])
        .args(["-c:v", "libx264", "-b:v", "8M", "-pix_fmt", "yuv420p"])
        .arg("-x264-params")
        .arg(
            "bluray-compat=1:keyint=24:min-keyint=1:bframes=3:b-pyramid=strict:vbv-maxrate=35000:vbv-bufsize=30000:\
             nal-hrd=vbr:level=4.1:aud=1:open-gop=0:slices=4:ref=4",
        )
        .args(["-c:a", "ac3", "-b:a", "192k", "-f", "mpegts"])
        .arg(&part)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg could not create the fixture");
    disccraft_test_support::into_place(&part, &video).unwrap();
    video
}

/// M6.1712: 20 seconds of 1080i59.94 MPEG-2 in groups of three pictures (ten a second), with Dolby Digital, which a Blu-ray
/// takes as it is.
fn kept_short_groups(ffmpeg: &Path) -> PathBuf {
    let fixtures = fixtures();
    let video = fixtures.join("fit_mpeg2_1080i_groups3.ts");
    if video.is_file() {
        return video;
    }
    std::fs::create_dir_all(&fixtures).unwrap();
    let part = disccraft_test_support::temp_path(&video);
    let ok = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=1920x1080:rate=30000/1001,setfield=tff")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-t", "20", "-map", "0:v", "-map", "1:a"])
        .args(["-c:v", "mpeg2video", "-b:v", "12M", "-maxrate", "20M"])
        .args(["-bufsize", "9781248", "-g", "3", "-bf", "0"])
        .args(["-flags", "+ilme+ildct", "-pix_fmt", "yuv420p"])
        .args(["-c:a", "ac3", "-b:a", "192k", "-f", "mpegts"])
        .arg(&part)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg could not create the fixture");
    disccraft_test_support::into_place(&part, &video).unwrap();
    video
}

/// A tone of `seconds`, 48 kHz stereo, in a WAV file.
fn tone(ffmpeg: &Path, seconds: u32) -> PathBuf {
    let fixtures = fixtures();
    let sound = fixtures.join(format!("fit_tone_{seconds}.wav"));
    if sound.is_file() {
        return sound;
    }
    std::fs::create_dir_all(&fixtures).unwrap();
    let part = disccraft_test_support::temp_path(&sound);
    let ok = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("sine=frequency=660:sample_rate=48000")
        .args(["-ac", "2", "-t", &seconds.to_string(), "-f", "wav"])
        .arg(&part)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg could not create the fixture");
    disccraft_test_support::into_place(&part, &sound).unwrap();
    sound
}

/// M6.1732: `seconds` of a tone in 5.1 DTS of 1,411.2 kbit/s (frames of 1,884 bytes) in a file of `extension`: `dts` or
/// `mka` (Matroska).
fn dts_tone(ffmpeg: &Path, seconds: u32, extension: &str) -> PathBuf {
    let fixtures = fixtures();
    let sound = fixtures.join(format!("fit_dts1411_{seconds}.{extension}"));
    if sound.is_file() {
        return sound;
    }
    std::fs::create_dir_all(&fixtures).unwrap();
    let part = disccraft_test_support::temp_path(&sound);
    let ok = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!(
            "sine=frequency=440:sample_rate=48000:duration={seconds},aformat=channel_layouts=5.1"
        ))
        .args(["-c:a", "dca", "-strict", "-2", "-b:a", "1411200"])
        .arg(&part)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg could not create the fixture");
    disccraft_test_support::into_place(&part, &sound).unwrap();
    sound
}

/// M6.1732: ten seconds of 720×480 29.97 MPEG-2 without sound in a DVD's program stream: a DVD and an SD Blu-ray take it as
/// it is.
fn kept_dvd_video(ffmpeg: &Path) -> PathBuf {
    let fixtures = fixtures();
    let video = fixtures.join("fit_dvd_video_10.mpg");
    if video.is_file() {
        return video;
    }
    std::fs::create_dir_all(&fixtures).unwrap();
    let part = disccraft_test_support::temp_path(&video);
    let ok = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=720x480:rate=30000/1001")
        .args(["-t", "10", "-c:v", "mpeg2video", "-b:v", "4M"])
        .args([
            "-maxrate", "6M", "-bufsize", "1835k", "-g", "15", "-bf", "2",
        ])
        .args(["-aspect", "4:3", "-pix_fmt", "yuv420p", "-an", "-f", "dvd"])
        .arg(&part)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg could not create the fixture");
    disccraft_test_support::into_place(&part, &video).unwrap();
    video
}

/// M6.1732: ten seconds of 720p 23.976 coded as a Blu-ray's H.264 (8 Mbit/s) without sound, in a transport stream: it goes
/// on a Blu-ray as it is.
fn kept_film_without_sound(ffmpeg: &Path) -> PathBuf {
    let fixtures = fixtures();
    let video = fixtures.join("fit_film_720p23_10_silent.ts");
    if video.is_file() {
        return video;
    }
    std::fs::create_dir_all(&fixtures).unwrap();
    let part = disccraft_test_support::temp_path(&video);
    let ok = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=1280x720:rate=24000/1001")
        .args(["-t", "10", "-an", "-c:v", "libx264", "-b:v", "8M"])
        .args(["-pix_fmt", "yuv420p", "-x264-params"])
        .arg(
            "bluray-compat=1:keyint=24:min-keyint=1:bframes=3:b-pyramid=strict:vbv-maxrate=35000:vbv-bufsize=30000:\
             nal-hrd=vbr:level=4.1:aud=1:open-gop=0:slices=4:ref=4",
        )
        .args(["-f", "mpegts"])
        .arg(&part)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg could not create the fixture");
    disccraft_test_support::into_place(&part, &video).unwrap();
    video
}

/// That `project`, whose estimate says it fits its disc, fits from its first build at the rate its estimate says, with
/// nothing to take off, and that the estimate is no less than its image and no more than `most_more` bytes more.
fn fits_as_estimated(project: &Project, most_more: u64) {
    let capacity = project.settings.capacity.bytes();
    let dir = TempDir::new("disc-fit-counted").unwrap();
    let (counted, rate, taken_off) = estimate(project);
    assert!(
        counted <= capacity && taken_off == 0,
        "{counted} {taken_off}"
    );
    let (first, converted) = built(project, &dir.join("disc.iso"), &dir.join("cache"));
    assert!(converted, "the video is converted");
    assert!(!too_large(&first) && first.over_bytes == 0, "{first:?}");
    assert!(
        first.fit.is_none() && first.total_bytes <= capacity,
        "{first:?}"
    );
    eprintln!(
        "the estimate {counted} at {rate} bit/s of the image {}",
        first.total_bytes
    );
    assert!(
        (first.total_bytes..first.total_bytes + most_more).contains(&counted),
        "the estimate {counted} at {rate} bit/s of {first:?}"
    );
}

/// M6.1650: a Blu-ray in HD and a DVD whose titles go on in black after their video (50 seconds kept after the clip), which
/// the estimate the plan is worked out of counts as the build makes it.
#[test]
fn a_disc_with_black_that_does_not_fit_is_built_again_to_fit() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = noisy(&ffmpeg, "fit_noise_hd.mp4", ("1280x720", "60000/1001"));
    let _ = built_again_to_fit(&video, DiscKind::BluRay, (12_000_000, 1500));
    let video = noisy(&ffmpeg, "fit_noise_sd.mp4", ("720x480", "30000/1001"));
    let _ = built_again_to_fit(&video, DiscKind::Dvd, (9_000_000, 1500));
}

/// M6.1658: an SD Blu-ray whose one title is made in HD (its clip shown in 720p: M6.1321) had no plan: the SD titles'
/// estimate converts nothing (`Estimate::transcode_seconds` 0), and the HD titles' rate, which the budget of the SD titles
/// shares the disc with, was not looked at. It has one now, and says the HD titles' rates (of a 20 MB disc of a clip of 10
/// seconds, which came out 0.76 MB larger, 14.5 Mbit/s and 13.5).
#[test]
fn an_sd_blu_ray_of_an_hd_title_that_does_not_fit_is_built_again_to_fit() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = noisy(&ffmpeg, "fit_noise_hd.mp4", ("1280x720", "60000/1001"));
    // (M6.1694: its file system and navigation files counted for nothing, as `built_again_to_fit` has them.)
    let _uncounted = disccraft_dvd::UncountedFileSystem::for_tests();
    let dir = TempDir::new("disc-fit-hd-on-sd").unwrap();
    let mut project = project(&video, DiscKind::BluRay, (20_000_000, 0));
    project.settings.bd_video = BdVideo::Sd;
    for asset in project.assets.values_mut() {
        asset.bluray_video = Some(BdVideo::Hd720p59);
    }
    let timeline = project.timelines.values().next().unwrap();
    assert!(disccraft_dvd::hd_on_sd(&project, timeline));
    let rate = |project: &Project| {
        let budget = disccraft_dvd::hd_budget(project).unwrap().unwrap();
        budget.target_kbps * 1000
    };
    let usual = rate(&project);
    assert_eq!(estimate(&project).2, 0);
    let (iso, cache) = (dir.join("disc.iso"), dir.join("cache"));
    let (first, converted) = built(&project, &iso, &cache);
    assert!(converted && too_large(&first), "{first:?}");
    assert!(first.over_bytes > 0, "{first:?}");
    let fit = first.fit.clone().expect("lower rates that fit");
    assert!(fit.taken_off > first.over_bytes, "{fit:?}");
    assert_eq!(fit.bitrate_before, usual, "{fit:?}");
    assert!(fit.bitrate_after < fit.bitrate_before, "{fit:?}");

    fit.remember();
    assert_eq!(rate(&project), fit.bitrate_after);
    assert_eq!(estimate(&project).2, fit.taken_off);
    let (fitted, converted) = built(&project, &iso, &cache);
    assert!(converted, "the video is converted at the lower rate");
    assert!(!too_large(&fitted) && fitted.over_bytes == 0, "{fitted:?}");
    assert!(
        fitted.total_bytes <= 20_000_000 && fitted.fit.is_none(),
        "{fitted:?}"
    );
    let (again, converted) = built(&project, &iso, &cache);
    assert!(!converted, "converted again");
    assert_eq!(again.total_bytes, fitted.total_bytes);
    assert!(disccraft_dvd::forget_fit(&project));
    assert_eq!(rate(&project), usual);
}

/// M6.1745: a chapter in the middle of each title of `project` beside its HD ([`held_project`]) that has none.
fn chapters_in_the_others(project: &mut Project) {
    let second = 254_016_000_000;
    let others: Vec<_> = (project.timelines.values())
        .filter(|timeline| timeline.chapters.len() < 2)
        .filter_map(|timeline| {
            let asset = project.assets.get(&timeline.video)?;
            let at = match asset.bluray_video {
                Some(BdVideo::Hd1080p23) => return None,
                Some(BdVideo::Hd1080i59) => second * 3 / 2,
                _ => second * 3,
            };
            Some((timeline.id, at))
        })
        .collect();
    for (timeline, at) in others {
        project.add_chapter(timeline, Tick(at), None).unwrap();
    }
}

/// M6.1745: Blu-rays in 1080p (H.264) of 3 s of HD beside titles of SD (two and four, 6 s each) and of 1080i (3 s), of
/// noise, with a chapter in each title (the build encodes the groups of pictures around it again), on discs where the build
/// encodes those titles at rates rounded down to a step below their shares of the target (SD in MPEG-2: to a step of
/// MPEG-2, then of its 32 % of that; 1080i to a step), are no larger than their estimates, which are within the discs (by 0.6
/// to 3.2 kB, but 56 and 70 kB on 9 and 9.75 MB), and little smaller (1.25 MiB, as the random test's, and what the estimate
/// counts of the chapters, of which this noise takes less): 40 kB to 2.42 MB smaller. The estimate counted those titles at
/// their shares (an SD title at 67 % of the target, 1080i at 2.08 times), more than they take, which the disc's own titles
/// went without: their targets were 4.5 Mbit/s (now 5) and 13.5 (14) of two titles of SD on 9 and 23 MB, 6 (6.5) of four on
/// 18.25 MB, 11 (11.5) of 1080i on 17 MB, and 4 (4.5) and 13 (13.5) of 1080i and SD on 9.75 and 27 MB.
#[test]
fn titles_at_the_steps_of_their_rates_are_estimated_as_they_are_built() {
    let dir = TempDir::new("disc-fit-steps").unwrap();
    let sd = [Held::Sd; 4];
    let mixed = [Held::Interlaced, Held::Sd];
    for (name, capacity, titles, target) in [
        ("SD", 9_000_000, &sd[..2], 5_000),
        ("SD", 23_000_000, &sd[..2], 14_000),
        ("four of SD", 18_250_000, &sd[..], 6_500),
        ("1080i", 17_000_000, &mixed[..1], 11_500),
        ("1080i and SD", 9_750_000, &mixed[..], 4_500),
        ("1080i and SD", 27_000_000, &mixed[..], 13_500),
    ] {
        let mut project = held_project(&dir, name, (capacity, true), titles);
        chapters_in_the_others(&mut project);
        let budget = disccraft_dvd::hd_budget(&project).unwrap().unwrap();
        eprintln!("{name} on {capacity}: the target {}", budget.target_kbps);
        assert_eq!(budget.target_kbps, target, "{name} on {capacity}");
        let chapters: u64 = (project.timelines.keys())
            .map(|id| budget.chapter_bytes(*id))
            .sum();
        fits_as_estimated(&project, (5 << 18) + chapters);
    }
}

/// M6.1745: a Blu-ray in 1080p (H.264) of 3 s of HD and two titles of SD of 6 s, which comes out larger than its estimate
/// (by what its file system takes, which it counts as nothing: [`disccraft_dvd::UncountedFileSystem`]), is offered Build
/// Again to Fit only where it fits at a lower rate, and then fits once it is built again: of 7 MB at a target of 5 Mbit/s,
/// built again at 3.5. The plan counted the SD titles at their shares of the target (67 %), and they are encoded at 2.5
/// Mbit/s of any target below 5, so that the disc did not come out as much smaller as the plan said: of 7 MB it was
/// offered 4 Mbit/s of 4.5 and came out 166 kB too large again, and 3.5 next; of 6.75 MB, which does not fit at any rate,
/// it was offered 3.5 Mbit/s of 4, and came out 219 kB too large.
#[test]
fn a_blu_ray_of_titles_at_the_steps_of_their_rates_is_built_again_to_fit_as_planned() {
    let _uncounted = disccraft_dvd::UncountedFileSystem::for_tests();
    let dir = TempDir::new("disc-fit-steps-again").unwrap();
    let sd = [Held::Sd, Held::Sd];
    let options = |dir: &Path| BuildOptions {
        output: OutputKind::Iso,
        path: dir.join("disc.iso"),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    };
    let small = held_project(&dir, "small", (6_750_000, false), &sd);
    let report = build_with_progress(&small, &options(&dir.join("small")), &mut |_, _| {}).unwrap();
    assert!(report.over_bytes > 0, "{report:?}");
    assert!(report.fit.is_none(), "no lower rate fits: {report:?}");

    let project = held_project(&dir, "fits", (7_000_000, false), &sd);
    assert_eq!(estimate(&project).1, 5_000_000);
    let first = build_with_progress(&project, &options(&dir.join("fits")), &mut |_, _| {}).unwrap();
    assert!(first.over_bytes > 0, "{first:?}");
    let fit = first.fit.clone().expect("lower rates that fit");
    assert_eq!(
        (fit.bitrate_before, fit.bitrate_after),
        (5_000_000, 3_500_000),
        "{fit:?}"
    );
    fit.remember();
    let again = build_with_progress(&project, &options(&dir.join("fits")), &mut |_, _| {}).unwrap();
    assert!(
        again.over_bytes == 0 && again.total_bytes <= 7_000_000 && again.fit.is_none(),
        "{again:?}"
    );
    assert!(disccraft_dvd::forget_fit(&project));
}

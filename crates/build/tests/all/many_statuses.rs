//! M6.1717: the transcode status of many videos that a Blu-ray's build encodes itself works out the disc's HD bit rates a
//! few times, not once for each video (each time it looks at every file of the project: 2,000 videos, each in a title of
//! its own, took 88 s once in a test build).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{
    BuildOptions, OutputKind, TranscodeStatus, cache_dir, revert_to_original_of, transcode_now,
    transcode_states,
};
use disccraft_project::{
    AssetId, BdVideo, BlurayTranscode, Capacity, DiscKind, LocatedTranscode, Project,
};
use disccraft_test_support::TempDir;

#[test]
fn the_status_of_many_encoded_videos_works_out_the_rates_a_few_times() {
    let dir = TempDir::new("many-statuses").unwrap();
    let first = dir.join("v0.m2v");
    disccraft_test_support::made::video(&first).unwrap();
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    // (An HD Blu-ray's build encodes a video into its titles itself, here one with a Blu-ray preset of its own.)
    let told = |videos: usize| {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        project.settings.capacity = Capacity::Bd25;
        project.settings.bd_video = BdVideo::Hd720p23;
        for at in 0..videos {
            let path = dir.join(format!("v{at}.m2v"));
            if !path.is_file() {
                std::fs::copy(&first, &path).unwrap();
            }
            let asset = project.add_asset(&path).unwrap();
            project.assets.get_mut(&asset).unwrap().bluray_transcode = Some(BlurayTranscode {
                kbps: 8_000,
                max_kbps: 12_000,
                preset: String::new(),
                quality: disccraft_project::BEST_QUALITY,
                mode: disccraft_project::TranscodeMode::Vbr,
            });
            let _ = project.add_timeline(asset, Some(format!("T{at}"))).unwrap();
        }
        let before = disccraft_dvd::hd_budgets();
        let states = transcode_states(&project, Some(&cache));
        let worked_out = disccraft_dvd::hd_budgets() - before;
        let unmade = states.status.values();
        let unmade = unmade.filter(|status| **status == TranscodeStatus::Untranscoded);
        (worked_out, unmade.count())
    };
    let (few, few_unmade) = told(3);
    let (many, many_unmade) = told(12);
    assert_eq!((few_unmade, many_unmade), (3, 12));
    assert!(
        many <= few,
        "the rates worked out {few} times for 3 videos, {many} for 12"
    );
}

/// M6.1722: Revert to Original of many videos that a Blu-ray's build encodes itself, at once (Encore's of the assets
/// chosen), works out the disc's HD bit rates a few times, not once for each video (3 seconds a video of an HD Blu-ray of
/// 1,000 in a test build), and takes out what it made of each.
#[test]
fn reverting_many_encoded_videos_at_once_works_out_the_rates_a_few_times() {
    let dir = TempDir::new("many-reverts").unwrap();
    let first = dir.join("v0.m2v");
    disccraft_test_support::made::video(&first).unwrap();
    let options = |name: &str| BuildOptions {
        output: OutputKind::Folder,
        path: dir.join(name),
        cache: None,
        audio_language: None,
        project_cache: None,
    };
    let reverted = |videos: usize| {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        project.settings.capacity = Capacity::Bd25;
        project.settings.bd_video = BdVideo::Hd720p23;
        for at in 0..videos {
            let path = dir.join(format!("v{at}.m2v"));
            if !path.is_file() {
                std::fs::copy(&first, &path).unwrap();
            }
            let asset = project.add_asset(&path).unwrap();
            // (Encoded by the build itself: a Blu-ray preset of its own.)
            project.assets.get_mut(&asset).unwrap().bluray_transcode = Some(BlurayTranscode {
                kbps: 8_000,
                max_kbps: 12_000,
                preset: String::new(),
                quality: disccraft_project::BEST_QUALITY,
                mode: disccraft_project::TranscodeMode::Vbr,
            });
            let _ = project.add_timeline(asset, Some(format!("T{at}"))).unwrap();
        }
        let options = options(&format!("disc-{videos}"));
        transcode_now(&project, &options, None, &mut |_, _| {}).unwrap();
        let assets: Vec<_> = project.assets.keys().copied().collect();
        let before = disccraft_dvd::hd_budgets();
        let removed = revert_to_original_of(&project, &options, &assets).unwrap();
        let worked_out = disccraft_dvd::hd_budgets() - before;
        let status = transcode_states(&project, Some(&cache_dir(&options))).status;
        let unmade = status.values();
        let unmade = unmade.filter(|status| **status == TranscodeStatus::Untranscoded);
        (worked_out, removed, unmade.count())
    };
    let (few, few_removed, few_unmade) = reverted(2);
    let (many, many_removed, many_unmade) = reverted(6);
    assert_eq!(
        (few_unmade, many_unmade, many_removed),
        (2, 6, few_removed * 3),
        "{few_removed} files taken out of 2 videos"
    );
    assert!(
        many <= few,
        "the rates worked out {few} times for 2 videos, {many} for 6"
    );
}

/// M6.1731: Revert to Original of several assets, one of which is not there (`build.revert`'s `"assets"`), takes nothing out
/// and says so: what a Blu-ray's build had encoded of the others went first (its HD video), and of a DVD's video whose
/// transcode is located, what was made of its own file, and then the command said that it failed. (One asset at a time took
/// nothing out before it failed.)
#[test]
fn reverting_assets_one_of_which_is_not_there_takes_nothing_out() {
    let dir = TempDir::new("revert-missing").unwrap();
    let video = dir.join("v.m2v");
    disccraft_test_support::made::video(&video).unwrap();
    let files_in = |folder: &std::path::Path| {
        std::fs::read_dir(folder).map_or(0, |entries| entries.filter_map(Result::ok).count())
    };
    let options = |name: &str| BuildOptions {
        output: OutputKind::Folder,
        path: dir.join(name),
        cache: None,
        audio_language: None,
        project_cache: None,
    };
    let missing = AssetId(9_999);
    // An HD Blu-ray whose build encodes the video itself.
    let mut blu_ray = Project::default();
    blu_ray.settings.kind = DiscKind::BluRay;
    blu_ray.settings.capacity = Capacity::Bd25;
    blu_ray.settings.bd_video = BdVideo::Hd720p23;
    let encoded = blu_ray.add_asset(&video).unwrap();
    blu_ray.assets.get_mut(&encoded).unwrap().bluray_transcode = Some(BlurayTranscode {
        kbps: 8_000,
        max_kbps: 12_000,
        preset: String::new(),
        quality: disccraft_project::BEST_QUALITY,
        mode: disccraft_project::TranscodeMode::Vbr,
    });
    let _ = blu_ray.add_timeline(encoded, None).unwrap();
    let hd = options("blu-ray");
    transcode_now(&blu_ray, &hd, None, &mut |_, _| {}).unwrap();
    let hd_cache = cache_dir(&hd);
    let status = |project: &Project, options: &BuildOptions, asset| {
        transcode_states(project, Some(&cache_dir(options))).status[&asset]
    };
    let made = files_in(&hd_cache);
    let refused = revert_to_original_of(&blu_ray, &hd, &[encoded, missing]);
    let bd_refused =
        disccraft_bd::revert_transcodes_of(&blu_ray, &hd_cache, &[encoded, missing]).is_err();
    let hd_kept = (status(&blu_ray, &hd, encoded), files_in(&hd_cache));
    // A DVD's video converted at a rate of its own, its transcode then located.
    let mut dvd = Project::default();
    let located = dvd.add_asset(&video).unwrap();
    dvd.set_asset_transcode(located, Some(4_000)).unwrap();
    let _ = dvd.add_timeline(located, None).unwrap();
    let sd = options("dvd");
    transcode_now(&dvd, &sd, None, &mut |_, _| {}).unwrap();
    let sd_cache = cache_dir(&sd);
    let converted = files_in(&sd_cache);
    dvd.assets.get_mut(&located).unwrap().located_dvd = Some(LocatedTranscode {
        video: video.to_string_lossy().into_owned(),
        audio: None,
    });
    let dvd_refused = revert_to_original_of(&dvd, &sd, &[located, missing]);
    let sd_kept = files_in(&sd_cache);
    assert_eq!(
        (
            refused.map_err(|error| error.contains("does not exist")),
            bd_refused,
            hd_kept,
            dvd_refused.map_err(|error| error.contains("does not exist")),
            sd_kept,
        ),
        (
            Err(true),
            true,
            (TranscodeStatus::Transcoded, made),
            Err(true),
            converted
        )
    );
    // (Of those that are there, as before.)
    assert!(revert_to_original_of(&blu_ray, &hd, &[encoded]).unwrap() > 0);
    assert_eq!(
        status(&blu_ray, &hd, encoded),
        TranscodeStatus::Untranscoded
    );
    assert!(revert_to_original_of(&dvd, &sd, &[located]).unwrap() > 0);
}

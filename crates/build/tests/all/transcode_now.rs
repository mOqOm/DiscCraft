//! M12.20 check: Transcode Now makes a build's transcodes ahead, in the build's cache, for one asset or for the
//! whole project; the build that follows finds them.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{
    BuildOptions, OutputKind, TranscodeStatus, build, cache_dir, revert_to_original, transcode_now,
    transcode_status,
};
use disccraft_project::{AssetId, AudioClip, AudioTrack, BdVideo, DiscKind, Link, Project};
use disccraft_test_support::{ffmpeg, fixtures};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Two seconds of a small H.264 picture with AAC sound in an MP4 (a build transcodes it).
fn video(ffmpeg: &Path) -> PathBuf {
    let fixtures = fixtures();
    let video = fixtures.join("sound_track.mp4");
    if video.is_file() {
        return video;
    }
    std::fs::create_dir_all(&fixtures).unwrap();
    // M9.172: made beside it and moved into place (a test of another file of this program may read it).
    let part = disccraft_test_support::temp_path(&video);
    let ok = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=320x240:rate=30000/1001")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-t", "2", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .args(["-c:a", "aac", "-shortest"])
        .arg(&part)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg could not create the fixture");
    disccraft_test_support::into_place(&part, &video).unwrap();
    video
}

/// The video made in `cache`, and when each was written: one made again has another time.
fn written(cache: &std::path::Path) -> Vec<(PathBuf, std::time::SystemTime)> {
    let files = std::fs::read_dir(cache)
        .unwrap()
        .map(|entry| entry.unwrap());
    let mut videos: Vec<_> = files
        .filter(|file| file.path().extension().is_some_and(|kind| kind == "m2v"))
        .map(|file| (file.path(), file.metadata().unwrap().modified().unwrap()))
        .collect();
    videos.sort();
    videos
}

/// M6.1387: `project`'s video `a` beside a timeline with nothing on it, which takes next to nothing of the disc: both of its
/// videos transcoded into the cache of a build with `options`, as `status` tells. The Project panel said Untranscoded for
/// every video (the rates stopped at its video, which it has not), and Revert to Original left the video's conversion in
/// the cache. Transcode Now there makes what the status looks for.
fn beside_an_empty_timeline(
    project: &Project,
    options: &BuildOptions,
    a: AssetId,
    status: &dyn Fn(&Project) -> (TranscodeStatus, TranscodeStatus),
) {
    let mut beside = project.clone();
    beside
        .add_empty_timeline(Some("Nothing".to_string()))
        .unwrap();
    assert_eq!(
        status(&beside),
        (TranscodeStatus::Transcoded, TranscodeStatus::Transcoded)
    );
    assert!(revert_to_original(&beside, options, a).unwrap() >= 2);
    assert_eq!(
        status(&beside),
        (TranscodeStatus::Untranscoded, TranscodeStatus::Transcoded)
    );
    transcode_now(&beside, options, Some(a), &mut |_, _| {}).unwrap();
    assert_eq!(
        status(&beside),
        (TranscodeStatus::Transcoded, TranscodeStatus::Transcoded)
    );
}

#[test]
fn transcode_now_fills_the_builds_cache() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let source = video(&ffmpeg);
    let dir = std::env::temp_dir().join(format!("disccraft-transcode-now-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Two files of their own: each has its own transcode.
    let (first, second) = (dir.join("first.mp4"), dir.join("second.mp4"));
    std::fs::copy(&source, &first).unwrap();
    std::fs::copy(&source, &second).unwrap();

    let mut project = Project::default();
    let a = project.add_asset(&first).unwrap();
    let b = project.add_asset(&second).unwrap();
    let t = project.add_timeline(a, Some("A".to_string())).unwrap();
    let _ = project.add_timeline(b, Some("B".to_string())).unwrap();
    project.settings.first_play = Link::Timeline { id: t, chapter: 0 };
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: None,
        audio_language: None,
        project_cache: None,
    };
    let cache = cache_dir(&options);
    let status = |project: &Project| {
        let all = transcode_status(project, Some(&cache));
        (all[&a], all[&b])
    };
    assert_eq!(
        status(&project),
        (TranscodeStatus::Untranscoded, TranscodeStatus::Untranscoded)
    );

    // One asset: its timeline's transcode only. The progress names what is being made.
    let mut steps = Vec::new();
    transcode_now(&project, &options, Some(a), &mut |step, _| {
        if steps.last().map(String::as_str) != Some(step) {
            steps.push(step.to_owned());
        }
    })
    .unwrap();
    assert!(!steps.is_empty());
    // M6.1563: the reader of the file it converted was let go of, with the pictures it had decoded ahead. (What reads its
    // sound may have opened it again, for that alone, when other tests had opened so many files that it was let go.)
    assert!(
        !disccraft_transcode::media_holds_pictures(&first),
        "kept with its pictures"
    );
    assert_eq!(
        status(&project),
        (TranscodeStatus::Transcoded, TranscodeStatus::Untranscoded)
    );
    // No disc was written.
    assert!(!dir.join("disc").join("VIDEO_TS").exists());

    // The whole project; a second time there is nothing left to make.
    transcode_now(&project, &options, None, &mut |_, _| {}).unwrap();
    assert_eq!(
        status(&project),
        (TranscodeStatus::Transcoded, TranscodeStatus::Transcoded)
    );
    let made = written(&cache);
    transcode_now(&project, &options, None, &mut |_, _| {}).unwrap();
    // The build uses them.
    let report = build(&project, &options).unwrap();
    assert_eq!(report.titles, 2);
    assert_eq!(made.len(), 2, "{made:?}");
    assert_eq!(written(&cache), made, "made again");

    // Revert to Original: one asset's transcodes go, the other's stay; the build makes them again.
    assert!(revert_to_original(&project, &options, a).unwrap() >= 2);
    assert_eq!(
        status(&project),
        (TranscodeStatus::Untranscoded, TranscodeStatus::Transcoded)
    );
    assert_eq!(revert_to_original(&project, &options, a).unwrap(), 0);
    transcode_now(&project, &options, Some(a), &mut |_, _| {}).unwrap();
    assert_eq!(status(&project).0, TranscodeStatus::Transcoded);

    beside_an_empty_timeline(&project, &options, a, &status);

    // An HD Blu-ray: its titles' H.264 is made ahead in the same way.
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd720p59;
    let hd = BuildOptions {
        path: dir.join("bd"),
        ..options
    };
    let hd_status = |project: &Project| {
        let all = transcode_status(project, Some(&cache_dir(&hd)));
        (all[&a], all[&b])
    };
    transcode_now(&project, &hd, Some(a), &mut |_, _| {}).unwrap();
    assert_eq!(
        hd_status(&project),
        (TranscodeStatus::Transcoded, TranscodeStatus::Untranscoded)
    );
    let streams = |dir: &Path| {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "h264"))
            .count()
    };
    assert_eq!(streams(&cache_dir(&hd)), 1);
    // M6.572: the Project Preview's lookup finds the clip's encode, which starts at the clip's in point.
    let (es, start) =
        disccraft_build::disc_video(&project, &cache_dir(&hd), t, 0).expect("the HD encode");
    assert_eq!(start, disccraft_build::DiscVideoStart::InPoint);
    assert!(es.starts_with(cache_dir(&hd)) && es.extension().is_some_and(|ext| ext == "h264"));
    transcode_now(&project, &hd, None, &mut |_, _| {}).unwrap();
    assert_eq!(streams(&cache_dir(&hd)), 2);
    assert_eq!(
        hd_status(&project),
        (TranscodeStatus::Transcoded, TranscodeStatus::Transcoded)
    );
    assert!(revert_to_original(&project, &hd, b).unwrap() >= 2);
    assert_eq!(
        hd_status(&project),
        (TranscodeStatus::Transcoded, TranscodeStatus::Untranscoded)
    );
    transcode_now(&project, &hd, Some(b), &mut |_, _| {}).unwrap();
    assert_eq!(hd_status(&project).1, TranscodeStatus::Transcoded);
    // Trimming a clip asks for another encode.
    let second = *project.timelines.keys().nth(1).unwrap();
    project.timelines.get_mut(&second).unwrap().video_trims = vec![disccraft_project::ClipTrim {
        start: 5,
        end: None,
    }];
    assert_eq!(hd_status(&project).1, TranscodeStatus::Untranscoded);
    assert!(!dir.join("bd").join("BDMV").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The HD video in `cache`, and when each was written.
fn hd_written(cache: &Path) -> Vec<(PathBuf, std::time::SystemTime)> {
    let files = std::fs::read_dir(cache)
        .unwrap()
        .map(|entry| entry.unwrap());
    let mut videos: Vec<_> = files
        .filter(|file| file.path().extension().is_some_and(|kind| kind == "h264"))
        .map(|file| (file.path(), file.metadata().unwrap().modified().unwrap()))
        .collect();
    videos.sort();
    videos
}

/// M6.1633: Transcode Now of an HD Blu-ray whose title has a video in place of a chapter makes that video too, at the rates
/// the build works out with it (its build adds the video as a hidden title, which shares the disc's room): the build that
/// follows converts nothing again, and both videos are said to be transcoded. Transcode Now worked its rates out without it,
/// and left it to the build: of a disc that it made tight (two seconds and two more on 4 MB), the build converted the title
/// again at a lower rate.
#[test]
fn transcode_now_makes_a_parental_video_at_the_rates_of_the_build() {
    use disccraft_project::{Capacity, ParentalChapter, Tick};
    let dir = disccraft_test_support::TempDir::new("transcode-now-parental").unwrap();
    let (main, other) = (dir.join("main.avi"), dir.join("other.avi"));
    disccraft_test_support::pins::movie(&main, 60, (160, 120)).unwrap();
    disccraft_test_support::pins::movie(&other, 60, (160, 120)).unwrap();
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd720p59;
    project.settings.capacity = Capacity::Custom { bytes: 4_000_000 };
    let asset = project.add_asset(&main).unwrap();
    let alternative = project.add_asset(&other).unwrap();
    let t = project.add_timeline(asset, None).unwrap();
    project.add_chapter(t, Tick(254_016_000_000), None).unwrap();
    project.timelines.get_mut(&t).unwrap().parental_chapters = vec![ParentalChapter {
        chapter: 1,
        level: 4,
        alternative,
    }];
    project.settings.first_play = Link::Timeline { id: t, chapter: 0 };
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    };
    transcode_now(&project, &options, None, &mut |_, _| {}).unwrap();
    let made = hd_written(&dir.join("cache"));
    // (The title, the video in place of its chapter, and the title's parts beside it in the version that plays it.)
    assert!(made.len() >= 2, "{made:?}");
    let status = disccraft_build::transcode_status(&project, Some(&dir.join("cache")));
    for id in [asset, alternative] {
        assert_eq!(
            status.get(&id),
            Some(&TranscodeStatus::Transcoded),
            "{id:?}: {status:?}"
        );
    }
    std::thread::sleep(std::time::Duration::from_millis(20));
    let report = build(&project, &options).unwrap();
    assert_eq!(report.titles, 2, "{report:?}");
    assert_eq!(hd_written(&dir.join("cache")), made);
}

/// M6.1662: Transcode Now of a sound that an audio track plays after another (a later clip of the track, as every sound file
/// of a slideshow of sound alone after its first, which its disc plays one after another since M6.1656) converts it, as the
/// build does: it did nothing (it looked at the tracks' first clips alone), and the sound's status stayed Untranscoded
/// until a build. Of a DVD and an HD Blu-ray; the build that follows makes nothing more.
#[test]
fn transcode_now_converts_a_sound_a_track_plays_after_another() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let film = video(&ffmpeg);
    let tone = |name: &str, seconds| super::cache_sound_room::tone(&ffmpeg, name, seconds);
    let (first, second, later) = (
        tone("later_clip_first_2.m4a", 2),
        tone("later_clip_second_3.m4a", 3),
        tone("later_clip_after_4.m4a", 4),
    );
    let dir = disccraft_test_support::TempDir::new("transcode-now-later-clip").unwrap();
    let mut wrong = Vec::new();
    for (name, kind, video) in [
        ("dvd", DiscKind::Dvd, BdVideo::Sd),
        ("720p", DiscKind::BluRay, BdVideo::Hd720p59),
    ] {
        let mut project = Project::default();
        project.settings.kind = kind;
        project.settings.bd_video = video;
        let film = project.add_asset(&film).unwrap();
        let [first, second, later] =
            [&first, &second, &later].map(|sound| project.add_asset(sound).unwrap());
        // A slideshow of two sound files and no slide, and a timeline whose sound is followed by another on its track.
        let show = project.add_slideshow(Some("Sound".to_string())).unwrap();
        for sound in [first, second] {
            project.add_slideshow_audio(show, sound).unwrap();
        }
        let t = project
            .add_timeline(film, Some("Film".to_string()))
            .unwrap();
        project.timeline_mut(t).unwrap().audio.push(AudioTrack {
            more: vec![AudioClip {
                asset: later,
                start: 60,
                trim_start: 0,
                trim_end: None,
                end_gap: 0,
            }],
            ..AudioTrack::of(film)
        });
        project.settings.first_play = Link::Timeline { id: t, chapter: 0 };
        project.timeline_mut(t).unwrap().end_action = Link::Slideshow { id: show };
        let options = BuildOptions {
            output: OutputKind::Folder,
            path: dir.join(name),
            cache: Some(dir.join(format!("cache-{name}"))),
            audio_language: None,
            project_cache: None,
        };
        let cache = cache_dir(&options);
        let status = |asset| transcode_status(&project, Some(&cache))[&asset];
        for sound in [second, later] {
            let before = status(sound);
            transcode_now(&project, &options, Some(sound), &mut |_, _| {}).unwrap();
            let after = status(sound);
            if (before, after) != (TranscodeStatus::Untranscoded, TranscodeStatus::Transcoded) {
                wrong.push(format!("{name} {sound:?}: {before:?}, {after:?}"));
            }
        }
        let kept = super::cache_sound_room::bytes_in(&cache);
        build(&project, &options).unwrap();
        let written = super::cache_sound_room::bytes_in(&cache) - kept;
        if written > 4096 {
            wrong.push(format!("{name}: the build wrote {written} bytes"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

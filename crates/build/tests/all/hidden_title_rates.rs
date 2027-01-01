//! M6.1636 check: what a build makes of a disc whose build adds hidden titles (the versions of a Blu-ray's title whose
//! chapters have parental alternatives, a button's transition) is looked for at the rates the build works out, with the
//! hidden titles: the room asked for before the build, the slideshows' render, the transcode status, the Project Preview's
//! disc video and Revert to Original.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::room::{Sizes, build_writes, taken_out, writes_of};
use disccraft_build::{
    BuildOptions, OutputKind, Render, TranscodeStatus, build, disc_video, render,
    rendered_slideshows, revert_to_original, transcode_status,
};
use disccraft_project::{
    AssetId, BdVideo, Capacity, DiscKind, Link, ParentalChapter, Project, Tick, TimelineId,
};
use disccraft_test_support::{TempDir, ffmpeg, fixtures, pictures::stored_png};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// One second, in ticks.
const SECOND: i64 = 254_016_000_000;

/// What the build adds to the disc of the project.
#[derive(Clone, Copy, Debug)]
enum Hidden {
    /// A version of the title with a video in place of its second chapter, for a parental level.
    Parental,
    /// A transition video that plays when the Play button is pressed.
    Transition,
}

/// A project for a disc of `kind` that holds `capacity` bytes: a timeline of `main` with a second chapter at `chapter`
/// seconds, a slideshow of three slides of `picture`, and a menu (first play) whose buttons play them; with `other` in
/// the place `hidden` says.
fn project_of(
    kind: DiscKind,
    hidden: Hidden,
    capacity: u64,
    (main, other, picture): (&Path, &Path, &Path),
    chapter: i64,
) -> (Project, AssetId, TimelineId, u64) {
    let mut project = Project::default();
    project.settings.kind = kind;
    project.settings.bd_video = BdVideo::Hd720p59;
    project.settings.capacity = Capacity::Custom { bytes: capacity };
    let asset = project.add_asset(main).unwrap();
    let alternative = project.add_asset(other).unwrap();
    let still = project.add_asset(picture).unwrap();
    let t = project.add_timeline(asset, None).unwrap();
    project
        .add_chapter(t, Tick(chapter * SECOND), None)
        .unwrap();
    let show = project.add_slideshow(Some("Slides".to_string())).unwrap();
    for _ in 0..3 {
        project.add_slide(show, still, Tick(2 * SECOND)).unwrap();
    }
    let menu = project.add_menu(None).unwrap();
    project
        .add_button(
            menu,
            "Play".to_string(),
            None,
            Link::Timeline { id: t, chapter: 0 },
        )
        .unwrap();
    project
        .add_button(menu, "Show".to_string(), None, Link::Slideshow { id: show })
        .unwrap();
    project.settings.first_play = Link::Menu {
        id: menu,
        button: None,
    };
    match hidden {
        Hidden::Parental => {
            project.timelines.get_mut(&t).unwrap().parental_chapters = vec![ParentalChapter {
                chapter: 1,
                level: 4,
                alternative,
            }];
        }
        Hidden::Transition => {
            project.menu_mut(menu).unwrap().buttons[0].transition = Some(alternative);
        }
    }
    (project, asset, t, show)
}

/// A build of a folder at `path` with its cache in `cache`.
fn options(path: PathBuf, cache: &Path) -> BuildOptions {
    BuildOptions {
        output: OutputKind::Folder,
        path,
        cache: Some(cache.to_path_buf()),
        audio_language: None,
        project_cache: None,
    }
}

/// The files in `cache`, and when each was written.
fn files(cache: &Path) -> BTreeMap<String, std::time::SystemTime> {
    std::fs::read_dir(cache)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| {
            let written = entry.metadata().unwrap().modified().unwrap();
            (entry.file_name().to_string_lossy().into_owned(), written)
        })
        .collect()
}

/// How many bytes the files under `folder` take.
fn bytes_in(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => bytes_in(&entry.path()),
            _ => entry.metadata().map_or(0, |metadata| metadata.len()),
        })
        .sum()
}

/// The estimate of `project` as its build counts it (with the hidden titles), and as the project is.
fn estimates(project: &Project) -> (disccraft_dvd::Estimate, disccraft_dvd::Estimate) {
    let counted = disccraft_dvd::counted_on_the_disc(project).unwrap().0;
    (
        disccraft_dvd::estimate(&counted).unwrap(),
        disccraft_dvd::estimate(project).unwrap(),
    )
}

/// M6.1636: of a disc made tight by its hidden titles, the room a build asks for counts them, a Blu-ray's build takes the
/// slideshow rendered before it, the main video is transcoded after it, the preview finds the disc's video, and Revert to
/// Original takes it away. Each looked at the project as it is, whose titles had the room of the hidden ones: the room
/// asked for was that of the titles alone (5,488,737 bytes of a disc counted at 5,867,981), the build rendered the
/// slideshow of a Blu-ray with parental versions again (at 3 Mbit/s, the render at 3.5), the main video was said to be
/// untranscoded after the build of a disc with a transition, the preview had no disc video, and Revert to Original took
/// nothing away (a DVD's: the scan alone).
#[test]
fn what_a_build_makes_of_a_disc_with_hidden_titles_is_found() {
    let dir = TempDir::new("hidden-title-rates").unwrap();
    let (main, other, picture) = (
        dir.join("main.avi"),
        dir.join("other.avi"),
        dir.join("slide.png"),
    );
    disccraft_test_support::pins::movie(&main, 60, (160, 120)).unwrap();
    disccraft_test_support::pins::movie(&other, 60, (160, 120)).unwrap();
    std::fs::write(&picture, stored_png(320, 240, [200, 120, 40])).unwrap();
    for (kind, hidden) in [
        (DiscKind::BluRay, Hidden::Parental),
        (DiscKind::BluRay, Hidden::Transition),
        (DiscKind::Dvd, Hidden::Transition),
    ] {
        let case = format!("{kind:?} {hidden:?}");
        // (A disc of 6 MB: the hidden title takes room from the others, so their rates are lower than without it. M6.1694:
        // a Blu-ray's 1.5 MB more, for its file system and navigation files, which its rates leave room for.)
        let capacity = match kind {
            DiscKind::BluRay => 7_500_000,
            DiscKind::Dvd => 6_000_000,
        };
        let (project, asset, t, show) =
            project_of(kind, hidden, capacity, (&main, &other, &picture), 1);
        let (counted, raw) = estimates(&project);
        assert!(
            counted.video_bitrate < raw.video_bitrate,
            "{case}: {} {}",
            counted.video_bitrate,
            raw.video_bitrate
        );
        let cache = dir.join(format!("{kind:?}-{hidden:?}-cache"));
        let options = options(dir.join(format!("{kind:?}-{hidden:?}")), &cache);
        // The room asked for the disc is what the estimate says of it (M6.1694: of a folder, without an image's file
        // system and navigation files).
        let writes = build_writes(&project, &options);
        assert_eq!(writes[0].0, options.path, "{case}");
        let folder = counted.estimated_bytes - counted.file_system_bytes;
        assert!(writes[0].1 >= folder, "{case}: {} of {folder}", writes[0].1);
        // The slideshow rendered is what the build takes.
        render(&project, &options, Render::Slideshows(None), &mut |_, _| {}).unwrap();
        let rendered = files(&cache);
        assert!(
            rendered_slideshows(&project, &options)[&show].whole,
            "{case}"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
        build(&project, &options).unwrap();
        let made = files(&cache);
        let again: Vec<&String> = (made.iter())
            .filter(|(name, written)| {
                name.starts_with("section-") && rendered.get(*name) != Some(*written)
            })
            .map(|(name, _)| name)
            .collect();
        assert!(again.is_empty(), "{case}: made again {again:?}");
        assert!(
            rendered_slideshows(&project, &options)[&show].whole,
            "{case}"
        );
        // The main video is transcoded, and the preview plays the disc's.
        let status = transcode_status(&project, Some(&cache));
        assert_eq!(
            status.get(&asset),
            Some(&TranscodeStatus::Transcoded),
            "{case}"
        );
        let (video, _) = disc_video(&project, &cache, t, 0).expect(&case);
        assert!(video.is_file(), "{case}");
        // Revert to Original takes it away.
        assert!(
            revert_to_original(&project, &options, asset).unwrap() > 0,
            "{case}"
        );
        assert!(!video.exists(), "{case}: {}", video.display());
        let status = transcode_status(&project, Some(&cache));
        assert_eq!(
            status.get(&asset),
            Some(&TranscodeStatus::Untranscoded),
            "{case}"
        );
        assert_eq!(disc_video(&project, &cache, t, 0), None, "{case}");
    }
}

/// `seconds` of noise over a moving picture with a tone, 720p 59.94, in an MP4 (each picture as busy as the last: the
/// encoder spends the whole rate it is given).
fn noisy(ffmpeg: &Path, seconds: u32) -> PathBuf {
    let fixtures = fixtures();
    let video = fixtures.join(format!("hidden_noise_hd_{seconds}.mp4"));
    if video.is_file() {
        return video;
    }
    std::fs::create_dir_all(&fixtures).unwrap();
    let part = disccraft_test_support::temp_path(&video);
    let ok = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=1280x720:rate=60000/1001,noise=alls=40:allf=t")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-t", &seconds.to_string(), "-c:v", "libx264", "-crf", "16"])
        .args(["-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
        .arg(&part)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg could not create the fixture");
    disccraft_test_support::into_place(&part, &video).unwrap();
    video
}

/// M6.1636: the room asked for before the build of a Blu-ray with a parental version of its title holds what the build
/// writes, as the command line and the window ask for it (of the drive the disc and its cache are on). They counted the
/// title alone: of a 10-second title in HD with a 6-second video in place of its second chapter, the build wrote 111.6 MB
/// (the disc's 53.5 and the cache's 58.1), and the command line asked for 87.8 MB (the estimate of the disc without the
/// hidden title, 54.6, and its transcodes, 33.2), the window for 107.8 (the estimate with it, 74.5, and the transcodes of the
/// title alone). With it, they ask for 127.7 MB: the cache's 53.2 of it leaves out what the build makes there of the
/// videos' sound and the pieces of the main video it encodes for the joins of the version (about 8 MB), which the estimate
/// of the disc, larger than the disc, makes up for here. (M6.1639: the pieces were the groups of pictures encoded again
/// around the chapter; both are counted now: [`super::cache_sound_room`].)
#[test]
fn the_room_asked_for_holds_what_a_build_with_hidden_titles_writes() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let (main, other) = (noisy(&ffmpeg, 10), noisy(&ffmpeg, 6));
    let dir = TempDir::new("hidden-title-room").unwrap();
    let picture = dir.join("slide.png");
    std::fs::write(&picture, stored_png(320, 240, [200, 120, 40])).unwrap();
    // (Room to spare: every title at the usual rate.)
    let (project, _, _, _) = project_of(
        DiscKind::BluRay,
        Hidden::Parental,
        200_000_000,
        (&main, &other, &picture),
        5,
    );
    let (counted, raw) = estimates(&project);
    assert_eq!(counted.video_bitrate, raw.video_bitrate);
    let cache = dir.join("cache");
    let options = options(dir.join("disc"), &cache);
    std::fs::create_dir_all(&cache).unwrap();
    // As the command line asks, and as the window does: with the estimate and the transcode status it was told.
    let asked = build_writes(&project, &options);
    let status = transcode_status(&project, Some(&cache));
    let timelines = &counted.timelines;
    let window = writes_of(
        &project,
        &options,
        &cache,
        &Sizes {
            disc: counted.estimated_bytes,
            file_system: counted.file_system_bytes,
            menus: counted.menu_bytes,
            timeline: &|id| {
                let found = timelines.iter().find(|(of, _)| *of == id);
                found.map_or(0, |(_, bytes)| *bytes)
            },
            made_anew: &|asset| status.get(&asset) == Some(&TranscodeStatus::Untranscoded),
            taken_out: taken_out(&project, &options),
        },
    );
    build(&project, &options).unwrap();
    let (disc, transcodes) = (bytes_in(&options.path), bytes_in(&cache));
    for (who, writes) in [("command line", &asked), ("window", &window)] {
        assert_eq!(writes[0].0, options.path, "{who}");
        assert_eq!(writes[1].0, cache, "{who}");
        let needed = writes[0].1.saturating_add(writes[1].1);
        assert!(
            needed >= disc + transcodes,
            "{who}: {needed} for a disc of {disc} and transcodes of {transcodes}"
        );
    }
}

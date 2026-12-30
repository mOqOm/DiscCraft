//! M6.1658 check: the estimate counts a slideshow as much as its pictures may take (the costliest pictures, noise over the
//! whole frame, take no more), and one rendered into the cache it is told of as large as they came out; the sound that only
//! slideshows play is converted once the build has made them.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::cache_sound_room::tone;
use disccraft_build::{BuildOptions, OutputKind, TranscodeStatus, build};
use disccraft_project::{
    AssetId, BdCodec, BdVideo, Capacity, DiscKind, Link, Project, SlideEffect, SlidePan, SlideZoom,
    Tick, TransitionKind, VideoStandard,
};
use disccraft_test_support::{TempDir, ffmpeg, fixtures};
use std::path::{Path, PathBuf};
use std::process::Command;

/// One second, in ticks.
const SECOND: i64 = 254_016_000_000;

/// A 1920 x 1080 picture of noise (seeded with `seed`) named `name`: the costliest a slide can be.
fn noise(ffmpeg: &Path, seed: u32) -> PathBuf {
    sized_noise(
        ffmpeg,
        ("1920x1080", seed),
        &format!("show_room_noise_{seed}.png"),
    )
}

/// A picture of noise of `size` (seeded with `seed`) named `name` in the fixtures.
fn sized_noise(ffmpeg: &Path, (size, seed): (&str, u32), name: &str) -> PathBuf {
    let source = format!("color=c=gray:s={size},noise=alls=100:allf=u:all_seed={seed}");
    picture(ffmpeg, &source, name)
}

/// A picture of ffmpeg's `source` named `name` in the fixtures.
fn picture(ffmpeg: &Path, source: &str, name: &str) -> PathBuf {
    let fixtures = fixtures();
    let path = fixtures.join(name);
    if path.is_file() {
        return path;
    }
    std::fs::create_dir_all(&fixtures).unwrap();
    let part = disccraft_test_support::temp_path(&path);
    let ok = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(source)
        .args(["-frames:v", "1", "-f", "image2", "-c:v", "png"])
        .arg(&part)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg could not create the fixture");
    disccraft_test_support::into_place(&part, &path).unwrap();
    path
}

/// The formats a show is counted in: a DVD, an SD Blu-ray in H.264, an HD Blu-ray (720p, H.264); with the bytes of a disc
/// that gives a minute of video a low rate (about 1.2, 3.3 and 3.6 Mbit/s).
const FORMATS: [(&str, DiscKind, BdVideo, BdCodec, u64); 3] = [
    ("dvd", DiscKind::Dvd, BdVideo::Sd, BdCodec::Auto, 12_000_000),
    (
        "sd-h264",
        DiscKind::BluRay,
        BdVideo::Sd,
        BdCodec::H264,
        26_000_000,
    ),
    (
        "720p",
        DiscKind::BluRay,
        BdVideo::Hd720p59,
        BdCodec::Auto,
        30_000_000,
    ),
];

/// A project of a disc of `format` that holds 200 MB, which plays a slideshow first: of `pictures`, each `seconds` long,
/// the show's `transition` between them, and `sound` (that plays on in black after the slides when it is longer).
fn show(
    (kind, video, codec): (DiscKind, BdVideo, BdCodec),
    (pictures, seconds): (&[PathBuf], i64),
    transition: Option<(TransitionKind, i64)>,
    sound: Option<&Path>,
) -> (Project, Option<AssetId>) {
    let mut project = Project::default();
    project.settings.kind = kind;
    project.settings.bd_video = video;
    project.settings.bd_codec = codec;
    project.settings.capacity = Capacity::Custom { bytes: 200_000_000 };
    let id = project.add_slideshow(Some("Show".to_string())).unwrap();
    for picture in pictures {
        let asset = project.add_asset(picture).unwrap();
        project
            .add_slide(id, asset, Tick(seconds * SECOND / 1000))
            .unwrap();
    }
    let sound = sound.map(|sound| {
        let asset = project.add_asset(sound).unwrap();
        project.add_slideshow_audio(id, asset).unwrap();
        asset
    });
    let slideshow = project.slideshow_mut(id).unwrap();
    match transition {
        Some((kind, milliseconds)) => {
            slideshow.transition = kind;
            slideshow.transition_duration = Tick(milliseconds * SECOND / 1000);
        }
        None => slideshow.transition = TransitionKind::None,
    }
    project.settings.first_play = Link::Slideshow { id };
    (project, sound)
}

/// The bytes of the files under `folder`.
fn files_in(folder: &Path) -> u64 {
    let mut bytes = 0;
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap().filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else {
                bytes += entry.metadata().unwrap().len();
            }
        }
    }
    bytes
}

/// `project` built into a folder in `dir` named `name` with its cache `cache`: the bytes of its files (the estimate counts
/// them all, not the file system of an image).
fn built(project: &Project, (dir, cache): (&Path, &Path), name: &str) -> u64 {
    let path = dir.join(name);
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: path.clone(),
        cache: Some(cache.to_path_buf()),
        audio_language: None,
        project_cache: None,
    };
    build(project, &options).unwrap();
    let bytes = files_in(&path);
    std::fs::remove_dir_all(&path).unwrap();
    bytes
}

/// M6.1658: the budget gives a show's seconds the titles' rate, and the estimate counted them so: a slide held still
/// takes much less (a DVD of a minute of slides of noise held at 8 Mbit/s came out two fifths of its estimate, an HD
/// Blu-ray's a quarter; of a test pattern a sixth and a nineteenth), and the black after the slides next to nothing. Of
/// shows of noise in each format (held slides, a slide and the black after it to the end of its sound, slides with
/// transitions, and two slides and the black to the end of a minute's sound on a disc that gives them a low rate), the
/// estimate is no less than the disc the build makes, and no more than 1.5 times it where the slides are held (1.14 to
/// 1.41; M6.1662: of an SD Blu-ray in H.264 no more than 2.0 times, 1.67 and 1.81, as its groups are counted as noise of
/// the frame's size takes, more than this noise scaled down to it takes); before, 2.0 to 34 times (of the shows with
/// transitions, 1.37 to 2.63 before and 1.21 to 1.53 now; M6.1662: 1.21 to 1.37, and 1.80 of an SD Blu-ray in H.264).
/// Where the rate gives a group of pictures less than a picture of noise takes, the encoder does not keep to it (at
/// about 1.2 Mbit/s an SD MPEG-2 group came out up to 2.7 times the rate's share, at 3.0 Mbit/s an H.264 one 1.25
/// times): an MPEG-2 group is counted as at any rate, an H.264 one as one and a half times the share. Once the show is
/// made, the estimate that is told of the cache counts it as large as it came out: as near as the estimate of such a
/// disc comes, within two hundredths and 32 KiB (of the files beside the titles of a disc of a few seconds, it counts
/// some 15 to 20 KB more or less; of a minute in 720p at a low rate, 1.5 % more).
#[test]
fn a_slideshow_is_counted_as_its_pictures_take() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let pictures: Vec<PathBuf> = (1..=3).map(|seed| noise(&ffmpeg, seed)).collect();
    let sound = tone(&ffmpeg, "show_room_tone_6.m4a", 6);
    let minute = tone(&ffmpeg, "show_room_tone_60.m4a", 60);
    let dir = TempDir::new("slideshow-room").unwrap();
    let mut wrong = Vec::new();
    for (format, kind, video, codec, low) in FORMATS {
        let cache = dir.join(format!("cache-{format}"));
        std::fs::create_dir_all(&cache).unwrap();
        let fade = Some((TransitionKind::CrossDissolve, 500));
        let shapes = [
            ("held", (&pictures[..], 1500), None, None, 1.5),
            (
                "black",
                (&pictures[..1], 1000),
                None,
                Some(sound.as_path()),
                1.5,
            ),
            ("fade", (&pictures[..], 1500), fade, None, f64::MAX),
            (
                "low",
                (&pictures[..2], 5000),
                None,
                Some(minute.as_path()),
                f64::MAX,
            ),
        ];
        for (shape, slides, transition, sound, most) in shapes {
            // (M6.1662: of an SD Blu-ray in H.264, where noise the frame's size takes more than this noise scaled down to
            // it does: [`an_sd_blu_rays_slide_of_noise_of_its_size_is_counted_as_it_takes`].)
            let most = if format == "sd-h264" {
                most.max(2.0)
            } else {
                most
            };
            let name = format!("{format}-{shape}");
            let (mut project, _) = show((kind, video, codec), slides, transition, sound);
            if shape == "low" {
                project.settings.capacity = Capacity::Custom { bytes: low };
            }
            let counted = disccraft_dvd::estimate(&project).unwrap();
            let disc = built(&project, (&dir, &cache), &name);
            let told = {
                let _shows = disccraft_dvd::ShowsIn::new(Some(&cache));
                disccraft_dvd::estimate(&project).unwrap()
            };
            // (The rates are as before: nothing is converted again for the estimate.)
            if told.video_bitrate != counted.video_bitrate {
                wrong.push(format!("{name}: rates {counted:?} and {told:?}"));
            }
            let share = counted.estimated_bytes as f64 / disc as f64;
            let made = told.estimated_bytes as f64 / disc as f64;
            eprintln!(
                "{name}: estimate {share:.4} of the disc, once made {made:.4} ({}, {} and {disc} bytes at {} bit/s)",
                counted.estimated_bytes, told.estimated_bytes, counted.video_bitrate
            );
            let near = disc / 50 + 32_768;
            if !(1.0..=most).contains(&share) || told.estimated_bytes.abs_diff(disc) > near {
                wrong.push(format!(
                    "{name}: estimate {} and once made {} of the disc's {disc}",
                    counted.estimated_bytes, told.estimated_bytes
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// M6.1662: of an SD Blu-ray in H.264, a slide of noise as large as the frame it is coded in takes more than the estimate
/// counted it with (a group of pictures as 1.1 bytes a pixel, which the 1920 x 1080 noise above, scaled down to the frame,
/// keeps within): its groups after the first came out 1.53 to 1.60 bytes a pixel, and of a slide of it held 4 seconds the
/// estimate was 0.81 of the disc (NTSC 16:9) and 0.84 (PAL 4:3). It is no less than the disc, and no more than 1.5 times it.
#[test]
fn an_sd_blu_rays_slide_of_noise_of_its_size_is_counted_as_it_takes() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("slideshow-room-sd").unwrap();
    let cache = dir.join("cache");
    let mut wrong = Vec::new();
    for (standard, wide, size) in [
        (VideoStandard::Ntsc, true, "853x480"),
        (VideoStandard::Pal, false, "768x576"),
    ] {
        let name = format!("show_room_noise_{size}.png");
        let picture = sized_noise(&ffmpeg, (size, 1), &name);
        let format = (DiscKind::BluRay, BdVideo::Sd, BdCodec::H264);
        let (mut project, _) = show(format, (&[picture], 4000), None, None);
        project.settings.standard = standard;
        project.settings.widescreen = wide;
        let counted = disccraft_dvd::estimate(&project).unwrap().estimated_bytes;
        let disc = built(&project, (&dir, &cache), size);
        let share = counted as f64 / disc as f64;
        eprintln!("{size}: estimate {counted} of the disc's {disc} ({share:.4})");
        if !(1.0..=1.5).contains(&share) {
            wrong.push(format!("{size}: estimate {counted} of the disc's {disc}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// M6.1662: a show made larger than the rate gives its seconds is counted as large as it came out once it is made, as one
/// made smaller is. It was counted as its seconds at the rate: Pan & Zoom of a slide of a fine grid in HD MPEG-2 at 32
/// Mbit/s came out 6 % larger than that, and the estimate of the disc that was told of the made show was 0.94 of it. Not
/// made, the show is counted at the rate as before (no more than the budget gives it).
#[test]
fn a_show_made_larger_than_its_rate_gives_is_counted_as_it_came_out() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let grid = "color=c=white:s=1920x1080,drawgrid=w=3:h=3:t=1:c=black";
    let grid = picture(&ffmpeg, grid, "show_room_grid.png");
    let dir = TempDir::new("slideshow-room-pan").unwrap();
    let cache = dir.join("cache");
    let format = (DiscKind::BluRay, BdVideo::Hd720p59, BdCodec::Mpeg2);
    let (mut project, _) = show(format, (&[grid], 4000), None, None);
    let Link::Slideshow { id } = project.settings.first_play else {
        panic!("the show plays first");
    };
    project.slideshow_mut(id).unwrap().slides[0].effect = Some(SlideEffect {
        pan: SlidePan::Left,
        zoom: SlideZoom::In,
    });
    let counted = disccraft_dvd::estimate(&project).unwrap();
    let disc = built(&project, (&dir, &cache), "pan");
    let told = {
        let _shows = disccraft_dvd::ShowsIn::new(Some(&cache));
        disccraft_dvd::estimate(&project).unwrap()
    };
    eprintln!(
        "estimate {} and once made {} of the disc's {disc} at {} bit/s",
        counted.estimated_bytes, told.estimated_bytes, counted.video_bitrate
    );
    let near = disc / 50 + 32_768;
    assert!(
        told.estimated_bytes.abs_diff(disc) <= near && told.video_bitrate == counted.video_bitrate,
        "estimate {} and once made {} of the disc's {disc}",
        counted.estimated_bytes,
        told.estimated_bytes
    );
}

/// M6.1658: a sound that only slideshows play is made into each show's own sound (on a DVD with its pictures, on a
/// Blu-ray whose titles are encoded beside them): its **DVD Transcode Status** said it was not converted, also after a
/// build that made the shows (alpha.31 too). It says so until a build has made them; a sound a title plays as well is
/// as that title has it.
#[test]
fn a_sound_that_only_slideshows_play_is_converted_once_they_are_made() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let pictures = [noise(&ffmpeg, 1)];
    let sound = tone(&ffmpeg, "show_room_tone_6.m4a", 6);
    let dir = TempDir::new("slideshow-sound-status").unwrap();
    let mut wrong = Vec::new();
    for (format, kind, video, codec, _) in [FORMATS[0], FORMATS[2]] {
        let cache = dir.join(format!("cache-{format}"));
        std::fs::create_dir_all(&cache).unwrap();
        let (project, sound) = show(
            (kind, video, codec),
            (&pictures, 1000),
            None,
            Some(sound.as_path()),
        );
        let sound = sound.unwrap();
        let status =
            |project: &Project| disccraft_build::transcode_status(project, Some(&cache))[&sound];
        let before = status(&project);
        let _ = built(&project, (&dir, &cache), format);
        let after = status(&project);
        // (Another show with the sound: not made yet.)
        let mut more = project.clone();
        let other = more.add_slideshow(Some("Other".to_string())).unwrap();
        let picture = project.slideshows.values().next().unwrap().slides[0].asset;
        more.add_slide(other, picture, Tick(2 * SECOND)).unwrap();
        more.add_slideshow_audio(other, sound).unwrap();
        let another = status(&more);
        if (before, after, another)
            != (
                TranscodeStatus::Untranscoded,
                TranscodeStatus::Transcoded,
                TranscodeStatus::Untranscoded,
            )
        {
            wrong.push(format!("{format}: {before:?}, {after:?}, {another:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

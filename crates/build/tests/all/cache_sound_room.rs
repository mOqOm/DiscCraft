//! M6.1639 check: the room a build asks for before it begins (the command line's and the window's) counts what it writes
//! into its cache of a title's video's own sound (decoded, cut as the clip is trimmed, made Dolby Digital), of a DVD's
//! title with a parental chapter (its alternative converted, their sound, the sound joined), of a track of clips far
//! apart (their file decoded once, the clips joined with the silence between them), and of the groups of pictures a
//! Blu-ray in HD encodes again around a chapter; and asks for no more than about what it writes, nor for it again once it
//! is there.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::room::{Sizes, build_writes, taken_out, writes_of};
use disccraft_build::{BuildOptions, OutputKind, TranscodeStatus, build, transcode_status};
use disccraft_project::{
    AudioClip, AudioTrack, BdVideo, Capacity, ClipTrim, DiscKind, Link, ParentalChapter, Project,
    Tick,
};
use disccraft_test_support::{TempDir, ffmpeg, fixtures};
use std::path::{Path, PathBuf};
use std::process::Command;

/// One second, in ticks.
const SECOND: i64 = 254_016_000_000;

/// `seconds` of noise over a moving picture of `size` at `rate` frames a second, with a tone, in an MP4 named `name` (each
/// picture as busy as the last: the encoder spends the whole rate it is given).
pub(super) fn noisy(
    ffmpeg: &Path,
    name: &str,
    (size, rate): (&str, &str),
    seconds: u32,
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
            "testsrc2=size={size}:rate={rate},noise=alls=40:allf=t"
        ))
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

/// `seconds` of a tone in an M4A file named `name` (AAC: decoded, and made Dolby Digital).
pub(super) fn tone(ffmpeg: &Path, name: &str, seconds: u32) -> PathBuf {
    let fixtures = fixtures();
    let sound = fixtures.join(name);
    if sound.is_file() {
        return sound;
    }
    std::fs::create_dir_all(&fixtures).unwrap();
    let part = disccraft_test_support::temp_path(&sound);
    let ok = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!(
            "sine=frequency=440:sample_rate=48000:duration={seconds}"
        ))
        .args(["-ac", "2", "-c:a", "aac", "-f", "mp4"])
        .arg(&part)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg could not create the fixture");
    disccraft_test_support::into_place(&part, &sound).unwrap();
    sound
}

/// How many bytes the files under `folder` take.
pub(super) fn bytes_in(folder: &Path) -> u64 {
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

/// What a title is made of besides its video.
#[derive(Clone, Copy, Debug)]
enum Shape {
    /// The whole video, with a second chapter.
    Plain,
    /// The video trimmed to its 30th to 270th frames, with a second chapter.
    Trimmed,
    /// The whole video, with another video in place of its second chapter, for a parental level.
    Parental,
}

/// A disc of `kind` (`video` a Blu-ray's) that holds `capacity` bytes, of one timeline of `main` with a second chapter
/// at five seconds, as `shape` says (`other` the parental alternative).
fn project_of(
    (kind, video): (DiscKind, BdVideo),
    shape: Shape,
    capacity: u64,
    (main, other): (&Path, &Path),
) -> Project {
    let mut project = Project::default();
    project.settings.kind = kind;
    project.settings.bd_video = video;
    project.settings.capacity = Capacity::Custom { bytes: capacity };
    let asset = project.add_asset(main).unwrap();
    let alternative = project.add_asset(other).unwrap();
    let t = project.add_timeline(asset, None).unwrap();
    project.add_chapter(t, Tick(5 * SECOND), None).unwrap();
    let timeline = project.timelines.get_mut(&t).unwrap();
    match shape {
        Shape::Plain => {}
        Shape::Trimmed => {
            timeline.video_trims = vec![ClipTrim {
                start: 30,
                end: Some(270),
            }];
        }
        Shape::Parental => {
            timeline.parental_chapters = vec![ParentalChapter {
                chapter: 1,
                level: 4,
                alternative,
            }];
        }
    }
    project
}

/// A DVD that holds `capacity` bytes, of a timeline of sound only (black): the first five seconds of `sound` at its
/// start, and its last five a minute after.
fn far_apart(sound: &Path, capacity: u64) -> Project {
    let mut project = Project::default();
    project.settings.kind = DiscKind::Dvd;
    project.settings.capacity = Capacity::Custom { bytes: capacity };
    let t = project.add_empty_timeline(Some("tone".to_owned())).unwrap();
    let sound = project.add_asset(sound).unwrap();
    let mut track = AudioTrack::of(sound);
    track.trim_end = Some(150);
    track.more = vec![AudioClip {
        asset: sound,
        start: 1800,
        trim_start: 150,
        trim_end: None,
        end_gap: 0,
    }];
    project.timeline_mut(t).unwrap().audio.push(track);
    project.settings.first_play = Link::Timeline { id: t, chapter: 0 };
    project
}

/// What the room asked for may leave out of what the build writes, at most: a part in two hundred. The video converted and
/// the sound made are counted by their rates, which the encoders come within that of, and the files of a few kilobytes
/// (marks, scans, indexes) are not counted; nor is what the disc's estimate leaves out of the disc (the DVD's with a
/// parental chapter left out 1.4 % of it, its alternative's sound, until M6.1647).
const SHORT_BY: u64 = 200;
/// What the room asked for may take more than what the build writes, at most: 15 %. Of these short titles, the groups of
/// pictures encoded again around a chapter are counted at the most they may take, and an HD title at its estimate.
const MORE_BY: f64 = 1.15;

/// The room the command line and the window ask for, each, of the folder of a disc and of its cache.
type Asked = [(&'static str, Vec<(PathBuf, u64)>); 2];

/// What a build wrote, and what was asked for before it and after it.
struct Built {
    /// What was asked for before the build.
    before: Asked,
    /// What was asked for once it was made.
    after: Asked,
    /// The bytes written to the disc's folder.
    disc: u64,
    /// The bytes written to the cache.
    transcodes: u64,
}

/// The build of the disc `name` of `project` (in `dir`), with what the command line and the window ask for before it and
/// after it.
fn built(dir: &TempDir, name: &str, project: &Project) -> Built {
    let cache = dir.join(format!("{name}-cache"));
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join(name),
        cache: Some(cache.clone()),
        audio_language: None,
        project_cache: None,
    };
    std::fs::create_dir_all(&cache).unwrap();
    // As the command line asks, and as the window does: with the estimate and the transcode status it was told.
    let window = |project: &Project| {
        let counted = disccraft_dvd::counted_on_the_disc(project).unwrap().0;
        let counted = disccraft_dvd::estimate(&counted).unwrap();
        let status = transcode_status(project, Some(&cache));
        let timelines = &counted.timelines;
        writes_of(
            project,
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
                taken_out: taken_out(project, &options),
            },
        )
    };
    let asked = |project: &Project| -> Asked {
        [
            ("command line", build_writes(project, &options)),
            ("window", window(project)),
        ]
    };
    let before = asked(project);
    build(project, &options).unwrap();
    let (disc, transcodes) = (bytes_in(&options.path), bytes_in(&cache));
    let sizes = |asked: &Asked| {
        let each = asked
            .iter()
            .map(|(_, writes)| writes.iter().map(|(_, bytes)| *bytes));
        each.map(Iterator::collect::<Vec<_>>).collect::<Vec<_>>()
    };
    eprintln!(
        "{name}: asked {:?}, wrote {disc} and {transcodes}",
        sizes(&before)
    );
    for (who, writes) in &before {
        assert_eq!(writes[0].0, options.path, "{name}, {who}");
        assert_eq!(writes[1].0, cache, "{name}, {who}");
    }
    Built {
        before,
        after: asked(project),
        disc,
        transcodes,
    }
}

/// M6.1639: of the build of the disc `name` of `project` (in `dir`), the room the command line and the window ask for
/// before it holds what it writes (of the drive the disc and its cache are on, as the room is looked at), and is no more
/// than [`MORE_BY`] of it; and once it is made, they ask for no more of the cache than [`SHORT_BY`] of what is there.
fn check(dir: &TempDir, name: &str, project: &Project) {
    let Built {
        before,
        after,
        disc,
        transcodes,
        ..
    } = built(dir, name, project);
    let written = disc + transcodes;
    for (who, writes) in &before {
        let needed = writes[0].1.saturating_add(writes[1].1);
        assert!(
            needed >= written - written / SHORT_BY,
            "{name}, {who}: {needed} ({} and {}) for a disc of {disc} and transcodes of {transcodes}",
            writes[0].1,
            writes[1].1
        );
        // `as`: the sizes are far inside the range.
        assert!(
            needed as f64 <= written as f64 * MORE_BY,
            "{name}, {who}: {needed} ({} and {}) for a disc of {disc} and transcodes of {transcodes}",
            writes[0].1,
            writes[1].1
        );
    }
    // Once the cache has it all, none of it is asked for again.
    for (who, writes) in &after {
        assert!(
            writes[1].1 <= transcodes / SHORT_BY,
            "{name}, {who}: {} asked again of the cache's {transcodes}",
            writes[1].1
        );
    }
}

/// M6.1639: of a 10-second title in HD with a chapter at five seconds, on a Blu-ray filled up by it, the room asked for held
/// the title's estimate twice (the disc's, and the transcode's in the cache), and left out the sound the build decodes of
/// its video and makes Dolby Digital (2.2 MB; with the clip trimmed, 1.7 MB more of the sound cut), and the groups of
/// pictures it encodes again around the chapter (1.6 MB): 31.1 MB for 33.9 written, 26.0 for 30.8 of the trimmed clip, and
/// with a 6-second video in place of the second chapter, 45.6 for 49.1.
#[test]
fn the_room_asked_for_holds_the_sound_and_the_chapters_of_an_hd_title() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let hd = ("1280x720", "60000/1001");
    let main = noisy(&ffmpeg, "hidden_noise_hd_10.mp4", hd, 10);
    let other = noisy(&ffmpeg, "hidden_noise_hd_6.mp4", hd, 6);
    let dir = TempDir::new("cache-sound-room-hd").unwrap();
    let kind = (DiscKind::BluRay, BdVideo::Hd720p59);
    for (name, shape, capacity) in [
        ("plain", Shape::Plain, 16_000_000),
        ("trimmed", Shape::Trimmed, 14_000_000),
        ("parental", Shape::Parental, 24_000_000),
    ] {
        let project = project_of(kind, shape, capacity, (&main, &other));
        check(&dir, name, &project);
    }
}

/// M6.1639: of a 10-second title on a DVD filled up by it, the room asked for left out the sound the build decodes of its
/// video beside its picture and makes Dolby Digital (2.2 MB): 15.3 MB for 17.5 written; and with a 6-second video in
/// place of its second chapter, the alternative converted (4.2 MB), the sound of both, decoded again to be joined, and the
/// sound joined (11.1 MB): 30.1 for 44.4. An SD Blu-ray's the same: 14.9 for 17.1, and with the alternative (its sound
/// left out, 3.5 MB), 22.4 for 25.8.
#[test]
fn the_room_asked_for_holds_the_sound_of_a_dvds_title() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let sd = ("720x480", "30000/1001");
    let main = noisy(&ffmpeg, "room_noise_sd_10.mp4", sd, 10);
    let other = noisy(&ffmpeg, "room_noise_sd_6.mp4", sd, 6);
    let dir = TempDir::new("cache-sound-room-dvd").unwrap();
    for (name, kind, shape, capacity) in [
        ("dvd", DiscKind::Dvd, Shape::Plain, 8_000_000),
        ("dvd-parental", DiscKind::Dvd, Shape::Parental, 12_000_000),
        ("sd-bd", DiscKind::BluRay, Shape::Plain, 8_000_000),
        (
            "sd-bd-parental",
            DiscKind::BluRay,
            Shape::Parental,
            12_000_000,
        ),
    ] {
        let project = project_of((kind, BdVideo::Sd), shape, capacity, (&main, &other));
        check(&dir, name, &project);
    }
}

/// M6.1639: of a DVD of a timeline of sound only, a track of two clips of five seconds a minute apart (one file's first and
/// last five seconds), the room asked for in the cache holds the sound the build makes there: the file decoded once, the
/// clips joined with the silence between them, and that made Dolby Digital. It counted the file decoded and made Dolby
/// Digital for each clip, 4.3 MB of 16.0. (M6.1647: and the black the title plays, on the disc and in the cache, which was
/// not counted: of the disc, 1.85 MB of 3.49; this test looked at the cache's sound alone.)
#[test]
fn the_room_asked_for_holds_the_sound_of_clips_far_apart() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let sound = tone(&ffmpeg, "room_tone_10.m4a", 10);
    let dir = TempDir::new("cache-sound-room-apart").unwrap();
    check(&dir, "apart", &far_apart(&sound, 30_000_000));
}

/// M6.1728: of a 10-second title on a Blu-ray in 1080p that takes a rate of its own of the disc's (1080i, coded as MPEG-2 at
/// what that codec takes beside the disc's H.264; SD, at a part of it), with chapters, the room asked for counts the
/// groups of pictures the build may encode again around them (2.75 seconds of each, at most) by the title's own seconds of
/// video. They were what the title takes of the disc's target (20.8 seconds of the 1080i, 6.7 of the SD), so of three
/// chapters of the 1080i 12.1 MB were counted, not 25.1, and of two of the SD 6.1 MB, not 4.1 (the SD's build wrote 1.4 MB
/// of them; the 1080i's none, its groups being 3 pictures long). And the room asked for still holds what the build writes.
/// (M6.1737: of the title's estimate without what it counts of those groups, which the room asked for counts so, and with what
/// the title takes more or less where those make the disc lower its rate.)
#[test]
fn the_room_asked_for_counts_the_chapters_of_a_title_by_its_own_seconds() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let interlaced = noisy(
        &ffmpeg,
        "room_noise_1080_10.mp4",
        ("1920x1080", "30000/1001"),
        10,
    );
    let sd = noisy(
        &ffmpeg,
        "room_noise_sd_10.mp4",
        ("720x480", "30000/1001"),
        10,
    );
    let dir = TempDir::new("cache-chapter-room").unwrap();
    for (name, video, format, capacity, chapters) in [
        (
            "interlaced",
            &interlaced,
            BdVideo::Hd1080i59,
            32_000_000,
            &[23, 53, 73][..],
        ),
        ("sd", &sd, BdVideo::Sd480i, 9_000_000, &[33, 66][..]),
    ] {
        let mut asked = Vec::new();
        for chapters in [&[][..], chapters] {
            let mut project = Project::default();
            project.settings.kind = DiscKind::BluRay;
            project.settings.bd_video = BdVideo::Hd1080p23;
            project.settings.capacity = Capacity::Custom { bytes: capacity };
            let asset = project.add_asset(video).unwrap();
            project.assets.get_mut(&asset).unwrap().bluray_video = Some(format);
            let t = project.add_timeline(asset, None).unwrap();
            for tenths in chapters {
                let at = Tick(tenths * SECOND / 10);
                project.add_chapter(t, at, None).unwrap();
            }
            let estimate = disccraft_dvd::estimate(&project).unwrap();
            // (M6.1737: less what the estimate counts of these groups, as the room asked for has it.)
            let groups = disccraft_dvd::hd_budget(&project)
                .unwrap()
                .unwrap()
                .chapter_bytes(t);
            let bytes = estimate
                .timelines
                .iter()
                .find(|(of, _)| *of == t)
                .unwrap()
                .1
                - groups;
            let name = format!("{name}-{}", chapters.len());
            let Built {
                before,
                disc,
                transcodes,
                ..
            } = built(&dir, &name, &project);
            let written = disc + transcodes;
            for (who, writes) in &before {
                let needed = writes[0].1.saturating_add(writes[1].1);
                assert!(
                    needed >= written - written / SHORT_BY,
                    "{name}, {who}: {needed} for {disc} and {transcodes}"
                );
            }
            asked.push((before[0].1[1].1, before[1].1[1].1, bytes));
        }
        // 2.75 seconds of each chapter, of the title's 10 seconds of video (300 pictures of 29.97 a second), at its rate (and
        // M6.1737: the title at that rate).
        let (plain, with, bytes) = (asked[0], asked[1], asked[1].2);
        // `as`: the sizes are far inside the range.
        let expected =
            bytes as f64 * (chapters.len() as f64 * 2.75) / 10.01 + (bytes as f64 - plain.2 as f64);
        for (who, plain, with) in [
            ("command line", plain.0, with.0),
            ("window", plain.1, with.1),
        ] {
            let more = with.saturating_sub(plain) as f64;
            assert!(
                (more - expected).abs() <= expected / 100.0,
                "{name}, {who}: {more} more for the chapters, not {expected:.0} ({plain} without them, {with} with them)"
            );
        }
    }
}

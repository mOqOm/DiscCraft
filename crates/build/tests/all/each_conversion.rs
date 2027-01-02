//! M6.1713: what a build converts of a video is every conversion it makes of it, as each timeline that plays it converts
//! it. A DVD's (and an SD Blu-ray's titles in MPEG-2) converts a video once at each 16:9 or 4:3 of the timelines that play
//! it, and a clip of a timeline of several at the rate of its first video's own transcode setting; the transcode status,
//! the room the build asks for and Revert to Original took the first timeline's alone, at the disc's rate: a video that
//! two titles play at 4:3 and 16:9 was "Transcoded" with one of its two conversions in the cache, its room was asked for
//! one (none once that one was there), and Revert to Original left the other; a clip of a timeline of several whose first
//! video has a rate of its own stayed "Untranscoded" after Transcode Now and the build, and its room was asked for at each
//! build. A Blu-ray that encodes its titles itself encodes a clip of two titles into two streams where they differ (in SD
//! at 16:9 and 4:3, at a peak rate of each title's own), and the room was asked for one of them. ffmpeg makes the sources
//! (skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{
    BuildOptions, OutputKind, TranscodeStatus, build, revert_to_original, room, transcode_now,
    transcode_states,
};
use disccraft_project::{
    AssetId, AudioTrack, BdCodec, BdVideo, BlurayTranscode, DiscKind, Link, Project, TimelineId,
};
use disccraft_test_support::{TempDir, ffmpeg, fixtures, make_fixture};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Two seconds of `size` video at `rate` frames a second (noise over a test picture) with a tone, H.264 in an MP4 made
/// by `ffmpeg`, as the fixture `name`: a video a DVD converts.
fn source(ffmpeg: &Path, name: &str, (size, rate): (&str, &str)) -> PathBuf {
    let video = fixtures().join(name);
    make_fixture(&video, |part| {
        Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!(
                "testsrc2=size={size}:rate={rate},noise=alls=20:allf=t"
            ))
            .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
            .args([
                "-t",
                "2",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-crf",
                "20",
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
    video
}

/// The options of a folder built in `dir`, with its cache there.
fn options(dir: &Path) -> BuildOptions {
    BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    }
}

/// A disc of `kind` (an SD Blu-ray's `bd_video` and `codec`) of `video` in two timelines, the second at 16:9 (the first
/// at the disc's 4:3); with the timelines' ids.
fn two_titles(
    kind: DiscKind,
    (bd_video, codec): (BdVideo, BdCodec),
    video: &Path,
) -> (Project, AssetId, [TimelineId; 2]) {
    let mut project = Project::default();
    project.settings.kind = kind;
    project.settings.bd_video = bd_video;
    project.settings.bd_codec = codec;
    let asset = project.add_asset(video).unwrap();
    let first = project.add_timeline(asset, Some("One".into())).unwrap();
    let second = project.add_timeline(asset, Some("Two".into())).unwrap();
    project.timelines.get_mut(&second).unwrap().widescreen = Some(true);
    project.settings.first_play = Link::Timeline {
        id: first,
        chapter: 0,
    };
    (project, asset, [first, second])
}

/// `project` with the timeline `id` alone, which it starts with.
fn only(project: &Project, id: TimelineId) -> Project {
    let mut alone = project.clone();
    alone.timelines.retain(|of, _| *of == id);
    alone.settings.first_play = Link::Timeline { id, chapter: 0 };
    alone
}

/// What the build of `project` with `options` asks room for in its cache, bytes.
fn asked(project: &Project, options: &BuildOptions) -> u64 {
    room::build_writes(project, options)[1].1
}

/// The transcode status of `asset`, and the room asked for in the cache.
fn state(project: &Project, options: &BuildOptions, asset: AssetId) -> (TranscodeStatus, u64) {
    let cache = options.cache.clone().unwrap();
    let status = transcode_states(project, Some(&cache)).status[&asset];
    (status, asked(project, options))
}

/// How many converted videos the cache of `options` has.
fn converted(options: &BuildOptions) -> usize {
    let cache = options.cache.clone().unwrap();
    let Ok(entries) = std::fs::read_dir(cache) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.ends_with(".m2v") && !name.ends_with(".joined.m2v")
        })
        .count()
}

/// A DVD, and an SD Blu-ray in MPEG-2, of a video that two titles play at 4:3 and 16:9: its room is asked for both
/// conversions; with the 4:3 one in the cache it is "Untranscoded" and the room is asked for the other; Transcode Now makes
/// that, and it is "Transcoded"; the build makes neither again; Revert to Original takes both away.
#[test]
fn a_video_two_titles_convert_at_4_3_and_16_9_is_transcoded_once_both_are_made() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let video = source(
        &ffmpeg,
        "each_conversion_480.mp4",
        ("640x480", "30000/1001"),
    );
    for (kind, formats) in [
        (DiscKind::Dvd, (BdVideo::Sd, BdCodec::Auto)),
        (DiscKind::BluRay, (BdVideo::Sd, BdCodec::Mpeg2)),
    ] {
        let dir = TempDir::new("each-conversion").unwrap();
        let options = options(&dir);
        let (project, asset, [first, _]) = two_titles(kind, formats, &video);
        let alone = only(&project, first);
        let one = asked(&alone, &options);
        let both = asked(&project, &options);
        // The 4:3 one made: the 16:9 one is not.
        transcode_now(&alone, &options, None, &mut |_, _| {}).unwrap();
        let first_made = (converted(&options), state(&project, &options, asset));
        transcode_now(&project, &options, Some(asset), &mut |_, _| {}).unwrap();
        let both_made = (converted(&options), state(&project, &options, asset));
        let report = build(&project, &options).unwrap();
        let built = (converted(&options), report.warnings.len());
        let reverted = revert_to_original(&project, &options, asset).unwrap() > 0;
        let after_revert = (converted(&options), state(&project, &options, asset));
        assert_eq!(
            (both, first_made, both_made, built, reverted, after_revert),
            (
                2 * one,
                (1, (TranscodeStatus::Untranscoded, one)),
                (2, (TranscodeStatus::Transcoded, 0)),
                (2, 0),
                true,
                (0, (TranscodeStatus::Untranscoded, both))
            ),
            "{kind:?}"
        );
    }
}

/// A DVD of a timeline of two clips whose first has a rate of its own: the second is converted at that rate, and is
/// "Transcoded" once Transcode Now and the build have made it, with no room asked for it; a title of it alone too is
/// converted at the disc's rate, which its room is asked for as for that title alone, and it is "Untranscoded" until the
/// build has made that.
#[test]
fn a_clip_converted_at_its_timelines_rate_is_transcoded_once_it_is_made() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let first_video = source(
        &ffmpeg,
        "each_conversion_480.mp4",
        ("640x480", "30000/1001"),
    );
    let second_video = source(
        &ffmpeg,
        "each_conversion_480_second.mp4",
        ("640x480", "30000/1001"),
    );
    let dir = TempDir::new("each-conversion-joined").unwrap();
    let options = options(&dir);
    let mut project = Project::default();
    let first = project.add_asset(&first_video).unwrap();
    let second = project.add_asset(&second_video).unwrap();
    project.assets.get_mut(&first).unwrap().transcode_kbps = Some(3_000);
    let joined = project.add_timeline(first, Some("Joined".into())).unwrap();
    let clips = project.timelines.get_mut(&joined).unwrap();
    clips.more_video.push(second);
    project.settings.first_play = Link::Timeline {
        id: joined,
        chapter: 0,
    };
    transcode_now(&project, &options, None, &mut |_, _| {}).unwrap();
    let made = state(&project, &options, second);
    build(&project, &options).unwrap();
    let built = state(&project, &options, second);
    // And a title of the second clip alone.
    let alone = project.add_timeline(second, Some("Alone".into())).unwrap();
    let fresh = TempDir::new("each-conversion-alone").unwrap();
    let its_own = asked(&only(&project, alone), &self::options(&fresh));
    let with_alone = state(&project, &options, second);
    build(&project, &options).unwrap();
    let built_alone = state(&project, &options, second);
    assert_eq!(
        (made, built, with_alone, built_alone),
        (
            (TranscodeStatus::Transcoded, 0),
            (TranscodeStatus::Transcoded, 0),
            (TranscodeStatus::Untranscoded, its_own),
            (TranscodeStatus::Transcoded, 0)
        ),
        "{joined:?}"
    );
}

/// A Blu-ray that encodes its titles itself, of a clip that two titles encode into two streams (in SD as H.264 at 4:3
/// and 16:9; in HD at a peak rate of each title's own, as one has seven tracks of LPCM besides): the room the build asks
/// for counts both, each as its title's (the sound of the clip once, as the build makes it once).
#[test]
fn two_titles_that_encode_two_streams_of_a_clip_are_asked_room_for_both() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("each-conversion-streams").unwrap();
    let options = options(&dir);
    // (What the room asks for of the titles the Blu-ray encodes, without the rest.)
    let encoded = |project: &Project| asked(project, &options) - room::taken_out(project, &options);
    let sd = source(
        &ffmpeg,
        "each_conversion_480.mp4",
        ("640x480", "30000/1001"),
    );
    let (project, _, [first, _]) = two_titles(DiscKind::BluRay, (BdVideo::Sd, BdCodec::H264), &sd);
    let (one, both) = (encoded(&only(&project, first)), encoded(&project));
    let hd = source(
        &ffmpeg,
        "each_conversion_720.mp4",
        ("1280x720", "60000/1001"),
    );
    let (mut project, asset, [first, second]) =
        two_titles(DiscKind::BluRay, (BdVideo::Hd720p59, BdCodec::Auto), &hd);
    project.assets.get_mut(&asset).unwrap().bluray_transcode = Some(BlurayTranscode {
        kbps: 30_000,
        max_kbps: 40_000,
        preset: String::new(),
        quality: disccraft_project::BEST_QUALITY,
        mode: disccraft_project::TranscodeMode::Vbr,
    });
    let sound = disccraft_test_support::fixtures().join("each_conversion_tone.wav");
    make_fixture(&sound, |part| {
        Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("sine=frequency=300:sample_rate=48000")
            .args(["-t", "2", "-ac", "2", "-c:a", "pcm_s16le", "-f", "wav"])
            .arg(part)
            .status()
            .is_ok_and(|status| status.success())
    })
    .unwrap();
    let tone = project.add_asset(&sound).unwrap();
    let two = project.timelines.get_mut(&second).unwrap();
    two.audio = vec![AudioTrack::of(tone); 7];
    let alone = (
        encoded(&only(&project, first)),
        encoded(&only(&project, second)),
    );
    assert_eq!(
        (both, encoded(&project)),
        (2 * one, alone.0 + alone.1),
        "{alone:?}"
    );
}

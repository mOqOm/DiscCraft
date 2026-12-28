//! M6.185 check: a timeline whose Audio 1 is its video file's own sound (as a timeline made from a video with sound
//! now lays it out, like Encore) builds the same DVD title as one that plays the video's sound without a track:
//! MPEG-2 video and one AC-3 audio stream, read by ffprobe when ffmpeg is installed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{BuildOptions, OutputKind, build};
use disccraft_project::{AudioTrack, Link, Project};
use disccraft_test_support::{ffmpeg, ffprobe, fixtures};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Two seconds of a small H.264 picture with AAC sound in an MP4 (transcoded by the build).
fn video_with_sound(ffmpeg: &Path) -> PathBuf {
    let video = fixtures().join("sound_track.mp4");
    if video.is_file() {
        return video;
    }
    std::fs::create_dir_all(fixtures()).unwrap();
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

/// The audio and video streams of the title's VOB as "codec,type" lines (the navigation packets left out).
/// The samples of audio stream `stream` of `file`, made mono.
fn samples(ffmpeg: &Path, file: &Path, stream: usize) -> Vec<i16> {
    let out = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args([
            "-map",
            &format!("0:a:{stream}"),
            "-ac",
            "1",
            "-f",
            "s16le",
            "-",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes(*pair))
        .collect()
}

/// The bit rates of the audio streams of `file`, in their order.
fn bit_rates(ffprobe: &Path, file: &Path) -> Vec<u64> {
    let out = Command::new(ffprobe)
        .args(["-v", "error", "-select_streams", "a"])
        .args(["-show_entries", "stream=bit_rate", "-of", "csv=p=0"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.trim().trim_end_matches(',').parse().ok())
        .collect()
}

fn streams(ffprobe: &Path, vob: &Path) -> Vec<String> {
    let out = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name,codec_type",
        ])
        .args(["-of", "csv=p=0"])
        .arg(vob)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut lines: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|line| line.trim().trim_end_matches(',').to_owned())
        .filter(|line| line.ends_with(",audio") || line.ends_with(",video"))
        .collect();
    lines.sort();
    lines
}

#[test]
fn the_videos_own_sound_as_audio_1_builds_like_the_implicit_soundtrack() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg / ffprobe not found; skipping");
        return;
    };
    let video = video_with_sound(&ffmpeg);
    let dir = std::env::temp_dir().join(format!("disccraft-sound-track-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let mut built = Vec::new();
    for explicit in [false, true] {
        let mut project = Project::default();
        let v = project.add_asset(&video).unwrap();
        let t = project.add_timeline(v, Some("Main".to_string())).unwrap();
        if explicit {
            project.timeline_mut(t).unwrap().audio.push(AudioTrack {
                more: Vec::new(),
                asset: v,
                stream: 0,
                language: String::new(),
                start: 0,
                trim_start: 0,
                trim_end: None,
                end_gap: 0,
            });
        }
        project.settings.first_play = Link::Timeline { id: t, chapter: 0 };
        let out = dir.join(if explicit { "explicit" } else { "implicit" });
        let report = build(
            &project,
            &BuildOptions {
                output: OutputKind::Folder,
                path: out.clone(),
                // One cache: the second build reuses the picture's transcode.
                cache: Some(dir.join("cache")),
                audio_language: Some("en".to_owned()),
                project_cache: None,
            },
        )
        .unwrap();
        assert_eq!(report.titles, 1);
        built.push(streams(
            &ffprobe,
            &out.join("VIDEO_TS").join("VTS_01_1.VOB"),
        ));
    }
    let expected = vec!["ac3,audio".to_owned(), "mpeg2video,video".to_owned()];
    assert_eq!(built.first(), Some(&expected), "the implicit soundtrack");
    assert_eq!(
        built.get(1),
        Some(&expected),
        "the video's sound as Audio 1"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// M6.378: a title of two clips with sound and no audio tracks (as made before M6.361, or with its tracks taken
/// away) plays the clips' own sound on the disc too, as in the preview: one AC-3 stream, as long as the two clips.
#[test]
fn a_title_of_two_clips_without_tracks_has_their_sound() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg / ffprobe not found; skipping");
        return;
    };
    let video = video_with_sound(&ffmpeg);
    let mut project = Project::default();
    let asset = project.add_asset(&video).unwrap();
    let timeline = project
        .add_timeline(asset, Some("Two".to_string()))
        .unwrap();
    // The second clip right after the first (two seconds of 29.97 is about 60 frames).
    let frame = 8_475_667_200_i64;
    let _ = project
        .append_timeline_video(timeline, asset, disccraft_project::Tick(60 * frame))
        .unwrap();
    project.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    // The build sees a track of the two clips' sounds, the second at the join.
    let built = disccraft_dvd::with_clip_sounds(&project);
    let track = built
        .timeline(timeline)
        .and_then(|found| found.audio.first())
        .unwrap();
    let starts: Vec<u32> = track.clips().iter().map(|(_, clip)| clip.start).collect();
    // The first clip's length as the timeline counts it (its seconds at 29.97).
    let length =
        (disccraft_transcode::probe_video(&video).unwrap().seconds * 30_000.0 / 1001.0).round();
    assert_eq!(starts, [0, length as u32]);

    let dir = std::env::temp_dir().join(format!("disccraft-two-clips-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    };
    build(&project, &options).unwrap();
    let vob = dir.join("disc/VIDEO_TS/VTS_01_1.VOB");
    assert_eq!(streams(&ffprobe, &vob), ["ac3,audio", "mpeg2video,video"]);
    let duration = Command::new(&ffprobe)
        .args(["-v", "error", "-select_streams", "a:0", "-show_entries"])
        .args(["format=duration", "-of", "csv=p=0"])
        .arg(&vob)
        .output()
        .unwrap();
    let seconds: f64 = String::from_utf8_lossy(&duration.stdout)
        .trim()
        .parse()
        .unwrap_or(0.0);
    assert!((3.8..4.4).contains(&seconds), "{seconds}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// M6.1357: an audio track whose clips were all taken off (Encore keeps it) is a sound stream of the title, in its place
/// and silent: a moment of Dolby Digital (M6.1358: Encore CS6's, 1.28 seconds at 128 kbit/s). Without it a build stopped
/// with "referenced asset does not exist", and so did the estimate.
#[test]
fn an_empty_audio_track_is_a_moment_of_silence() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg / ffprobe not found; skipping");
        return;
    };
    let video = video_with_sound(&ffmpeg);
    let dir = disccraft_test_support::TempDir::new("empty-track").unwrap();
    let mut project = Project::default();
    let v = project.add_asset(&video).unwrap();
    let t = project.add_timeline(v, Some("Main".to_string())).unwrap();
    let mut empty = AudioTrack::empty();
    empty.language = "ja".to_owned();
    project.timeline_mut(t).unwrap().audio = vec![empty, AudioTrack::of(v)];
    project.settings.first_play = Link::Timeline { id: t, chapter: 0 };
    assert!(disccraft_dvd::build_stops(&project).is_empty());
    assert!(disccraft_dvd::estimate(&project).is_ok());
    let out = dir.join("out");
    let report = build(
        &project,
        &BuildOptions {
            output: OutputKind::Folder,
            path: out.clone(),
            cache: Some(dir.join("cache")),
            audio_language: Some("en".to_owned()),
            project_cache: None,
        },
    )
    .unwrap();
    assert_eq!(report.titles, 1);
    let vob = out.join("VIDEO_TS").join("VTS_01_1.VOB");
    assert_eq!(
        streams(&ffprobe, &vob),
        ["ac3,audio", "ac3,audio", "mpeg2video,video"]
    );
    // The first stream is the empty track's: 1.28 seconds of silence (40 frames of 1,536 samples) at 128 kbit/s; the
    // second plays the sine to the end.
    let silence = samples(&ffmpeg, &vob, 0);
    assert_eq!(silence.len(), 40 * 1_536);
    assert!(silence.iter().all(|sample| *sample == 0));
    assert_eq!(bit_rates(&ffprobe, &vob).first().copied(), Some(128_000));
    let sine = samples(&ffmpeg, &vob, 1);
    assert!(sine.len() > 90_000, "{}", sine.len());
    assert!(sine.iter().any(|sample| sample.unsigned_abs() > 1_000));

    // A Blu-ray Disc too: two Dolby Digital streams beside the video.
    project.settings.kind = disccraft_project::DiscKind::BluRay;
    let out = dir.join("bd");
    let _ = build(
        &project,
        &BuildOptions {
            output: OutputKind::Folder,
            path: out.clone(),
            cache: Some(dir.join("bd-cache")),
            audio_language: Some("en".to_owned()),
            project_cache: None,
        },
    )
    .unwrap();
    let m2ts = std::fs::read_dir(out.join("BDMV").join("STREAM"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .max_by_key(|path| std::fs::metadata(path).map_or(0, |found| found.len()))
        .unwrap();
    // (ffprobe tells a transport stream's streams once more under its program.)
    let found = streams(&ffprobe, &m2ts);
    let count = |kind: &str| found.iter().filter(|line| *line == kind).count();
    assert_eq!(
        count("ac3,audio"),
        2 * count("mpeg2video,video"),
        "{found:?}"
    );
    assert!(count("mpeg2video,video") > 0, "{found:?}");
}

/// M6.1358: a timeline with nothing on it is built, as Encore CS6 builds it (docs/encore-behavior.md 9.97): its title is
/// 1.28 seconds of black (38 frames of NTSC) with 1.28 seconds of silent Dolby Digital at 128 kbit/s.
/// Its build stopped with "has no video".
#[test]
fn an_empty_timeline_is_a_moment_of_black_and_silence() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg / ffprobe not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("empty-timeline").unwrap();
    let mut project = Project::default();
    let t = project
        .add_empty_timeline(Some("Nothing".to_owned()))
        .unwrap();
    project.settings.first_play = Link::Timeline { id: t, chapter: 0 };
    assert_eq!(disccraft_dvd::build_stops(&project), []);
    assert!(disccraft_dvd::estimate(&project).is_ok());
    let out = dir.join("out");
    let report = build(
        &project,
        &BuildOptions {
            output: OutputKind::Folder,
            path: out.clone(),
            cache: Some(dir.join("cache")),
            audio_language: Some("en".to_owned()),
            project_cache: None,
        },
    )
    .unwrap();
    assert_eq!(report.titles, 1);
    let vob = out.join("VIDEO_TS").join("VTS_01_1.VOB");
    assert_eq!(streams(&ffprobe, &vob), ["ac3,audio", "mpeg2video,video"]);
    let silence = samples(&ffmpeg, &vob, 0);
    assert_eq!(silence.len(), 40 * 1_536);
    assert!(silence.iter().all(|sample| *sample == 0));
    assert_eq!(bit_rates(&ffprobe, &vob), [128_000]);
    // The black: 38 frames (Encore's end cell is not made: docs/encore-behavior.md 10.1).
    let frames = Command::new(&ffprobe)
        .args(["-v", "error", "-select_streams", "v", "-count_frames"])
        .args(["-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"])
        .arg(&vob)
        .output()
        .unwrap();
    let frames = String::from_utf8_lossy(&frames.stdout).trim().to_owned();
    assert_eq!(frames.trim_end_matches(','), "38");

    // A Blu-ray Disc too (Encore's has a frame of black and no sound: DiscCraft's is the DVD's title).
    project.settings.kind = disccraft_project::DiscKind::BluRay;
    let out = dir.join("bd");
    let _ = build(
        &project,
        &BuildOptions {
            output: OutputKind::Folder,
            path: out.clone(),
            cache: Some(dir.join("bd-cache")),
            audio_language: Some("en".to_owned()),
            project_cache: None,
        },
    )
    .unwrap();
    assert!(out.join("BDMV").join("index.bdmv").is_file());
}

//! M6.1455: a recording whose sound moved to another PID on the way, heard as one (`JoinedSounds`, M6.1449), goes on a DVD and
//! a Blu-ray with all of its sound: Dolby Digital of one form as it is, the frames of both streams one after the other (the
//! first stream's alone went on, silent after the move); of two forms (5.1, then stereo) converted, all of it in 5.1. The check
//! counts each as the build makes it. A file that nothing says so of goes on as before. M6.1456: a build hears it so where the
//! project's video says so (`sync_media_choices`). ffmpeg makes the recordings; skipped without it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use disccraft_dvd::{
    TitleAudio, TitleStreams, load_title_streams, timeline_rates, with_clip_sounds,
};
use disccraft_project::{DiscKind, Project, VideoStandard};
use disccraft_psmux::es::Ac3Stream;
use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::JoinedSounds;

/// How long a part is (seconds).
const PART: u32 = 2;

/// A sound of a part: its tone, channels and bit rate (kbit/s), in Dolby Digital.
#[derive(Clone, Copy)]
struct Sound {
    pitch: u32,
    channels: u32,
    kbps: u32,
}

/// Stereo of `pitch` at 192 kbit/s.
const fn stereo(pitch: u32) -> Sound {
    Sound {
        pitch,
        channels: 2,
        kbps: 192,
    }
}

fn run(ffmpeg: &Path, args: &[&str]) {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y"])
        .args(args)
        .status();
    assert!(status.unwrap().success(), "{args:?}");
}

/// A part of PAL pictures (whose frames end where the part does) and of `sound` in a transport stream, made with `more`
/// options.
fn part(ffmpeg: &Path, path: &Path, sound: Sound, more: &[&str]) -> Vec<u8> {
    let picture = format!("testsrc2=s=720x576:r=25:d={PART}");
    let tone = format!("sine=f={}:r=48000:d={PART}", sound.pitch);
    let (channels, kbps) = (sound.channels.to_string(), format!("{}k", sound.kbps));
    let coded = "-map 0:v -map 1:a -c:v mpeg2video -b:v 6M -maxrate 8M -bufsize 1835k -g 12 -bf 0 -aspect 4:3 -c:a ac3";
    let coded: Vec<&str> = coded.split(' ').collect();
    let sound = ["-ac", &channels, "-b:a", &kbps];
    let inputs = ["-f", "lavfi", "-i", &picture, "-f", "lavfi", "-i", &tone];
    let out = ["-f", "mpegts", path.to_str().unwrap()];
    run(ffmpeg, &[&inputs[..], &coded, &sound, more, &out].concat());
    std::fs::read(path).unwrap()
}

/// A recording of a part of `first`, then one of `then` on another PID whose tables are of the next version and whose times go
/// on from the first's.
fn recording(ffmpeg: &Path, dir: &Path, name: &str, first: Sound, then: Sound) -> PathBuf {
    let one = part(ffmpeg, &dir.join("first.ts"), first, &[]);
    // (ffmpeg starts the pictures of a stream that it gives an offset a frame sooner.)
    let offset = format!("{PART}.04");
    let options = [
        "-output_ts_offset",
        &offset,
        "-tables_version",
        "1",
        "-streamid",
        "1:0x102",
    ];
    let other = part(ffmpeg, &dir.join("then.ts"), then, &options);
    let path = dir.join(name);
    std::fs::write(&path, [one, other].concat()).unwrap();
    path
}

/// A project of a disc of `kind` with a PAL title of the file `path`.
fn project_of(path: &Path, kind: DiscKind) -> Project {
    let mut project = Project::default();
    project.settings.kind = kind;
    project.settings.standard = VideoStandard::Pal;
    let video = project.add_asset(path).unwrap();
    let _ = project.add_timeline(video, None).unwrap();
    project
}

/// The one title of `project` as a build makes it.
fn title(project: &Project, dir: &Path) -> TitleStreams {
    let cache = dir.join("cache");
    let mut titles =
        load_title_streams(&with_clip_sounds(project), &cache, &mut |_, _| {}).unwrap();
    titles.remove(0)
}

/// The Dolby Digital of the first track of `title`, its bytes, and its sound decoded by `ffmpeg`: the left side, 48 kHz from
/// the title's first picture.
fn sound<'a>(
    ffmpeg: &Path,
    title: &'a TitleStreams,
    dir: &Path,
) -> (&'a Ac3Stream, Vec<u8>, Vec<f32>) {
    let TitleAudio::Ac3 { stream, data, .. } = &title.audio[0] else {
        panic!("{:?}", title.audio[0]);
    };
    let bytes = data.bytes(0..data.len()).unwrap();
    let (coded, pcm) = (dir.join("title.ac3"), dir.join("title.pcm"));
    std::fs::write(&coded, &bytes).unwrap();
    let (from, to) = (coded.to_str().unwrap(), pcm.to_str().unwrap());
    run(
        ffmpeg,
        &["-i", from, "-ac", "2", "-ar", "48000", "-f", "s16le", to],
    );
    let late = (stream.frames[0].pts - title.first_pts) * 48_000 / 27_000_000;
    let mut samples = vec![0.0; usize::try_from(late.max(0)).unwrap()];
    let decoded = std::fs::read(&pcm).unwrap();
    let left = decoded.as_chunks::<2>().0.iter().step_by(2);
    samples.extend(left.map(|sample| f32::from(i16::from_le_bytes(*sample)) / 32_768.0));
    (stream, bytes, samples)
}

/// Whether every Dolby Digital frame of `stream` (whose bytes are `bytes`) is one of the sound streams' of `path`, or a silent
/// one of their form.
fn is_not_converted(
    ffmpeg: &Path,
    (stream, bytes): (&Ac3Stream, &[u8]),
    path: &Path,
    dir: &Path,
) -> bool {
    let mut own = Vec::new();
    for number in 0..2 {
        let out = dir.join(format!("own{number}.ac3"));
        let map = format!("0:a:{number}");
        let (from, to) = (path.to_str().unwrap(), out.to_str().unwrap());
        run(
            ffmpeg,
            &["-i", from, "-map", &map, "-c", "copy", "-f", "ac3", to],
        );
        own.extend(std::fs::read(&out).unwrap());
    }
    let silent =
        disccraft_ac3enc::silent_frame(stream.acmod, stream.lfe, stream.bit_rate_kbps).unwrap();
    let mut frames = stream
        .frames
        .iter()
        .map(|frame| &bytes[frame.offset..frame.offset + frame.len]);
    frames.all(|frame| frame == silent || own.chunks_exact(silent.len()).any(|own| own == frame))
}

/// How loud `frequency` is in the half second of `samples` (48 kHz) from `seconds` on.
fn level(samples: &[f32], seconds: f64, frequency: u32) -> f64 {
    const LENGTH: usize = 24_000;
    let from = (seconds * 48_000.0) as usize;
    let step = std::f64::consts::TAU * f64::from(frequency) / 48_000.0;
    let (mut re, mut im) = (0.0, 0.0);
    for at in 0..LENGTH {
        let sample = f64::from(samples.get(from + at).copied().unwrap_or(0.0));
        re += sample * (step * at as f64).cos();
        im += sample * (step * at as f64).sin();
    }
    2.0 * re.hypot(im) / LENGTH as f64
}

/// Whether `samples` have the tone `pitch` alone in the half second from `seconds` on (`None`: they are silent there).
fn has_tone(samples: &[f32], seconds: f64, pitch: Option<u32>) -> bool {
    let loud = |tone: u32| level(samples, seconds, tone) > 0.02;
    [400, 700]
        .iter()
        .all(|tone| loud(*tone) == (Some(*tone) == pitch))
}

/// The audio bit rate the check counts for the one title of the DVD `project` (bit/s), whose video goes on it as it is.
fn counted(project: &Project) -> u32 {
    assert!(disccraft_dvd::asset_goes_as_is(
        project,
        project.timelines.values().next().unwrap().video
    ));
    timeline_rates(project)[0].audio
}

#[test]
fn dolby_digital_that_moved_goes_on_as_it_is_all_of_it() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    for kind in [DiscKind::Dvd, DiscKind::BluRay] {
        let dir = TempDir::new(&format!("moved-sound-{kind:?}")).unwrap();
        let path = recording(&ffmpeg, &dir, "moved.ts", stereo(400), stereo(700));
        let project = project_of(&path, kind);
        // As before: the first stream's, silent after the move.
        let (_, _, before) = sound(&ffmpeg, &title(&project, &dir), &dir);
        assert!(has_tone(&before, 0.5, Some(400)), "{kind:?}");
        assert!(has_tone(&before, 2.5, None), "{kind:?}");
        // Heard as one: both streams' frames, as they are.
        let joined = JoinedSounds::new();
        joined.set(vec![path.clone()]);
        let built = title(&project, &dir);
        let (stream, bytes, heard) = sound(&ffmpeg, &built, &dir);
        assert!(has_tone(&heard, 0.5, Some(400)), "{kind:?}");
        assert!(has_tone(&heard, 2.5, Some(700)), "{kind:?}");
        assert_eq!(
            (stream.channels, stream.bit_rate_kbps),
            (2, 192),
            "{kind:?}"
        );
        assert!(
            is_not_converted(&ffmpeg, (stream, &bytes), &path, &dir),
            "{kind:?}"
        );
        if kind == DiscKind::Dvd {
            assert_eq!(counted(&project), 192_000);
        }
        // And as before again once nothing says so.
        drop(joined);
        let (_, _, after) = sound(&ffmpeg, &title(&project, &dir), &dir);
        assert!(has_tone(&after, 2.5, None), "{kind:?}");
    }
}

#[test]
fn dolby_digital_of_two_forms_that_moved_is_converted_all_in_5_1() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let wide = Sound {
        channels: 6,
        kbps: 384,
        ..stereo(400)
    };
    for kind in [DiscKind::Dvd, DiscKind::BluRay] {
        let dir = TempDir::new(&format!("moved-sound-5-1-{kind:?}")).unwrap();
        let path = recording(&ffmpeg, &dir, "moved.ts", wide, stereo(700));
        let project = project_of(&path, kind);
        // As before: the first stream's as it is, silent after the move.
        if kind == DiscKind::Dvd {
            assert_eq!(counted(&project), 384_000);
        }
        let built = title(&project, &dir);
        let (stream, _, before) = sound(&ffmpeg, &built, &dir);
        assert_eq!(
            (stream.channels, stream.bit_rate_kbps),
            (6, 384),
            "{kind:?}"
        );
        assert!(has_tone(&before, 2.5, None), "{kind:?}");
        // Heard as one: converted, all of it in 5.1, the stereo from the front left and right.
        let joined = JoinedSounds::new();
        joined.set(vec![path.clone()]);
        let built = title(&project, &dir);
        let (stream, bytes, heard) = sound(&ffmpeg, &built, &dir);
        let five_one = disccraft_ac3enc::FIVE_ONE_KBPS;
        assert_eq!(
            (stream.channels, stream.bit_rate_kbps),
            (6, five_one),
            "{kind:?}"
        );
        assert!(has_tone(&heard, 0.5, Some(400)), "{kind:?}");
        assert!(has_tone(&heard, 2.5, Some(700)), "{kind:?}");
        assert!(
            !is_not_converted(&ffmpeg, (stream, &bytes), &path, &dir),
            "{kind:?}"
        );
        if kind == DiscKind::Dvd {
            assert_eq!(counted(&project), five_one * 1000);
        }
        drop(joined);
    }
}

#[test]
fn a_build_hears_the_sound_as_one_where_the_video_says_so() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("moved-sound-said").unwrap();
    let path = recording(&ffmpeg, &dir, "moved.ts", stereo(400), stereo(700));
    let mut project = project_of(&path, DiscKind::Dvd);
    let video = project.timelines.values().next().unwrap().video;
    project.assets.get_mut(&video).unwrap().joins_moved_sound = true;
    let joined = disccraft_dvd::sync_media_choices(&project);
    let (_, _, heard) = sound(&ffmpeg, &title(&project, &dir), &dir);
    assert!(has_tone(&heard, 2.5, Some(700)));
    // (Only while what the build holds lives.)
    drop(joined);
    let (_, _, after) = sound(&ffmpeg, &title(&project, &dir), &dir);
    assert!(has_tone(&after, 2.5, None));
}

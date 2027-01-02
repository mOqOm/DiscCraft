//! M6.1769: a recording whose Dolby Digital changes its form on the way (stereo, then 5.1 for the programme, then
//! stereo again: broadcasts have it so) goes on a DVD and a Blu-ray as one track: it is converted into one form, that
//! of the most channels, each part heard at its time; the build stopped with "inconsistent AC-3 stream" where the
//! frames of both forms are as long (it went on as it is). A part of it of one form that a title plays goes on as it
//! is, as a file of one form does; an AC-3 file whose frames change so is converted too. What is at 44.1 kHz (or 32
//! kHz) on the way is heard at its pitch and its time (M6.1776). ffmpeg makes the recordings (in a transport stream and
//! a program stream); skipped without it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use disccraft_dvd::{
    TitleAudio, TitleStreams, TranscodeStatus, ac3_change, load_title_streams, timeline_rates,
    transcode_status, with_clip_sounds,
};
use disccraft_project::{AssetId, AudioTrack, ClipTrim, DiscKind, Project, VideoStandard};
use disccraft_psmux::es::Ac3Stream;
use disccraft_test_support::{TempDir, ffmpeg};

/// How long a part is, seconds: 60 frames of 48 kHz Dolby Digital, 48 pictures of PAL.
pub(crate) const PART: f64 = 1.92;

/// A part's sound: its tone, channels, bit rate (kbit/s) and sampling frequency, in Dolby Digital.
#[derive(Clone, Copy)]
pub(crate) struct Sound {
    pub(crate) pitch: u32,
    pub(crate) channels: u32,
    pub(crate) kbps: u32,
    pub(crate) rate: u32,
}

/// Stereo of `pitch` at 384 kbit/s.
pub(crate) const fn stereo(pitch: u32) -> Sound {
    Sound {
        pitch,
        channels: 2,
        kbps: 384,
        rate: 48_000,
    }
}

/// 5.1 of `pitch` at 384 kbit/s: its frames are as long as the stereo's.
const fn five_one(pitch: u32) -> Sound {
    Sound {
        channels: 6,
        ..stereo(pitch)
    }
}

/// The tones of the parts.
pub(crate) const TONES: [u32; 3] = [400, 700, 1000];

pub(crate) fn run(ffmpeg: &Path, args: &[&str]) {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y"])
        .args(args)
        .status();
    assert!(status.unwrap().success(), "{args:?}");
}

/// The parts `parts` of Dolby Digital one after the other, in the AC-3 file `name` in `dir`.
pub(crate) fn joined(ffmpeg: &Path, dir: &Path, name: &str, parts: &[Sound]) -> PathBuf {
    let mut bytes = Vec::new();
    for (number, sound) in parts.iter().enumerate() {
        let part = dir.join(format!("{name}-{number}.ac3"));
        let tone = format!("sine=f={}:r={}:d={PART}", sound.pitch, sound.rate);
        let (channels, kbps) = (sound.channels.to_string(), format!("{}k", sound.kbps));
        let out = part.to_str().unwrap();
        run(
            ffmpeg,
            &[
                "-f", "lavfi", "-i", &tone, "-ac", &channels, "-b:a", &kbps, "-c:a", "ac3", "-f",
                "ac3", out,
            ],
        );
        bytes.extend(std::fs::read(&part).unwrap());
    }
    let path = dir.join(format!("{name}.ac3"));
    std::fs::write(&path, bytes).unwrap();
    path
}

/// PAL pictures (MPEG-2 that a disc takes as it is, each a GOP of its own: a clip may be trimmed at any) for `seconds`, with the Dolby Digital file `sound` as it is, or none, in
/// the file `name` in `dir` of ffmpeg's `format` (`mpegts`, `dvd`).
pub(crate) fn recording(
    ffmpeg: &Path,
    dir: &Path,
    name: &str,
    sound: Option<&Path>,
    seconds: f64,
    format: &str,
) -> PathBuf {
    let picture = format!("testsrc2=s=720x576:r=25:d={seconds}");
    let path = dir.join(name);
    let mut args = vec!["-f", "lavfi", "-i", &picture];
    if let Some(sound) = sound {
        args.extend([
            "-i",
            sound.to_str().unwrap(),
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-c:a",
            "copy",
        ]);
    }
    let coded = "-c:v mpeg2video -b:v 6M -maxrate 8M -bufsize 1835k -g 1 -bf 0 -aspect 4:3";
    args.extend(coded.split(' '));
    args.extend(["-f", format, path.to_str().unwrap()]);
    run(ffmpeg, &args);
    path
}

/// A project of a PAL disc of `kind` with a title of the file `path`.
pub(crate) fn project_of(path: &Path, kind: DiscKind) -> (Project, AssetId) {
    let mut project = Project::default();
    project.settings.kind = kind;
    project.settings.standard = VideoStandard::Pal;
    let video = project.add_asset(path).unwrap();
    let _ = project.add_timeline(video, None).unwrap();
    (project, video)
}

/// The one title of `project` as a build makes it.
pub(crate) fn title(project: &Project, dir: &Path) -> Result<TitleStreams, String> {
    let cache = dir.join("cache");
    load_title_streams(&with_clip_sounds(project), &cache, &mut |_, _| {})
        .map(|mut titles| titles.remove(0))
        .map_err(|err| err.to_string())
}

/// The Dolby Digital of the first track of `title`, its bytes, and its sound decoded by `ffmpeg`: the left side, 48 kHz from
/// the title's first picture.
pub(crate) fn sound<'a>(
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

/// Whether every Dolby Digital frame of `stream` (whose bytes are `bytes`) is one of the file `own`'s, or a silent one of
/// their form.
pub(crate) fn is_not_converted((stream, bytes): (&Ac3Stream, &[u8]), own: &Path) -> bool {
    let own = std::fs::read(own).unwrap();
    let silent =
        disccraft_ac3enc::silent_frame(stream.acmod, stream.lfe, stream.bit_rate_kbps).unwrap();
    let mut frames = stream
        .frames
        .iter()
        .map(|frame| &bytes[frame.offset..frame.offset + frame.len]);
    frames.all(|frame| frame == silent || own.chunks_exact(silent.len()).any(|own| own == frame))
}

/// How loud `frequency` is in the half second of `samples` (48 kHz) from `seconds` on.
pub(crate) fn level(samples: &[f32], seconds: f64, frequency: u32) -> f64 {
    level_in(samples, (seconds, 0.5), frequency)
}

/// How loud `frequency` is in the `length` seconds of `samples` (48 kHz) from `from` on.
fn level_in(samples: &[f32], (from, length): (f64, f64), frequency: u32) -> f64 {
    let (from, length) = ((from * 48_000.0) as usize, (length * 48_000.0) as usize);
    let step = std::f64::consts::TAU * f64::from(frequency) / 48_000.0;
    let (mut re, mut im) = (0.0, 0.0);
    for at in 0..length {
        let sample = f64::from(samples.get(from + at).copied().unwrap_or(0.0));
        re += sample * (step * at as f64).cos();
        im += sample * (step * at as f64).sin();
    }
    2.0 * re.hypot(im) / length as f64
}

/// Where `frequency` starts in `samples`, within a tenth of a second of `near`: where it is heard in 20 ms at half as loud
/// as it is in the half second after.
fn onset(samples: &[f32], frequency: u32, near: f64) -> Option<f64> {
    let steady = level_in(samples, (near + 0.2, 0.5), frequency);
    (0..400)
        .map(|step| near - 0.1 + f64::from(step) * 0.0005)
        .find(|at| level_in(samples, (at - 0.01, 0.02), frequency) > steady / 2.0)
}

/// The left side of the sound of the file `path` as `ffmpeg` decodes it, at 48 kHz.
fn decoded(ffmpeg: &Path, path: &Path, dir: &Path) -> Vec<f32> {
    let pcm = dir.join("decoded.pcm");
    let (from, to) = (path.to_str().unwrap(), pcm.to_str().unwrap());
    run(
        ffmpeg,
        &["-i", from, "-ac", "2", "-ar", "48000", "-f", "s16le", to],
    );
    let bytes = std::fs::read(&pcm).unwrap();
    let left = bytes.as_chunks::<2>().0.iter().step_by(2);
    left.map(|sample| f32::from(i16::from_le_bytes(*sample)) / 32_768.0)
        .collect()
}

/// The tones of [`TONES`] heard in the half second of `samples` from `seconds` on.
pub(crate) fn tones(samples: &[f32], seconds: f64) -> Vec<u32> {
    TONES
        .into_iter()
        .filter(|tone| level(samples, seconds, *tone) > 0.02)
        .collect()
}

/// What is heard of `samples` just before and after each of the times `changes` (60 ms from it, half a second), and in the
/// middle of the first part.
fn heard_around(samples: &[f32], changes: &[f64]) -> Vec<Vec<u32>> {
    let mut heard = vec![tones(samples, 0.5)];
    for change in changes {
        heard.push(tones(samples, change - 0.56));
        heard.push(tones(samples, change + 0.06));
    }
    heard
}

#[test]
fn dolby_digital_whose_form_changes_is_converted_into_one() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    for format in ["mpegts", "dvd"] {
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let case = format!("{format} {kind:?}");
            let dir = TempDir::new(&format!("changing-ac3-{format}-{kind:?}")).unwrap();
            let parts = [stereo(400), five_one(700), stereo(1000)];
            let sound = joined(&ffmpeg, &dir, "changes", &parts);
            let path = recording(
                &ffmpeg,
                &dir,
                "changes.rec",
                Some(&sound),
                3.0 * PART,
                format,
            );
            let (project, video) = project_of(&path, kind);
            // Where it changes, and from what to what.
            let change = ac3_change(&project, video).expect(&case);
            assert!((change.seconds - PART).abs() < 0.05, "{case}: {change:?}");
            let forms = [change.from, change.to]
                .map(|form| (form.acmod, form.lfe, form.kbps, form.sample_rate));
            assert_eq!(
                forms,
                [(2, false, 384, 48_000), (7, true, 384, 48_000)],
                "{case}"
            );
            // The estimate counts it converted, in 5.1.
            let five_one = disccraft_ac3enc::FIVE_ONE_KBPS;
            if kind == DiscKind::Dvd {
                assert_eq!(timeline_rates(&project)[0].audio, five_one * 1000, "{case}");
            }
            // Built: one track of 5.1, each part heard at its time.
            let built = title(&project, &dir).expect(&case);
            let (stream, bytes, heard) = self::sound(&ffmpeg, &built, &dir);
            assert_eq!(
                (stream.channels, stream.bit_rate_kbps),
                (6, five_one),
                "{case}"
            );
            assert!(!is_not_converted((stream, &bytes), &sound), "{case}");
            assert_eq!(
                heard_around(&heard, &[PART, 2.0 * PART]),
                [vec![400], vec![400], vec![700], vec![700], vec![1000]],
                "{case}"
            );
            // Its pictures go on as they are.
            let status = transcode_status(&project, None);
            assert_eq!(
                status.get(&video),
                Some(&TranscodeStatus::Unneeded),
                "{case}"
            );
            // Of sound whose frames change their length too (its bit rate), converted before as well (M6.783).
            if kind == DiscKind::Dvd {
                let lower = Sound {
                    kbps: 192,
                    ..stereo(400)
                };
                let parts = [
                    lower,
                    Sound {
                        channels: 6,
                        ..stereo(700)
                    },
                    Sound {
                        pitch: 1000,
                        ..lower
                    },
                ];
                let sound = joined(&ffmpeg, &dir, "longer", &parts);
                let path = recording(
                    &ffmpeg,
                    &dir,
                    "longer.rec",
                    Some(&sound),
                    3.0 * PART,
                    format,
                );
                let (project, video) = project_of(&path, kind);
                let change = ac3_change(&project, video).expect(&case);
                let forms = [change.from, change.to]
                    .map(|form| (form.acmod, form.lfe, form.kbps, form.sample_rate));
                assert_eq!(
                    (forms, (change.seconds - PART).abs() < 0.05),
                    ([(2, false, 192, 48_000), (7, true, 384, 48_000)], true),
                    "{case}: longer frames"
                );
                let built = title(&project, &dir).expect(&case);
                let (stream, _, heard) = self::sound(&ffmpeg, &built, &dir);
                assert_eq!(
                    (stream.channels, stream.bit_rate_kbps),
                    (6, five_one),
                    "{case}: longer frames"
                );
                assert_eq!(
                    heard_around(&heard, &[PART, 2.0 * PART]),
                    [vec![400], vec![400], vec![700], vec![700], vec![1000]],
                    "{case}: longer frames"
                );
            }
        }
    }
}

#[test]
fn a_part_of_one_form_goes_on_as_it_is() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    // The clips (the pictures they play, of 25 a second) of each case: whether they go on as they are, and in what form.
    // The sound changes at pictures 48 and 96 (1.92 and 3.84 seconds): stereo of 400, 5.1 of 700, stereo of 1000.
    let stereo_kept = Some((2, 384));
    let five_one_kept = Some((6, 384));
    let cases: [(&str, &[(u32, u32)], Option<(u8, u32)>); 9] = [
        ("in the first part", &[(12, 36)], stereo_kept),
        (
            "a picture and a half of a frame after the change, and more",
            &[(51, 90)],
            five_one_kept,
        ),
        ("from the change", &[(48, 84)], None),
        ("a picture after it", &[(49, 84)], None),
        ("two pictures after it", &[(50, 84)], None),
        ("up to the change", &[(12, 48)], None),
        ("up to three pictures before it", &[(12, 45)], stereo_kept),
        (
            "two clips of stereo with the 5.1 between",
            &[(12, 36), (108, 132)],
            stereo_kept,
        ),
        ("two clips, stereo and 5.1", &[(12, 36), (60, 84)], None),
    ];
    let tone_at = |picture: u32| TONES[usize::try_from(picture / 48).unwrap().min(2)];
    for kind in [DiscKind::Dvd, DiscKind::BluRay] {
        let dir = TempDir::new(&format!("changing-ac3-part-{kind:?}")).unwrap();
        let sound = joined(
            &ffmpeg,
            &dir,
            "changes",
            &[stereo(400), five_one(700), stereo(1000)],
        );
        let path = recording(
            &ffmpeg,
            &dir,
            "changes.ts",
            Some(&sound),
            3.0 * PART,
            "mpegts",
        );
        for (case, clips, kept) in cases {
            let case = format!("{kind:?} {case}");
            let (mut project, video) = project_of(&path, kind);
            let timeline = project.timelines.values_mut().next().unwrap();
            timeline.more_video = vec![video; clips.len() - 1];
            timeline.video_trims = (clips.iter())
                .map(|(start, end)| ClipTrim {
                    start: *start,
                    end: Some(*end),
                })
                .collect();
            assert_eq!(
                ac3_change(&project, video).is_none(),
                kept.is_some(),
                "{case}"
            );
            let built = title(&project, &dir).expect(&case);
            let (stream, bytes, heard) = self::sound(&ffmpeg, &built, &dir);
            let five_one = (6, disccraft_ac3enc::FIVE_ONE_KBPS);
            assert_eq!(
                Some((stream.channels, stream.bit_rate_kbps)),
                kept.or(Some(five_one)),
                "{case}"
            );
            assert_eq!(
                is_not_converted((stream, &bytes), &sound),
                kept.is_some(),
                "{case}"
            );
            // Each clip's sound at its time: from 60 ms after it starts, and up to 60 ms before it ends.
            let mut at = 0.0;
            for (start, end) in clips {
                let length = f64::from(end - start) / 25.0;
                assert_eq!(
                    tones(&heard, at + 0.06),
                    [tone_at(*start)],
                    "{case} at {at}"
                );
                assert_eq!(
                    tones(&heard, at + length - 0.56),
                    [tone_at(end - 1)],
                    "{case} at {at}"
                );
                at += length;
            }
            if kind == DiscKind::Dvd {
                let counted = kept.map_or(five_one.1, |(_, kbps)| kbps);
                assert_eq!(timeline_rates(&project)[0].audio, counted * 1000, "{case}");
            }
        }
        // A file of one form, all of it.
        let one = joined(&ffmpeg, &dir, "one", &[five_one(700); 2]);
        let path = recording(&ffmpeg, &dir, "one.ts", Some(&one), 2.0 * PART, "mpegts");
        let (project, video) = project_of(&path, kind);
        assert_eq!(ac3_change(&project, video), None, "{kind:?}");
        let built = title(&project, &dir).unwrap();
        let (stream, bytes, _) = self::sound(&ffmpeg, &built, &dir);
        assert_eq!(
            (stream.channels, stream.bit_rate_kbps),
            (6, 384),
            "{kind:?}"
        );
        assert!(is_not_converted((stream, &bytes), &one), "{kind:?}");
    }
}

/// The sound the user chose for the file is made of it: PCM, or Dolby Digital at a bit rate of their own; a part of one form
/// of a file whose sound changes as of a file of one form.
#[test]
fn the_sound_chosen_for_it_is_kept() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("changing-ac3-chosen").unwrap();
    let sound = joined(
        &ffmpeg,
        &dir,
        "changes",
        &[stereo(400), five_one(700), stereo(1000)],
    );
    let path = recording(
        &ffmpeg,
        &dir,
        "changes.ts",
        Some(&sound),
        3.0 * PART,
        "mpegts",
    );
    let one = joined(&ffmpeg, &dir, "one", &[stereo(400); 3]);
    let other = recording(&ffmpeg, &dir, "one.ts", Some(&one), 3.0 * PART, "mpegts");
    let made =
        |path: &Path, trim: Option<ClipTrim>, chosen: &dyn Fn(&mut disccraft_project::Asset)| {
            let (mut project, video) = project_of(path, DiscKind::Dvd);
            chosen(project.assets.get_mut(&video).unwrap());
            if let Some(trim) = trim {
                project.timelines.values_mut().next().unwrap().video_trims = vec![trim];
            }
            let built = title(&project, &dir).unwrap();
            match &built.audio[0] {
                TitleAudio::Ac3 { stream, .. } => {
                    format!("Dolby Digital {} {}", stream.channels, stream.bit_rate_kbps)
                }
                TitleAudio::Lpcm { .. } => "LPCM".to_owned(),
                other => format!("{other:?}"),
            }
        };
    let pcm = |asset: &mut disccraft_project::Asset| {
        asset.transcode_audio = disccraft_project::TranscodeAudio::Pcm
    };
    // (A DVD preset's audio bit rate, with the video's bit rate of its own.)
    let rate = |asset: &mut disccraft_project::Asset| {
        asset.transcode_kbps = Some(5_000);
        asset.transcode_audio_kbps = Some(320);
    };
    let first = Some(ClipTrim {
        start: 12,
        end: Some(36),
    });
    assert_eq!(made(&path, None, &pcm), "LPCM");
    assert_eq!(made(&path, None, &rate), "Dolby Digital 6 320");
    // Of the first part (stereo) as of the file of one form.
    for chosen in [&pcm as &dyn Fn(&mut disccraft_project::Asset), &rate] {
        assert_eq!(made(&path, first, chosen), made(&other, first, chosen));
    }
}

#[test]
fn an_ac3_file_whose_form_changes_is_converted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    for kind in [DiscKind::Dvd, DiscKind::BluRay] {
        let dir = TempDir::new(&format!("changing-ac3-file-{kind:?}")).unwrap();
        let sound = joined(
            &ffmpeg,
            &dir,
            "changes",
            &[stereo(400), five_one(700), stereo(1000)],
        );
        let path = recording(&ffmpeg, &dir, "pictures.mpg", None, 3.0 * PART, "dvd");
        let (mut project, _) = project_of(&path, kind);
        let audio = project.add_asset(&sound).unwrap();
        project
            .timelines
            .values_mut()
            .next()
            .unwrap()
            .audio
            .push(AudioTrack::of(audio));
        let change = ac3_change(&project, audio).expect("a change");
        assert!((change.seconds - PART).abs() < 0.05, "{kind:?}: {change:?}");
        let status = transcode_status(&project, None);
        assert_eq!(
            status.get(&audio),
            Some(&TranscodeStatus::Untranscoded),
            "{kind:?}"
        );
        let built = title(&project, &dir).expect("built");
        let (stream, _, heard) = self::sound(&ffmpeg, &built, &dir);
        let five_one = disccraft_ac3enc::FIVE_ONE_KBPS;
        assert_eq!(
            (stream.channels, stream.bit_rate_kbps),
            (6, five_one),
            "{kind:?}"
        );
        assert_eq!(
            heard_around(&heard, &[PART, 2.0 * PART]),
            [vec![400], vec![400], vec![700], vec![700], vec![1000]],
            "{kind:?}"
        );
        // One of one form goes on as it is.
        let one = joined(&ffmpeg, &dir, "one", &[stereo(400); 3]);
        let other = project.add_asset(&one).unwrap();
        project.timelines.values_mut().next().unwrap().audio[0] = AudioTrack::of(other);
        assert_eq!(ac3_change(&project, other), None, "{kind:?}");
        let status = transcode_status(&project, None);
        assert_eq!(
            status.get(&other),
            Some(&TranscodeStatus::Unneeded),
            "{kind:?}"
        );
    }
}

#[test]
fn dolby_digital_at_44_1_khz_on_the_way_is_heard_at_its_time() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let at = |rate, pitch| Sound {
        rate,
        ..stereo(pitch)
    };
    for rates in [
        [48_000, 44_100, 48_000],
        [44_100, 48_000, 44_100],
        [48_000, 32_000, 48_000],
    ] {
        let what = format!("{}/{}", rates[0], rates[1]);
        let dir = TempDir::new(&format!("changing-ac3-rate-{}-{}", rates[0], rates[1])).unwrap();
        let parts: Vec<Sound> = rates
            .iter()
            .zip(TONES)
            .map(|(rate, pitch)| at(*rate, pitch))
            .collect();
        let sound = joined(&ffmpeg, &dir, "rate", &parts);
        // Where ffmpeg hears each part start (a part at 44.1 kHz is a whole number of its frames, longer than 1.92 s).
        let wanted = decoded(&ffmpeg, &sound, &dir);
        let changes: Vec<f64> = (1..3)
            .map(|part| onset(&wanted, TONES[part], part as f64 * PART).expect("the change"))
            .collect();
        let seconds = wanted.len() as f64 / 48_000.0;
        let files = [
            ("ts", "mpegts"),
            ("mpg", "dvd"),
            ("mkv", "matroska"),
            ("mp4", "mp4"),
        ];
        let files = files.map(|(extension, format)| {
            let name = format!("rate.{extension}");
            let path = recording(&ffmpeg, &dir, &name, Some(&sound), seconds + 0.1, format);
            (extension, path)
        });
        let pictures = recording(&ffmpeg, &dir, "pictures.mpg", None, seconds + 0.1, "dvd");
        let mut cases: Vec<(String, Project, AssetId)> = Vec::new();
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            for (extension, path) in &files {
                let (project, video) = project_of(path, kind);
                cases.push((format!("{what} {extension} {kind:?}"), project, video));
            }
            // And as the audio track of a timeline.
            let (mut project, _) = project_of(&pictures, kind);
            let audio = project.add_asset(&sound).unwrap();
            let timeline = project.timelines.values_mut().next().unwrap();
            timeline.audio.push(AudioTrack::of(audio));
            cases.push((format!("{what} ac3 {kind:?}"), project, audio));
        }
        for (case, project, asset) in &cases {
            // Where it changes (not looked for in an MKV or MP4 file, whose sound is converted all the same, nor in an AC-3
            // file at 44.1 kHz from its start, converted for that).
            let (contained, raw) = (
                case.contains("mkv") || case.contains("mp4"),
                case.contains("ac3"),
            );
            if raw && rates[0] != 48_000 {
                assert_eq!(ac3_change(project, *asset), None, "{case}");
            } else if !contained {
                let change = ac3_change(project, *asset).expect(case);
                assert_eq!(change.to.sample_rate, rates[1], "{case}");
                assert!(
                    (change.seconds - changes[0]).abs() < 0.05,
                    "{case}: {change:?}"
                );
            }
            // Converted, to 48 kHz, each part at its pitch and from its time.
            let built = title(project, &dir).expect(case);
            let (stream, bytes, heard) = self::sound(&ffmpeg, &built, &dir);
            assert_eq!(stream.sample_rate, 48_000, "{case}");
            assert!(!is_not_converted((stream, &bytes), &sound), "{case}");
            let length = heard.len() as f64 / 48_000.0;
            assert!(length > seconds - 0.05, "{case}: {length} s, not {seconds}");
            let starts = [0.0, changes[0], changes[1]];
            for (part, tone) in TONES.iter().enumerate() {
                let loud = level(&heard, starts[part] + 0.5, *tone);
                assert!(loud > 0.05, "{case}: part {part} at {tone} Hz is {loud}");
            }
            for (part, change) in changes.iter().enumerate() {
                let off = onset(&heard, TONES[part + 1], *change).map(|found| found - change);
                assert!(
                    off.is_some_and(|off| off.abs() < 0.004),
                    "{case}: part {} starts {off:?} s off {change}",
                    part + 1
                );
            }
        }
        // Where the title plays the first part alone, it goes on as it is.
        let (_, project, video) = &mut cases[0];
        let timeline = project.timelines.values_mut().next().unwrap();
        timeline.video_trims = vec![ClipTrim {
            start: 12,
            end: Some(36),
        }];
        assert_eq!(ac3_change(project, *video), None, "{what}");
    }
}

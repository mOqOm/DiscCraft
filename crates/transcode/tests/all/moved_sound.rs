//! M6.1449: a recording whose sound moves to another PID on the way while its pictures go on (its programme map table sent
//! anew, of another version) has the sound after the move as another stream. Where a project says so (`JoinedSounds`), the
//! first stream is heard as both, one after the other, in the channels of the one with the most; the other stays as it was.
//! Two sounds that move together, one that comes in beside another that goes on, a programme whose pictures move too and two
//! sounds from the start are never one. ffmpeg makes the recordings; skipped without it.
//!
//! M6.1455: and Dolby Digital that moved goes on a disc as it is, all of it, when it is of one form.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::{
    AudioReader, Fold, JoinedSounds, SoundClip, ac3_sound, audio_stream_count, converted_channels,
    has_moved_sound, is_heard_in_another, joined_streams, write_ac3,
};

/// How long a part is (seconds).
const PART: u32 = 2;

/// A sound of a part: its tone, channels and coding.
#[derive(Clone, Copy)]
struct Sound {
    pitch: u32,
    channels: u32,
    codec: &'static str,
    rate: u32,
}

/// Dolby Digital stereo of `pitch`.
const fn ac3(pitch: u32) -> Sound {
    Sound {
        pitch,
        channels: 2,
        codec: "ac3",
        rate: 48_000,
    }
}

/// A part of pictures that go on (PAL's, whose frames end where the part does) and of `sounds`, a stream each, in a
/// transport stream, made with `more` options.
fn part(ffmpeg: &Path, path: &Path, sounds: &[Sound], more: &[&str]) -> Vec<u8> {
    let mut command = Command::new(ffmpeg);
    command.args(["-v", "error", "-y", "-f", "lavfi", "-i"]);
    command.arg(format!("testsrc2=s=720x576:r=25:d={PART}"));
    for sound in sounds {
        command.args(["-f", "lavfi", "-i"]);
        command.arg(format!("sine=f={}:r=48000:d={PART}", sound.pitch));
    }
    command.args(["-map", "0:v"]);
    for number in 1..=sounds.len() {
        command.args(["-map".to_owned(), format!("{number}:a")]);
    }
    command.args(["-c:v", "mpeg2video", "-b:v", "6M", "-g", "12", "-bf", "0"]);
    for (number, sound) in sounds.iter().enumerate() {
        command.args([format!("-c:a:{number}"), sound.codec.to_owned()]);
        command.args([format!("-ac:a:{number}"), sound.channels.to_string()]);
        command.args([format!("-ar:a:{number}"), sound.rate.to_string()]);
        command.args([format!("-b:a:{number}"), "192k".to_owned()]);
    }
    let status = command.args(more).args(["-f", "mpegts"]).arg(path).status();
    assert!(status.unwrap().success(), "{}", path.display());
    std::fs::read(path).unwrap()
}

/// A recording of a part of `first` (made with `first_more`), then one of `then` (with `then_more`) whose tables are of the
/// next version and whose times go on from the first's.
fn recording(
    ffmpeg: &Path,
    dir: &Path,
    name: &str,
    (first, first_more): (&[Sound], &[&str]),
    (then, then_more): (&[Sound], &[&str]),
) -> PathBuf {
    let one = part(ffmpeg, &dir.join("first.ts"), first, first_more);
    // (ffmpeg starts the pictures of a stream that it gives an offset a frame sooner.)
    let offset = format!("{PART}.04");
    let mut options = vec!["-output_ts_offset", &offset, "-tables_version", "1"];
    options.extend(then_more);
    let other = part(ffmpeg, &dir.join("then.ts"), then, &options);
    let path = dir.join(name);
    std::fs::write(&path, [one, other].concat()).unwrap();
    path
}

/// The sound of stream `stream` of `path` as the disc gets it in 5.1: six channels at 48 kHz, each on its own.
fn converted(path: &Path, stream: usize, out: &Path) -> Vec<Vec<f32>> {
    disccraft_transcode::transcode_audio_stream(path, stream, out, None, Fold::FiveOne).unwrap();
    let bytes = std::fs::read(out).unwrap();
    let channels = usize::from(bytes[22]);
    let data = bytes.windows(4).position(|tag| tag == b"data").unwrap() + 8;
    let samples = bytes[data..].as_chunks::<2>().0.iter();
    let samples: Vec<f32> = samples
        .map(|sample| f32::from(i16::from_le_bytes(*sample)) / 32_768.0)
        .collect();
    (0..channels)
        .map(|channel| {
            samples
                .iter()
                .skip(channel)
                .step_by(channels)
                .copied()
                .collect()
        })
        .collect()
}

/// The Dolby Digital of stream `stream` of `path` as it goes on a disc as it is (all of it), decoded by `ffmpeg`: the left
/// side (48 kHz).
fn taken_out(ffmpeg: &Path, path: &Path, stream: usize, out: &Path) -> Vec<f32> {
    let clip = SoundClip {
        path,
        stream,
        at: 0,
        from: 0,
        to: None,
        moved: None,
    };
    let _ = write_ac3(&[clip], out).unwrap();
    let pcm = out.with_extension("pcm");
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(out)
        .args(["-ac", "2", "-ar", "48000", "-f", "s16le"])
        .arg(&pcm)
        .status();
    assert!(status.unwrap().success());
    let bytes = std::fs::read(&pcm).unwrap();
    let samples = bytes.as_chunks::<2>().0.iter().step_by(2);
    samples
        .map(|sample| f32::from(i16::from_le_bytes(*sample)) / 32_768.0)
        .collect()
}

/// The sound of stream `stream` of `path` heard in stereo, the left side (48 kHz).
fn heard(path: &Path, stream: usize) -> Vec<f32> {
    let reader = AudioReader::open_stream(path, stream).unwrap();
    let frames = usize::try_from(2 * PART * 48_000).unwrap();
    let stereo = reader.read_stereo(0, frames, 48_000).unwrap();
    stereo.iter().step_by(2).copied().collect()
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
    let tones = [400, 500, 700];
    let loud = |tone: u32| level(samples, seconds, tone) > 0.02;
    tones
        .iter()
        .all(|tone| loud(*tone) == (Some(*tone) == pitch))
}

/// The quietest stretch of 20 ms of `samples` from `from` to `to` (seconds), as the loudest sample in it.
fn quietest(samples: &[f32], from: f64, to: f64) -> f32 {
    let (from, to) = ((from * 48_000.0) as usize, (to * 48_000.0) as usize);
    samples[from..to]
        .chunks(960)
        .map(|stretch| {
            stretch
                .iter()
                .fold(0.0_f32, |most, sample| most.max(sample.abs()))
        })
        .fold(f32::MAX, f32::min)
}

#[test]
fn sound_that_moved_is_heard_as_one_where_the_project_says_so() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    let dir = TempDir::new("moved-sound").unwrap();
    let path = recording(
        &ffmpeg,
        &dir,
        "moved.ts",
        (&[ac3(400)], &[]),
        (&[ac3(700)], &["-streamid", "1:0x102"]),
    );
    assert!(has_moved_sound(&path));
    // As it was: two streams, each silent half the time.
    assert_eq!(audio_stream_count(&path), 2);
    let once = heard(&path, 0);
    assert!(has_tone(&once, 0.5, Some(400)));
    assert!(has_tone(&once, 2.5, None));
    assert!(!is_heard_in_another(&path, 1));
    // Heard as one: the first stream has both, one after the other, with no gap; the second is as it was.
    let joined = JoinedSounds::new();
    joined.set(vec![path.clone()]);
    assert_eq!(audio_stream_count(&path), 2);
    let first = heard(&path, 0);
    assert!(has_tone(&first, 0.5, Some(400)));
    assert!(has_tone(&first, 2.5, Some(700)));
    let second = heard(&path, 1);
    assert!(has_tone(&second, 0.5, None));
    assert!(has_tone(&second, 2.5, Some(700)));
    // Each sample is the first's up to where the second starts, then the second's.
    let starts = second.iter().position(|sample| sample.abs() > 0.0).unwrap();
    assert!((1.9..2.1).contains(&(starts as f64 / 48_000.0)), "{starts}");
    assert_eq!(first[..starts], once[..starts]);
    assert_eq!(first[starts..], second[starts..]);
    assert!(is_heard_in_another(&path, 1));
    assert!(!is_heard_in_another(&path, 0));
    assert_eq!(joined_streams(&path), [[0, 1]]);
    assert_eq!(converted_channels(&path, 0), 2);
    let disc = converted(&path, 0, &dir.join("joined.wav"));
    assert!(has_tone(&disc[0], 2.5, Some(700)));
    // And as it was again once nothing says so.
    drop(joined);
    assert!(has_tone(&heard(&path, 0), 2.5, None));
    assert!(!is_heard_in_another(&path, 1));
    assert!(joined_streams(&path).is_empty());
}

#[test]
fn dolby_digital_that_moved_goes_on_a_disc_as_it_is_all_of_it() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    let dir = TempDir::new("moved-sound-as-it-is").unwrap();
    let path = recording(
        &ffmpeg,
        &dir,
        "moved.ts",
        (&[ac3(400)], &[]),
        (&[ac3(700)], &["-streamid", "1:0x102"]),
    );
    // As it was: the first stream's frames, up to the move.
    let form = ac3_sound(&path, 0);
    assert!(form.is_some());
    let taken = taken_out(&ffmpeg, &path, 0, &dir.join("once.ac3"));
    assert!(has_tone(&taken, 0.5, Some(400)));
    assert!(has_tone(&taken, 2.5, None));
    // Heard as one, of one form: the frames of both streams, one after the other. (They were left out.)
    let joined = JoinedSounds::new();
    joined.set(vec![path.clone()]);
    assert_eq!(ac3_sound(&path, 0), form);
    assert_eq!(ac3_sound(&path, 1), form);
    let taken = taken_out(&ffmpeg, &path, 0, &dir.join("joined.ac3"));
    assert!(has_tone(&taken, 0.5, Some(400)));
    assert!(has_tone(&taken, 2.5, Some(700)));
    drop(joined);
}

#[test]
fn stereo_after_5_1_comes_out_of_the_front_left_and_right() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    let dir = TempDir::new("moved-sound-channels").unwrap();
    let wide = Sound {
        channels: 6,
        ..ac3(400)
    };
    let path = recording(
        &ffmpeg,
        &dir,
        "moved.ts",
        (&[wide], &[]),
        (&[ac3(700)], &["-streamid", "1:0x102"]),
    );
    assert!(has_moved_sound(&path));
    assert_eq!(converted_channels(&path, 1), 2);
    assert!(ac3_sound(&path, 0).is_some());
    let joined = JoinedSounds::new();
    joined.set(vec![path.clone()]);
    assert_eq!(converted_channels(&path, 0), 6);
    // (M6.1455: Dolby Digital of two forms is converted.)
    assert!(ac3_sound(&path, 0).is_none());
    assert!(ac3_sound(&path, 1).is_some());
    let disc = converted(&path, 0, &dir.join("joined.wav"));
    assert_eq!(disc.len(), 6);
    // (ffmpeg puts one channel into the centre of 5.1.)
    assert!(has_tone(&disc[2], 0.5, Some(400)));
    for channel in [0, 1] {
        assert!(has_tone(&disc[channel], 2.5, Some(700)), "{channel}");
    }
    for channel in 2..6 {
        assert!(has_tone(&disc[channel], 2.5, None), "{channel}");
    }
}

#[test]
fn sound_of_another_coding_and_rate_is_heard_on_too() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    let dir = TempDir::new("moved-sound-coding").unwrap();
    let mpeg = Sound {
        codec: "mp2",
        rate: 44_100,
        ..ac3(700)
    };
    let path = recording(
        &ffmpeg,
        &dir,
        "moved.ts",
        (&[ac3(400)], &[]),
        (&[mpeg], &["-streamid", "1:0x102"]),
    );
    assert!(has_moved_sound(&path));
    let joined = JoinedSounds::new();
    joined.set(vec![path.clone()]);
    let first = heard(&path, 0);
    assert!(has_tone(&first, 0.5, Some(400)));
    assert!(has_tone(&first, 2.5, Some(700)));
    // (M6.1455: Dolby Digital that goes on as MPEG audio is converted.)
    assert!(ac3_sound(&path, 0).is_none());
    assert!(
        quietest(&first, 0.1, 3.9) > 0.05,
        "{}",
        quietest(&first, 0.1, 3.9)
    );
}

#[test]
fn sounds_heard_at_the_same_time_are_never_one() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    let dir = TempDir::new("moved-sound-not").unwrap();
    let none = |path: &Path| {
        let joined = JoinedSounds::new();
        joined.set(vec![path.to_path_buf()]);
        assert!(!has_moved_sound(path), "{}", path.display());
        assert!((0..audio_stream_count(path)).all(|stream| !is_heard_in_another(path, stream)));
    };
    // Two languages that move together: which goes on in which is not sure.
    none(&recording(
        &ffmpeg,
        &dir,
        "two.ts",
        (&[ac3(400), ac3(500)], &[]),
        (
            &[ac3(400), ac3(500)],
            &["-streamid", "1:0x103", "-streamid", "2:0x104"],
        ),
    ));
    // Another sound that comes in beside one that goes on.
    none(&recording(
        &ffmpeg,
        &dir,
        "added.ts",
        (&[ac3(400)], &[]),
        (&[ac3(400), ac3(700)], &[]),
    ));
    // The programme's pictures move as well.
    none(&recording(
        &ffmpeg,
        &dir,
        "all.ts",
        (&[ac3(400)], &[]),
        (&[ac3(700)], &["-mpegts_start_pid", "0x200"]),
    ));
    // Two sounds from the start.
    let both = dir.join("both.ts");
    let _ = part(&ffmpeg, &both, &[ac3(400), ac3(700)], &[]);
    none(&both);
}

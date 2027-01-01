//! M6.1776: Dolby Digital whose sampling frequency changes on the way (48 kHz, then 44.1 kHz, then 48 kHz, as a
//! recording's may, the other way round, and 32 kHz on the way) is heard as ffmpeg decodes it: each part at its own
//! pitch and from its own time, in a raw AC-3 file, a transport stream, a program stream, an MKV and an MP4 file. The
//! parts at another rate than the first one's were heard as if they were at that one (8.8 % high or low), broken up in
//! the files with pictures, and a raw AC-3 file was as long as its frames at the first rate. ffmpeg makes the files and
//! decodes them for the comparison; skipped without it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::{AudioReader, probe_audio_seconds};

/// How long a part is asked to be, seconds (at 44.1 kHz ffmpeg makes it a whole number of frames longer).
const PART: f64 = 1.92;
/// The tones of the parts.
const TONES: [u32; 3] = [400, 700, 1000];

fn run(ffmpeg: &Path, args: &[&str]) {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y"])
        .args(args)
        .status();
    assert!(status.unwrap().success(), "{args:?}");
}

/// Stereo Dolby Digital at 192 kbit/s of the tones of [`TONES`] one after the other, each part at its rate of `rates`, in
/// the AC-3 file `name` in `dir`.
fn joined(ffmpeg: &Path, dir: &Path, name: &str, rates: [u32; 3]) -> PathBuf {
    let mut bytes = Vec::new();
    for (number, (rate, tone)) in rates.iter().zip(TONES).enumerate() {
        let part = dir.join(format!("{name}-{number}.ac3"));
        let sine = format!("sine=f={tone}:r={rate}:d={PART}");
        let out = part.to_str().unwrap();
        let args = [
            "-f", "lavfi", "-i", &sine, "-ac", "2", "-b:a", "192k", "-c:a", "ac3", "-f", "ac3", out,
        ];
        run(ffmpeg, &args);
        bytes.extend(std::fs::read(&part).unwrap());
    }
    let path = dir.join(format!("{name}.ac3"));
    std::fs::write(&path, bytes).unwrap();
    path
}

/// PAL pictures for as long as the sound, with the Dolby Digital file `sound` as it is, in the file `name` in `dir` of
/// ffmpeg's `format`.
fn contained(ffmpeg: &Path, dir: &Path, sound: &Path, (name, format): (&str, &str)) -> PathBuf {
    let path = dir.join(name);
    let picture = format!("testsrc2=s=720x576:r=25:d={}", 3.0 * PART + 0.2);
    let mut args = vec!["-f", "lavfi", "-i", &picture, "-i", sound.to_str().unwrap()];
    args.extend(["-map", "0:v", "-map", "1:a", "-c:a", "copy", "-shortest"]);
    args.extend("-c:v mpeg2video -b:v 4M -g 12 -aspect 4:3".split(' '));
    args.extend(["-f", format, path.to_str().unwrap()]);
    run(ffmpeg, &args);
    path
}

/// The left side of the sound of `path` as ffmpeg decodes it, at 48 kHz.
fn decoded(ffmpeg: &Path, path: &Path, dir: &Path) -> Vec<f32> {
    let pcm = dir.join("decoded.pcm");
    let (from, to) = (path.to_str().unwrap(), pcm.to_str().unwrap());
    run(
        ffmpeg,
        &[
            "-i", from, "-map", "0:a:0", "-ac", "2", "-ar", "48000", "-f", "s16le", to,
        ],
    );
    let bytes = std::fs::read(&pcm).unwrap();
    let left = bytes.as_chunks::<2>().0.iter().step_by(2);
    left.map(|sample| f32::from(i16::from_le_bytes(*sample)) / 32_768.0)
        .collect()
}

/// The left side of the sound of `reader`, at 48 kHz.
fn heard(reader: &AudioReader) -> Vec<f32> {
    let length = (reader.duration_seconds() * 48_000.0).round() as u64;
    let mut samples = Vec::new();
    let mut at = 0;
    while at < length {
        let count = (length - at).min(48_000) as usize;
        let read = reader.read_stereo(at, count, 48_000).unwrap();
        samples.extend(read.iter().step_by(2));
        at += count as u64;
    }
    samples
}

/// How loud `tone` is in the `seconds` of `samples` (48 kHz) from `from` on.
fn level(samples: &[f32], from: f64, seconds: f64, tone: u32) -> f64 {
    let (from, length) = ((from * 48_000.0) as usize, (seconds * 48_000.0) as usize);
    let step = std::f64::consts::TAU * f64::from(tone) / 48_000.0;
    let (mut re, mut im) = (0.0, 0.0);
    for at in 0..length {
        let sample = f64::from(samples.get(from + at).copied().unwrap_or(0.0));
        re += sample * (step * at as f64).cos();
        im += sample * (step * at as f64).sin();
    }
    2.0 * re.hypot(im) / length as f64
}

/// Where `tone` starts in `samples`, within a tenth of a second of `near`: where it is heard in 20 ms at half as loud as it
/// is in the half second after.
fn onset(samples: &[f32], tone: u32, near: f64) -> Option<f64> {
    let steady = level(samples, near + 0.2, 0.5, tone);
    (0..400)
        .map(|step| near - 0.1 + f64::from(step) * 0.0005)
        .find(|at| level(samples, at - 0.01, 0.02, tone) > steady / 2.0)
}

#[test]
fn sound_whose_rate_changes_is_heard_as_it_is() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("changing-rate").unwrap();
    for rates in [
        [48_000, 44_100, 48_000],
        [44_100, 48_000, 44_100],
        [48_000, 32_000, 48_000],
    ] {
        let name = format!("from-{}", rates[0]);
        let sound = joined(&ffmpeg, &dir, &name, rates);
        let wanted = decoded(&ffmpeg, &sound, &dir);
        let changes: Vec<f64> = (1..3)
            .map(|part| onset(&wanted, TONES[part], part as f64 * PART).expect("the change"))
            .collect();
        let length = wanted.len() as f64 / 48_000.0;
        let seconds = probe_audio_seconds(&sound).unwrap();
        assert!(
            (seconds - length).abs() < 0.01,
            "{name}: {seconds} s, not {length}"
        );
        let files = [
            ("ts", "mpegts"),
            ("mpg", "dvd"),
            ("mkv", "matroska"),
            ("mp4", "mp4"),
        ];
        let files = files.map(|(extension, format)| {
            let file = format!("{name}.{extension}");
            contained(&ffmpeg, &dir, &sound, (&file, format))
        });
        for path in std::iter::once(sound.clone()).chain(files) {
            let what = path.file_name().unwrap().to_string_lossy().into_owned();
            let reader = AudioReader::open(&path).unwrap();
            let samples = heard(&reader);
            assert!(
                samples.len() as f64 / 48_000.0 > length - 0.05,
                "{what}: {} s",
                samples.len()
            );
            let starts = [0.0, changes[0], changes[1]];
            for (part, tone) in TONES.iter().enumerate() {
                let loud = level(&samples, starts[part] + 0.5, 0.5, *tone);
                assert!(loud > 0.05, "{what}: part {part} at {tone} Hz is {loud}");
            }
            for (part, change) in changes.iter().enumerate() {
                let found = onset(&samples, TONES[part + 1], *change);
                let off = found.map(|found| found - change);
                assert!(
                    off.is_some_and(|off| off.abs() < 0.004),
                    "{what}: part {} starts {off:?} s off {change}",
                    part + 1
                );
            }
        }
    }
}

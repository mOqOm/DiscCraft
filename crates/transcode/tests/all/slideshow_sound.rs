//! M6.851: a slideshow's sounds follow one another, and start over when they are looped, whatever kind of file they are.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

use disccraft_test_support::TempDir;
use disccraft_transcode::{AudioReader, Standard, probe_audio_seconds, slideshow};

/// A 16-bit stereo WAV at 48 kHz, one second and a quarter of a tone of `frequency` Hz.
fn tone(path: &Path, frequency: f64) {
    tone_of(path, frequency, 60_000);
}

/// [`tone`] of `frames` samples.
fn tone_of(path: &Path, frequency: f64, frames: u32) {
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&(36 + frames * 4).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&[1, 0, 2, 0]);
    bytes.extend_from_slice(&48_000_u32.to_le_bytes());
    bytes.extend_from_slice(&192_000_u32.to_le_bytes());
    bytes.extend_from_slice(&[4, 0, 16, 0]);
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(frames * 4).to_le_bytes());
    for frame in 0..frames {
        let turns = frequency * f64::from(frame) / 48_000.0;
        let sample = (std::f64::consts::TAU * turns).sin() * 9_000.0;
        for _ in 0..2 {
            bytes.extend_from_slice(&(sample as i16).to_le_bytes());
        }
    }
    std::fs::write(path, bytes).unwrap();
}

/// Which of the two tones (1 or 2, 0 none) is heard in each twentieth of a second of the stereo WAV `path`.
fn heard(path: &Path) -> Vec<u8> {
    let bytes = std::fs::read(path).unwrap();
    let left: Vec<f64> = bytes[44..]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|frame| f64::from(i16::from_le_bytes([frame[0], frame[1]])) / 32_768.0)
        .collect();
    let level = |part: &[f64], frequency: f64| {
        let step = std::f64::consts::TAU * frequency / 48_000.0;
        let (mut re, mut im) = (0.0, 0.0);
        for (index, sample) in part.iter().enumerate() {
            re += sample * (step * index as f64).cos();
            im += sample * (step * index as f64).sin();
        }
        2.0 * re.hypot(im) / part.len() as f64
    };
    left.as_chunks::<2_400>()
        .0
        .iter()
        .map(|part| {
            let (one, two) = (level(part, 400.0), level(part, 1_200.0));
            match (one > 0.1, two > 0.1) {
                (true, false) => 1,
                (false, true) => 2,
                _ => 0,
            }
        })
        .collect()
}

/// One slide of six seconds (its picture is not read for the sound).
fn slides(dir: &Path) -> Vec<slideshow::SlideInput> {
    vec![slideshow::SlideInput {
        image: dir.join("slide.png"),
        seconds: 6.0,
        fit: slideshow::SlideFit::ScaleAndMatte,
        transition: None,
        motion: None,
        opaque: false,
        held: false,
    }]
}

fn check(dir: &Path, sounds: &[PathBuf]) {
    let name = sounds[0].display();
    let out = dir.join("show.wav");
    let slides = slides(dir);
    let made = |looped: bool| {
        slideshow::render_slideshow_audio(&slides, sounds, looped, &out, Standard::Pal).unwrap();
        heard(&out)
    };
    // Each is 25 twentieths of a second long.
    let of = |part: usize| [1, 2][part % 2];
    let once = made(false);
    assert_eq!(once.len(), 120, "{name}");
    for (at, heard) in once.iter().enumerate() {
        // The part a sound ends and the next starts in may have either.
        if at % 25 != 24 && at % 25 != 0 {
            let want = if at < 50 { of(at / 25) } else { 0 };
            assert_eq!(*heard, want, "{name}, once, part {at}");
        }
    }
    for (at, heard) in made(true).iter().enumerate() {
        if at % 25 != 24 && at % 25 != 0 {
            assert_eq!(*heard, of(at / 25), "{name}, looped, part {at}");
        }
    }
    // A sound ends where its file does.
    let reader = AudioReader::open(&sounds[0]).unwrap();
    let end = (probe_audio_seconds(&sounds[0]).unwrap() * 48_000.0).round() as u64;
    assert_eq!(
        reader.read_stereo(end - 100, 4_800, 48_000).unwrap().len(),
        200,
        "{name}"
    );
    assert!(reader.read_stereo(end, 4_800, 48_000).unwrap().is_empty());
}

#[test]
fn a_slideshows_sounds_follow_one_another_and_loop() {
    let dir = TempDir::new("slideshow-sound").unwrap();
    let wavs = [dir.join("one.wav"), dir.join("two.wav")];
    tone(&wavs[0], 400.0);
    tone(&wavs[1], 1_200.0);
    check(dir.path(), &wavs);
    let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
        eprintln!("no ffmpeg: WAV only");
        return;
    };
    for extension in ["flac", "mp3", "m4a"] {
        let coded: Vec<PathBuf> = wavs
            .iter()
            .map(|wav| {
                let out = wav.with_extension(extension);
                let made = std::process::Command::new(&ffmpeg)
                    .args(["-v", "error", "-y", "-i"])
                    .arg(wav)
                    .arg(&out)
                    .status()
                    .unwrap();
                assert!(made.success(), "{extension}");
                out
            })
            .collect();
        check(dir.path(), &coded);
    }
}

/// M6.1573: a show of 105 sounds (Encore CS6 takes as many) has every one, in order and looped, though not all of them are
/// held open.
#[test]
fn a_slideshow_has_every_one_of_105_sounds() {
    let dir = TempDir::new("slideshow-105-sounds").unwrap();
    // A tenth of a second each: no two in a row are as the ones 64 or fewer before them would be.
    let of = |number: usize| if number * number % 7 < 3 { 1 } else { 2 };
    let sounds: Vec<PathBuf> = (0..105)
        .map(|number| {
            let path = dir.join(format!("{number:03}.wav"));
            tone_of(&path, [400.0, 1_200.0][usize::from(of(number)) - 1], 4_800);
            path
        })
        .collect();
    let out = dir.join("show.wav");
    let mut slides = slides(dir.path());
    slides[0].seconds = 12.0;
    for looped in [false, true] {
        slideshow::render_slideshow_audio(&slides, &sounds, looped, &out, Standard::Pal).unwrap();
        let heard = heard(&out);
        assert_eq!(heard.len(), 240);
        for (at, heard) in heard.iter().enumerate() {
            let want = if at < 210 || looped {
                of(at / 2 % 105)
            } else {
                0
            };
            assert_eq!(*heard, want, "looped {looped}, part {at}");
        }
    }
}

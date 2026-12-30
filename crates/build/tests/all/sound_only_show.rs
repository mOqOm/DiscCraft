//! M6.1656 check: a slideshow without slides that has sound files (Encore CS6's slideshow made from a sound file alone)
//! is a title of its sound over black, its files one after another, as long as they last: on a DVD, as Encore CS6's
//! (docs/encore-behavior.md 9.151), and on a Blu-ray in SD and in HD (where Encore's build stops). It was a moment of
//! black, 38 frames without the sound (M6.1375). With ffmpeg (an outside oracle), the disc's sound is the two files'
//! tones.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use disccraft_build::{BuildOptions, OutputKind, build};
use disccraft_project::{DiscKind, Link, Project};
use disccraft_test_support::TempDir;
use std::path::{Path, PathBuf};
use std::process::Command;

/// `samples` of a stereo tone of `hertz` at 48 kHz.
fn tone_wav(path: &Path, hertz: f64, samples: u32) {
    let data = samples * 4;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend([1, 0, 2, 0]);
    out.extend(48_000_u32.to_le_bytes());
    out.extend(192_000_u32.to_le_bytes());
    out.extend([4, 0, 16, 0]);
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    for at in 0..samples {
        let level = (f64::from(at) / 48_000.0 * hertz * std::f64::consts::TAU).sin() * 8_000.0;
        // `as` is exact enough: a sample of a tone.
        let sample = (level as i16).to_le_bytes();
        out.extend(sample);
        out.extend(sample);
    }
    std::fs::write(path, out).unwrap();
}

/// What ffmpeg hears in `file` (its first sound, mono at 48 kHz): how many seconds, and the pitch from `from` to `to`
/// seconds (by its crossings of zero). `None` without ffmpeg.
fn heard(file: &Path) -> Option<(f64, impl Fn(f64, f64) -> f64)> {
    let ffmpeg = disccraft_test_support::ffmpeg()?;
    let out = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args([
            "-map", "0:a:0", "-f", "s16le", "-ac", "1", "-ar", "48000", "-",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let samples: Vec<i16> = out
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes(*pair))
        .collect();
    // `as` is exact: a sample count.
    let seconds = samples.len() as f64 / 48_000.0;
    let pitch = move |from: f64, to: f64| {
        // `as` is exact: places in the samples.
        let part = &samples[(from * 48_000.0) as usize..(to * 48_000.0) as usize];
        let crossings = part
            .windows(2)
            .filter(|pair| (pair[0] < 0) != (pair[1] < 0))
            .count();
        crossings as f64 / 2.0 / (to - from)
    };
    Some((seconds, pitch))
}

/// The disc's sound of `file` is the first file's tone and then the second's, five seconds in all.
fn sounds_in(file: &Path, what: &str) {
    let Some((seconds, pitch)) = heard(file) else {
        return;
    };
    assert!((seconds - 5.0).abs() < 0.1, "{what}: {seconds} seconds");
    let (first, second) = (pitch(0.5, 2.5), pitch(3.3, 4.8));
    assert!(
        (first - 440.0).abs() < 10.0 && (second - 880.0).abs() < 10.0,
        "{what}: {first} Hz, {second} Hz"
    );
}

/// An NTSC disc of `kind` (`hd`: a Blu-ray in HD) whose first play is a slideshow without slides of two sound files, of
/// 3 seconds of 440 Hz and 2 of 880 Hz.
fn project(dir: &Path, kind: DiscKind, hd: bool) -> Project {
    let mut project = Project::default();
    project.settings.kind = kind;
    if hd {
        let _ = project.settings.take_blu_ray_defaults();
    }
    let mut sound = |name: &str, hertz: f64, samples: u32| {
        let path = dir.join(name);
        tone_wav(&path, hertz, samples);
        project.add_asset(&path).unwrap()
    };
    let sounds = vec![
        sound("first.wav", 440.0, 144_000),
        sound("second.wav", 880.0, 96_000),
    ];
    let show = project.add_slideshow(Some("Song".to_owned())).unwrap();
    project.slideshows.get_mut(&show).unwrap().audio_clips = sounds;
    project.settings.first_play = Link::Slideshow { id: show };
    project
}

fn built(project: &Project, dir: &Path) -> PathBuf {
    let path = dir.join("disc");
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: path.clone(),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    };
    let report = build(project, &options).unwrap();
    assert_eq!(report.left_off, []);
    let checked = disccraft_vm::verify_disc(&path);
    assert!(checked.problems.is_empty(), "{:?}", checked.problems);
    path
}

/// The 3 seconds of the first file are 89.91 frames: the second one starts on frame 90, and the title lasts to its end
/// (5.003 seconds, 149.94 frames), 150 frames as Encore counts them (M6.1661: the last one once three quarters of it
/// are in; 149, its whole frames, before).
const TITLE_FRAMES: u64 = 150;

#[test]
fn a_slideshow_of_sound_alone_is_its_sound_over_black_on_a_dvd() {
    let dir = TempDir::new("sound-only-show-dvd").unwrap();
    let project = project(dir.path(), DiscKind::Dvd, false);
    let disc = built(&project, dir.path());
    let video_ts = disc.join("VIDEO_TS");
    let vtsi =
        disccraft_ifo::read_vtsi(&std::fs::read(video_ts.join("VTS_01_0.IFO")).unwrap()).unwrap();
    let pgc = vtsi.pgcs.first().unwrap();
    let frames: u64 = pgc
        .cells
        .iter()
        .map(|cell| (cell.playback_time.to_90k().unwrap() + 1_501) / 3_003)
        .sum();
    assert_eq!((vtsi.audio.len(), frames), (1, TITLE_FRAMES));
    sounds_in(&video_ts.join("VTS_01_1.VOB"), "DVD");
}

#[test]
fn a_slideshow_of_sound_alone_is_its_sound_over_black_on_a_blu_ray() {
    for hd in [true, false] {
        let dir = TempDir::new("sound-only-show-bd").unwrap();
        let project = project(dir.path(), DiscKind::BluRay, hd);
        let disc = built(&project, dir.path());
        let list = disccraft_bdmv::mpls::read_mpls(
            &std::fs::read(disc.join("BDMV/PLAYLIST/00001.mpls")).unwrap(),
        )
        .unwrap();
        let length: u32 = list
            .items
            .iter()
            .map(|item| item.out_time - item.in_time)
            .sum();
        let frames = f64::from(length) / 45_000.0 * 30_000.0 / 1_001.0;
        // `as` is exact: a frame count.
        let wanted = TITLE_FRAMES as f64;
        assert!((frames - wanted).abs() <= 1.0, "hd {hd}: {frames} frames");
        let audio: Vec<usize> = list
            .items
            .iter()
            .map(|item| item.streams.audio.len())
            .collect();
        assert!(
            audio.iter().all(|streams| *streams == 1),
            "hd {hd}: {audio:?}"
        );
        let clip = list.items[0]
            .clip
            .map(char::from)
            .iter()
            .collect::<String>();
        sounds_in(
            &disc.join(format!("BDMV/STREAM/{clip}.m2ts")),
            &format!("hd {hd}"),
        );
    }
}

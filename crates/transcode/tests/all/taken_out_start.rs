//! M6.1792: sound taken out of a recording and placed (Dolby Digital whose sampling frequency or channels change on the
//! way, in a transport stream and a program stream, and that of recordings joined end to end) is heard from the
//! recording's first picture on, as the media reader plays the same sound of a recording that is not taken out. The frame
//! heard at the first picture, which starts before it, was left out, and the sound started with the next one (29 ms late,
//! of sound that starts 5 ms before the pictures). A disc is made again of those it converts, not of Dolby Digital that it
//! takes as it is (the window's thread is told as before until a thread that waits works it out, and knows that it was not
//! told). ffmpeg makes the recordings; skipped without it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::{AudioReader, NoWait, not_waited, sound_start_was_left_out};

/// How long a part of the sound is, seconds.
const PART: f64 = 1.92;

fn run(ffmpeg: &Path, args: &[&str]) -> bool {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y"])
        .args(args)
        .status();
    status.is_ok_and(|status| status.success())
}

/// Dolby Digital of a 400 Hz tone in three parts, each at its sampling frequency and with its channels of `parts`, in the
/// AC-3 file `name` in `dir`.
fn parts(ffmpeg: &Path, dir: &Path, name: &str, parts: [(u32, u32); 3]) -> PathBuf {
    let mut bytes = Vec::new();
    for (number, (rate, channels)) in parts.into_iter().enumerate() {
        let part = dir.join(format!("{name}-{number}.ac3"));
        let sine = format!("sine=f=400:r={rate}:d={PART}");
        let (channels, rate) = (
            channels.to_string(),
            if channels > 2 { "384k" } else { "192k" },
        );
        let out = part.to_str().unwrap();
        let args = [
            "-f", "lavfi", "-i", &sine, "-ac", &channels, "-b:a", rate, "-c:a", "ac3", "-f", "ac3",
            out,
        ];
        assert!(run(ffmpeg, &args), "{args:?}");
        bytes.extend(std::fs::read(&part).unwrap());
    }
    let path = dir.join(format!("{name}.ac3"));
    std::fs::write(&path, bytes).unwrap();
    path
}

/// NTSC MPEG-2 pictures with B pictures, as long as three parts, in `dir`; PAL H.264 ones with `h264` (`None` without
/// libx264).
fn pictures(ffmpeg: &Path, dir: &Path, h264: bool) -> Option<PathBuf> {
    let (name, size, rate) = if h264 {
        ("pictures-h264.mkv", "720x576", "25")
    } else {
        ("pictures.mkv", "720x480", "30000/1001")
    };
    let path = dir.join(name);
    let picture = format!("testsrc2=s={size}:r={rate}:d={}", 3.0 * PART);
    let mut args = vec!["-f", "lavfi", "-i", &picture, "-g", "12", "-bf", "2"];
    let codec = if h264 {
        "-c:v libx264 -preset veryfast -b:v 4M"
    } else {
        "-c:v mpeg2video -b:v 4M -aspect 4:3"
    };
    args.extend(codec.split(' '));
    args.push(path.to_str().unwrap());
    run(ffmpeg, &args).then_some(path)
}

/// The `pictures`, which start 5 ms after the Dolby Digital file `sound`, and it, as they are, in the file `name` in `dir`
/// of ffmpeg's `format`.
fn recorded(
    ffmpeg: &Path,
    (pictures, sound): (&Path, &Path),
    dir: &Path,
    (name, format): (&str, &str),
) -> PathBuf {
    let path = dir.join(name);
    let mut args = vec!["-itsoffset", "0.005", "-i", pictures.to_str().unwrap()];
    args.extend([
        "-i",
        sound.to_str().unwrap(),
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-c",
        "copy",
    ]);
    args.extend(["-f", format, path.to_str().unwrap()]);
    assert!(run(ffmpeg, &args), "{args:?}");
    path
}

/// Where the sound of `path` is first heard, seconds from its start: the first sample of its left side above a sixth of
/// the tone's loudness, in its first tenth of a second.
fn heard_from(path: &Path) -> Option<f64> {
    let samples = AudioReader::open(path)
        .unwrap()
        .read_stereo(0, 4_800, 48_000)
        .unwrap();
    let mut left = samples.iter().step_by(2);
    let first = left.position(|sample| sample.abs() > 0.02)?;
    Some(first as f64 / 48_000.0)
}

#[test]
fn taken_out_sound_is_heard_from_the_first_picture() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("taken-out-start").unwrap();
    let plain = parts(&ffmpeg, &dir, "plain", [(48_000, 2); 3]);
    let rate = parts(
        &ffmpeg,
        &dir,
        "rate",
        [(48_000, 2), (44_100, 2), (48_000, 2)],
    );
    let channels = parts(
        &ffmpeg,
        &dir,
        "channels",
        [(48_000, 2), (48_000, 6), (48_000, 2)],
    );
    let mpeg2 = pictures(&ffmpeg, &dir, false).unwrap();
    let (ts, ps) = (("ts", "mpegts"), ("mpg", "dvd"));
    for (extension, format) in [ts, ps] {
        let file = format!("plain.{extension}");
        let recording = recorded(&ffmpeg, (&mpeg2, &plain), &dir, (&file, format));
        // (Played by the media reader.)
        assert!(!sound_start_was_left_out(&recording), "{file}");
        let wanted = heard_from(&recording).unwrap();
        assert!(wanted < 0.01, "{file}: from {wanted} s");
        let name = format!("rate.{extension}");
        let mut taken_out = vec![recorded(&ffmpeg, (&mpeg2, &rate), &dir, (&name, format))];
        if extension == "ts" {
            let name = format!("channels.{extension}");
            taken_out.push(recorded(
                &ffmpeg,
                (&mpeg2, &channels),
                &dir,
                (&name, format),
            ));
        }
        heard_as(&taken_out, wanted, true);
    }

    // The same recording twice, its clock set anew in the middle.
    let Some(h264) = pictures(&ffmpeg, &dir, true) else {
        eprintln!("ffmpeg has no libx264; skipping the recordings joined end to end");
        return;
    };
    let recording = recorded(&ffmpeg, (&h264, &plain), &dir, ("h264.ts", "mpegts"));
    assert!(!sound_start_was_left_out(&recording));
    let wanted = heard_from(&recording).unwrap();
    assert!(wanted < 0.01, "h264.ts: from {wanted} s");
    let joined = dir.join("joined.ts");
    let bytes = std::fs::read(&recording).unwrap();
    std::fs::write(&joined, [&bytes[..], &bytes].concat()).unwrap();
    // (Its Dolby Digital goes onto a disc as it is.)
    heard_as(&[joined], wanted, false);
}

/// Whether the sound of each of `paths`, which is taken out of it, is first heard where the media reader's of the same
/// recording is, `wanted` seconds from its start, and a disc is made again of it when `again`: on the window's thread once a
/// thread that waits has worked that out (before, as before, and it is told that it was not waited for).
fn heard_as(paths: &[PathBuf], wanted: f64, again: bool) {
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let window = |what: &str| {
            let asked = not_waited();
            let _window = NoWait::begin(true);
            let told = sound_start_was_left_out(path);
            (
                told,
                not_waited() != asked,
                format!("{name}, on the window's thread {what}"),
            )
        };
        let (told, not_told, what) = window("at first");
        assert!(!told && not_told, "{what}");
        let from = heard_from(path);
        let off = from.map(|from| from - wanted);
        assert!(
            off.is_some_and(|off| off.abs() < 0.001),
            "{name}: from {from:?} s, not {wanted}"
        );
        assert_eq!(sound_start_was_left_out(path), again, "{name}");
        let (told, not_told, what) = window("then");
        assert!(told == again && !not_told, "{what}");
    }
}

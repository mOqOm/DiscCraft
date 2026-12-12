//! M6.779: an MP4 or Matroska file starts with the first of its picture and its sound, whatever time it says that is:
//! its first picture's distance from there is told, and its chapters and subtitles are counted from there. ffmpeg makes
//! the files; skipped without it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_test_support::{TempDir, ffmpeg};
use std::path::Path;
use std::process::Command;

fn run(ffmpeg: &Path, args: &[&str], from: &[&Path], rest: &[&str], to: &Path) {
    let mut command = Command::new(ffmpeg);
    command.args(["-v", "error", "-y"]).args(args);
    for file in from {
        command.arg("-i").arg(file);
    }
    let made = command.args(rest).arg(to).status().unwrap();
    assert!(made.success(), "{}", to.display());
}

/// Two seconds of 25 frames a second with B pictures and a group of pictures every second, and their sound.
fn source(ffmpeg: &Path, dir: &TempDir) -> std::path::PathBuf {
    let path = dir.join("source.mp4");
    let args = "-f lavfi -i testsrc2=s=320x180:rate=25:duration=2 -f lavfi -i sine=frequency=440:sample_rate=48000 \
                -t 2 -c:v libx264 -preset ultrafast -g 25 -bf 2 -sc_threshold 0 -pix_fmt yuv420p -c:a ac3";
    let args: Vec<&str> = args.split_whitespace().collect();
    run(ffmpeg, &args, &[], &[], &path);
    path
}

#[test]
fn the_first_pictures_distance_from_the_files_start_is_told() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("file-start").unwrap();
    let source = source(&ffmpeg, &dir);
    let two = [source.as_path(), source.as_path()];
    let copy = ["-map", "0:v", "-map", "1:a", "-c", "copy"];
    let seconds = |name: &str, args: &[&str], from: &[&Path], rest: &[&str]| {
        let path = dir.join(name);
        run(&ffmpeg, args, from, rest, &path);
        disccraft_transcode::first_picture_seconds(&path).unwrap()
    };
    for extension in ["mp4", "mkv", "mov"] {
        let name = |kind: &str| format!("{kind}.{extension}");
        let same = seconds(&name("same"), &[], &[&source], &["-c", "copy"]);
        assert!(same.abs() < 0.02, "{extension}: {same}");
        let late = seconds(&name("late"), &["-itsoffset", "0.6"], &two, &copy);
        assert!((late - 0.6).abs() < 0.02, "{extension}: {late}");
        // Times that start 5 seconds into the file.
        let moved = ["-c", "copy", "-output_ts_offset", "5"];
        let moved = seconds(&name("moved"), &[], &[&source], &moved);
        assert!(moved.abs() < 0.02, "{extension}: {moved}");
    }
    // Cut 0.4 seconds into the second group of pictures: an edit hides what is before.
    let cut = seconds("cut.mp4", &["-ss", "1.4"], &[&source], &["-c", "copy"]);
    assert!((cut + 0.4).abs() < 0.1, "{cut}");
    assert!(disccraft_transcode::starts_apart(&dir.join("cut.mp4")));
    assert!(disccraft_transcode::starts_apart(&dir.join("late.mkv")));
    assert!(!disccraft_transcode::starts_apart(&dir.join("moved.mkv")));
    assert_eq!(
        disccraft_transcode::first_picture_seconds(&dir.join("none.mp4")),
        None
    );
}

/// A file whose times start at 5 seconds, and one of them whose first subtitle is shown before its pictures: the
/// chapters and the subtitles are at the pictures' times, and the subtitle does not make the file longer.
#[test]
fn chapters_and_subtitles_are_counted_from_the_files_start() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("file-start-subtitles").unwrap();
    let source = source(&ffmpeg, &dir);
    let subtitles = dir.join("source.srt");
    let cues =
        "1\n00:00:01,000 --> 00:00:02,000\ngone\n\n2\n00:00:05,500 --> 00:00:06,000\nshown\n";
    std::fs::write(&subtitles, cues).unwrap();
    let chapters = dir.join("chapters.txt");
    let chapter =
        |from: u32, to: u32| format!("[CHAPTER]\nTIMEBASE=1/1000\nSTART={from}\nEND={to}\n");
    let list = format!(
        ";FFMETADATA1\n{}{}",
        chapter(5000, 6000),
        chapter(6000, 7000)
    );
    std::fs::write(&chapters, list).unwrap();
    for (name, text) in [("moved.mkv", "copy"), ("moved.mp4", "mov_text")] {
        let path = dir.join(name);
        let from = [source.as_path(), subtitles.as_path(), chapters.as_path()];
        let rest = [
            "-map",
            "0",
            "-map",
            "1",
            "-map_chapters",
            "2",
            "-c",
            "copy",
            "-c:s",
            text,
        ];
        run(&ffmpeg, &["-itsoffset", "5"], &from, &rest, &path);
        let probe = disccraft_transcode::probe_video(&path).unwrap();
        assert!((probe.seconds - 2.0).abs() < 0.05, "{name}: {probe:?}");
        let found = disccraft_transcode::file_chapters(&path);
        assert_eq!(found.len(), 2, "{name}: {found:?}");
        for (chapter, wanted) in found.iter().zip([0.0, 1.0]) {
            assert!((chapter.0 - wanted).abs() < 0.02, "{name}: {found:?}");
        }
        let out = dir.join(format!("{name}-out"));
        std::fs::create_dir_all(&out).unwrap();
        let taken = disccraft_transcode::extract_embedded_subtitle(&path, 0, &out).unwrap();
        let taken = std::fs::read_to_string(taken).unwrap();
        assert!(!taken.contains("gone"), "{name}: {taken}");
        assert!(taken.contains("shown"), "{name}: {taken}");
        let start = taken.lines().find(|line| line.contains("-->")).unwrap();
        assert!(
            start.starts_with("00:00:00,50") || start.starts_with("00:00:00,49"),
            "{name}: {start}"
        );
    }
}

/// Matroska sound whose decoder needs a little first (AAC, Opus: its CodecDelay) is heard from the file's start, with
/// the first picture: DiscCraft's own reader (FFV1) held the first picture that much longer, more than a frame of 50 a
/// second.
#[test]
fn what_a_sound_decoder_needs_first_does_not_make_the_pictures_late() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("file-start-delay").unwrap();
    // Each picture is lighter than the one before it.
    let args = "-f lavfi -i color=black:s=64x64:r=50:d=1,format=yuv420p,geq=lum=20+N*4:cb=128:cr=128 -f lavfi -i \
                sine=frequency=440:sample_rate=48000:duration=1 -c:a aac";
    let args: Vec<&str> = args.split_whitespace().collect();
    for (name, codec) in [("own.mkv", "ffv1"), ("other.mkv", "libx264")] {
        let path = dir.join(name);
        run(&ffmpeg, &args, &[], &["-c:v", codec], &path);
        for picture in 0..8_u32 {
            let time = (f64::from(picture) + 0.5) / 50.0;
            let (width, height, rgb) = disccraft_transcode::frame_at(&path, time).unwrap();
            let middle = (width * (height / 2) + width / 2) as usize * 3;
            let green = f64::from(*rgb.get(middle + 1).unwrap());
            let luma = 16.0 + green * 219.0 / 255.0;
            let shown = (luma - 20.0) / 4.0;
            assert!(
                (shown - f64::from(picture)).abs() < 0.4,
                "{name}: {shown} at picture {picture}"
            );
        }
    }
}

//! M6.1778 check: what a build finds of a recording whose own sequence parameter set says another buffer on the way (two
//! recordings that say other buffers joined into one transport stream: DiscCraft's HRD is written into each part's set,
//! `disccraft_dvd::h264_mended`, all of its pictures read for it) is kept in the media cache with where its parts start.
//! DiscCraft run again (what it knew in memory forgotten) takes it from there without reading the file, and a file that
//! changes is read again. (One test in this file: the media cache is the process's.) Needs ffmpeg (with libx264) to make
//! the recording; skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_dvd::{
    BdVideoFormat, Passthrough, forget_h264_looks_for_tests, h264_mended, h264_mends_for_tests,
};
use disccraft_project::BdVideo;
use disccraft_test_support::{TempDir, ffmpeg};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime};

/// Runs `command`; whether it made what it was asked.
fn ran(command: &mut Command) -> bool {
    command.status().is_ok_and(|status| status.success())
}

/// 48 pictures of 720p59.94 of lavfi's testsrc2 (with `filter` after it) by x264 for a Blu-ray at level 4.1 saying
/// its buffer (`rates`: the average, the most and the buffer; `more` behind its options), at `out`.
fn x264(ffmpeg: &Path, out: &Path, filter: &str, rates: [&str; 3], more: &str) -> bool {
    let source = format!("testsrc2=size=1280x720:rate=60000/1001{filter},format=yuv420p");
    let options =
        format!("bluray-compat=1:aud=1:slices=4:keyint=24:bframes=2:force-cfr=1:nal-hrd=vbr{more}");
    ran(Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", &source])
        .args(["-frames:v", "48", "-c:v", "libx264", "-threads", "1"])
        .args([
            "-preset",
            "veryfast",
            "-level",
            "4.1",
            "-x264opts",
            &options,
        ])
        .args(["-b:v", rates[0], "-maxrate", rates[1], "-bufsize", rates[2]])
        .arg(out))
}

#[test]
fn the_parts_of_a_recording_given_one_buffer_are_kept_until_its_file_changes() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("dvd-mends-kept").unwrap();
    // 8 Mbit/s and 8 Mbit, then (with noise, some 36 Mbit/s) 40 and 30.
    let (low, high) = (dir.join("low.mp4"), dir.join("high.mp4"));
    let eight = ["8M", "16M", "8M"];
    if !x264(&ffmpeg, &low, "", eight, ":vbv-maxrate=8000") {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    }
    let noise = ",noise=alls=30:allf=t";
    assert!(x264(&ffmpeg, &high, noise, ["30M", "40M", "30M"], ""));
    let list = dir.join("parts.txt");
    let line = |path: &Path| format!("file '{}'\n", path.to_string_lossy().replace('\\', "/"));
    std::fs::write(&list, line(&low) + &line(&high)).unwrap();
    let joined = dir.join("Kept mends.ts");
    assert!(ran(Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list)
        .args(["-map", "0:v:0", "-c", "copy", "-f", "mpegts"])
        .arg(&joined)));
    disccraft_transcode::enable_probe_cache(&dir.join("cache"));
    let format = BdVideoFormat::of_video(BdVideo::Hd720p59).unwrap();
    let mark = "Kept mends";
    assert_eq!(h264_mends_for_tests(mark), 0);
    // Where each part starts, and its set (its own: DiscCraft's HRD is written into it as the clip is).
    let parts = || {
        let build = dir.join("build");
        let kept = disccraft_dvd::demux_h264_for_bd(&joined, &build, format, &mut |_| {});
        let kept = kept.unwrap().unwrap();
        let Passthrough::Transport(ts) = h264_mended(&joined, format, kept, &mut |_| {}).unwrap()
        else {
            panic!("not left in its transport stream");
        };
        let parts = ts.told_parts().into_iter();
        parts
            .map(|(at, set)| (at, set.to_vec()))
            .collect::<Vec<_>>()
    };
    let found = parts();
    let starts: Vec<usize> = found.iter().map(|(at, _)| *at).collect();
    assert_eq!(starts, [0, 48]);
    assert_ne!(found[0].1, found[1].1);
    assert_eq!(h264_mends_for_tests(mark), 1);

    // Run again: from the media cache.
    forget_h264_looks_for_tests(mark);
    assert_eq!(parts(), found);
    assert_eq!(h264_mends_for_tests(mark), 1);

    // A file that changes is read again.
    let file = std::fs::File::options().write(true).open(&joined).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(60))
        .unwrap();
    drop(file);
    forget_h264_looks_for_tests(mark);
    assert_eq!(parts(), found);
    assert_eq!(h264_mends_for_tests(mark), 2);
}

//! M6.1725: what a timeline asks of a file ahead of it (`Ahead::Timeline`, also for the new file of a Replace) has
//! whether its Dolby Digital goes on a disc as it is ([`ac3_sound`]): the window, which does not wait for what is read,
//! then finds it known. What a build leaves off asks it of each title's sound, and the window's status after an edit worked
//! it out on the window's thread when no other thread had yet: all of a program stream, a transport stream or a Matroska
//! file read (after a Replace, on a busy computer: 5.4 times a 12-second program stream). ffmpeg makes the files; skipped
//! without it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::Path;
use std::process::Command;
use std::time::Instant;

use disccraft_test_support::{LONGEST_WAIT, TempDir, ffmpeg};
use disccraft_transcode::{
    Ahead, NoWait, ac3_sound, ask_ahead, asking_ahead, count_reads_for_tests, reads_here_for_tests,
};

/// Two seconds of NTSC MPEG-2 pictures and of 48 kHz stereo Dolby Digital at `path`, in the container `args` say.
fn made(ffmpeg: &Path, path: &Path, args: &[&str]) {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-t", "2", "-i"])
        .arg("testsrc2=size=720x480:rate=30000/1001")
        .args(["-f", "lavfi", "-t", "2", "-i"])
        .arg("sine=frequency=440:sample_rate=48000")
        .args(args)
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success(), "{}", path.display());
}

#[test]
fn whether_a_files_dolby_digital_goes_on_a_disc_is_asked_ahead_of_a_timeline() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    let dir = TempDir::new("ac3-asked-ahead").unwrap();
    let own = [
        "-c:v",
        "mpeg2video",
        "-b:v",
        "4M",
        "-c:a",
        "ac3",
        "-b:a",
        "192k",
    ];
    let files = [
        (
            "program.mpg",
            vec!["-target", "ntsc-dvd", "-aspect", "4:3", "-f", "dvd"],
        ),
        ("transport.ts", [own.as_slice(), &["-f", "mpegts"]].concat()),
        ("film.mkv", [own.as_slice(), &["-f", "matroska"]].concat()),
    ];
    count_reads_for_tests();
    let mut found = Vec::new();
    for (name, args) in &files {
        let path = dir.join(name);
        made(&ffmpeg, &path, args);
        ask_ahead(&path, Ahead::Timeline);
        let began = Instant::now();
        while asking_ahead(&path, Ahead::Timeline) {
            assert!(began.elapsed() < LONGEST_WAIT, "{name}: still asked");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // (As the window asks it.)
        let _pass = NoWait::begin(true);
        let before = reads_here_for_tests().bytes;
        let form = ac3_sound(&path, 0);
        let read = reads_here_for_tests().bytes - before;
        let size = std::fs::metadata(&path).unwrap().len();
        found.push((*name, form.map(|form| form.sample_rate), read, size));
    }
    let sizes: Vec<u64> = found.iter().map(|(_, _, _, size)| *size).collect();
    let asked: Vec<_> = found
        .iter()
        .map(|(name, rate, read, _)| (*name, *rate, *read))
        .collect();
    let known: Vec<_> = files
        .iter()
        .map(|(name, _)| (*name, Some(48_000), 0))
        .collect();
    assert_eq!(
        asked, known,
        "read when it was asked again, of files of {sizes:?} bytes"
    );
}

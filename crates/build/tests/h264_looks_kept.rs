//! M6.1367 check: what is known of H.264 that a Blu-ray title takes as it is (whether it plays right there as it is: all of
//! its pictures may be read for that, seconds for a long file) is kept in the media cache. The program opened again (what it
//! knew in memory forgotten) takes it from there without reading the file, at once also on the window's thread (which does
//! not wait for it), and a file that changes is read again. M6.1388: and so is whether DiscCraft's buffer can be written into
//! a recording that goes on a title as it is beside what DiscCraft encodes (M6.1384: all of its pictures are read for that),
//! so that a build again does not read the recording again. (One test in this file: the media cache is the process's.)
//! Needs ffmpeg (with libx264) to make the clips; skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{NoWait, forget_h264_looks_for_tests, h264_looks_for_tests, not_waited};
use disccraft_dvd::{BdVideoFormat, h264_misfit, hrd_rewritten};
use disccraft_project::{BdCodec, BdVideo, DiscKind, Link, Project, Tick};
use disccraft_test_support::TempDir;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime};

#[test]
fn what_is_known_of_h264_is_kept_until_its_file_changes() {
    let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("h264-looks-kept").unwrap();
    // Two seconds of 1080p23.976 High profile H.264 in MP4: a 1080p23.976 title takes it as it is.
    let video = dir.join("Kept look.mp4");
    let made = std::process::Command::new(&ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=1920x1080:rate=24000/1001:duration=2")
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-profile:v",
            "high",
        ])
        .args(["-level", "4.1", "-pix_fmt", "yuv420p", "-b:v", "8M"])
        .args([
            "-x264-params",
            "bframes=2:keyint=24:vbv-maxrate=20000:vbv-bufsize=20000",
        ])
        .arg(&video)
        .status();
    if !made.is_ok_and(|status| status.success()) {
        eprintln!("ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    }
    disccraft_transcode::enable_probe_cache(&dir.join("cache"));
    let format = BdVideoFormat::of_video(BdVideo::Hd1080p23).unwrap();
    let mark = "Kept look";
    let looks = || h264_looks_for_tests(mark);
    assert_eq!(looks(), 0);

    // The first time, it is told from the file and kept on disk.
    assert_eq!(h264_misfit(&video, format), None);
    assert!(!hrd_rewritten(&video, format));
    assert_eq!(looks(), 1);
    let kept: Vec<_> = std::fs::read_dir(dir.join("cache"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("h264asis"))
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");

    // The program opened again: taken from the cache, the file not read; at once on a thread that does not wait.
    forget_h264_looks_for_tests(mark);
    {
        let _no_wait = NoWait::begin(true);
        let before = not_waited();
        assert_eq!(h264_misfit(&video, format), None);
        assert_eq!(not_waited(), before, "it was known");
    }
    assert_eq!(looks(), 1, "it was not read again");

    // The file changes (its time): it is read again, also after the program is opened again.
    let later = SystemTime::now() + Duration::from_secs(60);
    std::fs::File::options()
        .write(true)
        .open(&video)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert_eq!(h264_misfit(&video, format), None);
    assert_eq!(looks(), 2, "the changed file was read again");
    forget_h264_looks_for_tests(mark);
    assert_eq!(h264_misfit(&video, format), None);
    assert_eq!(looks(), 2);

    together_is_kept(&ffmpeg, dir.path());
}

/// M6.1388: a recording that says its buffer (x264 made for a Blu-ray) with a clip encoded behind it: the first build reads
/// all of its pictures to write DiscCraft's buffer into them, and a build again only its first one.
fn together_is_kept(ffmpeg: &Path, dir: &Path) {
    let recording = dir.join("Kept together.mp4");
    let options = "bluray-compat=1:aud=1:slices=4:keyint=24:bframes=2:force-cfr=1:nal-hrd=vbr";
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=1280x720:rate=60000/1001,format=yuv420p")
        .args(["-frames:v", "60", "-c:v", "libx264", "-threads", "1"])
        .args(["-preset", "veryfast", "-level", "4.1", "-x264opts", options])
        .args(["-b:v", "8M", "-maxrate", "16M", "-bufsize", "8M"])
        .arg(&recording)
        .status();
    assert!(made.is_ok_and(|status| status.success()));
    let encoded = dir.join("encoded.ts");
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc=size=1280x720:rate=60000/1001,format=yuv420p")
        .args(["-frames:v", "24", "-c:v", "mpeg2video", "-q:v", "3"])
        .args(["-f", "mpegts"])
        .arg(&encoded)
        .status();
    assert!(made.is_ok_and(|status| status.success()));
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.bd_video = BdVideo::Hd720p59;
    p.settings.bd_codec = BdCodec::H264;
    let asset = p.add_asset(&recording).unwrap();
    let timeline = p.add_timeline(asset, Some("Main".to_string())).unwrap();
    let behind = p.add_asset(&encoded).unwrap();
    let join = Tick(60 * 254_016_000_000 * 1001 / 60_000);
    let _ = p.append_timeline_video(timeline, behind, join).unwrap();
    p.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    let mark = "Kept together";
    let reads = || disccraft_bd::together_reads_for_tests(mark);
    assert_eq!(reads(), 0);
    let out = dir.join("disc");
    let _ = disccraft_bd::build_bdmv(&p, &out).unwrap();
    assert_eq!(reads(), 1);
    let report = disccraft_vm::verify_streams(&out);
    let said = report.streams.iter().flat_map(|clip| clip.lines.clone());
    let said = said.collect::<Vec<_>>().join("\n");
    assert!(
        said.contains("says 40.0 Mbit/s and a buffer of 30.0 Mbit"),
        "{said}"
    );
    let _ = disccraft_bd::build_bdmv(&p, &out).unwrap();
    assert_eq!(reads(), 1, "the recording was not read again");
}

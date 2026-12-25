//! M6.1490: the video of a Matroska file that goes on a Blu-ray as it is, which the disc's estimate reads all of the file to
//! count (M6.1483), is counted once and remembered on disk: every run of the program read the whole file again for its
//! first estimate. In a process of its own, for the folder it is remembered in. ffmpeg makes the file (skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_project::{BdCodec, BdVideo, DiscKind, Project};
use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::{cached_blob, enable_probe_cache, store_blob};
use std::path::Path;

/// What a Blu-ray of the video `path` is estimated at, in bytes.
fn estimated(path: &Path) -> u64 {
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd1080p23;
    project.settings.bd_codec = BdCodec::H264;
    let video = project.add_asset(path).unwrap();
    let _ = project.add_timeline(video, None).unwrap();
    let estimate = disccraft_dvd::estimate(&project).unwrap();
    assert!(
        estimate.transcode_seconds < 0.1,
        "it goes as it is: {estimate:?}"
    );
    estimate.estimated_bytes
}

#[test]
fn the_video_of_a_matroska_file_is_counted_once() {
    const BLOB: &str = "mkvvideo1";
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("mkv-counted").unwrap();
    enable_probe_cache(&dir.join("cache"));
    let film = dir.join("film.mkv");
    let made = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-threads", "4", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=1920x1080:r=24000/1001:d=2,noise=alls=16:allf=t,format=yuv420p")
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-profile:v",
            "high",
        ])
        .args(["-level", "4.1", "-b:v", "6M", "-g", "24", "-bf", "2"])
        .args([
            "-x264-params",
            "bluray-compat=1:slices=4:aud=1:vbv-maxrate=8000:vbv-bufsize=8000:open-gop=0:scenecut=0",
        ])
        .arg(&film)
        .status();
    if !made.is_ok_and(|status| status.success()) {
        eprintln!("ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    }
    let first = estimated(&film);
    let size = std::fs::metadata(&film).unwrap().len();
    let counted = cached_blob(BLOB, &film).expect("the count is remembered");
    let counted = u64::from_le_bytes(counted.try_into().unwrap());
    assert!(
        counted < size && counted > size / 100 * 95,
        "{counted} of {size}"
    );
    // What is remembered is taken, without the file read through: a copy remembered as 50 MB larger.
    let copy = dir.join("copy.mkv");
    std::fs::copy(&film, &copy).unwrap();
    store_blob(BLOB, &copy, &(counted + 50_000_000).to_le_bytes());
    let larger = estimated(&copy);
    assert!(larger > first + 45_000_000, "{larger} against {first}");
}

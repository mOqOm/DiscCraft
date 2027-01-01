//! M6.1716: a Matroska file that goes on a Blu-ray as it is is read through once for its first estimate in a run without
//! the media cache (the command line's `inspect`, `--no-media-cache`, `DISCCRAFT_NO_MEDIA_CACHE=1`): the bytes of its video
//! (M6.1483) and its frames (M6.1700, for the pictures the build puts after a clip) each read all of it, twice a run.
//! In a process of its own, without the media cache. ffmpeg makes the file (skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_project::{BdCodec, BdVideo, DiscKind, Project};
use disccraft_test_support::{TempDir, ffmpeg};

#[test]
fn a_matroska_file_kept_as_it_is_is_read_through_once_without_the_media_cache() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("mkv-read-once").unwrap();
    let film = dir.join("film.mkv");
    let made = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-threads", "4", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=1920x1080:r=24000/1001:d=2,noise=alls=16:allf=t,format=yuv420p")
        .args(["-c:v", "libx264", "-preset", "ultrafast"])
        .args(["-profile:v", "high", "-level", "4.1", "-b:v", "6M"])
        .args(["-g", "24", "-bf", "2", "-x264-params"])
        .arg("bluray-compat=1:slices=4:aud=1:vbv-maxrate=8000:vbv-bufsize=8000:open-gop=0:scenecut=0")
        .arg(&film)
        .status();
    if !made.is_ok_and(|status| status.success()) {
        eprintln!("ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    }
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd1080p23;
    project.settings.bd_codec = BdCodec::H264;
    let video = project.add_asset(&film).unwrap();
    // Two clips of it: the pictures the build puts after a clip are counted of a title of more than one.
    let timeline = project.add_timeline(video, None).unwrap();
    project
        .timeline_mut(timeline)
        .unwrap()
        .more_video
        .push(video);
    assert!(disccraft_transcode::probe_cache_dir().is_none());

    let before = disccraft_dvd::matroska_read_throughs();
    let first = disccraft_dvd::estimate(&project).unwrap();
    let read = disccraft_dvd::matroska_read_throughs() - before;
    let again = disccraft_dvd::estimate(&project).unwrap();
    assert!(first.transcode_seconds < 0.1, "it goes as it is: {first:?}");
    assert_eq!(
        (read, disccraft_dvd::matroska_read_throughs() - before),
        (1, 1),
        "{} and {} bytes",
        first.estimated_bytes,
        again.estimated_bytes
    );
}

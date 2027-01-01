//! M6.1423: a title that DiscCraft converts at the rate that fills its disc comes out no larger than the estimate counts
//! it: four seconds of 1080p23.976 noise in H.264 with a Dolby Digital stereo soundtrack, on a disc just large enough for
//! 6 Mbit/s. Its clip was counted as 4 % more than its streams, and came out larger than that: each 192-byte packet carries
//! 184 bytes, each picture's PES packet takes its header and part of its last packet, each Dolby Digital frame of 768 bytes
//! takes five packets, and the tables and the clock 69 kbit/s. ffmpeg makes the file (skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_bd::build_bdmv_with;
use disccraft_project::{BdCodec, BdVideo, Capacity, DiscKind, Link, Project};
use disccraft_test_support::{TempDir, ffmpeg};
use std::path::Path;
use std::process::Command;

/// The bytes of the files in `folder`, and in the folders in it.
fn bytes_in(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => bytes_in(&entry.path()),
            _ => entry.metadata().map_or(0, |metadata| metadata.len()),
        })
        .sum()
}

#[test]
fn a_title_fitted_to_its_disc_is_no_larger_than_counted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-fitted-size").unwrap();
    let source = dir.path().join("noise.mp4");
    let made = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-threads", "4", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=1920x1080:r=24000/1001:d=4,noise=alls=16:allf=t,format=yuv420p")
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=4",
        ])
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-crf", "12"])
        .args(["-c:a", "aac", "-ac", "2", "-b:a", "192k", "-shortest"])
        .arg(&source)
        .status();
    if !made.is_ok_and(|status| status.success()) {
        eprintln!("ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    }
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd1080p23;
    project.settings.bd_codec = BdCodec::H264;
    let video = project.add_asset(&source).unwrap();
    let title = project
        .add_timeline(video, Some("Noise".to_string()))
        .unwrap();
    project.settings.first_play = Link::Timeline {
        id: title,
        chapter: 0,
    };

    // A disc on which the video gets 6 Mbit/s: its 96 % holds the streams and 4 % more at a quarter of a step above it
    // (M6.1694: besides its file system and its navigation files, which take more than the 0.2 % left for them).
    project.settings.capacity = Capacity::Bd25;
    let roomy = disccraft_dvd::estimate(&project).unwrap();
    assert!(roomy.transcode_seconds > 3.9, "{roomy:?}");
    let streams = (6_125_000.0 + 192_000.0) * roomy.transcode_seconds / 8.0;
    // `as` saturates; a few megabytes.
    let bytes = (streams * 1.04 / 0.96).ceil() as u64 + roomy.file_system_bytes;
    project.settings.capacity = Capacity::Custom { bytes };
    let estimate = disccraft_dvd::estimate(&project).unwrap();
    assert_eq!(estimate.video_bitrate, 6_000_000, "{estimate:?}");
    assert!(
        estimate.estimated_bytes <= estimate.capacity_bytes,
        "{estimate:?}"
    );

    let out = dir.path().join("bd");
    let report =
        build_bdmv_with(&project, &out, &dir.path().join("cache"), &mut |_, _| {}).unwrap();
    assert_eq!(report.titles.len(), 1);
    let clips: Vec<u64> = std::fs::read_dir(out.join("BDMV/STREAM"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.metadata().unwrap().len())
        .collect();
    let [clip] = clips[..] else {
        panic!("one clip: {clips:?}");
    };
    let counted = estimate.timelines.first().map_or(0, |(_, bytes)| *bytes);
    assert!(clip <= counted, "the clip {clip} > {counted} counted");
    // (M6.1694: the folder's files, which the image's file system is not one of.)
    let disc = bytes_in(&out.join("BDMV")) + bytes_in(&out.join("CERTIFICATE"));
    let counted = estimate.estimated_bytes - estimate.file_system_bytes;
    assert!(disc <= counted, "the disc {disc} > {estimate:?}");
    // Not much more, either.
    assert!(
        disc as f64 >= counted as f64 * 0.97,
        "the disc {disc} < {estimate:?}"
    );
}

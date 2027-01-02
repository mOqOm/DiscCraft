//! M6.1478: a title whose H.264 goes on the Blu-ray as it is, from a file with its sound inside, is estimated at what it
//! comes out. The estimate took the file's size as the bytes of its video, which counted the packets' headers of a
//! transport stream (192 bytes of the file for 184 of the stream, and the multiplexer counts its own packets on top) and
//! the file's sound, which is counted as the title's sound too: three hours of an .m2ts with no sound in it came out 4.5 %
//! smaller than estimated, past a BD-25 that it fitted, an .m2ts with its Dolby Digital inside 7.2 % and an MP4 with its
//! AAC 1.5 %. And Dolby Digital of 640 kbit/s a frame longer than the video was counted in LPCM's packets, 4 % more of
//! this title. M6.1483: a Matroska file with its Dolby Digital inside was counted at the file's size still (10.6 % more).
//! Six seconds of 1080p23.976 noise in H.264 at 6 Mbit/s with stereo at a high rate in each, so that the sound is a large
//! part of the file. ffmpeg makes the files (skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_bd::build_bdmv_with;
use disccraft_project::{AudioTrack, BdCodec, BdVideo, Capacity, DiscKind, Link, Project};
use disccraft_test_support::{TempDir, ffmpeg};
use std::path::{Path, PathBuf};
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

/// Six seconds of noise in H.264 as a Blu-ray has it, with the sound `sound` (ffmpeg's arguments), in `name` (its
/// container as `container` has it): `None` when ffmpeg cannot make it.
fn made(
    ffmpeg: &Path,
    dir: &TempDir,
    name: &str,
    sound: &[&str],
    container: &[&str],
) -> Option<PathBuf> {
    let file = dir.join(name);
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-threads", "4", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=1920x1080:r=24000/1001:d=6,noise=alls=16:allf=t,format=yuv420p")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=6"])
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-profile:v", "high", "-level", "4.1"])
        .args(["-b:v", "6M", "-g", "24", "-bf", "2"])
        .args([
            "-x264-params",
            "bluray-compat=1:slices=4:aud=1:vbv-maxrate=8000:vbv-bufsize=8000:open-gop=0:scenecut=0",
        ])
        .args(["-ac", "2"])
        .args(sound)
        .arg("-shortest")
        .args(container)
        .arg(&file)
        .status();
    status.is_ok_and(|status| status.success()).then_some(file)
}

#[test]
fn a_kept_title_with_its_sound_inside_is_estimated_as_it_comes_out() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-kept-size").unwrap();
    let files = [
        (
            "dolby.m2ts",
            &["-c:a", "ac3", "-b:a", "640k"][..],
            &["-f", "mpegts", "-mpegts_m2ts_mode", "1"][..],
        ),
        ("aac.mp4", &["-c:a", "aac", "-b:a", "512k"][..], &[][..]),
        // M6.1483: Matroska was counted at the file's size, its sound too (+10.6 % here).
        (
            "dolby.mkv",
            &["-c:a", "ac3", "-b:a", "640k"][..],
            &["-f", "matroska"][..],
        ),
    ];
    for (name, sound, container) in files {
        let Some(source) = made(&ffmpeg, &dir, name, sound, container) else {
            eprintln!("ffmpeg cannot make H.264 (no libx264?); skipping");
            return;
        };
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        project.settings.bd_video = BdVideo::Hd1080p23;
        project.settings.bd_codec = BdCodec::H264;
        project.settings.capacity = Capacity::Bd25;
        let video = project.add_asset(&source).unwrap();
        let title = project
            .add_timeline(video, Some("Noise".to_string()))
            .unwrap();
        project.timeline_mut(title).unwrap().audio = vec![AudioTrack {
            asset: video,
            language: String::new(),
            stream: 0,
            start: 0,
            trim_start: 0,
            trim_end: None,
            more: Vec::new(),
            end_gap: 0,
        }];
        project.settings.first_play = Link::Timeline {
            id: title,
            chapter: 0,
        };
        let estimate = disccraft_dvd::estimate(&project).unwrap();
        // Its video goes on the disc as it is.
        assert!(estimate.transcode_seconds < 0.1, "{name}: {estimate:?}");

        let out = dir.path().join(name.replace('.', "-"));
        let report =
            build_bdmv_with(&project, &out, &dir.path().join("cache"), &mut |_, _| {}).unwrap();
        assert_eq!(report.titles.len(), 1, "{name}");
        // (M6.1694: the folder's files, which the image's file system is not one of.)
        let disc = bytes_in(&out.join("BDMV")) + bytes_in(&out.join("CERTIFICATE"));
        let counted = estimate.estimated_bytes - estimate.file_system_bytes;
        let off = counted as f64 / disc as f64 - 1.0;
        assert!(
            (0.0..0.015).contains(&off),
            "{name}: the disc {disc}, estimated {counted} ({:+.2} %): {estimate:?}",
            off * 100.0
        );
    }
}

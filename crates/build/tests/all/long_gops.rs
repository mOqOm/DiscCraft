//! M6.1340: Encore's M Frames of 4 to 8 on a DVD. A video transcoded with an M of 8 and an N of 16 and a chapter
//! (NTSC), with an M of 5 and an N of 15 (PAL), and as film with an M of 8 (3:2 pulldown) builds a DVD that passes the
//! structural check and that ffmpeg decodes without an error; its video has more B pictures in a row than an M of 3,
//! no more than the M less one, and no GOP longer than the DVD takes. Skipped without ffmpeg (which makes the sources
//! and takes the video out of the VOB).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{BuildOptions, OutputKind, build};
use disccraft_project::{Link, Project, Tick, VideoStandard};
use disccraft_test_support::{TempDir, ffmpeg, fixtures, make_fixture};
use disccraft_vm::verify_disc;
use std::path::{Path, PathBuf};
use std::process::Command;

const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// Four seconds of ffmpeg's moving test picture at `rate`, H.264 with AAC sound: transcoded by a DVD build.
fn source(ffmpeg: &Path, name: &str, rate: &str) -> PathBuf {
    let video = fixtures().join(format!("long_gops_{name}.mp4"));
    make_fixture(&video, |part| {
        Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=size=320x240:rate={rate}"))
            .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
            .args(["-t", "4", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .args(["-c:a", "aac", "-shortest"])
            .arg(part)
            .status()
            .is_ok_and(|status| status.success())
    })
    .expect("ffmpeg could not create the fixture");
    video
}

/// The video's pictures in decoding order: whether a GOP header comes before it, and its coding type (1 I, 2 P, 3 B).
fn pictures(data: &[u8]) -> Vec<(bool, u8)> {
    let mut pictures = Vec::new();
    let mut gop = false;
    for at in 0..data.len().saturating_sub(6) {
        if data[at..at + 3] != [0, 0, 1] {
            continue;
        }
        match data[at + 3] {
            0xB8 => gop = true,
            0x00 => {
                pictures.push((gop, (data[at + 5] >> 3) & 7));
                gop = false;
            }
            _ => {}
        }
    }
    pictures
}

/// A DVD of `video` in `standard`, transcoded at 5 Mbit/s with M Frames `m` and N Frames `n` (as film when `film`), a
/// chapter at two seconds: built and checked, its video's GOP lengths and longest run of B pictures.
fn built(
    ffmpeg: &Path,
    video: &Path,
    standard: VideoStandard,
    (m, n, film): (u8, u8, bool),
) -> (Vec<usize>, usize) {
    let case = format!("M {m} N {n} {standard:?} film {film}");
    let dir = TempDir::new("long-gops").unwrap();
    let mut project = Project::default();
    project.settings.standard = standard;
    let asset = project.add_asset(video).unwrap();
    let own = project.assets.get_mut(&asset).unwrap();
    own.transcode_kbps = Some(5_000);
    own.transcode_gop_m = Some(m);
    own.transcode_gop_n = Some(n);
    own.transcode_film = film;
    let timeline = project
        .add_timeline(asset, Some("Main".to_string()))
        .unwrap();
    project
        .add_chapter(timeline, Tick(2 * TICKS_PER_SECOND), None)
        .unwrap();
    project.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    let out = dir.join("out");
    let _ = build(
        &project,
        &BuildOptions {
            output: OutputKind::Folder,
            path: out.clone(),
            cache: Some(dir.join("cache")),
            audio_language: Some("en".to_owned()),
            project_cache: None,
        },
    )
    .unwrap();
    let report = verify_disc(&out);
    assert!(report.problems.is_empty(), "{case}: {:#?}", report.problems);
    assert!(report.passed(), "{case}");
    let vob = out.join("VIDEO_TS").join("VTS_01_1.VOB");
    let decoded = Command::new(ffmpeg)
        .args(["-v", "error", "-xerror", "-i"])
        .arg(&vob)
        .args(["-f", "null", "-"])
        .output()
        .unwrap();
    assert!(
        decoded.status.success() && decoded.stderr.is_empty(),
        "{case}: {}",
        String::from_utf8_lossy(&decoded.stderr)
    );
    let es = dir.join("video.m2v");
    let copied = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(&vob)
        .args(["-map", "0:v:0", "-c", "copy", "-f", "mpeg2video"])
        .arg(&es)
        .status()
        .unwrap();
    assert!(copied.success(), "{case}");
    let coded = pictures(&std::fs::read(&es).unwrap());
    let mut lengths = Vec::new();
    for &(gop, _) in &coded {
        match lengths.last_mut() {
            Some(length) if !gop => *length += 1,
            _ => lengths.push(1),
        }
    }
    let b_run = coded
        .split(|(_, kind)| *kind != 3)
        .map(<[(bool, u8)]>::len)
        .max()
        .unwrap_or(0);
    eprintln!("{case}: GOPs {lengths:?}, at most {b_run} B pictures in a row");
    assert!(
        (3..usize::from(m)).contains(&b_run),
        "{case}: {b_run} B pictures in a row"
    );
    (lengths, b_run)
}

#[test]
fn encores_m_frames_of_4_to_8_build_a_dvd() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let ntsc = source(&ffmpeg, "ntsc", "30000/1001");
    let (lengths, _) = built(&ffmpeg, &ntsc, VideoStandard::Ntsc, (8, 16, false));
    assert!(lengths.iter().all(|&length| length <= 18), "{lengths:?}");
    let pal = source(&ffmpeg, "pal", "25");
    let (lengths, _) = built(&ffmpeg, &pal, VideoStandard::Pal, (5, 15, false));
    assert!(lengths.iter().all(|&length| length <= 15), "{lengths:?}");
    let film = source(&ffmpeg, "film", "24000/1001");
    let (lengths, _) = built(&ffmpeg, &film, VideoStandard::Ntsc, (8, 8, true));
    assert!(lengths.iter().all(|&length| length <= 14), "{lengths:?}");
}

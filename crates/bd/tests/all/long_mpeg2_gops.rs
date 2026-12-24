//! M6.1317: HD MPEG-2 with a GOP longer than a second is converted for a Blu-ray at any bit rate, as Encore CS6 converts a
//! 23.976 stream with GOPs of 25 frames and keeps one with 24; where the project keeps its source's video (Keep Source Video)
//! it goes on as it is. Each disc's video is read as a player's decoder takes it (`check-disc --streams`). Needs ffmpeg to make
//! the clips; skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use disccraft_bd::build_bdmv;
use disccraft_project::{BdVideo, DiscKind, Link, Project};
use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_vm::verify_streams;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 96 pictures of 720p MPEG-2 at 24000/1001 in a transport stream, with GOPs of `gop` pictures, at 8 Mbit/s (12 at the
/// most). `None` when ffmpeg cannot make it.
fn recording(ffmpeg: &Path, out: PathBuf, gop: u32) -> Option<PathBuf> {
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=1280x720:rate=24000/1001,format=yuv420p")
        .args(["-frames:v", "96", "-c:v", "mpeg2video", "-threads", "1"])
        .args([
            "-g",
            &gop.to_string(),
            "-bf",
            "2",
            "-sc_threshold",
            "1000000000",
        ])
        .args(["-b:v", "8M", "-maxrate", "12M", "-bufsize", "7340032"])
        .arg(&out)
        .status();
    made.is_ok_and(|status| status.success()).then_some(out)
}

/// The 720p23.976 Blu-ray of a title that plays `path` (with the source's video kept: `keep`), made in `out`: whether any
/// video was encoded for it, whether its title's video has a GOP longer than a second, its pictures and the problems
/// `check-disc --streams` finds.
fn built(path: &Path, out: &Path, keep: bool) -> (bool, bool, String, Vec<String>) {
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.bd_video = BdVideo::Hd720p23;
    p.settings.bd_source_video_only = keep;
    let asset = p.add_asset(path).unwrap();
    let timeline = p.add_timeline(asset, None).unwrap();
    p.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    let _ = build_bdmv(&p, out).unwrap();
    let cache = std::fs::read_dir(out.join("disccraft-cache"));
    let mut cached = cache.into_iter().flatten().filter_map(Result::ok);
    let encoded = cached.any(|entry| entry.file_name().to_string_lossy().starts_with("hd-"));
    let streams = std::fs::read_dir(out.join("BDMV").join("STREAM")).unwrap();
    let streams = streams.filter_map(Result::ok).map(|entry| entry.path());
    let title =
        streams.max_by_key(|stream| std::fs::metadata(stream).map_or(0, |found| found.len()));
    let long = !disccraft_transcode::long_groups(&title.unwrap())
        .groups
        .is_empty();
    let report = verify_streams(out);
    let facts = report.streams.iter().flat_map(|clip| clip.lines.clone());
    let facts: Vec<String> = facts.collect();
    let problems = report.problems.iter().map(|problem| {
        let severity = problem.severity.name();
        format!("{severity} {}: {}", problem.object, problem.message)
    });
    (encoded, long, facts.join("\n"), problems.collect())
}

#[test]
fn mpeg2_with_gops_longer_than_a_second_is_converted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-long-mpeg2-gops").unwrap();
    // The GOP, whether the source's video is kept, and whether it is encoded.
    for (gop, keep, encodes) in [(24, false, false), (25, false, true), (25, true, false)] {
        let path = recording(&ffmpeg, dir.join(format!("g{gop}.ts")), gop).unwrap();
        let out = dir.join(format!("disc-{gop}-{keep}"));
        let (encoded, long, said, problems) = built(&path, &out, keep);
        let what = format!("GOP {gop}, kept: {keep}");
        assert_eq!(encoded, encodes, "{what}");
        // (What is kept keeps its GOPs; the encoded H.264 has a second's at the most.)
        assert_eq!(long, gop > 24 && !encodes, "{what}");
        let wanted: &[&str] = if encodes {
            &["H.264 ", "96 frames, ", "1.001 s apart at the most"]
        } else {
            &["96 pictures; "]
        };
        for wanted in wanted {
            assert!(said.contains(wanted), "{what}: no {wanted} in {said}");
        }
        assert_eq!(problems, [""; 0], "{what}");
    }
}

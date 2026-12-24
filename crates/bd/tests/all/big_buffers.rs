//! M6.1334: video whose own headers ask a decoder for a larger buffer than its level allows goes on a Blu-ray converted, as
//! Encore CS6 converts High-1440 MPEG-2 of 1280 x 720 and 1440 x 1080 with a buffer of 9.01 Mbit (docs/encore-behavior.md
//! 9.81): MPEG-2 by its sequence header, H.264 by its HRD parameters, on an HD Blu-ray and as an HD title of an SD one. It
//! went on as it was, and the disc's own check said its sequence header was wrong. Where the project keeps its source's
//! video (Keep Source Video) it still goes on as it is. Each disc's video is read as a player's decoder takes it
//! (`check-disc --streams`). Needs ffmpeg (with libx264) to make the clips; skipped without.
//!
//! M6.1343: so does H.264 within its level that asks for more than a Blu-ray player's 30 Mbit (as graphics cards' encoders
//! do: NVIDIA's asks for a buffer of two seconds at its rate). The disc's check said a Blu-ray has 40 Mbit/s and 30 Mbit.
//!
//! M6.1349: H.264 that asks for too much but needs no more than a player has goes on as it is, with DiscCraft's HRD: its
//! clips here (x264's at 6 Mbit/s asking for 100 Mbit and for 40) are in told_buffers.rs, with clips that need more.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use disccraft_bd::build_bdmv;
use disccraft_project::{BdVideo, DiscKind, Link, Project};
use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_vm::verify_streams;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A second of `size` at `rate` made by ffmpeg with `codec` (its arguments), at `out`. `None` when ffmpeg cannot make it.
fn made(ffmpeg: &Path, out: PathBuf, (size, rate): (&str, &str), codec: &str) -> Option<PathBuf> {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size={size}:rate={rate},format=yuv420p"))
        .args(["-t", "1", "-threads", "1"])
        .args(codec.split_whitespace())
        .arg(&out)
        .status();
    status.is_ok_and(|status| status.success()).then_some(out)
}

/// The Blu-ray of `video` (an SD one: `Sd`) with a title that plays `path` (with the source's video kept: `keep`), made in
/// `out`: whether any video was encoded for it, and the problems `check-disc --streams` finds.
fn built(path: &Path, out: &Path, video: BdVideo, keep: bool) -> (bool, Vec<String>) {
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.bd_video = video;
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
    let report = verify_streams(out);
    let problems = report.problems.iter().map(|problem| {
        let severity = problem.severity.name();
        format!("{severity} {}: {}", problem.object, problem.message)
    });
    (encoded, problems.collect())
}

#[test]
fn video_asking_for_a_buffer_over_its_levels_is_converted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-big-buffers").unwrap();
    // (ffmpeg codes 1440 x 1080 and 1280 x 720 at High-1440: 7 340 032 bits at the most.)
    let mpeg2 = |buffer: &str| {
        format!(
            "-c:v mpeg2video -b:v 12M -maxrate 20M -bufsize {buffer} -g 15 -bf 2 -sc_threshold 1000000000"
        )
    };
    let fields = |buffer: &str| format!("{} -flags +ilme+ildct -vf setfield=tff", mpeg2(buffer));
    let h264 = |buffer: &str| {
        format!(
            "-c:v libx264 -preset ultrafast -bf 2 -level 4.1 -g 30 -b:v 6M -maxrate 30M -bufsize {buffer} \
             -x264-params nal-hrd=vbr -f mpegts"
        )
    };
    let (hdv, p720) = (("1440x1080", "30000/1001"), ("1280x720", "60000/1001"));
    // The file, its picture and coding, the disc, whether the source's video is kept, and whether it is encoded.
    for (name, picture, coding, video, keep, encodes) in [
        // Encore's d and c: 9 011 200 bits.
        (
            "d.m2v",
            hdv,
            fields("9011200"),
            BdVideo::Hd1080i59,
            false,
            true,
        ),
        (
            "c.m2v",
            p720,
            mpeg2("9011200"),
            BdVideo::Hd720p59,
            false,
            true,
        ),
        // As an HD title of an SD Blu-ray (M6.1321).
        ("d.m2v", hdv, fields("9011200"), BdVideo::Sd, false, true),
        // The level's own buffer goes as it is.
        (
            "e.m2v",
            hdv,
            fields("7340032"),
            BdVideo::Hd1080i59,
            false,
            false,
        ),
    ] {
        let path = dir.join(name);
        let path = if path.is_file() {
            path
        } else {
            let Some(path) = made(&ffmpeg, path, picture, &coding) else {
                eprintln!("this ffmpeg cannot make {name}; skipping");
                return;
            };
            path
        };
        let out = dir.join(format!("disc-{name}-{video:?}"));
        let (encoded, problems) = built(&path, &out, video, keep);
        assert_eq!(encoded, encodes, "{name} on {video:?}");
        assert_eq!(problems, [""; 0], "{name} on {video:?}");
    }
    // Kept with the source's video: as it is, and the disc's check says why it is converted otherwise.
    let path = dir.join("d.m2v");
    let (encoded, problems) = built(&path, &dir.join("disc-kept"), BdVideo::Hd1080i59, true);
    assert!(!encoded);
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("sequence header")
                && problem.contains("9011200")
                && problem.contains("7340032")),
        "{problems:?}"
    );
    // M6.1343: a Blu-ray's own 30 Mbit goes as it is (x264's quick clip is warned of for other things, not its buffer).
    let Some(path) = made(&ffmpeg, dir.join("i.ts"), p720, &h264("30M")) else {
        eprintln!("this ffmpeg cannot make i.ts; skipping");
        return;
    };
    let (encoded, problems) = built(&path, &dir.join("disc-i"), BdVideo::Hd720p59, false);
    assert!(!encoded);
    assert!(
        !problems
            .iter()
            .any(|problem| problem.starts_with("error") || problem.contains(" a buffer of ")),
        "{problems:?}"
    );
}

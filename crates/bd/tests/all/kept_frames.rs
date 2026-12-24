//! M6.1361: H.264 that a Blu-ray title takes as it is, of which a decoder would keep more frames than the stream says or its
//! level allows at the times its pictures are decoded and shown on the disc (NVIDIA's encoder's exports that refer to B
//! pictures keep a fifth at 1080 lines), is converted, as Encore CS6 converts such exports: it went on the disc as it was,
//! and the disc's check (`check-disc --streams`) said a decoder keeps more pictures than the stream says. Where the project
//! keeps its source's video it goes on as it is, as before. And H.264 whose own messages say times it cannot be decoded at
//! (by a different amount for different pictures) gets DiscCraft's messages for the disc's times at level 4.1, and is
//! converted below it: it went on the disc with its own, which the check found wrong. Needs ffmpeg with libx264; skipped
//! without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_bd::build_bdmv;
use disccraft_project::{BdVideo, DiscKind, Link, Project};
use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_vm::verify_streams;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Two seconds of testsrc2 of `size` at `rate` coded with `coding` (ffmpeg's arguments) into a transport stream at `out`.
/// `None` when ffmpeg cannot make it.
fn made(ffmpeg: &Path, out: PathBuf, (size, rate): (&str, &str), coding: &str) -> Option<PathBuf> {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size={size}:rate={rate},format=yuv420p"))
        .args(["-t", "2", "-threads", "2"])
        .args(coding.split_whitespace())
        .args(["-f", "mpegts"])
        .arg(&out)
        .status();
    status.is_ok_and(|status| status.success()).then_some(out)
}

/// `source` copied to `out` with its packets' decoding times changed by `dts` (ffmpeg's `setts` expression).
fn retimed(ffmpeg: &Path, source: &Path, out: PathBuf, dts: &str) -> PathBuf {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(source)
        .args(["-c", "copy", "-bsf:v"])
        .arg(format!("setts=dts={dts}:pts=PTS"))
        .args(["-f", "mpegts"])
        .arg(&out)
        .status();
    assert!(status.is_ok_and(|status| status.success()), "{dts}");
    out
}

/// The Blu-ray of `video` playing `path` (with the source's video kept: `kept`), made in `out`: whether any video was
/// encoded for it, and the errors `check-disc --streams` finds in it.
fn built(path: &Path, out: &Path, video: BdVideo, kept: bool) -> (bool, Vec<String>) {
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.bd_video = video;
    p.settings.bd_source_video_only = kept;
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
    let errors = report
        .problems
        .iter()
        .filter(|problem| problem.severity.name() == "error");
    let errors = errors.map(|problem| format!("{}: {}", problem.object, problem.message));
    (encoded, errors.collect())
}

/// x264 at 1080 lines and level 4.1 that refers to four frames and to B pictures, with no buffer said (no messages of the
/// times its pictures are decoded at): as it is, a decoder keeps no more than four frames, and it goes on the disc as it is.
/// The same in a transport stream whose packets have each picture decoded two frames sooner (as another program could write
/// them): a decoder keeps more while the pictures wait to be shown, and it is converted; with the source's video kept it goes
/// on as it is, and the disc's check says so.
#[test]
fn h264_keeping_more_frames_than_it_says_is_converted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-kept-frames").unwrap();
    let coding =
        "-c:v libx264 -preset ultrafast -bf 2 -refs 4 -level 4.1 -g 24 -sc_threshold 0 -b:v 8M";
    let Some(own) = made(
        &ffmpeg,
        dir.join("own.ts"),
        ("1920x1080", "24000/1001"),
        coding,
    ) else {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    };
    // (A frame of 23.976 is 3753.75 of 90 kHz.)
    let sooner = retimed(&ffmpeg, &own, dir.join("sooner.ts"), "DTS-7508");
    let video = BdVideo::Hd1080p23;
    let (encoded, errors) = built(&own, &dir.join("own"), video, false);
    assert!(!encoded);
    assert_eq!(errors, [""; 0]);
    let (encoded, errors) = built(&sooner, &dir.join("sooner"), video, false);
    assert!(encoded);
    assert_eq!(errors, [""; 0]);
    let (encoded, errors) = built(&sooner, &dir.join("kept"), video, true);
    assert!(!encoded);
    assert!(
        errors.iter().any(|error| error.contains("a decoder keeps")),
        "{errors:?}"
    );
}

/// x264 with its buffer and the times of its pictures said (as for a Blu-ray), in a transport stream whose packets have the
/// first half of its pictures decoded a frame sooner than the rest (so that its messages say one thing of some and another
/// of others): at level 4.1 it goes on the disc as it is with DiscCraft's messages, at level 3.2 it is converted; neither
/// disc has an error. With the source's video kept, one at 3.2 goes on as it is, with its own messages.
#[test]
fn h264_whose_messages_say_other_times_is_told_anew_or_converted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-own-times").unwrap();
    for (level, told) in [("4.1", true), ("3.2", false)] {
        let coding = format!(
            "-c:v libx264 -preset veryfast -level {level} -x264opts \
             bluray-compat=1:aud=1:slices=4:keyint=25:bframes=2:force-cfr=1:nal-hrd=vbr \
             -b:v 8M -maxrate 16M -bufsize 8M"
        );
        let Some(own) = made(
            &ffmpeg,
            dir.join(format!("own{level}.ts")),
            ("1280x720", "50"),
            &coding,
        ) else {
            eprintln!("ffmpeg cannot make H.264; skipping");
            return;
        };
        // (A frame of 50 is 1800 of 90 kHz.)
        let mixed = retimed(
            &ffmpeg,
            &own,
            dir.join(format!("mixed{level}.ts")),
            "if(lt(N\\,50)\\,DTS-1800\\,DTS)",
        );
        let video = BdVideo::Hd720p50;
        let (encoded, errors) = built(&mixed, &dir.join(format!("disc{level}")), video, false);
        assert_eq!(encoded, !told, "{level}");
        assert_eq!(errors, [""; 0], "{level}");
        if !told {
            let (encoded, errors) = built(&mixed, &dir.join(format!("kept{level}")), video, true);
            assert!(!encoded);
            assert!(!errors.is_empty());
        }
    }
}

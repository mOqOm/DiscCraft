//! M6.1361: H.264 that a Blu-ray title takes as it is but for the frames a decoder would keep of it (more than it says or
//! its level allows, at the times its pictures are decoded and shown on the disc) or for the times its own messages say
//! (which it cannot be decoded at, and DiscCraft cannot say its own of below level 4.0): converted, its reason told, and
//! told of in the Project Check where the project keeps its source's video. The transcode status (and with it the
//! estimate, `fits_bd_title`), the reason and the check give the same answer. M6.1398: H.264 below level 4.0 that says its
//! buffer, with a picture missing that its messages do not say, goes on as it is and is told of, also where the project does
//! not keep its source's video. ffmpeg makes the files; skipped without it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::Command;

use disccraft_dvd::{BdMisfit, BdVideoFormat, TranscodeStatus};
use disccraft_project::{AssetId, BdVideo, DiscKind, Project};
use disccraft_test_support::{TempDir, ffmpeg};

/// Two seconds of testsrc2 of `size` at `rate` in a transport stream `name`, coded as `coding` says, its packets' decoding
/// times changed by `dts` (ffmpeg's `setts`); `None` when this ffmpeg cannot.
fn made(
    ffmpeg: &Path,
    dir: &TempDir,
    name: &str,
    (size, rate): (&str, &str),
    (coding, dts): (&str, &str),
) -> Option<PathBuf> {
    let coded = dir.join(format!("coded-{name}"));
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size={size}:rate={rate},format=yuv420p"))
        .args(["-t", "2", "-threads", "2"])
        .args(coding.split_whitespace())
        .args(["-f", "mpegts"])
        .arg(&coded)
        .status()
        .is_ok_and(|status| status.success());
    if !made {
        return None;
    }
    let out = dir.join(name);
    let retimed = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(&coded)
        .args(["-c", "copy", "-bsf:v"])
        .arg(format!("setts=dts={dts}:pts=PTS"))
        .args(["-f", "mpegts"])
        .arg(&out)
        .status();
    assert!(retimed.is_ok_and(|status| status.success()), "{name}");
    Some(out)
}

/// A Blu-ray of `video` with a timeline of `path`.
fn disc(path: &Path, video: BdVideo) -> (Project, AssetId) {
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = video;
    let asset = project.add_asset(path).unwrap();
    let _ = project.add_timeline(asset, None).unwrap();
    (project, asset)
}

/// The transcode status of the video `asset` of `project`.
fn status(project: &Project, asset: AssetId) -> Option<TranscodeStatus> {
    disccraft_dvd::transcode_status(project, None)
        .get(&asset)
        .copied()
}

/// What the Project Check says of video that goes on a Blu-ray as it is though a player may not play it right: its codes
/// and messages.
fn told(project: &Project) -> Vec<(String, String)> {
    let problems = disccraft_check::check_project(project).into_iter();
    let told = problems.filter(|problem| {
        matches!(
            problem.code.as_str(),
            "bdKeptFrames" | "bdOwnTimes" | "bdBigBuffer"
        )
    });
    told.map(|problem| (problem.code, problem.message))
        .collect()
}

#[test]
fn h264_that_a_player_may_not_play_right_is_converted_and_told_of() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("blu-ray-kept-frames").unwrap();
    let film = ("1920x1080", "24000/1001");
    let refs =
        "-c:v libx264 -preset ultrafast -bf 2 -refs 4 -level 4.1 -g 24 -sc_threshold 0 -b:v 8M";
    let said = |level: &str| {
        format!(
            "-c:v libx264 -preset veryfast -level {level} -x264opts \
             bluray-compat=1:aud=1:slices=4:keyint=25:bframes=2:force-cfr=1:nal-hrd=vbr \
             -b:v 8M -maxrate 16M -bufsize 8M"
        )
    };
    let (said41, said32) = (said("4.1"), said("3.2"));
    // The file, its size and rate, its coding and the decoding times of its packets, its format on the disc; why it is
    // converted, and whether it goes on with DiscCraft's messages.
    for (name, size, coding, video, misfit, rewritten) in [
        // x264 refers to four frames and to B pictures, and says no buffer: as x264 has it, a decoder keeps four of its frames.
        ("a.ts", film, (refs, "DTS"), BdVideo::Hd1080p23, None, false),
        // Its pictures decoded two frames sooner: a fifth while they wait to be shown.
        (
            "b.ts",
            film,
            (refs, "DTS-7508"),
            BdVideo::Hd1080p23,
            Some(BdMisfit::Frames { kept: 5, room: 4 }),
            false,
        ),
        // x264 that says its buffer and its times: the first half of its pictures decoded a frame sooner than the rest, so
        // that its messages say one thing of some and another of others. DiscCraft's messages at level 4.1; converted at 3.2.
        (
            "c.ts",
            ("1280x720", "50"),
            (said41.as_str(), "if(lt(N\\,50)\\,DTS-1800\\,DTS)"),
            BdVideo::Hd720p50,
            None,
            true,
        ),
        (
            "d.ts",
            ("1280x720", "50"),
            (said32.as_str(), "if(lt(N\\,50)\\,DTS-1800\\,DTS)"),
            BdVideo::Hd720p50,
            Some(BdMisfit::Times),
            false,
        ),
    ] {
        let Some(path) = made(&ffmpeg, &dir, name, size, coding) else {
            eprintln!("this ffmpeg cannot make {name}; skipping");
            return;
        };
        let (mut project, asset) = disc(&path, video);
        assert_eq!(disccraft_dvd::bd_misfit(&project, asset), misfit, "{name}");
        let format = BdVideoFormat::of_asset(&project, asset).unwrap();
        assert_eq!(
            disccraft_dvd::hrd_rewritten(&path, format),
            rewritten,
            "{name}"
        );
        let kept = misfit.is_none();
        assert_eq!(
            disccraft_dvd::asset_goes_as_is(&project, asset),
            kept,
            "{name}"
        );
        assert_eq!(
            disccraft_dvd::video_fits_as_is(&project, asset),
            kept,
            "{name}"
        );
        let wanted = if kept {
            TranscodeStatus::Unneeded
        } else {
            TranscodeStatus::Untranscoded
        };
        assert_eq!(status(&project, asset), Some(wanted), "{name}");
        assert_eq!(told(&project), [], "{name}");
        // Kept as it is with the source's video: told of.
        project.settings.bd_source_video_only = true;
        assert!(disccraft_dvd::asset_goes_as_is(&project, asset), "{name}");
        assert_eq!(disccraft_dvd::bd_misfit(&project, asset), None, "{name}");
        assert_eq!(
            status(&project, asset),
            Some(TranscodeStatus::Unneeded),
            "{name}"
        );
        let told_of = told(&project);
        match misfit {
            None => assert_eq!(told_of, [], "{name}"),
            Some(BdMisfit::Frames { .. }) => assert_eq!(
                told_of,
                [(
                    "bdKeptFrames".to_owned(),
                    format!(
                        "asset {} has a decoder keep 5 frames, more than the 4 it says or its level allows, and goes on \
                         the disc as it is",
                        asset.0
                    )
                )],
                "{name}"
            ),
            Some(_) => assert_eq!(
                told_of,
                [(
                    "bdOwnTimes".to_owned(),
                    format!(
                        "asset {} has pictures whose messages say other times than they are decoded at, and goes on the \
                         disc as it is",
                        asset.0
                    )
                )],
                "{name}"
            ),
        }
    }
}

/// M6.1398: x264 at level 3.2 that says its buffer, in an MP4 file of 40 seconds with a picture missing at 20 s (so few
/// missing that it goes on as it is, M6.1158): its messages count its pictures a frame apart, and DiscCraft cannot write its
/// own at that level. It goes on as it is all the same (what the recording is; the build does not stop for it), and the
/// Project Check tells of it whether or not the project keeps its source's video. At level 4.1 it gets DiscCraft's
/// messages, and nothing is told (disccraft-bd's `told_buffers`).
#[test]
fn h264_with_a_picture_missing_that_its_messages_do_not_say_is_told_of() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("blu-ray-missing-picture").unwrap();
    let path = dir.join("missing.mp4");
    let made = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=1280x720:rate=60000/1001,format=yuv420p")
        .args([
            "-t",
            "40",
            "-threads",
            "2",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
        ])
        .args(["-level", "3.2", "-x264opts"])
        .arg("bluray-compat=1:aud=1:slices=4:keyint=24:bframes=2:force-cfr=1:nal-hrd=vbr")
        .args(["-b:v", "8M", "-maxrate", "16M", "-bufsize", "8M", "-vf"])
        .arg("setpts='if(lt(N,1200),N,N+1)/(FRAME_RATE*TB)'")
        .args(["-fps_mode", "passthrough"])
        .arg(&path)
        .status()
        .is_ok_and(|status| status.success());
    if !made {
        eprintln!("this ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    }
    let (mut project, asset) = disc(&path, BdVideo::Hd720p59);
    let format = BdVideoFormat::of_asset(&project, asset).unwrap();
    assert_eq!(
        disccraft_dvd::h264_misfit(&path, format),
        Some(disccraft_dvd::H264Misfit::Gaps)
    );
    assert!(!disccraft_dvd::hrd_rewritten(&path, format));
    let told_of = [(
        "bdOwnTimes".to_owned(),
        format!(
            "asset {} has pictures whose messages say other times than they are decoded at, and goes on the disc as it is",
            asset.0
        ),
    )];
    for kept in [false, true] {
        project.settings.bd_source_video_only = kept;
        assert_eq!(disccraft_dvd::bd_misfit(&project, asset), None, "{kept}");
        assert!(disccraft_dvd::asset_goes_as_is(&project, asset), "{kept}");
        assert_eq!(
            status(&project, asset),
            Some(TranscodeStatus::Unneeded),
            "{kept}"
        );
        assert_eq!(told(&project), told_of, "{kept}");
    }
}

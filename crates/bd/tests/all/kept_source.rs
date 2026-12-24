//! M6.1368: with Keep Source Video a Blu-ray is made of what can be copied alone. What cannot be is told before the build
//! begins (the project's check has the same list), each clip with its reason. Needs ffmpeg with libx264; skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_bd::build_bdmv;
use disccraft_mpeg2venc::Frame420;
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_project::{BdVideo, ClipTrim, DiscKind, Project};
use disccraft_test_support::{TempDir, ffmpeg};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Two seconds of a test picture as `args` have it, called `name`: whether ffmpeg could make it.
fn made(ffmpeg: &Path, dir: &TempDir, name: &str, args: &[&str]) -> Option<PathBuf> {
    let file = dir.join(name);
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(&file)
        .status();
    status.is_ok_and(|status| status.success()).then_some(file)
}

/// H.264 with a group of pictures each second, of `source` (its size and rate).
fn h264(ffmpeg: &Path, dir: &TempDir, name: &str, (source, more): (&str, &[&str])) -> PathBuf {
    let source = format!("testsrc2={source}:duration=2");
    let coding = [
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-profile:v",
        "high",
        "-level",
        "4.1",
        "-pix_fmt",
        "yuv420p",
        "-g",
        "24",
        "-bf",
        "2",
        "-x264-params",
        "bluray-compat=1:slices=4:aud=1:vbv-maxrate=20000:vbv-bufsize=20000:open-gop=0:scenecut=0",
    ];
    let args = [&["-f", "lavfi", "-i", &source][..], more, &coding].concat();
    made(ffmpeg, dir, name, &args).expect("ffmpeg makes the fixture")
}

/// A second of film as a DVD has it: 24 pictures shown for three fields and two in turn.
fn pulled_down(path: &Path) {
    let mut encoder = Encoder::new(EncoderConfig {
        standard: disccraft_mpeg2venc::Standard::Ntsc,
        gop_size: 12,
        bitrate: 2_000_000,
        max_bitrate: 8_000_000,
        wide: true,
        format: Format::Sd,
        pulldown: true,
    })
    .unwrap();
    let grey = Frame420 {
        width: 720,
        height: 480,
        y: vec![128; 720 * 480],
        cb: vec![128; 360 * 240],
        cr: vec![128; 360 * 240],
    };
    let mut stream = Vec::new();
    for frame in 0..24 {
        stream.extend(encoder.encode_frame_gop(&grey, frame % 12 == 0).unwrap());
    }
    std::fs::write(path, stream).unwrap();
}

/// A disc in 720p24 that keeps the source video, with a title of `clips` (each from a frame of the timeline's rate on).
fn disc(clips: &[(&Path, u32)]) -> Project {
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd720p24;
    project.settings.bd_source_video_only = true;
    let assets: Vec<_> = clips
        .iter()
        .map(|(file, _)| project.add_asset(file).unwrap())
        .collect();
    let timeline = project
        .add_timeline(assets[0], Some("Film".to_owned()))
        .unwrap();
    let found = project.timeline_mut(timeline).unwrap();
    found.more_video = assets[1..].to_vec();
    found.video_trims = clips
        .iter()
        .map(|(_, start)| ClipTrim {
            start: *start,
            end: None,
        })
        .collect();
    project
}

#[test]
fn what_cannot_be_copied_is_told_before_the_build() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-kept-source").unwrap();
    let probe = [
        "-f",
        "lavfi",
        "-i",
        "color=size=64x64:duration=0.1",
        "-c:v",
        "libx264",
    ];
    if made(&ffmpeg, &dir, "probe.mp4", &probe).is_none() {
        eprintln!("ffmpeg has no libx264; skipping");
        return;
    }
    let h264 = |name: &str, of: (&str, &[&str])| h264(&ffmpeg, &dir, name, of);
    let good = h264("good.mp4", ("size=1280x720:rate=24", &[]));
    let other_rate = h264("rate.mp4", ("size=1280x720:rate=25", &[]));
    let small = h264("small.mp4", ("size=640x352:rate=24", &[]));
    let uneven = [
        "-vf",
        "select='not(eq(mod(n,5),3))+eq(n,0)'",
        "-fps_mode",
        "vfr",
    ];
    let uneven = h264("uneven.mp4", ("size=1280x720:rate=24", &uneven));
    let of_good = ["-ss", "0.5", "-i", good.to_str().unwrap(), "-c", "copy"];
    let cut = made(&ffmpeg, &dir, "cut.mp4", &of_good).unwrap();
    let mpeg2 = [
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=1280x720:rate=24:duration=2",
        "-c:v",
        "mpeg2video",
        "-b:v",
        "12M",
        "-maxrate",
        "20M",
        "-bufsize",
        "7M",
        "-g",
        "12",
        "-bf",
        "2",
        "-pix_fmt",
        "yuv420p",
    ];
    let mpeg2 = made(&ffmpeg, &dir, "mpeg2.m2v", &mpeg2).unwrap();
    // Film shown by 3:2 pulldown.
    let film = dir.join("film.m2v");
    pulled_down(&film);
    let between = "starts on a frame that cannot be decoded without those before it";
    // (Frame 30 of the timeline's 29.97 a second is the picture the second group starts with.)
    let discs: [(&[(&Path, u32)], &[(usize, &str)]); 9] = [
        (&[(&good, 0)], &[]),
        (&[(&mpeg2, 0)], &[]),
        (&[(&good, 30), (&good, 0)], &[]),
        (&[(&good, 0), (&good, 7)], &[(2, between)]),
        (&[(&cut, 0)], &[(1, between)]),
        (
            &[(&good, 0), (&other_rate, 0), (&small, 0)],
            &[
                (
                    2,
                    "plays at 25.000 frames a second, not at its title's 24.000",
                ),
                (3, "cannot go on the disc as it is"),
            ],
        ),
        (
            &[(&uneven, 0), (&film, 0)],
            &[
                (1, "cannot go on the disc as it is"),
                (2, "has frames of uneven lengths"),
            ],
        ),
        (
            &[(&good, 0), (&mpeg2, 0)],
            &[(2, "is of another coding than its title")],
        ),
        (
            &[(&good, 3), (&small, 0)],
            &[(1, between), (2, "cannot go on the disc as it is")],
        ),
    ];
    for (number, (clips, wanted)) in discs.into_iter().enumerate() {
        let project = disc(clips);
        let told: Vec<_> = disccraft_dvd::build_stops(&project)
            .into_iter()
            .map(|stop| (stop.code, stop.text))
            .collect();
        let wanted: Vec<_> = wanted
            .iter()
            .map(|(clip, why)| {
                (
                    "sourceNotCopied",
                    format!(
                        "clip {clip} {why}, and Keep Source Video is on: turn it off, or choose a transcode preset for the clip"
                    ),
                )
            })
            .collect();
        assert_eq!(told, wanted, "disc {number}");
        let built = build_bdmv(&project, &dir.join(format!("disc{number}")));
        match wanted.first() {
            None => assert!(built.is_ok(), "disc {number}: {built:?}"),
            Some((_, first)) => {
                let said = built.expect_err("it cannot be copied").to_string();
                assert!(
                    said.contains(&format!("\"Film\" {first}")),
                    "disc {number}: {said}"
                );
            }
        }
        // Converted, there is nothing to say.
        let mut converted = project;
        converted.settings.bd_source_video_only = false;
        assert_eq!(
            disccraft_dvd::build_stops(&converted),
            [],
            "disc {number} converted"
        );
    }
}

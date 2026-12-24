//! M6.1402: video that DiscCraft converts at a rate it works out itself is in time beside much sound. Its encoder was asked
//! for up to 31626 kbit/s beside 5.1 LPCM at 96 kHz with 24 bits, more than the 31618 the stream has room for, and did not
//! count what each picture's headers and its last packet take: after a calm stretch, noise sent the encoder to that rate
//! with its buffer empty, the build told of pictures a player does not have in time (M6.1398) and the disc check found the
//! buffers over. Now the encoder is asked for 1 % less than the least room the stream has. With an ordinary title on the
//! same disc. ffmpeg makes the files (skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_bd::build_bdmv_with;
use disccraft_project::{AudioTrack, BdCodec, BdVideo, Capacity, DiscKind, Project};
use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_vm::verify_streams;
use std::process::Command;

/// 720p at 59.94 frames a second.
const SIZE: &str = "s=1280x720:r=60000/1001";

#[test]
fn video_converted_at_its_own_rate_is_in_time_beside_much_sound() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-auto-rate-room").unwrap();
    let make = |name: &str, args: &[&str]| {
        let file = dir.path().join(name);
        let made = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-threads", "4"])
            .args(args)
            .arg(&file)
            .status();
        assert!(made.is_ok_and(|status| status.success()), "{name}");
        file
    };
    let video = ["-c:v", "mpeg2video", "-q:v", "8", "-g", "12", "-bf", "2"];
    // 10 seconds of bars, then 12 of noise: the encoder's buffer is full when the noise starts.
    let busy = format!(
        "testsrc2={SIZE}:d=10,format=yuv420p[a];color=c=gray:{SIZE}:d=12,noise=alls=80:allf=t+u,\
         format=yuv420p[b];[a][b]concat=n=2:v=1:a=0"
    );
    let calm = format!("testsrc2={SIZE}:d=3,format=yuv420p");
    let files = [
        make(
            "busy.m2v",
            &[&["-f", "lavfi", "-i", &busy][..], &video].concat(),
        ),
        make(
            "much.wav",
            &[
                "-f",
                "lavfi",
                "-i",
                "anullsrc=channel_layout=5.1:sample_rate=96000",
                "-t",
                "22",
                "-c:a",
                "pcm_s24le",
            ],
        ),
        make(
            "calm.m2v",
            &[&["-f", "lavfi", "-i", &calm][..], &video].concat(),
        ),
        make(
            "stereo.wav",
            &[
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000",
                "-ac",
                "2",
                "-t",
                "3",
                "-c:a",
                "pcm_s16le",
            ],
        ),
    ];

    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.capacity = Capacity::Bd25;
    project.settings.bd_video = BdVideo::Hd720p59;
    project.settings.bd_codec = BdCodec::Mpeg2;
    let [busy, much, calm, stereo] = files.map(|file| project.add_asset(&file).unwrap());
    for (video, sound, name) in [(busy, much, "Busy"), (calm, stereo, "Calm")] {
        let timeline = project.add_timeline(video, Some(name.to_string())).unwrap();
        project.timeline_mut(timeline).unwrap().audio = vec![AudioTrack::of(sound)];
    }
    let out = dir.path().join("bd");
    let report =
        build_bdmv_with(&project, &out, &dir.path().join("cache"), &mut |_, _| {}).unwrap();
    assert!(report.late.is_empty(), "{:?}", report.late);

    let check = verify_streams(&out);
    let errors: Vec<String> = check
        .problems
        .iter()
        .filter(|problem| problem.severity.name() == "error")
        .map(|problem| format!("{}: {}", problem.object, problem.message))
        .collect();
    assert_eq!(errors, [""; 0]);
}

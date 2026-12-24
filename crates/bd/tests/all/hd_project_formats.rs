//! M6.1326: an HD Blu-ray makes each title in the HD format its video is of, as Encore CS6 does (docs/encore-behavior.md
//! 9.81, measured on an NTSC 1080i29.97 project): video of a format's size and rate takes that format (1080p25 becomes
//! 1080i25, 720p50 stays 720p50), the rest the disc's (720p29.97 becomes 1080i29.97), and a format of the asset's own
//! (Transcode Settings) is kept, the disc's too. The titles are in the disc's codec; a pop-up over a title of another
//! frame is drawn on that frame (1280 x 720 at 50 over the 720p50 one), at its rate. The disc's streams read as a player's
//! decoder takes them, every title plays in the preview's interpreter with its pop-up, and the estimate is within the
//! disc. Needs ffmpeg (with libx264) and ffprobe; skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::hd_on_sd::{made, plays_every_title, popup_of, title_clip, video_of, with_menus};
use disccraft_bd::build_bdmv;
use disccraft_project::{BdCodec, BdVideo, DiscKind, Project, TimelineId};
use disccraft_test_support::{TempDir, ffmpeg, ffprobe};
use disccraft_vm::verify_streams;
use std::path::Path;

/// An NTSC 1080i29.97 Blu-ray project of five titles, each a second of video ffmpeg makes in `dir`: 1080i29.97 MPEG-2,
/// and H.264 of 1080p25, 720p50, 720p29.97 and 1080p25 again, the last given the disc's format as its own. `None` when
/// ffmpeg cannot make one.
fn five_titles(ffmpeg: &Path, dir: &TempDir) -> Option<(Project, Vec<TimelineId>)> {
    let fields = [
        "-c:v",
        "mpeg2video",
        "-b:v",
        "15M",
        "-maxrate",
        "20M",
        "-bufsize",
        "9781248",
        "-g",
        "15",
        "-bf",
        "2",
        "-flags",
        "+ilme+ildct",
        "-vf",
        "setfield=tff",
    ];
    let h264 = ["-c:v", "libx264", "-preset", "ultrafast"];
    let sources = [
        // The disc's format, MPEG-2 that goes as it is.
        (("1920x1080", "30000/1001"), &fields[..], "fields.m2v"),
        // 1080p25: 1080i25.
        (("1920x1080", "25"), &h264[..], "p1080_25.mp4"),
        // 720p50: 720p50.
        (("1280x720", "50"), &h264[..], "p720_50.mp4"),
        // 720p29.97: no 720p format has the rate, so the disc's.
        (("1280x720", "30000/1001"), &h264[..], "p720_30.mp4"),
        // 1080p25 again, given the disc's format as its own in Transcode Settings.
        (("1920x1080", "25"), &h264[..], "own.mp4"),
    ];
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.bd_video = BdVideo::Hd1080i59;
    // (MPEG-2 for every format: quicker to make than H.264.)
    p.settings.bd_codec = BdCodec::Mpeg2;
    let mut timelines: Vec<TimelineId> = Vec::new();
    for (shape, codec, name) in sources {
        let file = made(ffmpeg, dir.join(name), shape, codec)?;
        let asset = p.add_asset(&file).unwrap();
        timelines.push(p.add_timeline(asset, Some(name.to_owned())).unwrap());
    }
    let own = p.timeline(timelines[4]).unwrap().video;
    p.assets.get_mut(&own).unwrap().bluray_video = Some(BdVideo::Hd1080i59);
    Some((p, timelines))
}

#[test]
fn an_hd_blu_ray_makes_each_title_in_its_videos_format() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg / ffprobe not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-hd-project-formats").unwrap();
    let Some((mut p, timelines)) = five_titles(&ffmpeg, &dir) else {
        eprintln!("ffmpeg cannot make the videos; skipping");
        return;
    };
    let formats: Vec<BdVideo> = timelines
        .iter()
        .map(|id| disccraft_dvd::title_bd_video(&p, p.timeline(*id).unwrap()))
        .collect();
    assert_eq!(
        formats,
        [
            BdVideo::Hd1080i59,
            BdVideo::Hd1080i50,
            BdVideo::Hd720p50,
            BdVideo::Hd1080i59,
            BdVideo::Hd1080i59
        ]
    );
    // None of them is HD on an SD disc; all are made in the disc's codec.
    for id in &timelines {
        let timeline = p.timeline(*id).unwrap();
        assert!(!disccraft_dvd::hd_on_sd(&p, timeline));
        assert_eq!(disccraft_dvd::title_bd_codec(&p, timeline), BdCodec::Mpeg2);
    }
    // Pop-ups over the first three: the disc's frame, 1080i25's and 720p50's.
    with_menus(&mut p, &timelines, 3);

    let estimate = disccraft_dvd::estimate(&p).unwrap();
    let out = dir.join("disc");
    let report = build_bdmv(&p, &out).unwrap();

    // Each title in its format, with square pixels.
    let said: Vec<String> = (1..=timelines.len())
        .map(|number| video_of(&ffprobe, &title_clip(&out, number)))
        .collect();
    let wanted = [
        ("mpeg2video,1920,1080,1:1,tt,", "30000/1001"),
        // (Its pictures as progressive frames of the 1080i25 stream, as on an SD disc: M6.1321.)
        ("mpeg2video,1920,1080,1:1,", "25/1"),
        ("mpeg2video,1280,720,1:1,progressive,", "50/1"),
        ("mpeg2video,1920,1080,1:1,", "30000/1001"),
        ("mpeg2video,1920,1080,1:1,", "30000/1001"),
    ];
    for (said, (start, rate)) in said.iter().zip(wanted) {
        assert!(
            said.starts_with(start) && said.ends_with(rate),
            "{said} is not {start}…{rate}"
        );
    }

    // The pop-ups, each on its title's frame at its rate (BD frame_rate_id: 3 is 25, 4 is 29.97, 6 is 50).
    let frames: Vec<(u16, u16, u8)> = (1..=3)
        .map(|number| {
            let popup = popup_of(&out, number);
            assert!(popup.popup && popup.out_of_mux);
            (popup.width, popup.height, popup.frame_rate_id)
        })
        .collect();
    assert_eq!(frames, [(1920, 1080, 4), (1920, 1080, 3), (1280, 720, 6)]);

    // As a player's decoder takes them.
    let streams = verify_streams(&out);
    let errors: Vec<String> = streams
        .problems
        .iter()
        .filter(|problem| problem.severity.name() == "error")
        .map(|problem| format!("{}: {}", problem.object, problem.message))
        .collect();
    assert_eq!(errors, [""; 0]);

    plays_every_title(
        &out,
        timelines.len(),
        &[(1920, 1080), (1920, 1080), (1280, 720)],
    );

    // The estimate is within the disc, and so is the build.
    assert!(estimate.estimated_bytes <= estimate.capacity_bytes);
    assert!(report.total_bytes <= estimate.capacity_bytes);
}

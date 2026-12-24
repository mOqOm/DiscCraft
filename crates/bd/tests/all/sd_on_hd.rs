//! M6.1414: an HD Blu-ray makes each title in the format Encore CS6's "Automatic" chooses for its video
//! (docs/encore-behavior.md 9.109): 720 x 480 video at 29.97 in SD as 480i and 720 x 576 at 25 as 576i, whatever the disc's
//! TV standard, at their own shape (4:3 or 16:9), and 720p25 and 1600 x 900 at 25 as 1080i25. A title that starts with SD
//! video and has other video too, and SD with a picture a field, stay in HD (docs/encore-behavior.md 10.1). In MPEG-2 and in
//! H.264: the clips and playlists say what the streams are, the subtitles and the pop-up over an SD title are drawn on its SD
//! frame, the streams read as a player's decoder takes them, and every title plays in the preview's interpreter. Needs
//! ffmpeg (with libx264) and ffprobe; skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::hd_on_sd::{made, plays_every_title, popup_of, title_clip, video_of, with_menus};
use disccraft_bd::build_bdmv;
use disccraft_project::{BdCodec, BdVideo, DiscKind, Project, SubtitleTrack, Tick, TimelineId};
use disccraft_test_support::{TempDir, ffmpeg, ffprobe};
use disccraft_vm::verify_streams;
use std::path::Path;
use std::process::Command;

/// An NTSC 1080i29.97 Blu-ray project of titles of a second of video ffmpeg makes in `dir`. `None` when it cannot.
fn six_titles(ffmpeg: &Path, dir: &TempDir) -> Option<(Project, Vec<TimelineId>)> {
    let fields = |aspect: &'static str, order: &'static str| {
        [
            "-c:v",
            "mpeg2video",
            "-b:v",
            "6M",
            "-g",
            "15",
            "-bf",
            "2",
            "-flags",
            "+ilme+ildct",
            "-aspect",
            aspect,
            "-vf",
            order,
        ]
    };
    let (ntsc, pal) = (
        fields("16:9", "setfield=bff"),
        fields("4:3", "setfield=tff"),
    );
    let h264 = ["-c:v", "libx264", "-preset", "ultrafast"];
    let sources = [
        (("720x480", "30000/1001"), &ntsc[..], "ntsc.m2v"),
        (("720x576", "25"), &pal[..], "pal.m2v"),
        (("1280x720", "25"), &h264[..], "p720_25.mp4"),
        (("1600x900", "25"), &h264[..], "p900_25.mp4"),
        // With a clip of 720p59.94 behind it.
        (("720x480", "30000/1001"), &ntsc[..], "mixed.m2v"),
        // A picture a field.
        (("720x480", "60000/1001"), &h264[..], "p480_59.mp4"),
    ];
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.bd_video = BdVideo::Hd1080i59;
    let mut timelines: Vec<TimelineId> = Vec::new();
    for (shape, codec, name) in sources {
        let file = made(ffmpeg, dir.join(name), shape, codec)?;
        let asset = p.add_asset(&file).unwrap();
        let id = p.add_timeline(asset, Some(name.to_owned())).unwrap();
        p.timeline_mut(id).unwrap().widescreen = Some(name != "pal.m2v");
        timelines.push(id);
    }
    let shape = ("1280x720", "60000/1001");
    let behind = made(ffmpeg, dir.join("p720_59.mp4"), shape, &h264)?;
    let behind = p.add_asset(&behind).unwrap();
    // (A second: 30 frames of 1001/30000 s.)
    let _ = p
        .append_timeline_video(timelines[4], behind, Tick(30 * 8_475_667_200))
        .unwrap();
    let srt = dir.join("lines.srt");
    std::fs::write(&srt, "1\n00:00:00,200 --> 00:00:00,800\nA line\n\n").unwrap();
    let srt = p.add_asset(&srt).unwrap();
    for id in &timelines[..2] {
        p.timeline_mut(*id).unwrap().subtitles.push(SubtitleTrack {
            stream: 0,
            asset: srt,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        });
    }
    Some((p, timelines))
}

/// The size of the subtitles of `clip`, as ffprobe reads it.
fn subtitles_of(ffprobe: &Path, clip: &Path) -> String {
    let output = Command::new(ffprobe)
        .args(["-v", "error", "-select_streams", "s:0"])
        .args(["-show_entries", "stream=width,height", "-of", "csv=p=0"])
        .arg(clip)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().next().unwrap_or_default();
    line.trim().trim_end_matches(',').to_owned()
}

#[test]
fn an_hd_blu_ray_makes_sd_video_in_sd() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg / ffprobe not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-sd-on-hd").unwrap();
    let Some((mut p, timelines)) = six_titles(&ffmpeg, &dir) else {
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
            BdVideo::Sd480i,
            BdVideo::Sd576i,
            BdVideo::Hd1080i50,
            BdVideo::Hd1080i50,
            BdVideo::Hd1080i59,
            BdVideo::Hd1080i59
        ]
    );
    with_menus(&mut p, &timelines, 3);
    for codec in [BdCodec::Auto, BdCodec::H264] {
        p.settings.bd_codec = codec;
        let (name, kind) = if codec == BdCodec::H264 {
            ("h264", "H264Video")
        } else {
            ("mpeg2video", "Mpeg2Video")
        };
        let estimate = disccraft_dvd::estimate(&p).unwrap();
        let out = dir.join(name);
        let report = build_bdmv(&p, &out).unwrap();

        // Each title in its format, the SD ones in the shape of their video.
        let said: Vec<String> = (1..=timelines.len())
            .map(|number| video_of(&ffprobe, &title_clip(&out, number)))
            .collect();
        let (wide, narrow) = if codec == BdCodec::H264 {
            ("40:33", "12:11")
        } else {
            ("32:27", "16:15")
        };
        let wanted = [
            (format!("{name},720,480,{wide},bb,"), "30000/1001"),
            (format!("{name},720,576,{narrow},tt,"), "25/1"),
            (format!("{name},1920,1080,1:1,"), "25/1"),
            (format!("{name},1920,1080,1:1,"), "25/1"),
            (format!("{name},1920,1080,1:1,"), "30000/1001"),
            (format!("{name},1920,1080,1:1,"), "30000/1001"),
        ];
        for (said, (start, rate)) in said.iter().zip(&wanted) {
            // (ffprobe says fields a second of H.264 coded as fields.)
            let fields = match *rate {
                "25/1" => "50/1",
                _ => "60000/1001",
            };
            assert!(
                said.starts_with(start) && (said.ends_with(rate) || said.ends_with(fields)),
                "{said} is not {start}…{rate}"
            );
        }

        // The clips say so: video_format 1 is 480i, 2 576i, 4 1080i; frame_rate 3 is 25, 4 is 29.97; aspect 2 is 4:3.
        for (number, (format, rate, aspect)) in [(1, 4, 3), (2, 3, 2), (4, 3, 3)].iter().enumerate()
        {
            let clip = title_clip(&out, number + 1);
            let clip = out
                .join("BDMV/CLIPINF")
                .join(clip.file_stem().unwrap())
                .with_extension("clpi");
            let info = disccraft_bdmv::clpi::read_clpi(&std::fs::read(&clip).unwrap()).unwrap();
            let wanted = format!(
                "{kind} {{ video_format: {format}, frame_rate: {rate}, aspect: {aspect} }}"
            );
            let info = format!("{info:?}");
            assert!(info.contains(&wanted), "{wanted}: {info}");
        }

        // The subtitles and the pop-ups on the title's frame, at its rate.
        let subtitles: Vec<String> = (1..=2)
            .map(|number| subtitles_of(&ffprobe, &title_clip(&out, number)))
            .collect();
        assert_eq!(subtitles, ["720,480", "720,576"]);
        let frames: Vec<(u16, u16, u8)> = (1..=3)
            .map(|number| {
                let popup = popup_of(&out, number);
                assert!(popup.popup && popup.out_of_mux);
                (popup.width, popup.height, popup.frame_rate_id)
            })
            .collect();
        assert_eq!(frames, [(720, 480, 4), (720, 576, 3), (1920, 1080, 3)]);

        // As a player's decoder takes them.
        let streams = verify_streams(&out);
        let errors: Vec<String> = streams
            .problems
            .iter()
            .filter(|problem| problem.severity.name() == "error")
            .map(|problem| format!("{}: {}", problem.object, problem.message))
            .collect();
        assert_eq!(errors, [""; 0]);
        for number in 1..=timelines.len() {
            let clip = title_clip(&out, number);
            let decoded = Command::new(&ffmpeg)
                .args(["-v", "error", "-xerror", "-i"])
                .arg(&clip)
                .args(["-map", "0:v:0", "-f", "null", "-"])
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&decoded.stderr);
            assert!(decoded.status.success(), "{clip:?}: {said}");
        }

        plays_every_title(
            &out,
            timelines.len(),
            &[(720, 480), (720, 576), (1920, 1080)],
        );

        // The estimate is within the disc, and so is the build; an SD title takes less than an HD one of the same time.
        assert!(estimate.estimated_bytes <= estimate.capacity_bytes);
        assert!(report.total_bytes <= estimate.capacity_bytes);
        let of = |id: TimelineId| {
            estimate
                .timelines
                .iter()
                .find(|(timeline, _)| *timeline == id)
                .map(|(_, bytes)| *bytes)
                .unwrap()
        };
        assert!(
            of(timelines[0]) < of(timelines[5]),
            "{:?}",
            estimate.timelines
        );
    }
}

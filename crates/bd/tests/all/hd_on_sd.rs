//! M6.1321: an SD Blu-ray keeps video of a Blu-ray HD format HD, as Encore CS6 does (docs/encore-behavior.md 9.81): a
//! 1920 x 1080 or 1440 x 1080 title at a rate of a format of that size takes it (25p becomes 1080i25 on an NTSC disc), a
//! 1280 x 720 one at 59.94, 50, 23.976 or 24 stays 720p, and the others are made SD. Its HD titles are in the disc's codec
//! (MPEG-2 here, as the SD titles), top field first with square pixels, and a pop-up over one is the SD menu on its HD
//! frame (1920 x 1080 at its rate). The disc's streams read as a player's decoder takes them, every title plays in the
//! preview's interpreter with its pop-up, and the estimate counts the HD titles at their rate. Needs ffmpeg (with libx264)
//! and ffprobe; skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_bd::build_bdmv;
use disccraft_project::{BdVideo, DiscKind, Link, Project, TimelineId};
use disccraft_test_support::{TempDir, ffmpeg, ffprobe};
use disccraft_vm::{BdLocation, BdVm, Key, load_bdmv, verify_streams};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A second of `size` at `rate` made by ffmpeg with `codec` (its arguments), at `out`. `None` when ffmpeg cannot make it.
pub(super) fn made(
    ffmpeg: &Path,
    out: PathBuf,
    (size, rate): (&str, &str),
    codec: &[&str],
) -> Option<PathBuf> {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size={size}:rate={rate},format=yuv420p"))
        .args(["-t", "1", "-threads", "1"])
        .args(codec)
        .arg(&out)
        .status();
    status.is_ok_and(|status| status.success()).then_some(out)
}

/// What ffprobe says of the first video stream of `file`: codec, size, pixel shape, field order and rate.
pub(super) fn video_of(ffprobe: &Path, file: &Path) -> String {
    let output = Command::new(ffprobe)
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
        .arg("stream=codec_name,width,height,field_order,sample_aspect_ratio,r_frame_rate")
        .args(["-of", "csv=p=0"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .trim_end_matches(',')
        .to_owned()
}

/// The clip file the first play item of playlist `number` of the disc in `out` plays.
pub(super) fn title_clip(out: &Path, number: usize) -> PathBuf {
    let playlist = disccraft_bdmv::mpls::read_mpls(
        &std::fs::read(out.join(format!("BDMV/PLAYLIST/{number:05}.mpls"))).unwrap(),
    )
    .unwrap();
    let clip = playlist.items.first().unwrap().clip;
    out.join(format!(
        "BDMV/STREAM/{}.m2ts",
        std::str::from_utf8(&clip).unwrap()
    ))
}

/// The interactive composition of the pop-up of playlist `number` of the disc in `out` (in its sub-path's clip).
pub(super) fn popup_of(out: &Path, number: usize) -> disccraft_pgs::ig::InteractiveComposition {
    let playlist = disccraft_bdmv::mpls::read_mpls(
        &std::fs::read(out.join(format!("BDMV/PLAYLIST/{number:05}.mpls"))).unwrap(),
    )
    .unwrap();
    let clip = playlist
        .sub_paths
        .first()
        .unwrap()
        .items
        .first()
        .unwrap()
        .clip;
    let clip = std::fs::read(out.join(format!(
        "BDMV/STREAM/{}.m2ts",
        std::str::from_utf8(&clip).unwrap()
    )))
    .unwrap();
    let segments: Vec<u8> = disccraft_m2tsmux::pes_payloads(&clip, disccraft_m2tsmux::IG_PID)
        .unwrap()
        .concat();
    let compositions = disccraft_pgs::read::interactive_compositions(&segments).unwrap();
    compositions.into_iter().next().unwrap()
}

/// An SD Blu-ray project of five titles, each a second of video ffmpeg makes in `dir`: SD MPEG-2, 1080i29.97 MPEG-2, and
/// H.264 of 720p59.94, 1080p25 and 720p29.97. `None` when ffmpeg cannot make one.
fn five_titles(ffmpeg: &Path, dir: &TempDir) -> Option<(Project, Vec<TimelineId>)> {
    let mpeg2 = ["-c:v", "mpeg2video", "-b:v", "6M", "-g", "15", "-bf", "2"];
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
        // SD MPEG-2 that goes as it is: an SD title.
        (("720x480", "30000/1001"), &mpeg2[..], "sd.m2v"),
        // 1080i29.97: kept HD.
        (("1920x1080", "30000/1001"), &fields[..], "fields.m2v"),
        // 720p59.94 H.264: kept HD, made MPEG-2.
        (("1280x720", "60000/1001"), &h264[..], "p720.mp4"),
        // 1080p25: 1080i25 on this NTSC disc.
        (("1920x1080", "25"), &h264[..], "p1080.mp4"),
        // 720p29.97: no 720p format has the rate, so SD.
        (("1280x720", "30000/1001"), &h264[..], "p720_30.mp4"),
    ];
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    assert_eq!(p.settings.bd_video, BdVideo::Sd);
    let mut timelines: Vec<TimelineId> = Vec::new();
    for (shape, codec, name) in sources {
        let file = made(ffmpeg, dir.join(name), shape, codec)?;
        let asset = p.add_asset(&file).unwrap();
        timelines.push(p.add_timeline(asset, Some(name.to_owned())).unwrap());
    }
    Some((p, timelines))
}

/// Gives `p` a top menu that plays each of `timelines` and that they end on, and a pop-up over the first `popups` that goes
/// back to it.
pub(super) fn with_menus(p: &mut Project, timelines: &[TimelineId], popups: usize) {
    let top = p.add_menu(Some("Top".to_string())).unwrap();
    p.menu_mut(top).unwrap().buttons.clear();
    for (number, id) in timelines.iter().enumerate() {
        let link = Link::Timeline {
            id: *id,
            chapter: 0,
        };
        p.add_button(top, format!("Title {}", number + 1), None, link)
            .unwrap();
    }
    let popup = p.add_menu(Some("Popup".to_string())).unwrap();
    p.menu_mut(popup).unwrap().buttons.clear();
    let back = Link::Menu {
        id: top,
        button: None,
    };
    p.add_button(popup, "Menu".to_string(), None, back.clone())
        .unwrap();
    p.menu_mut(popup).unwrap().popup = true;
    for id in &timelines[..popups] {
        p.timeline_mut(*id).unwrap().menu_remote = Link::Menu {
            id: popup,
            button: None,
        };
    }
    for id in timelines {
        p.timeline_mut(*id).unwrap().end_action = back.clone();
    }
    p.settings.first_play = back.clone();
    p.settings.title_remote = back;
}

/// Plays each of the `count` titles of the disc in `out` from its top menu (a column of buttons) in the preview's
/// interpreter: the first ones have their pop-up, on the frames of `frames` (one each), whose button goes back.
pub(super) fn plays_every_title(out: &Path, count: usize, frames: &[(u16, u16)]) {
    let disc = load_bdmv(out).unwrap();
    let mut vm = BdVm::start(&disc).unwrap();
    let BdLocation::Playing {
        playlist: menu_playlist,
        ..
    } = vm.state().location
    else {
        panic!("not in the menu: {:?}", vm.state().location);
    };
    for number in 1..=count {
        // (From the first button.)
        for _ in 0..count {
            vm.press(Key::Up).unwrap();
        }
        for _ in 1..number {
            vm.press(Key::Down).unwrap();
        }
        vm.press(Key::Enter).unwrap();
        let playlist = u32::try_from(number).unwrap();
        assert_eq!(
            vm.state().location,
            BdLocation::Playing { playlist, mark: 0 },
            "title {number}"
        );
        let frame = frames.get(number - 1);
        assert_eq!(vm.has_popup(), frame.is_some(), "title {number}");
        if let Some(frame) = frame {
            vm.popup_key();
            let (shown, view) = vm.menu().unwrap();
            assert!(shown.popup && view.open);
            assert_eq!(shown.size, *frame, "title {number}");
            vm.press(Key::Enter).unwrap();
        } else {
            vm.finish().unwrap();
        }
        assert!(
            matches!(vm.state().location, BdLocation::Playing { playlist, .. } if playlist == menu_playlist),
            "title {number}: {:?}",
            vm.state().location
        );
    }
}

#[test]
fn an_sd_blu_ray_keeps_hd_video_hd() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg / ffprobe not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-hd-on-sd").unwrap();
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
            BdVideo::Sd,
            BdVideo::Hd1080i59,
            BdVideo::Hd720p59,
            BdVideo::Hd1080i50,
            BdVideo::Sd
        ]
    );
    with_menus(&mut p, &timelines, 2);

    let estimate = disccraft_dvd::estimate(&p).unwrap();
    let out = dir.join("disc");
    let report = build_bdmv(&p, &out).unwrap();

    // Each title in its format: the HD ones with square pixels, 1080i29.97 top field first.
    let said: Vec<String> = (1..=timelines.len())
        .map(|number| video_of(&ffprobe, &title_clip(&out, number)))
        .collect();
    let starts = [
        "mpeg2video,720,480,",
        "mpeg2video,1920,1080,1:1,tt,30000/1001",
        "mpeg2video,1280,720,1:1,progressive,60000/1001",
        // (Its pictures as progressive frames of the 1080i25 stream, as on an HD disc: Encore codes them as fields.)
        "mpeg2video,1920,1080,1:1,progressive,25/1",
        "mpeg2video,720,480,",
    ];
    for (said, wanted) in said.iter().zip(starts) {
        assert!(said.starts_with(wanted), "{said} is not {wanted}: {said:?}");
    }

    // The pop-ups: the SD title's on the SD frame, the HD title's the same menu on the 1920 x 1080 frame at 29.97.
    let sd = popup_of(&out, 1);
    assert_eq!((sd.width, sd.height, sd.frame_rate_id), (720, 480, 4));
    let hd = popup_of(&out, 2);
    assert!(hd.popup && hd.out_of_mux);
    assert_eq!((hd.width, hd.height, hd.frame_rate_id), (1920, 1080, 4));

    // As a player's decoder takes them.
    let streams = verify_streams(&out);
    let errors: Vec<String> = streams
        .problems
        .iter()
        .filter(|problem| problem.severity.name() == "error")
        .map(|problem| format!("{}: {}", problem.object, problem.message))
        .collect();
    assert_eq!(errors, [""; 0]);

    // The first two have their pop-up: the SD title's on the SD frame, the HD title's on the 1920 x 1080 one.
    plays_every_title(&out, timelines.len(), &[(720, 480), (1920, 1080)]);

    // The estimate is within the disc and counts the HD titles at their rate (more than the SD titles of a second).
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
    for hd in &timelines[1..4] {
        assert!(of(*hd) > of(timelines[4]), "{:?}", estimate.timelines);
    }
}

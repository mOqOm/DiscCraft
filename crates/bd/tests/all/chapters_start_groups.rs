//! M6.877: every chapter of an HD Blu-ray's title starts a group of pictures, so a player that goes to it shows its
//! first picture and not up to a second of what is before it. The encoders start a group each second; only the groups a
//! chapter is in are encoded again, so a chapter that moves does not have the whole clip encoded again. Each picture of
//! the clip has a square of a brightness of its own: none is missing, twice or out of its place where the pieces meet.
//! ffmpeg makes the clip and reads the disc (skipped without it). M6.1193: the squares are 4 levels apart (1 before): a
//! group encoded again is fitted into the bits it had, and the quantiser of its last pictures can be too coarse to pass
//! a step of one level. M6.1200: the squares of the two encodes still agree within 0.5 of 255 (8 bits), and a picture
//! out of its place is 4.7 off. M6.1260: MPEG-2 in two passes too (its groups are coded with the long encode's
//! reference pictures). M6.1651: and an SD Blu-ray's chapters, NTSC and PAL, in H.264 and in MPEG-2.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use disccraft_bd::build_bdmv_with;
use disccraft_project::{
    BdCodec, BdVideo, BlurayTranscode, DiscKind, Link, Project, Tick, TimelineId, TranscodeMode,
    VideoStandard,
};
use disccraft_test_support::{TempDir, ffmpeg, ffprobe};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The pictures of the clip: 8 seconds of 23.976 a second.
const PICTURES: i64 = 192;
const TICKS: i64 = 254_016_000_000;

/// The time of frame `frame` of the timeline (29.97 a second).
fn frame(frame: i64) -> Tick {
    Tick(frame * TICKS * 1001 / 30_000)
}

/// A project that plays `video` with chapters at `chapters` (frames of the timeline), and its timeline. `mode`: the
/// video's rate mode, when not the default one.
fn project(
    video: &Path,
    (codec, mode): (BdCodec, Option<TranscodeMode>),
    chapters: &[i64],
) -> (Project, TimelineId) {
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.capacity = disccraft_project::Capacity::Bd25;
    project.settings.bd_video = BdVideo::Hd720p23;
    project.settings.bd_codec = codec;
    let asset = project.add_asset(video).unwrap();
    if let Some(mode) = mode {
        project.assets.get_mut(&asset).unwrap().bluray_transcode = Some(BlurayTranscode {
            kbps: 20_000,
            max_kbps: 30_000,
            preset: String::new(),
            quality: 5,
            mode,
        });
    }
    let timeline = project
        .add_timeline(asset, Some("Film".to_string()))
        .unwrap();
    for chapter in chapters {
        project
            .add_chapter(timeline, frame(*chapter), None)
            .unwrap();
    }
    project.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    (project, timeline)
}

/// The brightness of the square in the pictures of the disc's title, in the order they are shown.
fn shown(ffmpeg: &Path, stream: &Path) -> Vec<f64> {
    let shown = Command::new(ffmpeg)
        .args(["-v", "error", "-xerror", "-i"])
        .arg(stream)
        .args(["-map", "0:v", "-fps_mode", "passthrough"])
        .args(["-vf", "crop=240:240:0:0,scale=16:16", "-pix_fmt", "gray"])
        .args(["-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert!(
        shown.status.success() && shown.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&shown.stderr)
    );
    shown
        .stdout
        .as_chunks::<256>()
        .0
        .iter()
        .map(|picture| picture.iter().map(|value| f64::from(*value)).sum::<f64>() / 256.0)
        .collect()
}

/// The pictures (counted from the first one shown) that start a group.
fn groups(ffprobe: &Path, stream: &Path) -> Vec<i64> {
    groups_at(ffprobe, stream, (24_000, 1001))
}

/// The pictures (counted from the first one shown, `rate` a second) that start a group.
fn groups_at(ffprobe: &Path, stream: &Path, (num, den): (i64, i64)) -> Vec<i64> {
    let found = Command::new(ffprobe)
        .args(["-v", "error", "-select_streams", "v:0"])
        .args(["-show_entries", "packet=pts,flags", "-of", "csv=p=0"])
        .arg(stream)
        .output()
        .unwrap();
    let packets: Vec<(i64, bool)> = String::from_utf8_lossy(&found.stdout)
        .lines()
        .filter_map(|line| {
            let (pts, flags) = line.split_once(',')?;
            Some((pts.parse().ok()?, flags.contains('K')))
        })
        .collect();
    let first = packets.iter().map(|(pts, _)| *pts).min().unwrap();
    packets
        .iter()
        .filter(|(_, key)| *key)
        .map(|(pts, _)| ((pts - first) as f64 * num as f64 / den as f64 / 90_000.0).round() as i64)
        .collect()
}

/// The encodes in the cache, and how long each is.
fn encodes(cache: &Path) -> Vec<(String, u64)> {
    let mut found: Vec<(String, u64)> = std::fs::read_dir(cache)
        .unwrap()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            name.ends_with(".h264")
                .then(|| (name, entry.metadata().map_or(0, |data| data.len())))
        })
        .collect();
    found.sort();
    found
}

/// The clip, made by ffmpeg in `dir`.
fn steps(ffmpeg: &Path, dir: &TempDir) -> PathBuf {
    let video = dir.path().join("steps.mp4");
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(
            "nullsrc=size=320x180:rate=24000/1001,geq=\
             lum='if(lt(X,64)*lt(Y,64),30+mod(4*N,180),128+50*sin(X/9)*sin(Y/7))':cb=128:cr=128",
        )
        .args(["-frames:v", &PICTURES.to_string()])
        .args(["-c:v", "libx264", "-qp", "4", "-pix_fmt", "yuv420p"])
        .arg(&video)
        .status();
    assert!(made.is_ok_and(|status| status.success()));
    video
}

#[test]
fn every_chapter_starts_a_group_of_pictures() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("chapters-start-groups").unwrap();
    let video = steps(&ffmpeg, &dir);

    for (codec, mode) in [
        (BdCodec::H264, None),
        (BdCodec::Mpeg2, None),
        (BdCodec::Mpeg2, Some(TranscodeMode::Vbr2Pass)),
    ] {
        let name = format!("{codec:?}{}", mode.map_or("", |_| "-2pass"));
        let out = dir.path().join(format!("bd-{name}"));
        let cache = dir.path().join(format!("cache-{name}"));
        let stream = out.join("BDMV/STREAM/00001.m2ts");
        let build = |chapters: &[i64]| {
            let (project, _) = project(&video, (codec, mode), chapters);
            build_bdmv_with(&project, &out, &cache, &mut |_, _| {}).unwrap();
            (shown(&ffmpeg, &stream), groups(&ffprobe, &stream))
        };
        let (plain, regular) = build(&[]);
        assert_eq!(plain.len() as i64, PICTURES, "{name}");
        let long = encodes(&cache);
        assert_eq!(long.len(), 1, "{name}: {long:?}");

        // Frames 70, 121 (picture 96.8, next to the start of a group) and 200 of the timeline are pictures 56, 97 and 160 of
        // the disc.
        let (pictures, starts) = build(&[70, 121, 200]);
        for chapter in [56, 97, 160] {
            assert!(!regular.contains(&chapter), "{name}: {regular:?}");
            assert!(starts.contains(&chapter), "{name}: {starts:?}");
        }
        // The same pictures, in the same places, and as bright (a picture's neighbours are 4.7 of 255 off).
        assert_eq!(pictures.len() as i64, PICTURES, "{name}");
        for (at, (picture, plain)) in pictures.iter().zip(&plain).enumerate() {
            assert!(
                (picture - plain).abs() < 0.5,
                "{name}: picture {at} is {picture}, {plain} without chapters"
            );
        }

        // A chapter that moves has its own groups encoded, and nothing else.
        let before = encodes(&cache);
        assert!(long.iter().all(|file| before.contains(file)), "{name}");
        let (_, starts) = build(&[70, 121, 215]);
        assert!(starts.contains(&172), "{name}: {starts:?}");
        let after = encodes(&cache);
        assert!(before.iter().all(|file| after.contains(file)), "{name}");
        let more = after.len() - before.len();
        assert!((2..=4).contains(&more), "{name}: {after:?}");
        let longest = long.first().map_or(0, |(_, length)| *length);
        assert!(
            after
                .iter()
                .filter(|file| !before.contains(file))
                .all(|(_, length)| *length < longest / 2),
            "{name}: {after:?}"
        );
    }
}

/// M6.1651: an SD Blu-ray's chapters start groups of pictures too, NTSC and PAL, in H.264 (M10.41: the encode of an HD
/// title, with its groups on the chapters of M6.877) and in MPEG-2 (the DVD's encode, which starts a group on each
/// chapter), and its play list's marks are on them. A chapter a few pictures from the start of the encoders' groups (a
/// second apart in H.264, 18 or 15 pictures in MPEG-2) is where it was put. (M6.1648 took an SD title's marks for late
/// ones: its project's chapters were not those of Encore's.) A clip of H.264, encoded for each disc.
#[test]
fn an_sd_blu_rays_chapters_start_groups_too() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("sd-chapters-start-groups").unwrap();
    for (standard, rate, chapters) in [
        (VideoStandard::Ntsc, (30_000, 1001), [117, 235]),
        (VideoStandard::Pal, (25, 1), [92, 178]),
    ] {
        let video = dir.path().join(format!("{standard:?}.mp4"));
        let made = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=size=320x180:rate={}/{}", rate.0, rate.1))
            .args(["-frames:v", "300", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&video)
            .status();
        assert!(made.is_ok_and(|status| status.success()));
        let tick = |frame: i64| Tick(frame * TICKS * rate.1 / rate.0);
        for codec in [BdCodec::H264, BdCodec::Mpeg2] {
            let name = format!("{standard:?} {codec:?}");
            let out = dir.path().join(format!("bd-{standard:?}-{codec:?}"));
            let cache = dir.path().join(format!("cache-{standard:?}-{codec:?}"));
            let build = |chapters: &[i64]| {
                let mut project = Project::default();
                project.settings.kind = DiscKind::BluRay;
                project.settings.standard = standard;
                project.settings.bd_video = BdVideo::Sd;
                project.settings.bd_codec = codec;
                let asset = project.add_asset(&video).unwrap();
                let timeline = project.add_timeline(asset, None).unwrap();
                for chapter in chapters {
                    project.add_chapter(timeline, tick(*chapter), None).unwrap();
                }
                project.settings.first_play = Link::Timeline {
                    id: timeline,
                    chapter: 0,
                };
                build_bdmv_with(&project, &out, &cache, &mut |_, _| {}).unwrap();
                let stream = out.join("BDMV/STREAM/00001.m2ts");
                let list = std::fs::read(out.join("BDMV/PLAYLIST/00001.mpls")).unwrap();
                let list = disccraft_bdmv::mpls::read_mpls(&list).unwrap();
                let start = list.items[0].in_time;
                let marks: Vec<i64> = list
                    .marks
                    .iter()
                    .map(|mark| {
                        let ticks = f64::from(mark.time - start);
                        (ticks * rate.0 as f64 / rate.1 as f64 / 45_000.0).round() as i64
                    })
                    .collect();
                (groups_at(&ffprobe, &stream, rate), marks)
            };
            let (regular, _) = build(&[]);
            let (starts, marks) = build(&chapters);
            for chapter in chapters {
                assert!(!regular.contains(&chapter), "{name}: {regular:?}");
                assert!(starts.contains(&chapter), "{name}: {chapter} {starts:?}");
            }
            assert_eq!(marks, [0, chapters[0], chapters[1]], "{name}");
        }
    }
}

/// M6.878: so does a chapter in the black in front of a clip.
#[test]
fn a_chapter_in_a_gap_starts_a_group_too() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("chapters-in-gaps").unwrap();
    let video = steps(&ffmpeg, &dir);
    let (mut project, timeline) = project(&video, (BdCodec::H264, None), &[]);
    // 40 frames of the timeline are 32 pictures of the disc, and 25 are 20.
    project.timeline_mut(timeline).unwrap().video_gaps = vec![40];
    project.add_chapter(timeline, frame(25), None).unwrap();
    let out = dir.path().join("bd");
    build_bdmv_with(&project, &out, &dir.path().join("cache"), &mut |_, _| {}).unwrap();
    let stream = out.join("BDMV/STREAM/00001.m2ts");
    let starts = groups(&ffprobe, &stream);
    assert!(starts.contains(&20) && starts.contains(&32), "{starts:?}");
    let pictures = shown(&ffmpeg, &stream);
    assert_eq!(pictures.len() as i64, PICTURES + 32);
    assert!(pictures[..32].iter().all(|picture| *picture < 5.0));
    assert!(pictures[32] > 10.0);
}

/// M6.1383: the numbers (`idr_pic_id`) of the IDR pictures of the stream's video, each with the number of its packet in
/// decoding order, as ffmpeg's `trace_headers` reads them.
fn idr_numbers(ffmpeg: &Path, stream: &Path) -> Vec<(usize, u32)> {
    let traced = Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "trace", "-i"])
        .arg(stream)
        .args([
            "-map",
            "0:v",
            "-c",
            "copy",
            "-bsf:v",
            "trace_headers",
            "-f",
            "null",
            "-",
        ])
        .output()
        .unwrap();
    let mut packet = 0_usize;
    let mut found: Vec<(usize, u32)> = Vec::new();
    for line in String::from_utf8_lossy(&traced.stderr).lines() {
        if !line.contains("trace_headers") {
            continue;
        }
        if line.contains("Packet:") {
            packet += 1;
        } else if line.contains("idr_pic_id")
            && let Some(value) = line
                .rsplit('=')
                .next()
                .and_then(|value| value.trim().parse().ok())
            && found.last().is_none_or(|(last, _)| *last != packet)
        {
            found.push((packet, value));
        }
    }
    found
}

/// M6.1383: a chapter one picture after the start of a group (the clip's second picture, and a chapter right after
/// another one), and one on the clip's last picture, start groups of their own too: before, each started with the picture
/// before it, a picture early. The picture before it, or the chapter's own, is a group alone: H.264's is numbered apart
/// from the IDR pictures beside it. And in the black in front of a clip, a chapter a picture after its start and one a
/// picture before its end.
#[test]
fn a_chapter_a_picture_after_the_start_of_a_group_starts_one_too() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("chapters-a-picture-on").unwrap();
    let video = steps(&ffmpeg, &dir);
    // Frames 1, 70, 71 and 239 of the timeline are pictures 1, 56, 57 and 191 of the disc.
    let chapters = [1, 56, 57, 191];
    for codec in [BdCodec::H264, BdCodec::Mpeg2] {
        let name = format!("{codec:?}");
        let out = dir.path().join(format!("bd-{name}"));
        let cache = dir.path().join(format!("cache-{name}"));
        let stream = out.join("BDMV/STREAM/00001.m2ts");
        let build = |frames: &[i64]| {
            let (project, _) = project(&video, (codec, None), frames);
            build_bdmv_with(&project, &out, &cache, &mut |_, _| {}).unwrap();
            (shown(&ffmpeg, &stream), groups(&ffprobe, &stream))
        };
        let (plain, regular) = build(&[]);
        let (pictures, starts) = build(&[1, 70, 71, 239]);
        for chapter in chapters {
            assert!(!regular.contains(&chapter), "{name}: {regular:?}");
            assert!(starts.contains(&chapter), "{name}: {starts:?}");
        }
        assert!(starts.contains(&0), "{name}: {starts:?}");
        assert_eq!(pictures.len() as i64, PICTURES, "{name}");
        for (at, (picture, plain)) in pictures.iter().zip(&plain).enumerate() {
            assert!(
                (picture - plain).abs() < 0.5,
                "{name}: picture {at} is {picture}, {plain} without chapters"
            );
        }
        if codec == BdCodec::H264 {
            let numbers = idr_numbers(&ffmpeg, &stream);
            assert!(numbers.len() >= starts.len(), "{numbers:?}");
            for pair in numbers.windows(2) {
                let [(a, first), (b, second)] = pair else {
                    continue;
                };
                assert!(*b > a + 1 || first != second, "{numbers:?}");
            }
        }
    }

    // In the black of a gap of 40 frames (32 pictures): frames 1 and 39 are pictures 1 and 31.
    let (mut project, timeline) = project(&video, (BdCodec::H264, None), &[1, 39]);
    project.timeline_mut(timeline).unwrap().video_gaps = vec![40];
    let out = dir.path().join("bd-gap");
    build_bdmv_with(
        &project,
        &out,
        &dir.path().join("cache-gap"),
        &mut |_, _| {},
    )
    .unwrap();
    let stream = out.join("BDMV/STREAM/00001.m2ts");
    let starts = groups(&ffprobe, &stream);
    for start in [0, 1, 31, 32] {
        assert!(starts.contains(&start), "{starts:?}");
    }
    let pictures = shown(&ffmpeg, &stream);
    assert_eq!(pictures.len() as i64, PICTURES + 32);
    assert!(pictures[..32].iter().all(|picture| *picture < 5.0));
    assert!(pictures[32] > 10.0);
    let numbers = idr_numbers(&ffmpeg, &stream);
    assert!(numbers.len() >= starts.len(), "{numbers:?}");
    for pair in numbers.windows(2) {
        let [(a, first), (b, second)] = pair else {
            continue;
        };
        assert!(*b > a + 1 || first != second, "{numbers:?}");
    }
}

//! M6.1034: the Project Check tells of H.264 and MPEG-2 that goes on a Blu-ray as it is with GOPs longer than a Blu-ray's
//! (a second; two of H.264 up to 15 Mbit/s), as x264 and other encoders make them when they are not told of a disc. M6.1317:
//! MPEG-2 with a GOP longer than a second is converted, as Encore CS6 converts it, and is told of only where the project keeps
//! its source's video. M6.1320: but 1080i 25 MPEG-2 up to 30 frames, as Encore CS6 keeps it. ffmpeg makes the files; skipped
//! without it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::Command;

use disccraft_dvd::{BdMisfit, BdVideoFormat, TranscodeStatus};
use disccraft_project::{
    AssetId, BdVideo, BlurayTranscode, ClipTrim, DiscKind, Project, Tick, TimelineId,
    TranscodeMode, VideoStandard,
};
use disccraft_test_support::{TempDir, ffmpeg};

const FILM: &str = "24000/1001";
const FAST_FILM: &str = "60000/1001";
const SD: &str = "30000/1001";
/// 1080i 25 (M6.1320).
const PAL_HD: &str = "25";

/// Seven seconds of 1280 x 720 pictures (720 x 480 at `SD`'s rate, 1920 x 1080 at `PAL_HD`'s), `rate` a second, in the
/// file `name`, coded as `coding` says; `None` when this ffmpeg cannot.
fn made(ffmpeg: &Path, dir: &TempDir, name: &str, rate: &str, coding: &str) -> Option<PathBuf> {
    let out = dir.join(name);
    let (size, shape) = match rate {
        SD => ("720x480", "4:3"),
        PAL_HD => ("1920x1080", "16:9"),
        _ => ("1280x720", "16:9"),
    };
    let args = format!(
        "-v error -y -f lavfi -i testsrc2=size={size}:rate={rate}:duration=7 -aspect {shape} -pix_fmt yuv420p -threads 2 {coding}"
    );
    let made = Command::new(ffmpeg)
        .args(args.split_whitespace())
        .arg(&out)
        .status()
        .is_ok_and(|status| status.success());
    made.then_some(out)
}

/// Takes the marks of the pictures to start at (the random access indicators, H.222.0 2.4.3.5) but the first out of the
/// transport stream at `path`, as streams have them whose sender marks but few.
fn without_marks(path: &Path) {
    let mut stream = std::fs::read(path).unwrap();
    let packets = stream.as_chunks_mut::<188>().0.iter_mut();
    let marked =
        packets.filter(|packet| packet[3] & 0x20 != 0 && packet[4] > 0 && packet[5] & 0x40 != 0);
    let mut taken = 0;
    for packet in marked.skip(1) {
        packet[5] &= !0x40;
        taken += 1;
    }
    assert!(taken > 0);
    std::fs::write(path, stream).unwrap();
}

/// A Blu-ray of film (or of `FAST_FILM`, or an `SD` one) with a title of the file at `path`, which goes there as it is.
fn title(path: &Path, rate: &str) -> (Project, AssetId, TimelineId) {
    let made = disc(path, rate);
    assert!(
        disccraft_dvd::asset_goes_as_is(&made.0, made.1),
        "{}",
        path.display()
    );
    made
}

/// A Blu-ray of film (or of `FAST_FILM`, or an `SD` one, or a PAL one of `PAL_HD`) with a title of the file at `path`.
fn disc(path: &Path, rate: &str) -> (Project, AssetId, TimelineId) {
    let mut project = Project::default();
    project.settings.standard = if rate == PAL_HD {
        VideoStandard::Pal
    } else {
        VideoStandard::Ntsc
    };
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = match rate {
        FILM => BdVideo::Hd720p23,
        FAST_FILM => BdVideo::Hd720p59,
        PAL_HD => BdVideo::Hd1080i50,
        _ => BdVideo::Sd,
    };
    let asset = project.add_asset(path).unwrap();
    let timeline = project.add_timeline(asset, None).unwrap();
    (project, asset, timeline)
}

/// The transcode status of the video `asset` of `project`.
fn status(project: &Project, asset: AssetId) -> Option<TranscodeStatus> {
    disccraft_dvd::transcode_status(project, None)
        .get(&asset)
        .copied()
}

/// The GOP that the Project Check tells of, and the most it says there can be.
fn told(project: &Project) -> Option<String> {
    let problems = disccraft_check::check_project(project);
    let mut long = problems
        .into_iter()
        .filter(|problem| problem.code == "bdLongGop");
    let found = long.next()?;
    assert_eq!(long.next(), None);
    let (_, gop) = found.message.split_once(" a GOP of ").unwrap();
    let (gop, most) = gop.split_once(" of the file, more than the ").unwrap();
    Some(format!("{gop}, {}", most.split_once(' ').unwrap().0))
}

#[test]
fn h264_with_long_gops_is_told_of() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("blu-ray-gops").unwrap();
    let slow = "-b:v 4M -maxrate 8M -bufsize 8M -x264-params nal-hrd=none";
    let fast = "-b:v 24M -minrate 24M -maxrate 24M -bufsize 4M -x264-params nal-hrd=cbr";
    for (name, coding, rate, told_of) in [
        // As an encoder makes it that is not told of a disc: 250 pictures at the most.
        (
            "a.mp4",
            slow,
            FILM,
            Some((250, "168 frames at 00;00;00;00, 48")),
        ),
        (
            "b.mkv",
            slow,
            FILM,
            Some((100, "100 frames at 00;00;00;00, 48")),
        ),
        (
            "c.ts",
            slow,
            FILM,
            Some((60, "60 frames at 00;00;00;00, 48")),
        ),
        // Two seconds, which a slow video may have and a fast one may not.
        ("d48.mp4", slow, FILM, None),
        ("e120.mkv", slow, FAST_FILM, None),
        (
            "f.mp4",
            fast,
            FILM,
            Some((48, "48 frames at 00;00;00;00, 24")),
        ),
        (
            "g.ts",
            fast,
            FAST_FILM,
            Some((61, "61 frames at 00;00;00;00, 60")),
        ),
        ("h24.mkv", fast, FILM, None),
        ("i60.ts", fast, FAST_FILM, None),
        // Open GOPs; those whose I pictures the file does not mark are looked for.
        ("j24.ts", "open", FILM, None),
        ("l24.ts", "unmarked", FILM, None),
        (
            "m.ts",
            "unmarked",
            FILM,
            Some((60, "60 frames at 00;00;02;15, 48")),
        ),
        (
            "k.ts",
            "open",
            FILM,
            Some((60, "60 frames at 00;00;02;15, 48")),
        ),
    ] {
        let digits = name.split('.').next().unwrap();
        let digits: String = digits.chars().filter(char::is_ascii_digit).collect();
        let gop = told_of.map_or_else(|| digits.parse().unwrap(), |(gop, _)| gop);
        let open = format!("{slow}:open-gop=1");
        // (Without the recovery points too: an I picture with its parameter sets, as camcorders write them.)
        let bare = format!("{open} -bsf:v filter_units=remove_types=6");
        let is_unmarked = coding == "unmarked";
        let coding = match coding {
            "open" => &open,
            "unmarked" => &bare,
            _ => coding,
        };
        let coding = format!(
            "-c:v libx264 -preset ultrafast -bf 2 -level 4.1 -g {gop} -sc_threshold 0 {coding}"
        );
        let Some(path) = made(&ffmpeg, &dir, name, rate, &coding) else {
            eprintln!("this ffmpeg makes no H.264; skipping");
            return;
        };
        if is_unmarked {
            without_marks(&path);
        }
        let (project, ..) = title(&path, rate);
        let told_of = told_of.map(|(_, words)| words);
        assert_eq!(told(&project).as_deref(), told_of, "{name}");
    }
}

/// M6.1317: MPEG-2 with a GOP longer than a second is converted for a Blu-ray at any bit rate, as Encore CS6 converts a 23.976
/// stream with GOPs of 25 frames and keeps one with 24, and is not told of then: the status and the reason say it. All of the
/// file counts, as when Encore imports it. Where the project keeps its source's video it goes on as it is, and is told of.
/// M6.1320: 1080i 25 up to 30 frames, as Encore CS6 keeps it (and SD at 25 up to 25, the dvd crate's test).
#[test]
fn mpeg2_with_long_gops_is_converted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("blu-ray-mpeg2-gops").unwrap();
    // The file, its rate, GOP and most Mbit/s, and the most frames of a Blu-ray's GOP when it is converted for a longer one.
    for (name, rate, gop, most, long) in [
        ("a.ts", FILM, 30, 25, Some(24)),
        ("b.m2v", FILM, 30, 25, Some(24)),
        ("c.ts", FILM, 24, 25, None),
        ("d.m2v", FILM, 24, 25, None),
        ("k.m2v", FILM, 25, 25, Some(24)),
        ("l.ts", FILM, 25, 25, Some(24)),
        // (Slow ones too: H.264's may be two seconds long there.)
        ("e.ts", FILM, 30, 12, Some(24)),
        ("f.m2v", FILM, 30, 12, Some(24)),
        ("g.m2v", FILM, 50, 12, Some(24)),
        ("h.m2v", SD, 90, 9, Some(30)),
        ("i.mpg", SD, 90, 9, Some(30)),
        ("j.m2v", SD, 45, 9, Some(30)),
        ("m.m2v", SD, 31, 9, Some(30)),
        ("n.m2v", SD, 30, 9, None),
        // M6.1320: 1080i 25 up to 30.
        ("p.m2v", PAL_HD, 30, 25, None),
        ("q.m2v", PAL_HD, 31, 25, Some(30)),
    ] {
        let interlaced = if rate == PAL_HD {
            " -flags +ilme+ildct"
        } else {
            ""
        };
        let coding = format!(
            "-c:v mpeg2video -b:v 6M -maxrate {most}M -bufsize 1835k -g {gop} -bf 0 -sc_threshold 1000000000{interlaced}"
        );
        let path = made(&ffmpeg, &dir, name, rate, &coding).unwrap();
        let (mut project, asset, _) = disc(&path, rate);
        let misfit = disccraft_dvd::bd_misfit(&project, asset);
        let misfit = misfit.map(|found| match found {
            BdMisfit::LongGop(found) => (found.frames, found.most, found.start),
            other => panic!("{name}: {other:?}"),
        });
        assert_eq!(misfit, long.map(|most| (gop, most, Tick(0))), "{name}");
        assert_eq!(
            disccraft_dvd::asset_goes_as_is(&project, asset),
            long.is_none(),
            "{name}"
        );
        assert_eq!(
            disccraft_dvd::video_fits_as_is(&project, asset),
            long.is_none(),
            "{name}"
        );
        let wanted = if long.is_some() {
            TranscodeStatus::Untranscoded
        } else {
            TranscodeStatus::Unneeded
        };
        assert_eq!(status(&project, asset), Some(wanted), "{name}");
        assert_eq!(told(&project), None, "{name}");
        if rate == SD {
            continue;
        }
        // Kept as it is with the source's video (on an HD Blu-ray): told of, at a second whatever its bit rate.
        project.settings.bd_source_video_only = true;
        assert!(disccraft_dvd::asset_goes_as_is(&project, asset), "{name}");
        assert_eq!(disccraft_dvd::bd_misfit(&project, asset), None);
        assert_eq!(status(&project, asset), Some(TranscodeStatus::Unneeded));
        let zero = if rate == PAL_HD {
            "00:00:00:00"
        } else {
            "00;00;00;00"
        };
        let told_of = long.map(|most| format!("{gop} frames at {zero}, {most}"));
        assert_eq!(told(&project), told_of, "{name}");
    }
    // GOPs of a second, then one of five: trimmed to the short ones, it is still converted (all of the file counts).
    let coding = "-c:v mpeg2video -b:v 6M -maxrate 25M -bufsize 1835k -g 250 -bf 0 -sc_threshold 1000000000 \
                  -force_key_frames 0,1.001,2.002";
    let path = made(&ffmpeg, &dir, "o.m2v", FILM, coding).unwrap();
    let (mut project, asset, timeline) = disc(&path, FILM);
    // (From 2.002 seconds on, in milliseconds.)
    let long = Some((120, 24, 2002));
    let misfit = |project: &Project| {
        let found = disccraft_dvd::bd_misfit(project, asset);
        let milliseconds = |start: Tick| (start.0 as f64 / 254_016_000.0).round() as i64;
        found.map(|found| match found {
            BdMisfit::LongGop(found) => (found.frames, found.most, milliseconds(found.start)),
            other => panic!("{other:?}"),
        })
    };
    assert_eq!(misfit(&project), long);
    for (start, end) in [(0, Some(48)), (24, Some(48)), (48, None)] {
        project.timeline_mut(timeline).unwrap().video_trims = vec![ClipTrim { start, end }];
        assert!(!disccraft_dvd::asset_goes_as_is(&project, asset));
        assert_eq!(misfit(&project), long, "{start} to {end:?}");
        assert_eq!(told(&project), None);
    }
}

/// Only what plays counts, and only what goes on the disc as it is.
#[test]
fn a_long_gop_that_is_not_on_the_disc_is_not_told_of() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("blu-ray-gops-played").unwrap();
    // GOPs of a second, then one of five.
    let coding = "-c:v libx264 -preset ultrafast -bf 2 -level 4.1 -g 250 -sc_threshold 0 -b:v 4M -maxrate 8M -bufsize 8M \
                  -force_key_frames 0,1.001,2.002";
    let Some(path) = made(&ffmpeg, &dir, "a.mp4", FILM, coding) else {
        eprintln!("this ffmpeg makes no H.264; skipping");
        return;
    };
    let (mut project, asset, timeline) = title(&path, FILM);
    let long = Some("120 frames at 00;00;02;00, 48");
    assert_eq!(told(&project).as_deref(), long);
    for (start, end, told_of) in [(0, Some(60), None), (30, Some(60), None), (60, None, long)] {
        project.timeline_mut(timeline).unwrap().video_trims = vec![ClipTrim { start, end }];
        assert!(disccraft_dvd::asset_goes_as_is(&project, asset));
        assert_eq!(told(&project).as_deref(), told_of, "{start} to {end:?}");
    }
    // With a quality preset it is converted.
    project.assets.get_mut(&asset).unwrap().bluray_transcode = Some(BlurayTranscode {
        kbps: 20_000,
        max_kbps: 30_000,
        preset: String::new(),
        quality: disccraft_project::BEST_QUALITY,
        mode: TranscodeMode::Vbr,
    });
    assert_eq!(told(&project), None);
    project.assets.get_mut(&asset).unwrap().bluray_transcode = None;
    assert_eq!(told(&project).as_deref(), long);
    // No title plays it, or it is converted for a DVD.
    project.settings.kind = DiscKind::Dvd;
    assert_eq!(told(&project), None);
    project.settings.kind = DiscKind::BluRay;
    let _ = project.timelines.remove(&timeline);
    assert_eq!(told(&project), None);
}

/// M6.1334: video whose own headers ask a decoder for a larger buffer than its level allows (MPEG-2's sequence header,
/// H.264's HRD parameters) is converted for a Blu-ray, as Encore CS6 converts High-1440 MPEG-2 of 1280 x 720 and 1440 x 1080
/// with a buffer of 9.01 Mbit (docs/encore-behavior.md 9.81), and is not told of then: the status and the reason say it.
/// Where the project keeps its source's video it goes on as it is, and is told of. M6.1343: so is H.264 within its level
/// that asks for more than a Blu-ray player's 30 Mbit (as graphics cards' encoders do), and is told of as that. M6.1349: but
/// H.264 that needs no more than a player has goes on as it is (with DiscCraft's HRD) and is not told of, kept or not.
#[test]
fn video_asking_for_a_buffer_over_its_levels_is_converted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("blu-ray-big-buffers").unwrap();
    let mpeg2 = |most: &str, buffer: &str| {
        format!(
            "-c:v mpeg2video -b:v 6M -maxrate {most} -bufsize {buffer} -g 12 -bf 2 -sc_threshold 1000000000"
        )
    };
    let h264 = |buffer: &str| {
        format!(
            "-c:v libx264 -preset ultrafast -bf 2 -level 4.1 -g 24 -sc_threshold 0 -b:v 4M -maxrate 30M -bufsize {buffer} \
             -x264-params nal-hrd=vbr"
        )
    };
    // M6.1349: two seconds of noise at 60 Mbit/s, then the plain pictures: at 40 Mbit/s a player's 30 Mbit is not enough.
    let needing = |buffer: &str| {
        format!(
            "-c:v libx264 -preset ultrafast -bf 2 -level 4.1 -g 24 -sc_threshold 0 -crf 18 -maxrate 60M -bufsize {buffer} \
             -x264-params nal-hrd=vbr -vf noise=alls=100:allf=t:enable=lt(t\\,2)"
        )
    };
    let fields = format!("{} -flags +ilme+ildct", mpeg2("25M", "10010624"));
    // The file, its rate and coding, the most buffer (bits) of its level when it asks for more, and (M6.1349) whether it
    // needs no more than a Blu-ray player has, so that it goes on as it is with DiscCraft's HRD.
    for (name, rate, coding, most, told) in [
        // 720p 59.94 at High-1440 (ffmpeg's level for it), as Encore's c: 9 011 200 bits.
        (
            "a.m2v",
            FAST_FILM,
            mpeg2("20M", "9011200"),
            Some(7_340_032),
            false,
        ),
        ("b.m2v", FAST_FILM, mpeg2("20M", "7340032"), None, false),
        // 1080i 25 at High.
        ("c.m2v", PAL_HD, fields, Some(9_781_248), false),
        // SD at Main level, a DVD's buffer.
        ("d.m2v", SD, mpeg2("8M", "2500k"), Some(1_835_008), false),
        ("e.m2v", SD, mpeg2("8M", "1835k"), None, false),
        // Level 4.1 Main profile H.264 (x264's ultrafast with B pictures): 62 500 000 bits times 1.2 for its NAL units. (M6.1349:
        // at 4 Mbit/s it needs far less, and goes on as it is: it was converted.)
        ("f.ts", FILM, h264("100M"), Some(75_000_000), true),
        ("g.ts", FILM, h264("30M"), None, false),
        // M6.1343: within the level, more than a Blu-ray player's 30 Mbit (NVIDIA's encoder at 20 Mbit/s asks for 40). (M6.1349:
        // as f.ts.)
        ("h.ts", FILM, h264("40M"), Some(30_000_000), true),
        // M6.1349: what needs more than a player has is converted, within the level and over it.
        ("j.ts", FILM, needing("70M"), Some(30_000_000), false),
        ("k.ts", FILM, needing("100M"), Some(75_000_000), false),
    ] {
        let Some(path) = made(&ffmpeg, &dir, name, rate, &coding) else {
            eprintln!("this ffmpeg cannot make {name}; skipping");
            return;
        };
        let (mut project, asset, _) = disc(&path, rate);
        let asked = disccraft_dvd::buffer_over_level(&path);
        assert_eq!(asked.map(|buffer| buffer.most.1), most, "{name}");
        let format = BdVideoFormat::of_asset(&project, asset);
        let rewritten = format.is_some_and(|format| disccraft_dvd::hrd_rewritten(&path, format));
        assert_eq!(rewritten, told, "{name}");
        // (Converted, and told of where the source's video is kept: what needs more.)
        let most = most.filter(|_| !told);
        let found = disccraft_dvd::bd_misfit(&project, asset).map(|misfit| match misfit {
            BdMisfit::Buffer(buffer) => buffer,
            other => panic!("{name}: {other:?}"),
        });
        assert_eq!(found.map(|buffer| buffer.most.1), most, "{name}");
        // (M6.1343: a Blu-ray's 30 Mbit, not the level's.)
        let disc = most.map(|most| most == 30_000_000);
        assert_eq!(found.map(|buffer| buffer.disc), disc, "{name}");
        assert!(
            found.is_none_or(|buffer| buffer.asked.1 > buffer.most.1),
            "{name}: {found:?}"
        );
        let kept = most.is_none();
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
        assert_eq!(told_big(&project), None, "{name}");
        if rate == SD {
            continue;
        }
        // Kept as it is with the source's video (on an HD Blu-ray): told of.
        project.settings.bd_source_video_only = true;
        assert!(disccraft_dvd::asset_goes_as_is(&project, asset), "{name}");
        assert_eq!(disccraft_dvd::bd_misfit(&project, asset), None, "{name}");
        assert_eq!(status(&project, asset), Some(TranscodeStatus::Unneeded));
        let told_of = found.map(|buffer| (buffer.asked.1, buffer.most.1, buffer.disc));
        assert_eq!(told_big(&project), told_of, "{name}");
    }
}

/// The buffer that the Project Check tells of (M6.1334), its level's, and (M6.1343) whether that is a Blu-ray player's.
fn told_big(project: &Project) -> Option<(u64, u64, bool)> {
    let problems = disccraft_check::check_project(project);
    let mut big = problems
        .into_iter()
        .filter(|problem| problem.code == "bdBigBuffer");
    let found = big.next()?;
    assert_eq!(big.next(), None);
    let number = |after: &str| {
        let (_, rest) = found.message.split_once(after).unwrap();
        rest.split(' ').next().unwrap().parse().unwrap()
    };
    let disc = found.message.contains(" of a Blu-ray player,");
    Some((number(" a buffer of "), number(" more than the "), disc))
}

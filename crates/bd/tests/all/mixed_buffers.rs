//! M6.1384: a Blu-ray title whose H.264 mixes recordings that go on the disc as they are, saying their buffer (x264 made for
//! a Blu-ray, NVIDIA's encoder that refers to no B picture, a camera's 1080i), with parts DiscCraft encodes (another clip,
//! black, the frames before a late first picture; or a recording with DiscCraft's HRD, M6.1349) says one buffer all through:
//! DiscCraft's HRD parameters and messages in the recordings' parameter sets and messages too, the times going on from part
//! to part. The disc's check (`check-disc --streams`) finds where they do not (some parts say a buffer and others none, or
//! the frames a decoder keeps change at an IDR picture), which it did in each of these before. The recordings' pictures stay
//! as they are, to the bit (ffmpeg decodes them, finding no error, to the files' own); a title of one kind stays as it was.
//! M6.1388: so does a title of recordings alone that do not say alike whether they say a buffer, or how many frames a
//! decoder keeps; a title of mostly 1440 x 1080 recordings (a camcorder's AVCHD, a broadcast recording) has what it encodes
//! as wide; and a recording at level 3.2 says 4.1 beside what is encoded.
//! Needs ffmpeg with libx264 (and for one of them NVIDIA's encoder); skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_bd::build_bdmv;
use disccraft_project::{BdCodec, BdVideo, DiscKind, Link, Project, Tick};
use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::h264_sps::{self, Sps};
use disccraft_vm::verify_streams;
use std::path::{Path, PathBuf};
use std::process::Command;

/// What a disc's check says of a buffer said all through: DiscCraft's.
const ONE_BUFFER: &str = "says 40.0 Mbit/s and a buffer of 30.0 Mbit";
/// Frames a second.
const NTSC_60: (i64, i64) = (60_000, 1001);
const FILM: (i64, i64) = (24_000, 1001);

/// ffmpeg, telling only of errors and writing over what is there.
fn command(ffmpeg: &Path) -> Command {
    let mut command = Command::new(ffmpeg);
    let _ = command.args(["-v", "error", "-y"]);
    command
}

/// Runs `command`; whether it made what it was asked.
fn ran(command: &mut Command) -> bool {
    command.status().is_ok_and(|status| status.success())
}

/// `frames` of `picture` (lavfi) of `size` at `rate`, coded by x264 for a Blu-ray at level 4.1 saying its buffer (8 Mbit/s,
/// 16 at the most, 8 Mbit; `more` behind its options), at `out`. `None` when ffmpeg cannot make it.
fn x264(
    ffmpeg: &Path,
    out: PathBuf,
    (picture, size, rate): (&str, &str, &str),
    frames: u32,
    more: &str,
) -> Option<PathBuf> {
    let source = format!("{picture}=size={size}:rate={rate},format=yuv420p");
    let frames = frames.to_string();
    let options = "bluray-compat=1:aud=1:slices=4:keyint=24:bframes=2:force-cfr=1:nal-hrd=vbr";
    let made = ran(command(ffmpeg)
        .args(["-f", "lavfi", "-i", &source, "-frames:v", &frames])
        .args(["-c:v", "libx264", "-threads", "1"])
        .args(["-preset", "veryfast", "-level", "4.1"])
        .args(["-x264opts", &format!("{options}{more}")])
        .args(["-b:v", "8M", "-maxrate", "16M", "-bufsize", "8M"])
        .arg(&out));
    made.then_some(out)
}

/// Two seconds of 1080i 29.97 as a camera records it (x264's MBAFF, the top field first, in a transport stream), `width`
/// wide (M6.1388: 1440, HDV's and AVCHD's, its pixels 4:3, shown 16:9), at `out`. `None` when ffmpeg cannot make it.
fn camera(ffmpeg: &Path, out: PathBuf, width: u32) -> Option<PathBuf> {
    let source = format!("testsrc2=size={width}x1080:rate=60000/1001,format=yuv420p");
    let fields = match width {
        1440 => "interlace=scan=tff,setsar=4/3",
        _ => "interlace=scan=tff",
    };
    let options =
        "bluray-compat=1:aud=1:slices=4:keyint=15:bframes=2:force-cfr=1:nal-hrd=vbr:tff=1";
    let made = ran(command(ffmpeg)
        .args(["-f", "lavfi", "-i", &source, "-frames:v", "60"])
        .args(["-vf", fields])
        .args(["-c:v", "libx264", "-threads", "1"])
        .args(["-preset", "veryfast", "-level", "4.1"])
        .args(["-x264opts", options])
        .args(["-b:v", "12M", "-maxrate", "24M", "-bufsize", "15M"])
        .args(["-f", "mpegts"])
        .arg(&out));
    made.then_some(out)
}

/// `frames` of testsrc of `size` at `rate` as MPEG-2 in a transport stream: a clip a Blu-ray's H.264 title converts.
fn mpeg2(ffmpeg: &Path, out: PathBuf, (size, rate): (&str, &str), frames: u32) -> Option<PathBuf> {
    let source = format!("testsrc=size={size}:rate={rate},format=yuv420p");
    let frames = frames.to_string();
    let made = ran(command(ffmpeg)
        .args(["-f", "lavfi", "-i", &source, "-frames:v", &frames])
        .args(["-c:v", "mpeg2video", "-q:v", "3", "-f", "mpegts"])
        .arg(&out));
    made.then_some(out)
}

/// A Blu-ray of `video` coded as H.264 (`rate` frames a second), whose title plays `clips` one after another, each of so
/// many frames.
fn disc(video: BdVideo, (num, den): (i64, i64), clips: &[(&Path, i64)]) -> Project {
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.bd_video = video;
    p.settings.bd_codec = BdCodec::H264;
    let mut timeline = None;
    let mut frames = 0;
    for (clip, own) in clips {
        let asset = p.add_asset(clip).unwrap();
        match timeline {
            None => timeline = Some(p.add_timeline(asset, Some("Main".to_string())).unwrap()),
            Some(timeline) => {
                let join = Tick(frames * 254_016_000_000 * den / num);
                let _ = p.append_timeline_video(timeline, asset, join).unwrap();
            }
        }
        frames += own;
    }
    p.settings.first_play = Link::Timeline {
        id: timeline.unwrap(),
        chapter: 0,
    };
    p
}

/// The NAL units of the H.264 of the stream file `file` (Annex B, without their start codes), by ffmpeg.
fn nals(ffmpeg: &Path, file: &Path, dir: &Path) -> Vec<Vec<u8>> {
    let es = dir.join("video.h264");
    assert!(ran(command(ffmpeg)
        .arg("-i")
        .arg(file)
        .args(["-map", "0:v:0", "-c", "copy", "-f", "h264"])
        .arg(&es)));
    let data = std::fs::read(&es).unwrap();
    let starts: Vec<usize> = (0..data.len().saturating_sub(2))
        .filter(|at| data[*at..*at + 3] == [0, 0, 1])
        .collect();
    let ends = starts.iter().skip(1).copied().chain([data.len()]);
    starts
        .iter()
        .zip(ends)
        .map(|(start, end)| {
            let mut nal = data[start + 3..end].to_vec();
            while nal.last() == Some(&0) {
                let _ = nal.pop();
            }
            nal
        })
        .filter(|nal| !nal.is_empty())
        .collect()
}

/// What the sequence parameter sets of `file`'s H.264 say (M6.1388), one after another, each once where it goes on
/// (`of`: what of them).
fn sets<T: PartialEq>(ffmpeg: &Path, file: &Path, dir: &Path, of: impl Fn(&Sps) -> T) -> Vec<T> {
    let nals = nals(ffmpeg, file, dir);
    let sets = nals.iter().filter(|nal| nal[0] & 0x1F == 7);
    let mut said: Vec<T> = sets
        .map(|nal| of(&h264_sps::parse(&nal[1..]).unwrap()))
        .collect();
    said.dedup();
    said
}

/// A built disc's title: whether any of its video was encoded, what its check says of its stream, its errors, and the MD5 of
/// each picture ffmpeg decodes of it (finding no error).
struct Built {
    encoded: bool,
    said: String,
    errors: Vec<String>,
    pictures: Vec<String>,
}

/// The MD5 of each picture of `file`'s video, decoded by ffmpeg; one that finds an error fails the test.
fn pictures(ffmpeg: &Path, file: &Path) -> Vec<String> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-err_detect", "explode", "-i"])
        .arg(file)
        .args(["-map", "0:v:0", "-fps_mode", "passthrough"])
        .args(["-f", "framemd5", "-"])
        .output()
        .unwrap();
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{file:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.rsplit(',').next().map(|hash| hash.trim().to_string()))
        .collect()
}

fn built(ffmpeg: &Path, p: &Project, out: &Path) -> Built {
    let _ = build_bdmv(p, out).unwrap();
    let cache = std::fs::read_dir(out.join("disccraft-cache"));
    let mut cached = cache.into_iter().flatten().filter_map(Result::ok);
    let encoded = cached.any(|entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        name.starts_with("hd-") && name.ends_with(".idx")
    });
    let report = verify_streams(out);
    let said = report.streams.iter().flat_map(|clip| clip.lines.clone());
    let errors = report.problems.iter();
    let errors = errors.filter(|problem| problem.severity.name() == "error");
    let clip = out.join("BDMV/STREAM/00001.m2ts");
    Built {
        encoded,
        said: said.collect::<Vec<_>>().join("\n"),
        errors: errors
            .map(|problem| format!("{}: {}", problem.object, problem.message))
            .collect(),
        pictures: pictures(ffmpeg, &clip),
    }
}

/// That `built` has something encoded, says one buffer and has no error, and that its pictures from `at` on are those of
/// `recording` (`own`, its pictures' MD5s), each `at`.
#[track_caller]
fn one_buffer(built: &Built, (own, at): (&[String], &[usize])) {
    assert!(built.encoded);
    assert_eq!(built.errors, [""; 0]);
    assert!(built.said.contains(ONE_BUFFER), "{}", built.said);
    for at in at {
        assert_eq!(built.pictures[*at..*at + own.len()], own[..], "at {at}");
    }
}

#[test]
fn a_clip_encoded_between_recordings_says_one_buffer_with_them() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-mixed-clip").unwrap();
    let picture = ("testsrc2", "1280x720", "60000/1001");
    let Some(recording) = x264(&ffmpeg, dir.join("recording.mp4"), picture, 96, "") else {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    };
    let other = mpeg2(
        &ffmpeg,
        dir.join("other.ts"),
        ("1280x720", "60000/1001"),
        72,
    )
    .unwrap();
    let clips = [
        (recording.as_path(), 96),
        (other.as_path(), 72),
        (recording.as_path(), 96),
    ];
    let p = disc(BdVideo::Hd720p59, NTSC_60, &clips);
    let built = built(&ffmpeg, &p, &dir.join("disc"));
    one_buffer(&built, (&pictures(&ffmpeg, &recording), &[0, 168]));
    assert_eq!(built.pictures.len(), 264);
}

#[test]
fn black_between_recordings_says_one_buffer_with_them() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-mixed-black").unwrap();
    let picture = ("testsrc2", "1280x720", "60000/1001");
    let Some(recording) = x264(&ffmpeg, dir.join("recording.mp4"), picture, 96, "") else {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    };
    let clips = [(recording.as_path(), 96), (recording.as_path(), 96)];
    let mut p = disc(BdVideo::Hd720p59, NTSC_60, &clips);
    let timeline = *p.timelines.keys().next().unwrap();
    // (A second, in frames of the disc's standard: 60 of the title's.)
    p.timeline_mut(timeline).unwrap().video_gaps = vec![0, 30];
    let built = built(&ffmpeg, &p, &dir.join("disc"));
    one_buffer(&built, (&pictures(&ffmpeg, &recording), &[0, 156]));
    assert_eq!(built.pictures.len(), 252);
}

#[test]
fn the_frames_before_a_late_first_picture_say_one_buffer_with_the_recordings() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-mixed-late").unwrap();
    let picture = ("testsrc2", "1280x720", "24000/1001");
    let Some(recording) = x264(&ffmpeg, dir.join("recording.mp4"), picture, 48, "") else {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    };
    let sound = dir.join("sound.ac3");
    let source = "sine=frequency=440:sample_rate=48000:duration=5";
    assert!(ran(command(&ffmpeg)
        .args(["-f", "lavfi", "-i", source, "-c:a", "ac3"])
        .arg(&sound)));
    // (Its pictures 2.5 seconds after its sound: the 60 frames before them are encoded, M6.1381.)
    let late = dir.join("late.mp4");
    assert!(ran(command(&ffmpeg)
        .args(["-itsoffset", "2.5", "-i"])
        .arg(&recording)
        .arg("-i")
        .arg(&sound)
        .args(["-map", "0:v:0", "-map", "1:a:0", "-c", "copy"])
        .arg(&late)));
    let p = disc(
        BdVideo::Hd720p23,
        FILM,
        &[(recording.as_path(), 48), (late.as_path(), 108)],
    );
    let built = built(&ffmpeg, &p, &dir.join("disc"));
    one_buffer(&built, (&pictures(&ffmpeg, &recording), &[0, 108]));
    assert_eq!(built.pictures.len(), 156);
}

/// 1080i 29.97 as a camera records it (x264's MBAFF, the top field first, in a transport stream).
#[test]
fn a_camera_s_1080i_says_one_buffer_with_what_is_encoded_beside_it() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-mixed-1080i").unwrap();
    let Some(camera) = camera(&ffmpeg, dir.join("camera.m2ts"), 1920) else {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    };
    let other = mpeg2(
        &ffmpeg,
        dir.join("other.ts"),
        ("1920x1080", "30000/1001"),
        15,
    )
    .unwrap();
    let clips = [
        (camera.as_path(), 60),
        (other.as_path(), 15),
        (camera.as_path(), 60),
    ];
    let p = disc(BdVideo::Hd1080i59, (30_000, 1001), &clips);
    let built = built(&ffmpeg, &p, &dir.join("disc"));
    one_buffer(&built, (&pictures(&ffmpeg, &camera), &[0, 75]));
    assert_eq!(built.pictures.len(), 135);
}

/// M6.1388: a camera's 1440 x 1080i (HDV's and AVCHD's width, shown 16:9; a broadcast recording's too) with a clip encoded
/// beside it. Most of the title's recordings are 1440 wide, so what is encoded is too (M6.393's rule): the frame stays one size
/// from part to part, and one buffer is said all through (the check found the size changing where pictures were still to be
/// shown, and some parts saying no buffer). A title of more 1920 x 1080 recordings is encoded at 1920, as before.
#[test]
fn what_is_encoded_beside_mostly_1440_recordings_is_as_wide() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-mixed-1440").unwrap();
    let Some(narrow) = camera(&ffmpeg, dir.join("narrow.m2ts"), 1440) else {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    };
    let wide = camera(&ffmpeg, dir.join("wide.m2ts"), 1920).unwrap();
    let other = mpeg2(
        &ffmpeg,
        dir.join("other.ts"),
        ("1920x1080", "30000/1001"),
        15,
    )
    .unwrap();
    let widths = |out: &Path| {
        let clip = out.join("BDMV/STREAM/00001.m2ts");
        sets(&ffmpeg, &clip, dir.path(), |sps| sps.width)
    };
    let clips = [
        (narrow.as_path(), 60),
        (other.as_path(), 15),
        (narrow.as_path(), 60),
    ];
    let p = disc(BdVideo::Hd1080i59, (30_000, 1001), &clips);
    let out = dir.join("narrow");
    let built = built(&ffmpeg, &p, &out);
    one_buffer(&built, (&pictures(&ffmpeg, &narrow), &[0, 75]));
    assert_eq!(built.pictures.len(), 135);
    assert_eq!(widths(&out), [1440]);
    // The Project Preview finds the encode, at 1440.
    let timeline = *p.timelines.keys().next().unwrap();
    let cache = out.join("disccraft-cache");
    assert!(disccraft_bd::hd_clip_video(&p, &cache, timeline, 1).is_some());

    // One of 1440 and two of 1920: what is encoded (in front of the 1440 one) is 1920 wide.
    let clips = [
        (other.as_path(), 15),
        (narrow.as_path(), 60),
        (wide.as_path(), 60),
        (wide.as_path(), 60),
    ];
    let p = disc(BdVideo::Hd1080i59, (30_000, 1001), &clips);
    let out = dir.join("wide");
    let _ = build_bdmv(&p, &out).unwrap();
    assert_eq!(widths(&out), [1920, 1440, 1920]);
}

/// NVIDIA's encoder referring to no B picture (M6.1361), saying a buffer a player has: 30 Mbit/s and 20 Mbit.
#[test]
fn nvidia_s_export_says_one_buffer_with_what_is_encoded_beside_it() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-mixed-nvenc").unwrap();
    let export = dir.join("export.mp4");
    let source = "testsrc2=size=1920x1080:rate=24000/1001,format=yuv420p";
    let made = ran(command(&ffmpeg)
        .args(["-f", "lavfi", "-i", source, "-frames:v", "48"])
        .args(["-c:v", "h264_nvenc", "-b_ref_mode", "disabled", "-g", "24"])
        .args(["-b:v", "20M", "-maxrate", "30M", "-bufsize", "20M"])
        .args(["-aud", "1", "-bluray-compat", "1", "-level", "4.1"])
        .arg(&export));
    if !made {
        eprintln!("ffmpeg cannot use NVIDIA's encoder here; skipping");
        return;
    }
    let other = mpeg2(
        &ffmpeg,
        dir.join("other.ts"),
        ("1920x1080", "24000/1001"),
        24,
    )
    .unwrap();
    let clips = [
        (export.as_path(), 48),
        (other.as_path(), 24),
        (export.as_path(), 48),
    ];
    let p = disc(BdVideo::Hd1080p23, FILM, &clips);
    let built = built(&ffmpeg, &p, &dir.join("disc"));
    one_buffer(&built, (&pictures(&ffmpeg, &export), &[0, 72]));
    assert_eq!(built.pictures.len(), 120);
}

/// A recording whose HRD DiscCraft writes anew (M6.1349: x264 asking for 40 Mbit, more than a player has) beside one that
/// says its own: nothing is encoded, but both say DiscCraft's buffer.
#[test]
fn a_told_recording_and_another_say_one_buffer() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-mixed-told").unwrap();
    let picture = ("testsrc2", "1280x720", "60000/1001");
    let Some(recording) = x264(&ffmpeg, dir.join("recording.mp4"), picture, 48, "") else {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    };
    let asking = dir.join("asking.mp4");
    let source = "testsrc=size=1280x720:rate=60000/1001,format=yuv420p";
    let options = "bluray-compat=1:aud=1:slices=4:keyint=24:bframes=2:force-cfr=1:nal-hrd=vbr";
    let made = ran(command(&ffmpeg)
        .args(["-f", "lavfi", "-i", source, "-frames:v", "48"])
        .args(["-c:v", "libx264", "-threads", "1"])
        .args(["-preset", "veryfast", "-level", "4.1"])
        .args(["-x264opts", options])
        .args(["-b:v", "8M", "-maxrate", "30M", "-bufsize", "40M"])
        .arg(&asking));
    assert!(made);
    let p = disc(
        BdVideo::Hd720p59,
        NTSC_60,
        &[(recording.as_path(), 48), (asking.as_path(), 48)],
    );
    let out = dir.join("disc");
    let _ = build_bdmv(&p, &out).unwrap();
    let report = verify_streams(&out);
    let errors = report.problems.iter();
    let errors = errors.filter(|problem| problem.severity.name() == "error");
    let errors: Vec<String> = errors.map(|problem| problem.message.clone()).collect();
    assert_eq!(errors, [""; 0]);
    let said = report.streams.iter().flat_map(|clip| clip.lines.clone());
    let said = said.collect::<Vec<_>>().join("\n");
    assert!(said.contains(ONE_BUFFER), "{said}");
    let decoded = pictures(&ffmpeg, &out.join("BDMV/STREAM/00001.m2ts"));
    let own = [pictures(&ffmpeg, &recording), pictures(&ffmpeg, &asking)].concat();
    assert_eq!(decoded, own);
}

/// M6.1388: a title of recordings alone that do not say alike whether they say a buffer (x264 asked for none), or how many
/// frames a decoder keeps (x264 with no B pictures), says DiscCraft's buffer all through: nothing is encoded, and not a bit of
/// a picture changes (the check found some parts saying a buffer and others none, and the frames kept changing at an IDR
/// picture where pictures were still to be shown).
#[test]
fn recordings_that_say_otherwise_say_one_buffer() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-mixed-recordings").unwrap();
    let picture = ("testsrc2", "1280x720", "60000/1001");
    let Some(said) = x264(&ffmpeg, dir.join("said.mp4"), picture, 48, "") else {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    };
    let picture = ("testsrc", "1280x720", "60000/1001");
    // (x264 asked for no buffer: says none.)
    let unsaid = dir.join("unsaid.mp4");
    let source = "testsrc=size=1280x720:rate=60000/1001,format=yuv420p";
    let options = "aud=1:slices=4:keyint=24:bframes=2:force-cfr=1";
    assert!(ran(command(&ffmpeg)
        .args(["-f", "lavfi", "-i", source, "-frames:v", "48"])
        .args(["-c:v", "libx264", "-threads", "1"])
        .args(["-preset", "veryfast", "-level", "4.1", "-b:v", "8M"])
        .args(["-x264opts", options])
        .arg(&unsaid)));
    let fewer = dir.join("fewer.mp4");
    let fewer = x264(&ffmpeg, fewer, picture, 48, ":bframes=0:ref=1").unwrap();
    let of = |file: &Path, of: &dyn Fn(&Sps) -> String| sets(&ffmpeg, file, dir.path(), of);
    let hrd = |sps: &Sps| format!("{:?}", sps.hrd);
    assert_eq!(of(&unsaid, &hrd), ["[None, None]"]);
    let references = |sps: &Sps| sps.slice.references.to_string();
    assert_ne!(of(&said, &references), of(&fewer, &references));
    let slices = |file: &Path| {
        let is_slice = |nal: &Vec<u8>| matches!(nal[0] & 0x1F, 1 | 5);
        let nals = nals(&ffmpeg, file, dir.path()).into_iter();
        nals.filter(is_slice).collect::<Vec<_>>()
    };
    // (The one without B pictures in front: decoded sooner, so that the other's first picture is decoded before it is
    // shown, it has a decoder keep a frame more than it says; and where the other starts, the frames kept go from 1 to 4
    // with a picture still to be shown.)
    for (name, clips) in [("unsaid", [&said, &unsaid]), ("fewer", [&fewer, &said])] {
        let p = disc(
            BdVideo::Hd720p59,
            NTSC_60,
            &[(clips[0].as_path(), 48), (clips[1].as_path(), 48)],
        );
        let out = dir.join(name);
        let built = built(&ffmpeg, &p, &out);
        assert!(!built.encoded, "{name}");
        assert_eq!(built.errors, [""; 0], "{name}");
        assert!(built.said.contains(ONE_BUFFER), "{name}: {}", built.said);
        let own = clips.map(|clip| pictures(&ffmpeg, clip)).concat();
        assert_eq!(built.pictures, own, "{name}");
        let clip = out.join("BDMV/STREAM/00001.m2ts");
        let own = clips.map(|clip| slices(clip)).concat();
        assert!(slices(&clip) == own, "{name}");
    }
}

/// M6.1396: two recordings that say alike (x264's buffer, four frames kept), the first without B pictures: the second's first
/// pictures wait longer to be shown, so the first one's last ones are decoded sooner on the disc than its own messages say
/// (M6.788's joint). The title says DiscCraft's buffer all through, at the disc's times (the check found the first one's
/// messages saying other times than its packets); nothing is encoded and not a bit of a picture changes.
#[test]
fn a_recording_decoded_sooner_before_another_says_the_disc_s_times() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-mixed-sooner").unwrap();
    let picture = ("testsrc2", "1280x720", "60000/1001");
    let Some(waiting) = x264(&ffmpeg, dir.join("waiting.mp4"), picture, 48, "") else {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    };
    let picture = ("testsrc", "1280x720", "60000/1001");
    let sooner = dir.join("sooner.mp4");
    let sooner = x264(&ffmpeg, sooner, picture, 48, ":bframes=0:ref=4").unwrap();
    // (Both keep four frames: x264's ref=4 without B pictures, and its own with them.)
    let said = |file: &Path| sets(&ffmpeg, file, dir.path(), |sps| format!("{:?}", sps.hrd));
    assert_eq!(said(&sooner), said(&waiting));
    let clips = [&sooner, &waiting];
    let p = disc(
        BdVideo::Hd720p59,
        NTSC_60,
        &[(clips[0].as_path(), 48), (clips[1].as_path(), 48)],
    );
    let out = dir.join("disc");
    let built = built(&ffmpeg, &p, &out);
    assert!(!built.encoded);
    assert_eq!(built.errors, [""; 0]);
    assert!(built.said.contains(ONE_BUFFER), "{}", built.said);
    let own = clips.map(|clip| pictures(&ffmpeg, clip)).concat();
    assert_eq!(built.pictures, own);
}

/// M6.1388: a recording at level 3.2 (x264's for 720p59.94; a camera's or a stream's) with a clip encoded beside it says one
/// buffer, at level 4.1, which takes all that 3.2 does; its pictures stay as they are. (At 3.2 it said none, the encode
/// DiscCraft's.)
#[test]
fn a_recording_at_level_3_2_says_one_buffer_at_4_1() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-mixed-level").unwrap();
    let picture = ("testsrc2", "1280x720", "60000/1001");
    let recording = dir.join("recording.mp4");
    let Some(recording) = x264(&ffmpeg, recording, picture, 96, ":level=3.2") else {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    };
    let levels = |file: &Path| sets(&ffmpeg, file, dir.path(), |sps| sps.level);
    assert_eq!(levels(&recording), [32]);
    let other = mpeg2(
        &ffmpeg,
        dir.join("other.ts"),
        ("1280x720", "60000/1001"),
        72,
    )
    .unwrap();
    let clips = [
        (recording.as_path(), 96),
        (other.as_path(), 72),
        (recording.as_path(), 96),
    ];
    let p = disc(BdVideo::Hd720p59, NTSC_60, &clips);
    let out = dir.join("disc");
    let built = built(&ffmpeg, &p, &out);
    one_buffer(&built, (&pictures(&ffmpeg, &recording), &[0, 168]));
    assert_eq!(built.pictures.len(), 264);
    assert_eq!(levels(&out.join("BDMV/STREAM/00001.m2ts")), [41]);
}

/// A title of recordings alone, or of what DiscCraft encodes alone, is made as before: the recordings say their own buffer
/// (one alone in a transport stream goes on as it is, to the byte), the encodes DiscCraft's.
#[test]
fn a_title_of_one_kind_stays_as_it_was() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-mixed-one-kind").unwrap();
    let picture = ("testsrc2", "1280x720", "60000/1001");
    let Some(recording) = x264(&ffmpeg, dir.join("recording.ts"), picture, 48, "") else {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    };
    let p = disc(
        BdVideo::Hd720p59,
        NTSC_60,
        &[(recording.as_path(), 48), (recording.as_path(), 48)],
    );
    let out = dir.join("recordings");
    let two = built(&ffmpeg, &p, &out);
    assert!(!two.encoded);
    assert_eq!(two.errors, [""; 0]);
    assert!(
        two.said
            .contains("says 16.0 Mbit/s and a buffer of 8.0 Mbit"),
        "{}",
        two.said
    );
    // Its parameter sets and pictures are the recording's own, to the byte.
    let kind = |nal: &Vec<u8>| nal[0] & 0x1F;
    let own = nals(&ffmpeg, &recording, dir.path());
    let made = nals(&ffmpeg, &out.join("BDMV/STREAM/00001.m2ts"), dir.path());
    let of = |nals: &[Vec<u8>], kinds: &[u8]| {
        let nals = nals.iter().filter(|nal| kinds.contains(&kind(nal)));
        nals.cloned().collect::<Vec<_>>()
    };
    assert!(
        of(&made, &[7, 8])
            .iter()
            .all(|set| of(&own, &[7, 8]).contains(set))
    );
    assert!(of(&made, &[1, 5]) == [of(&own, &[1, 5]), of(&own, &[1, 5])].concat());
    // And their messages, but for when the second one's first picture is taken out of the buffer, which is counted on from
    // the first one's period (M6.1158).
    let (said, seis) = (of(&made, &[6]), of(&own, &[6]));
    let twice = [seis.clone(), seis.clone()].concat();
    assert_eq!(said.len(), twice.len());
    let differ: Vec<usize> = (0..twice.len())
        .filter(|at| said[*at] != twice[*at])
        .collect();
    let timing = seis.iter().position(|sei| sei[1] == 1).unwrap();
    assert_eq!(differ, [seis.len() + timing]);
    // One recording alone: every NAL unit of it, to the byte.
    let p = disc(BdVideo::Hd720p59, NTSC_60, &[(recording.as_path(), 48)]);
    let out = dir.join("recording");
    let one = built(&ffmpeg, &p, &out);
    assert!(!one.encoded);
    let made = nals(&ffmpeg, &out.join("BDMV/STREAM/00001.m2ts"), dir.path());
    assert!(made == own);

    let other = mpeg2(
        &ffmpeg,
        dir.join("other.ts"),
        ("1280x720", "60000/1001"),
        24,
    )
    .unwrap();
    let p = disc(
        BdVideo::Hd720p59,
        NTSC_60,
        &[(other.as_path(), 24), (other.as_path(), 24)],
    );
    let encodes = built(&ffmpeg, &p, &dir.join("encodes"));
    assert!(encodes.encoded);
    assert_eq!(encodes.errors, [""; 0]);
    assert!(encodes.said.contains(ONE_BUFFER), "{}", encodes.said);
}

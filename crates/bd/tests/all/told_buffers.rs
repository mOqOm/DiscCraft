//! M6.1349: H.264 that asks a decoder for more of a buffer than a Blu-ray player has (M6.1343: graphics cards' exports ask for
//! two seconds at their rate) or than its level allows (M6.1334), but needs no more than a player has, goes on the disc as
//! it is with DiscCraft's HRD parameters and messages (M6.931's) in place of its own: nothing is encoded, the disc's check
//! (`check-disc --streams`) finds nothing wrong with its buffer, and its pictures decode without an error to the file's, one
//! by one, each shown as the file says (a 1080i file's fields too). So does the file in Matroska, with a chapter, trimmed
//! at its key pictures, behind black that is encoded (one buffer for both, M6.934), and where the project keeps its source's
//! video. One that needs more than a player has is converted, as before (or, with the source's video kept, goes on as it is
//! and the disc's check says so). libbluray (ffmpeg's `bluray:`) plays such a title through to the file's pictures. Needs
//! ffmpeg with libx264; skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_bd::build_bdmv;
use disccraft_project::{BdVideo, ClipTrim, DiscKind, Link, Project, Tick, TimelineId};
use disccraft_test_support::{TempDir, ffmpeg, ffprobe};
use disccraft_vm::verify_streams;
use std::path::{Path, PathBuf};
use std::process::Command;

/// `seconds` of testsrc2 of `size` at `rate` coded with `coding` (ffmpeg's arguments), at `out`. `None` when ffmpeg cannot
/// make it.
fn made(
    ffmpeg: &Path,
    out: PathBuf,
    (size, rate, seconds): (&str, &str, u32),
    coding: &str,
) -> Option<PathBuf> {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size={size}:rate={rate},format=yuv420p"))
        .args(["-t", &seconds.to_string(), "-threads", "2"])
        .args(coding.split_whitespace())
        .arg(&out)
        .status();
    status.is_ok_and(|status| status.success()).then_some(out)
}

/// x264 at level 4.1 (Main profile: its quick preset with B pictures), `rate` on average and 30 Mbit/s at the most, asking
/// in its HRD parameters for a buffer of `buffer`: NVIDIA's encoder at 20 Mbit/s asks for 40 Mbit, more than a player has.
fn asking(rate: &str, buffer: &str) -> String {
    format!(
        "-c:v libx264 -preset ultrafast -bf 2 -level 4.1 -g 30 -sc_threshold 0 -b:v {rate} -maxrate 30M \
         -bufsize {buffer} -x264-params nal-hrd=vbr"
    )
}

/// x264 that needs more than a player's buffer: two seconds of noise at 60 Mbit/s (the most it asks for, with a buffer of
/// `buffer`; at 40 Mbit/s a player's 30 Mbit would not be enough), then the plain pictures, slower.
fn needing(buffer: &str) -> String {
    format!(
        "-c:v libx264 -preset ultrafast -bf 2 -level 4.1 -g 30 -sc_threshold 0 -crf 18 -maxrate 60M \
         -bufsize {buffer} -x264-params nal-hrd=vbr -vf noise=alls=100:allf=t:enable=lt(t\\,2)"
    )
}

/// The Blu-ray of `video` playing `path`, edited by `edit`, made in `out`: whether any video was encoded for it, and what
/// `check-disc --streams` finds wrong with it: its errors, and what it says of the buffer the video asks for. (It warns of
/// x264's quick clips for other things: their rate is not said to be fixed, their slices, the transport buffer.)
fn built(
    path: &Path,
    out: &Path,
    video: BdVideo,
    edit: &dyn Fn(&mut Project, TimelineId),
) -> (bool, Vec<String>) {
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.bd_video = video;
    let asset = p.add_asset(path).unwrap();
    let timeline = p.add_timeline(asset, None).unwrap();
    p.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    edit(&mut p, timeline);
    let _ = build_bdmv(&p, out).unwrap();
    let cache = std::fs::read_dir(out.join("disccraft-cache"));
    let mut cached = cache.into_iter().flatten().filter_map(Result::ok);
    let encoded = cached.any(|entry| entry.file_name().to_string_lossy().starts_with("hd-"));
    let report = verify_streams(out);
    let problems = report.problems.iter().map(|problem| {
        let severity = problem.severity.name();
        format!("{severity} {}: {}", problem.object, problem.message)
    });
    let wrong = problems.filter(|problem| {
        problem.starts_with("error")
            || problem.contains(" a buffer of ")
            || problem.contains("what buffer")
    });
    (encoded, wrong.collect())
}

/// The disc's clip in `out`.
fn stream(out: &Path) -> String {
    out.join("BDMV/STREAM/00001.m2ts")
        .to_string_lossy()
        .into_owned()
}

/// The MD5 of each picture of the first video of `input` (a file, or a disc through `bluray:`), decoded with any error
/// stopping it. (M6.940: libbluray notes "no timestamp for SPN 0" for a clip whose first entry point is behind its tables,
/// as it does for Encore's discs.)
fn pictures(ffmpeg: &Path, input: &str) -> Vec<String> {
    let output = Command::new(ffmpeg)
        .args([
            "-v",
            "error",
            "-xerror",
            "-err_detect",
            "explode",
            "-i",
            input,
        ])
        .args(["-map", "0:v:0", "-f", "framemd5", "-"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut errors = stderr
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.contains("no timestamp for SPN 0"));
    assert!(
        output.status.success() && errors.next().is_none(),
        "{input}: {stderr}"
    );
    let text = String::from_utf8_lossy(&output.stdout);
    let lines = text.lines().filter(|line| !line.starts_with('#'));
    lines
        .filter_map(|line| line.rsplit(',').next())
        .map(|hash| hash.trim().to_string())
        .collect()
}

/// How each frame of `file` is shown: interlaced, and its top field first.
fn fields(ffprobe: &Path, file: &str) -> Vec<String> {
    let output = Command::new(ffprobe)
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
        .args(["frame=interlaced_frame,top_field_first", "-of", "csv=p=0"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.trim().trim_end_matches(',').to_string())
        .collect()
}

/// The time of frame `frame` of a timeline of 29.97 frames a second.
fn frame(frame: i64) -> Tick {
    Tick(frame * 254_016_000_000 * 1001 / 30_000)
}

#[test]
fn h264_asking_for_a_buffer_it_does_not_need_goes_on_as_it_is() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg / ffprobe not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-told-buffers").unwrap();
    let p720 = ("1280x720", "60000/1001", 4);
    let coding = format!("{} -f mpegts", asking("6M", "40M"));
    let Some(ts) = made(&ffmpeg, dir.join("asks.ts"), p720, &coding) else {
        eprintln!("this ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    };
    let file = pictures(&ffmpeg, &ts.to_string_lossy());
    assert_eq!(file.len(), 240);
    let none = |_: &mut Project, _: TimelineId| {};
    // All of it, from the transport stream, and from a Matroska file.
    let mkv = dir.join("asks.mkv");
    let remuxed = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(&ts)
        .args(["-c", "copy"])
        .arg(&mkv)
        .status();
    assert!(remuxed.is_ok_and(|status| status.success()));
    for (name, path) in [("ts", &ts), ("mkv", &mkv)] {
        let out = dir.join(format!("whole-{name}"));
        let (encoded, wrong) = built(path, &out, BdVideo::Hd720p59, &none);
        assert!(!encoded, "{name}");
        assert_eq!(wrong, [""; 0], "{name}");
        assert_eq!(pictures(&ffmpeg, &stream(&out)), file, "{name}");
    }
    // A chapter on its key picture of the second second.
    let out = dir.join("chapter");
    let chapter = |p: &mut Project, timeline: TimelineId| {
        p.add_chapter(timeline, frame(60), None).unwrap();
    };
    let (encoded, wrong) = built(&ts, &out, BdVideo::Hd720p59, &chapter);
    assert!(!encoded);
    assert_eq!(wrong, [""; 0]);
    assert_eq!(pictures(&ffmpeg, &stream(&out)), file);
    // Trimmed at its key pictures (the timeline's frames 30 to 90: its pictures 60 to 180).
    let out = dir.join("trimmed");
    let trimmed = |p: &mut Project, timeline: TimelineId| {
        p.timeline_mut(timeline).unwrap().video_trims = vec![ClipTrim {
            start: 30,
            end: Some(90),
        }];
    };
    let (encoded, wrong) = built(&ts, &out, BdVideo::Hd720p59, &trimmed);
    assert!(!encoded);
    assert_eq!(wrong, [""; 0]);
    assert_eq!(
        pictures(&ffmpeg, &stream(&out)).as_slice(),
        file.get(60..180).unwrap()
    );
    // Black in front of it (half a second of the timeline), which is encoded: one buffer for it and the file's pictures
    // (M6.934), each part with its own parameter sets.
    let out = dir.join("gap");
    let gap = |p: &mut Project, timeline: TimelineId| {
        p.timeline_mut(timeline).unwrap().video_gaps = vec![15];
    };
    let (encoded, wrong) = built(&ts, &out, BdVideo::Hd720p59, &gap);
    assert!(encoded);
    assert_eq!(wrong, [""; 0]);
    let disc = pictures(&ffmpeg, &stream(&out));
    assert_eq!(disc.get(30..), Some(file.as_slice()));
    // The source's video kept: as it is too, its buffer told anew.
    let out = dir.join("kept");
    let kept = |p: &mut Project, _: TimelineId| p.settings.bd_source_video_only = true;
    let (encoded, wrong) = built(&ts, &out, BdVideo::Hd720p59, &kept);
    assert!(!encoded);
    assert_eq!(wrong, [""; 0]);
    assert_eq!(pictures(&ffmpeg, &stream(&out)), file);

    // 1080i, its frames coded as fields (x264's MBAFF), top field first (as ffmpeg tells x264 of each frame): shown as the
    // file's are.
    let i1080 = ("1920x1080", "30000/1001", 3);
    let coding = "-c:v libx264 -preset ultrafast -bf 2 -level 4.1 -flags +ildct+ilme -b:v 8M -vf setfield=tff \
                  -x264-params tff=1:keyint=30:min-keyint=30:scenecut=0:nal-hrd=vbr:vbv-maxrate=30000:vbv-bufsize=40000 \
                  -f mpegts";
    let Some(fielded) = made(&ffmpeg, dir.join("fields.ts"), i1080, coding) else {
        eprintln!("this ffmpeg cannot make interlaced H.264; skipping");
        return;
    };
    let out = dir.join("fields");
    let (encoded, wrong) = built(&fielded, &out, BdVideo::Hd1080i59, &none);
    assert!(!encoded);
    assert_eq!(wrong, [""; 0]);
    let file = fielded.to_string_lossy();
    assert_eq!(pictures(&ffmpeg, &stream(&out)), pictures(&ffmpeg, &file));
    let shown = fields(&ffprobe, &stream(&out));
    assert_eq!(shown.len(), 90);
    assert!(shown.iter().all(|frame| frame == "1,1"), "{shown:?}");
    assert_eq!(shown, fields(&ffprobe, &file));
}

/// M6.1343 and M6.1334, as before: H.264 that needs more of a buffer than a player has is converted, whether it asks for no
/// more than its level allows or for more; and H.264 below level 4.0 that asks for more than a player has (DiscCraft's
/// buffer has more of a rate than such a level allows). Where the project keeps its source's video, that goes on as it is,
/// and the disc's check says what it asks for.
#[test]
fn h264_needing_more_than_a_player_has_is_converted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-needed-buffers").unwrap();
    // (Seven seconds: no more than 40 Mbit/s on average, as what goes on as it is has.)
    let p720 = ("1280x720", "60000/1001", 7);
    let none = |_: &mut Project, _: TimelineId| {};
    // A buffer of 70 Mbit (within level 4.1 of Main profile: 75 Mbit for its NAL units), of 100 Mbit (more), and one of
    // 40 Mbit that is not needed, at level 3.2.
    let low = asking("6M", "40M").replace("-level 4.1", "-level 3.2");
    let mut files = Vec::new();
    for (name, coding) in [
        ("disc.ts", needing("70M")),
        ("level.ts", needing("100M")),
        ("low.ts", low),
    ] {
        let coding = format!("{coding} -f mpegts");
        let Some(path) = made(&ffmpeg, dir.join(name), p720, &coding) else {
            eprintln!("this ffmpeg cannot make H.264 (no libx264?); skipping");
            return;
        };
        let (encoded, wrong) = built(
            &path,
            &dir.join(format!("out-{name}")),
            BdVideo::Hd720p59,
            &none,
        );
        assert!(encoded, "{name}");
        assert_eq!(wrong, [""; 0], "{name}");
        files.push(path);
    }
    let kept = |p: &mut Project, _: TimelineId| p.settings.bd_source_video_only = true;
    let (encoded, wrong) = built(
        files.get(2).unwrap(),
        &dir.join("kept"),
        BdVideo::Hd720p59,
        &kept,
    );
    assert!(!encoded);
    for told in [
        "the level has 24000000 and 24000000",
        "a Blu-ray has 40000000 and 30000000",
    ] {
        assert!(
            wrong.iter().any(|problem| problem.contains(told)),
            "{told}: {wrong:?}"
        );
    }
}

/// libbluray plays a title of H.264 whose buffer was told anew through, to the file's pictures (its `bluray:` input lists
/// only titles of three minutes and more).
#[test]
fn libbluray_plays_a_told_buffer_through() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-told-buffer-plays").unwrap();
    let film = ("1280x720", "24000/1001", 190);
    let coding = format!("{} -f mpegts", asking("2M", "40M"));
    let Some(ts) = made(&ffmpeg, dir.join("long.ts"), film, &coding) else {
        eprintln!("this ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    };
    let out = dir.join("disc");
    let none = |_: &mut Project, _: TimelineId| {};
    let (encoded, wrong) = built(&ts, &out, BdVideo::Hd720p23, &none);
    assert!(!encoded);
    assert_eq!(wrong, [""; 0]);
    let disc = format!("bluray:{}", out.display()).replace('\\', "/");
    let file = pictures(&ffmpeg, &ts.to_string_lossy());
    assert_eq!(file.len(), 4555);
    assert_eq!(pictures(&ffmpeg, &disc), file);
}

/// M6.1398: x264 that says its buffer and a fixed frame rate, in an MP4 file of 40 seconds with a picture missing at 20 s
/// (so few missing that it goes on as it is, M6.1158). Its messages count its pictures a frame apart, and the disc's check
/// found each picture after the missing one decoded a frame from where its PES packet says, and the frame rate it says
/// not kept there. It goes on with DiscCraft's HRD parameters and messages, which say the disc's times and no fixed rate,
/// and its pictures stay the file's.
#[test]
fn h264_with_a_picture_missing_goes_on_with_disccraft_s_messages() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-told-missing").unwrap();
    let p720 = ("1280x720", "60000/1001", 40);
    let coding = "-c:v libx264 -preset ultrafast -level 4.1 \
                  -x264opts bluray-compat=1:aud=1:slices=4:keyint=24:bframes=2:force-cfr=1:nal-hrd=vbr \
                  -b:v 8M -maxrate 16M -bufsize 8M -vf setpts='if(lt(N,1200),N,N+1)/(FRAME_RATE*TB)' \
                  -fps_mode passthrough";
    let Some(mp4) = made(&ffmpeg, dir.join("missing.mp4"), p720, coding) else {
        eprintln!("this ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    };
    let file = pictures(&ffmpeg, &mp4.to_string_lossy());
    assert!(file.len() > 2000, "{}", file.len());
    let out = dir.join("disc");
    let none = |_: &mut Project, _: TimelineId| {};
    let (encoded, wrong) = built(&mp4, &out, BdVideo::Hd720p59, &none);
    assert!(!encoded);
    assert_eq!(wrong, [""; 0]);
    let report = verify_streams(&out);
    let said: Vec<String> = report
        .streams
        .iter()
        .flat_map(|clip| clip.lines.clone())
        .collect();
    assert!(
        said.iter()
            .any(|line| line.contains("says 40.0 Mbit/s and a buffer of 30.0 Mbit")),
        "{said:?}"
    );
    assert_eq!(pictures(&ffmpeg, &stream(&out)), file);
}

/// M6.1402: x264 that says a fixed frame rate and no buffer (no VBV: with one, `bluray-compat` says it), in an MP4 file of 40
/// seconds with a picture missing at 20 s. It goes on as it is, and the disc's check found the rate it says not kept there
/// ("the next picture is shown 33.37 ms after it, and fixed_frame_rate_flag says 16.68"). Its parameter set says no fixed
/// rate, that one bit (100 bytes of the stream, in its 100 parameter sets, from 4 to 0), and nothing else of it changes: its
/// pictures stay the file's, and it says no buffer.
#[test]
fn h264_saying_no_buffer_with_a_picture_missing_says_no_fixed_rate() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-unfixed-missing").unwrap();
    let p720 = ("1280x720", "60000/1001", 40);
    let coding = "-c:v libx264 -preset ultrafast -level 4.1 \
                  -x264opts bluray-compat=1:aud=1:slices=4:keyint=24:bframes=2:force-cfr=1 \
                  -b:v 8M -vf setpts='if(lt(N,1200),N,N+1)/(FRAME_RATE*TB)' \
                  -fps_mode passthrough";
    let Some(mp4) = made(&ffmpeg, dir.join("missing.mp4"), p720, coding) else {
        eprintln!("this ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    };
    let file = pictures(&ffmpeg, &mp4.to_string_lossy());
    assert!(file.len() > 2000, "{}", file.len());
    let out = dir.join("disc");
    let none = |_: &mut Project, _: TimelineId| {};
    let (encoded, wrong) = built(&mp4, &out, BdVideo::Hd720p59, &none);
    assert!(!encoded);
    let errors: Vec<&String> = wrong
        .iter()
        .filter(|line| line.starts_with("error"))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    assert!(
        wrong
            .iter()
            .any(|line| line.contains("does not say what buffer it needs")),
        "{wrong:?}"
    );
    assert_eq!(pictures(&ffmpeg, &stream(&out)), file);
}

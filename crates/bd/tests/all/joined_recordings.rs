//! M6.776 (GitHub #68): a transport stream of H.264 recordings joined end to end (`copy /b` of a camcorder's files)
//! goes on a disc as it is, one recording after the other, with its AC-3 beside its pictures, when each starts as a
//! stream does and their pictures are of one kind (M6.993: whatever else differs); it is converted otherwise, and so is one
//! with lost packets. Needs ffmpeg with libx264; skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_bd::{build_bdmv, build_bdmv_with};
use disccraft_project::{BdVideo, DiscKind, Link, Project};
use disccraft_test_support::{TempDir, ffmpeg};
use std::path::Path;
use std::process::Command;

/// `seconds` of 720p50 H.264 of `level` with a tone of `hz` as AC-3.
fn recording(ffmpeg: &Path, out: &Path, clip: (&str, f64, u32), level: &str) -> bool {
    reordered(ffmpeg, out, clip, level, "2")
}

/// [`recording`] with up to `between` B pictures one after the other.
fn reordered(
    ffmpeg: &Path,
    out: &Path,
    (picture, seconds, hz): (&str, f64, u32),
    level: &str,
    between: &str,
) -> bool {
    Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("{picture}=size=1280x720:rate=50,format=yuv420p"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=frequency={hz}:sample_rate=48000"))
        .args(["-t", &seconds.to_string()])
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-threads", "1"])
        .args(["-level", level, "-bf", between, "-b_strategy", "0"])
        .args(["-x264-params", "b-pyramid=normal:cabac=1"])
        .args(["-g", "50", "-b:v", "8M", "-maxrate", "15M", "-bufsize"])
        .args(["15M", "-c:a", "ac3", "-b:a", "192k", "-f", "mpegts"])
        .arg(out)
        .status()
        .is_ok_and(|status| status.success())
}

/// A 720p50 disc of `video` alone in `out`, and the names of what its build left in its cache.
fn disc(video: &Path, out: &Path) -> Vec<String> {
    disc_of(video, out, false)
}

/// [`disc`], the source's video `kept` (Keep Source Video) or not.
fn disc_of(video: &Path, out: &Path, kept: bool) -> Vec<String> {
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.bd_video = BdVideo::Hd720p50;
    p.settings.bd_source_video_only = kept;
    let asset = p.add_asset(video).unwrap();
    let timeline = p.add_timeline(asset, Some("Main".to_string())).unwrap();
    p.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    let _ = build_bdmv(&p, out).unwrap();
    std::fs::read_dir(out.join("disccraft-cache"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

/// The MD5 of each decoded picture of `file`'s video.
fn frame_md5s(ffmpeg: &Path, file: &Path) -> Vec<String> {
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

#[test]
fn h264_recordings_joined_end_to_end_go_on_the_disc_as_they_are() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-joined").unwrap();
    let [one, two, other] = ["one.ts", "two.ts", "other.ts"].map(|name| dir.join(name));
    if !recording(&ffmpeg, &one, ("testsrc2", 2.0, 400), "4.1")
        || !recording(&ffmpeg, &two, ("testsrc", 3.0, 1000), "4.1")
        || !recording(&ffmpeg, &other, ("testsrc", 1.0, 1000), "4.0")
    {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    }
    let bytes = |path: &Path| std::fs::read(path).unwrap();
    let (joined, mixed) = (dir.join("joined.ts"), dir.join("mixed.ts"));
    std::fs::write(&joined, [bytes(&one), bytes(&two)].concat()).unwrap();
    std::fs::write(&mixed, [bytes(&one), bytes(&other)].concat()).unwrap();
    let format = disccraft_dvd::BdVideoFormat::of_video(BdVideo::Hd720p50).unwrap();
    assert!(disccraft_dvd::h264_fits_bd(&one, format));
    assert!(disccraft_dvd::h264_fits_bd(&other, format));
    assert!(disccraft_dvd::h264_fits_bd(&joined, format));
    assert!(
        disccraft_dvd::h264_fits_bd(&mixed, format),
        "one of another level"
    );

    let out = dir.join("disc");
    let cached = disc(&joined, &out);
    assert!(
        !cached.iter().any(|name| name.starts_with("hd-")),
        "{cached:?}"
    );
    // Every picture of the one, then of the other.
    let clip = out.join("BDMV/STREAM/00001.m2ts");
    let own = [frame_md5s(&ffmpeg, &one), frame_md5s(&ffmpeg, &two)].concat();
    assert_eq!(own.len(), 250);
    assert_eq!(frame_md5s(&ffmpeg, &clip), own);
    // And the sound: 400 Hz goes through zero 80 times in a tenth of a second, 1000 Hz 200 times.
    let sound = disccraft_transcode::AudioReader::open(&clip).unwrap();
    for (at, wanted) in [(0.1, 80), (1.85, 80), (2.05, 200), (4.8, 200)] {
        let samples = sound
            .read_stereo((at * 48_000.0) as u64, 4800, 48_000)
            .unwrap();
        let left: Vec<f32> = samples.iter().step_by(2).copied().collect();
        let heard = left
            .array_windows::<2>()
            .filter(|[one, next]| (*one < 0.0) != (*next < 0.0))
            .count();
        assert!(heard.abs_diff(wanted) <= 4, "{heard} at {at} s");
    }
}

/// M6.1057: so do recordings whose pictures wait for more or fewer others to be shown (another camera's, a tuner's after a
/// camera's): the last pictures of one are decoded a little earlier, before the first of the next. They were converted.
/// M6.1361: where the project keeps its source's video. Otherwise these are converted again: decoded sooner than its own
/// times, the first recording (no B pictures) has a decoder keep two frames, more than the one it says, as the disc's check
/// said of the disc made of it as it was.
#[test]
fn recordings_that_reorder_their_pictures_otherwise_go_on_the_disc_as_they_are() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-joined-reordered").unwrap();
    let parts = [("testsrc", "0"), ("testsrc2", "3"), ("testsrc", "1")];
    let mut joined = Vec::new();
    let mut own = Vec::new();
    for (picture, between) in parts {
        let part = dir.join(format!("{between}.ts"));
        if !reordered(&ffmpeg, &part, (picture, 2.0, 400), "4.1", between) {
            eprintln!("ffmpeg cannot make H.264; skipping");
            return;
        }
        joined.extend(std::fs::read(&part).unwrap());
        own.extend(frame_md5s(&ffmpeg, &part));
    }
    let video = dir.join("joined.ts");
    std::fs::write(&video, joined).unwrap();
    let format = disccraft_dvd::BdVideoFormat::of_video(BdVideo::Hd720p50).unwrap();
    assert_eq!(disccraft_dvd::bd_mismatch(&video, format), None);
    let cached = disc(&video, &dir.join("disc"));
    assert!(
        cached.iter().any(|name| name.starts_with("hd-")),
        "{cached:?}"
    );
    let out = dir.join("kept");
    let cached = disc_of(&video, &out, true);
    assert!(
        !cached.iter().any(|name| name.starts_with("hd-")),
        "{cached:?}"
    );
    let report = disccraft_vm::verify_streams(&out);
    assert!(
        report.problems.iter().any(|problem| problem
            .message
            .contains("a decoder keeps 2 pictures; the stream says 1")),
        "{:?}",
        report.problems
    );
    let clip = out.join("BDMV/STREAM/00001.m2ts");
    assert_eq!(own.len(), 300);
    assert_eq!(frame_md5s(&ffmpeg, &clip), own);
    // Each picture a frame after the one before it, and decoded no sooner.
    let (source, file) = disccraft_transcode::ts_index::open(&clip).unwrap();
    let frames = disccraft_transcode::coded_frames(&source, &file, 0);
    assert_eq!(frames.len(), own.len());
    let mut shown: Vec<i64> = frames.iter().map(|frame| frame.pts.unwrap()).collect();
    shown.sort_unstable();
    let decoded: Vec<i64> = frames
        .iter()
        .map(|frame| frame.dts.or(frame.pts).unwrap())
        .collect();
    let steps = |times: &[i64]| -> Vec<i64> {
        let steps = times.array_windows().map(|[one, next]| next - one);
        steps.collect()
    };
    assert!(steps(&shown).iter().all(|step| *step == 1800));
    // (More where the next one's pictures wait for fewer others.)
    let decoded = steps(&decoded);
    assert!(decoded.iter().all(|step| *step >= 1800), "{decoded:?}");
}

/// M6.777: H.264 with packets lost in the middle is converted, and says why. Before, the build stopped at the damaged
/// picture.
#[test]
fn h264_with_lost_packets_is_converted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-lost").unwrap();
    let whole = dir.join("whole.ts");
    if !recording(&ffmpeg, &whole, ("testsrc2", 3.0, 400), "4.1") {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    }
    let format = disccraft_dvd::BdVideoFormat::of_video(BdVideo::Hd720p50).unwrap();
    assert!(disccraft_dvd::h264_fits_bd(&whole, format));
    let bytes = std::fs::read(&whole).unwrap();
    let packets = bytes.len() / 188;
    let (from, to) = (packets * 2 / 5 * 188, packets / 2 * 188);
    let lost = dir.join("lost.ts");
    std::fs::write(&lost, [&bytes[..from], &bytes[to..]].concat()).unwrap();
    assert!(!disccraft_dvd::h264_fits_bd(&lost, format));
    assert_eq!(
        disccraft_dvd::bd_mismatch(&lost, format),
        Some(disccraft_dvd::BdMismatch::Gaps)
    );
    let out = dir.join("disc");
    let cached = disc(&lost, &out);
    assert!(
        cached.iter().any(|name| name.starts_with("hd-")),
        "{cached:?}"
    );
    let pictures = frame_md5s(&ffmpeg, &out.join("BDMV/STREAM/00001.m2ts")).len();
    assert!(pictures.abs_diff(150) <= 1, "{pictures}");
}

/// `seconds` of 1080i59.94 H.264 of a Blu-ray (x264 at level 4.1) of `picture`, whose HRD parameters and messages say its
/// buffer, as a transport stream.
fn buffered(ffmpeg: &Path, out: &Path, (picture, seconds): (&str, f64)) -> bool {
    Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!(
            "{picture}=size=1920x1080:rate=30000/1001,format=yuv420p"
        ))
        .args(["-t", &seconds.to_string()])
        .args(["-c:v", "libx264", "-preset", "veryfast", "-threads", "2"])
        .args(["-level", "4.1", "-b:v", "20M", "-flags", "+ildct+ilme"])
        .args(["-x264-params"])
        .arg(
            "tff=1:bluray-compat=1:keyint=30:min-keyint=1:bframes=3:b-pyramid=strict:vbv-maxrate=35000:\
             vbv-bufsize=30000:nal-hrd=vbr:aud=1:open-gop=0:slices=4:ref=4",
        )
        .args(["-f", "mpegts"])
        .arg(out)
        .status()
        .is_ok_and(|status| status.success())
}

/// M6.1734: recordings an editor joined into one stream without encoding them again (ffmpeg's `concat` with `-c copy`),
/// each saying its own buffer in its HRD parameters and messages, go on the disc as they are with DiscCraft's messages
/// (nothing is encoded, not a picture changes). Their own start the buffer anew where they are joined, and went on the disc:
/// its check (`check-disc --streams`) found the first picture of the second decoded before its bits are in, and at another
/// time than its packet says, though a player that takes the pictures at their packets' times plays them right. Trimmed
/// across the join too, and the disc is no larger than estimated. Each recording alone keeps its own messages.
#[test]
fn joined_recordings_go_on_with_messages_that_say_their_buffer() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-joined-messages").unwrap();
    let Some(joined) = joined_recording(&ffmpeg, &dir) else {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    };
    let mark = dir.to_string_lossy().into_owned();
    assert_eq!(disccraft_dvd::h264_mends_for_tests(&mark), 0);
    let format = disccraft_dvd::BdVideoFormat::of_video(BdVideo::Hd1080i59).unwrap();
    assert!(disccraft_dvd::h264_fits_bd(&joined, format));
    // (What its look tells: it plays right as it is, and gets no messages of DiscCraft's for another reason.)
    assert!(!disccraft_dvd::hrd_rewritten(&joined, format));
    assert_eq!(disccraft_dvd::h264_misfit(&joined, format), None);

    // The whole stream, and its pictures 30 to 90 (the second recording's from 60).
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.bd_video = BdVideo::Hd1080i59;
    let asset = p.add_asset(&joined).unwrap();
    let whole = p.add_timeline(asset, Some("Whole".to_string())).unwrap();
    let trimmed = p.add_timeline(asset, Some("Trimmed".to_string())).unwrap();
    p.timeline_mut(trimmed).unwrap().video_trims = vec![disccraft_project::ClipTrim {
        start: 30,
        end: Some(90),
    }];
    p.settings.first_play = Link::Timeline {
        id: whole,
        chapter: 0,
    };
    let estimate = disccraft_dvd::estimate(&p).unwrap();
    assert!(estimate.transcode_seconds < 0.1, "{estimate:?}");
    // The estimate and what the check asks do not read its pictures for its messages; the build does, once.
    assert!(disccraft_dvd::bd_player_misfit_in(&p, &joined, Some(format)).is_none());
    assert_eq!(disccraft_dvd::h264_mends_for_tests(&mark), 0);
    let out = dir.join("disc");
    // M6.1739: while it is read, the build tells how far as a step of its own, which ends at 1.
    let mut read = Vec::new();
    let _ = build_bdmv_with(
        &p,
        &out,
        &out.join("disccraft-cache"),
        &mut |step, fraction| {
            if let Some(name) = step.strip_suffix(disccraft_bd::STEP_READ) {
                read.push((name.to_owned(), fraction));
            }
        },
    )
    .unwrap();
    assert_eq!(disccraft_dvd::h264_mends_for_tests(&mark), 1);
    assert!(
        read.len() > 2
            && read.iter().all(|(name, _)| name == "HD: joined")
            && read.windows(2).all(|two| two[0].1 <= two[1].1)
            && read.last().is_some_and(|(_, fraction)| *fraction == 1.0),
        "{read:?}"
    );
    // The estimate is the same once that is known.
    assert_eq!(disccraft_dvd::estimate(&p).unwrap(), estimate);
    let cached = std::fs::read_dir(out.join("disccraft-cache"));
    let mut cached = cached.into_iter().flatten().filter_map(Result::ok);
    assert!(!cached.any(|entry| entry.file_name().to_string_lossy().starts_with("hd-")));
    let report = disccraft_vm::verify_streams(&out);
    let errors: Vec<String> = (report.problems.iter())
        .filter(|problem| problem.severity == disccraft_vm::Severity::Error)
        .map(|problem| format!("{} {}: {}", problem.file, problem.object, problem.message))
        .collect();
    assert_eq!(errors, [""; 0]);
    let own = frame_md5s(&ffmpeg, &joined);
    assert_eq!(own.len(), 120);
    let clips = ["00001", "00002"].map(|clip| out.join(format!("BDMV/STREAM/{clip}.m2ts")));
    assert_eq!(frame_md5s(&ffmpeg, &clips[0]), own);
    assert_eq!(
        frame_md5s(&ffmpeg, &clips[1]).as_slice(),
        own.get(30..90).unwrap()
    );
    // (The folder's files, which the image's file system is not one of.)
    let disc = bytes_in(&out.join("BDMV")) + bytes_in(&out.join("CERTIFICATE"));
    let counted = estimate.estimated_bytes - estimate.file_system_bytes;
    assert!(disc <= counted, "the disc {disc}, estimated {counted}");
    // A build again does not read it again.
    let again = dir.join("again");
    let _ = build_bdmv(&p, &again).unwrap();
    assert_eq!(disccraft_dvd::h264_mends_for_tests(&mark), 1);
    assert_eq!(
        std::fs::read(again.join("BDMV/STREAM/00001.m2ts")).unwrap(),
        std::fs::read(clips[0].clone()).unwrap()
    );
}

/// M6.1739: the build's stop ends the reading of a recording for its messages ([`disccraft_dvd::h264_mended`]) at its next
/// picture, as it is told how far it is, and nothing is remembered of what was read: it is read again, and mended, the next
/// time. It read on to the end (a minute or more of a long recording on a hard disk, which the build's progress stood still
/// for), and what it found then (that its own messages stay) was remembered until DiscCraft quit, and on disk too where the
/// second reading had begun.
#[test]
fn reading_a_recording_for_its_messages_is_told_and_ends_with_the_builds_stop() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("bd-joined-mend-stop").unwrap();
    let Some(joined) = joined_recording(&ffmpeg, &dir) else {
        eprintln!("ffmpeg cannot make H.264; skipping");
        return;
    };
    let mark = dir.to_string_lossy().into_owned();
    let (mends, reads) = (
        || disccraft_dvd::h264_mends_for_tests(&mark),
        || disccraft_dvd::h264_mend_reads_for_tests(&mark),
    );
    assert_eq!((mends(), reads()), (0, 0));
    let format = disccraft_dvd::BdVideoFormat::of_video(BdVideo::Hd1080i59).unwrap();
    // As the build takes it.
    let kept = disccraft_dvd::demux_h264_for_bd(&joined, &dir.join("cache"), format, &mut |_| {})
        .unwrap()
        .unwrap();
    assert!(kept.told().is_none());
    // Stopped as it is read the second time (its own messages are wrong), three quarters of the way.
    let given_up = Arc::new(AtomicBool::new(false));
    let mut told = Vec::new();
    let stopped = disccraft_transcode::unless(&given_up, || {
        disccraft_dvd::h264_mended(&joined, format, kept.clone(), &mut |fraction| {
            told.push(fraction);
            if fraction >= 0.75 {
                given_up.store(true, Ordering::Relaxed);
            }
        })
    });
    let read_then = reads();
    // Asked again: read again, all of it, and mended.
    let mut told_again = Vec::new();
    let mended = disccraft_dvd::h264_mended(&joined, format, kept.clone(), &mut |fraction| {
        told_again.push(fraction);
    })
    .unwrap();
    let read_through = reads() - read_then;
    // And then known.
    let mut told_last = Vec::new();
    let known = disccraft_dvd::h264_mended(&joined, format, kept, &mut |fraction| {
        told_last.push(fraction);
    })
    .unwrap();
    let rising = |told: &[f32]| told.windows(2).all(|two| two[0] <= two[1]);
    let ended =
        |told: &[f32]| told.last() == Some(&1.0) && told.iter().rev().skip(1).all(|f| *f < 1.0);
    assert!(
        stopped
            .as_ref()
            .is_err_and(|error| error.to_string().contains(disccraft_transcode::STOPPED)),
        "{:?}",
        stopped.map(|kept| kept.told().is_some())
    );
    assert!(rising(&told) && ended(&told), "{told:?}");
    assert!(rising(&told_again) && ended(&told_again), "{told_again:?}");
    // (Stopped at the next picture: of the two readings, three quarters and one picture.)
    assert!(
        read_then > read_through / 2 && read_then <= read_through * 3 / 4 + 8,
        "{read_then} of {read_through}"
    );
    assert_eq!(
        (
            mended.told().is_some(),
            known.told() == mended.told(),
            told_last,
            mends(),
            reads() - read_then
        ),
        (true, true, Vec::new(), 2, read_through)
    );
}

/// A recording joined from two of 2 seconds of 1080i H.264 whose own messages say their buffer ([`buffered`]), copied into
/// one transport stream by ffmpeg in `dir` (its messages start the buffer again where the second begins); `None` when ffmpeg
/// cannot make it.
fn joined_recording(ffmpeg: &Path, dir: &TempDir) -> Option<std::path::PathBuf> {
    let [one, two] = ["one.ts", "two.ts"].map(|name| dir.join(name));
    if !buffered(ffmpeg, &one, ("testsrc2", 2.0)) || !buffered(ffmpeg, &two, ("testsrc", 2.0)) {
        return None;
    }
    let list = dir.join("parts.txt");
    let line = |path: &Path| format!("file '{}'\n", path.to_string_lossy().replace('\\', "/"));
    std::fs::write(&list, line(&one) + &line(&two)).unwrap();
    let joined = dir.join("joined.ts");
    let concat = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list)
        .args(["-c", "copy", "-f", "mpegts"])
        .arg(&joined)
        .status();
    assert!(concat.is_ok_and(|status| status.success()));
    Some(joined)
}

/// The bytes of the files in `folder`, and in the folders in it.
fn bytes_in(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => bytes_in(&entry.path()),
            _ => entry.metadata().map_or(0, |metadata| metadata.len()),
        })
        .sum()
}

//! M6.1466: a clip whose out point is trimmed plays up to it, in the Monitor as in the Project Preview and on the disc, and
//! what comes after it on the timeline plays from there. ffmpeg makes the videos; skipped without it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![allow(clippy::indexing_slicing)]

use crate::app::Selection;
use crate::ui_test::Window;
use disccraft_project::TimelineId;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const FPS: f64 = 30_000.0 / 1_001.0;

/// A stretch played (a clip, or the black up to one): the frame of the timeline it ends in front of, and its last frame shown.
type Stretch = (i64, i64);

/// `seconds` seconds of moving picture, with a tone when `sound`.
pub(crate) fn video(ffmpeg: &Path, path: &Path, seconds: u32, sound: bool) -> PathBuf {
    video_of_gops(ffmpeg, path, seconds, sound, 15)
}

/// [`video`] with a GOP every `gop` pictures.
pub(crate) fn video_of_gops(
    ffmpeg: &Path,
    path: &Path,
    seconds: u32,
    sound: bool,
    gop: u32,
) -> PathBuf {
    let mut command = std::process::Command::new(ffmpeg);
    command.args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"]);
    command.arg(format!(
        "testsrc2=size=720x480:rate=30000/1001:duration={seconds}"
    ));
    if sound {
        command.args(["-f", "lavfi", "-i"]);
        command.arg(format!("sine=frequency=400:sample_rate=48000:d={seconds}"));
        command.args(["-c:a", "ac3", "-b:a", "192k", "-f", "vob"]);
    } else {
        command.args(["-f", "mpeg2video"]);
    }
    let made = command
        .args(["-c:v", "mpeg2video", "-b:v", "3M", "-g"])
        .arg(gop.to_string())
        .arg(path)
        .status();
    assert!(made.unwrap().success());
    path.to_path_buf()
}

/// `seconds` seconds of silence.
fn silence(path: &Path, seconds: f64) -> PathBuf {
    // `as`: a few seconds.
    let bytes = (seconds * 48_000.0) as u32 * 2;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    wav.extend([1, 0, 1, 0]);
    wav.extend(48_000_u32.to_le_bytes());
    wav.extend(96_000_u32.to_le_bytes());
    wav.extend([2, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    wav.resize(wav.len() + bytes as usize, 0);
    std::fs::write(path, wav).unwrap();
    path.to_path_buf()
}

/// The frame of the timeline at `seconds`.
fn frame(seconds: f64) -> i64 {
    // `as`: a few seconds.
    (seconds * FPS).round() as i64
}

/// What the Monitor plays of timeline `id`, from its start until the playback ends, and whether it left a clip whose last
/// pictures were still to come (a busy computer: M6.1521).
fn monitor(window: &mut Window, id: TimelineId) -> (Vec<Stretch>, bool) {
    let ctx = window.ctx.clone();
    window.app.start_playback_at(&ctx, id, 0.0);
    let mut played = Vec::new();
    let (mut shown, mut left) = (0, false);
    let started = Instant::now();
    while let Some(playback) = window.app.playback.as_ref() {
        let end = playback.clip_end;
        window.app.poll_playback(&ctx);
        if let Some((_, key, _)) = &window.app.monitor_frame {
            shown = *key;
        }
        let now = window.app.playback.as_ref();
        left |= now.is_some_and(|playback| playback.was_left);
        if now.is_none_or(|playback| (playback.clip_end - end).abs() > 1e-9) {
            played.push((frame(end), shown));
        }
        assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
        std::thread::sleep(Duration::from_millis(3));
    }
    // (The pictures given to egui go with a pass: they would pile up when it is played again.)
    let _ = window.pass(Vec::new());
    (played, left)
}

/// What the Project Preview plays of the project's first title, from its start until the title ends; what it showed
/// ([`crate::preview_playback::SHOWN`], M6.1568); and how long it was not looked at, seconds: before each stretch played was
/// first seen, the longest from one look at it to the next since the stretch before it was last seen (since it started, for the
/// first), and after the last, until the title ended (M6.1731).
fn preview(window: &mut Window) -> (Vec<Stretch>, Vec<Stretch>, Vec<f64>) {
    let ctx = window.ctx.clone();
    crate::preview_playback::SHOWN.with(|shown| shown.borrow_mut().clear());
    window.app.open_project_preview(json!({ "title": 1 }));
    let mut played: Vec<Stretch> = Vec::new();
    let started = Instant::now();
    let (mut unseen, mut looked) = (Vec::new(), Instant::now());
    let mut held = 0.0_f64;
    // (The clip after the first has a chapter of its own.)
    while window
        .app
        .preview
        .title
        .is_some_and(|(title, _)| title == 1)
    {
        held = held.max(looked.elapsed().as_secs_f64());
        looked = Instant::now();
        window.app.poll_preview_playback(&ctx);
        if let Some((Some(end), Some(at))) = window
            .app
            .preview_playback
            .as_ref()
            .map(crate::preview_playback::PreviewPlayback::end_and_place)
        {
            let now = (frame(end), frame(at));
            match played.last_mut() {
                Some(last) if last.0 == now.0 => *last = now,
                _ => {
                    played.push(now);
                    unseen.push(held);
                }
            }
            held = 0.0;
        }
        assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
        std::thread::sleep(Duration::from_millis(3));
    }
    unseen.push(held);
    window.app.project_preview = None;
    let _ = window.app.run_query("preview.close", json!({}));
    let shown = crate::preview_playback::SHOWN.with(std::cell::RefCell::take);
    let shown = shown
        .into_iter()
        .filter_map(|(end, at)| Some((frame(end?), frame(at))))
        .collect();
    (played, shown, unseen)
}

/// M6.1731: whether the stretches up to `ends` that are not among those `seen` (the ends of the stretches seen, in their order)
/// were all left out of it as this thread did not look at them, as `unseen` (of [`preview`]) and what was `shown` say: each was
/// shown up to its last picture, and from when the stretch before it was last seen until the one after it was first seen (until
/// the title ended, after the last), it was not looked at for at least half of its length. None, when one seen is not among
/// `ends`, or not in their order.
fn not_looked_at(seen: &[i64], unseen: &[f64], shown: &[Stretch], ends: &[i64]) -> bool {
    let (mut next, mut before, mut left_out) = (0, 0, false);
    for end in ends {
        if seen.get(next) == Some(end) {
            next += 1;
        } else {
            // (`as`: a few seconds.)
            let half = (end - before) as f64 / FPS / 2.0;
            if !shown.contains(&(*end, end - 1)) || unseen.get(next).is_none_or(|held| *held < half)
            {
                return false;
            }
            left_out = true;
        }
        before = *end;
    }
    left_out && next == seen.len()
}

/// M6.1731: a stretch not seen is not counted only when it was shown up to its last picture and not looked at for half of it,
/// and the others were seen in their order.
#[test]
fn a_stretch_not_seen_is_not_counted_only_when_it_was_not_looked_at() {
    let ends = [15, 30, 45, 75];
    let all = to_their_ends(&ends);
    let left_out =
        |seen: &[i64], unseen: &[f64], shown: &[Stretch]| not_looked_at(seen, unseen, shown, &ends);
    // As in the gate: the black up to 45 (half a second) not seen, 0.95 s before what comes after it was.
    let (seen, gate) = ([15, 30, 75], [0.1, 0.02, 0.95, 0.02]);
    assert!(left_out(&seen, &gate, &all));
    // Looked at more often than that, in the black.
    assert!(!left_out(&seen, &[0.1, 0.02, 0.2, 0.02], &all));
    assert!(!left_out(&seen, &[0.1, 0.95, 0.02, 0.02], &all));
    // Not shown up to its last picture, or not at all.
    let short: Vec<Stretch> = all
        .iter()
        .map(|&(end, at)| (end, if end == 45 { at - 5 } else { at }))
        .collect();
    assert!(!left_out(&seen, &gate, &short));
    let none: Vec<Stretch> = all.iter().copied().filter(|&(end, _)| end != 45).collect();
    assert!(!left_out(&seen, &gate, &none));
    // One seen that is not among them, or not in their order; and all seen.
    assert!(!left_out(&[15, 30, 60, 75], &[1.0; 5], &all));
    assert!(!left_out(&[30, 15, 75], &[1.0; 4], &all));
    assert!(!left_out(&ends, &[1.0; 5], &all));
    // The last, until the title ended.
    assert!(left_out(&[15, 30, 45], &[0.1, 0.02, 0.02, 1.1], &all));
    assert!(!left_out(&[15, 30, 45], &[0.1, 0.02, 0.02, 0.3], &all));
}

/// A project of kind `kind` whose timeline has the 3 s video `long`, trimmed to its frames `cut`, and after it the 1 s video
/// `short` from frame `next` on, with `sound` as its audio track (without one: none).
fn trimmed(
    window: &mut Window,
    kind: &str,
    (long, short): (&Path, &Path),
    (cut, next): ((i64, i64), i64),
    sound: Option<&Path>,
) -> TimelineId {
    let _ = window.run("file.new", json!({ "kind": kind, "standard": "ntsc" }));
    let long = window.run("asset.import", json!({ "path": long }))["asset"].clone();
    let short = window.run("asset.import", json!({ "path": short }))["asset"].clone();
    let made = window.run("timeline.create", json!({ "asset": long }));
    let id = TimelineId(made["timeline"].as_u64().unwrap());
    let tick = window.app.session.project.settings.frame_rate();
    let _ = window.run(
        "timeline.appendVideo",
        json!({ "timeline": id.0, "asset": short }),
    );
    for (edge, at) in [("out", cut.1), ("in", cut.0)] {
        let time = tick.tick_of(at).0;
        let _ = window.run(
            "timeline.trimVideo",
            json!({ "timeline": id.0, "clip": 0, "edge": edge, "time": time }),
        );
    }
    let _ = window.run(
        "timeline.moveVideo",
        json!({ "timeline": id.0, "clip": 1, "time": tick.tick_of(next).0 }),
    );
    // (The video's own sound came as a track.)
    while !window.app.session.project.timelines[&id].audio.is_empty() {
        let _ = window.run(
            "timeline.removeAudioTrack",
            json!({ "timeline": id.0, "track": 0 }),
        );
    }
    if let Some(sound) = sound {
        let sound = window.run("asset.import", json!({ "path": sound }))["asset"].clone();
        let _ = window.run(
            "timeline.addAudioTrack",
            json!({ "timeline": id.0, "asset": sound }),
        );
    }
    window.app.select(Selection::Timeline(id));
    let _ = window.settle_media();
    id
}

/// The stretches of the wanted ends, each played to its last frame and no further.
fn to_their_ends(ends: &[i64]) -> Vec<Stretch> {
    ends.iter().map(|end| (*end, end - 1)).collect()
}

/// The Monitor played a trimmed clip's file on to the file's end: the pictures cut away showed, the playhead waited at the
/// clip's end, and what came after it started that much late.
#[test]
fn a_trimmed_clip_plays_up_to_its_out_point() {
    let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("trimmed-play").unwrap();
    let long = video(&ffmpeg, &dir.join("long.mpg"), 3, true);
    let short = video(&ffmpeg, &dir.join("short.m2v"), 1, false);
    let (much, little) = (
        silence(&dir.join("much.wav"), 3.5),
        silence(&dir.join("little.wav"), 0.5),
    );
    let files = (long.as_path(), short.as_path());
    let mut window = Window::new();
    for kind in ["dvd", "bluRay"] {
        let mut check = |(cut, next), sound: Option<&Path>, ends: &[i64]| {
            let id = trimmed(&mut window, kind, files, (cut, next), sound);
            let wanted = to_their_ends(ends);
            crate::ui_test::unless_behind(|| {
                let (played, left) = monitor(&mut window, id);
                if played == wanted {
                    return Ok(());
                }
                let found = format!("{kind} {cut:?} {next}: {played:?}, not {wanted:?}");
                Err((found, left))
            });
            // (The Preview's last frame of a stretch goes with it: how far it came is not asked.) M6.1568: played again when
            // the preview fell behind, as what it showed says: a stretch not shown up to its last picture (its next pictures
            // came late). On a busy computer, once, [30, 40, 104]: it showed the first clip up to its picture 25 of 29, and the
            // clip that ends at 70 only in the look that went on to the black after it (up to its picture 69). (This thread
            // held up for 1.6 s between two looks, in the gap that ends at 40, did not do so: all was shown, and seen.)
            // M6.1731: and when this thread did not look at it: in the gate, once, [15, 30, 75] (the black up to 45, half a
            // second, was shown up to its last picture), the longest between two looks 0.95 s. The preview plays on while it
            // is not looked at, and a look in which a stretch shows its last picture and ends goes on to the next: it is not
            // seen. So it is when this thread is held up for a second outside the look, in the black: the same as in the
            // gate. Played again when each stretch not seen was shown up to its last picture and not looked at for half of it
            // ([`not_looked_at`]).
            crate::ui_test::unless_behind(|| {
                let (previewed, shown, unseen) = preview(&mut window);
                let previewed: Vec<i64> = previewed.iter().map(|part| part.0).collect();
                if previewed == ends {
                    return Ok(());
                }
                let held = unseen.iter().copied().fold(0.0, f64::max);
                let found = format!(
                    "{kind} {cut:?} {next}: the preview {previewed:?}, not {ends:?} (it showed {shown:?}, the longest \
                     between two looks {held:.2} s)"
                );
                let behind = shown.iter().any(|shown| !wanted.contains(shown))
                    || not_looked_at(&previewed, &unseen, &shown, ends);
                Err((found, behind))
            });
        };
        // The next clip right after it, with its own sound alone; both ends trimmed, and a gap after it.
        check(((0, 30), 30), None, &[30, 60]);
        check(((15, 30), 45), None, &[15, 30, 45, 75]);
        // With a track that goes on past the video (its 104.9 frames 105 as Encore counts them: M6.1661), and one that
        // ends before the cut.
        check(((0, 30), 40), Some(&much), &[30, 40, 70, 105]);
        check(((0, 30), 30), Some(&little), &[30, 60]);
    }
}

/// M6.1490: how the Monitor goes over the joins of a timeline of many clips: `DISCCRAFT_JOIN_FILES` (separated by `;`), each
/// trimmed to 1.5 seconds, played through twice from the start. How long after the last picture of a clip the first of the
/// next one shows, over a picture's time, the pictures left out inside the clips, and how many files were opened.
#[test]
#[ignore = "a measurement"]
fn joins_of_many_clips() {
    let files = std::env::var("DISCCRAFT_JOIN_FILES").unwrap();
    if let Ok(cache) = std::env::var("DISCCRAFT_JOIN_CACHE") {
        disccraft_engine::enable_media_cache(Path::new(&cache));
    }
    let mut window = Window::new();
    let kind = std::env::var("DISCCRAFT_JOIN_KIND").unwrap();
    let _ = window.run("file.new", json!({ "kind": kind, "standard": "ntsc" }));
    let files: Vec<&str> = files.split(';').collect();
    // How many frames are cut away between two clips (of the same file: a recording with its commercials cut out).
    let cut = std::env::var("DISCCRAFT_JOIN_CUT").map_or(0, |cut| cut.parse::<i64>().unwrap());
    let place = |clip: usize| (45 + cut) * i64::try_from(clip).unwrap();
    let made = window.run("timeline.import", json!({ "paths": [files[0]] }));
    let id = TimelineId(made["timelines"][0].as_u64().unwrap());
    for file in &files[1..] {
        let asset = window.run("asset.import", json!({ "path": file }))["asset"].clone();
        let _ = window.run(
            "timeline.appendVideo",
            json!({ "timeline": id.0, "asset": asset }),
        );
    }
    let tick = window.app.session.project.settings.frame_rate();
    // (From the last, so that the places of those before stay.)
    for clip in (0..files.len()).rev() {
        let start = window.app.timeline_clips(id)[clip].start;
        let from = if cut > 0 { place(clip) } else { 0 };
        let edges = [("out", from + 45), ("in", from)];
        for (edge, at) in edges.iter().take(if from > 0 { 2 } else { 1 }) {
            let at = tick.tick_of(frame(start) + at).0;
            let _ = window.run(
                "timeline.trimVideo",
                json!({ "timeline": id.0, "clip": clip, "edge": edge, "time": at, "ripple": true }),
            );
        }
    }
    for clip in 1..files.len() {
        let _ = window.run(
            "timeline.moveVideo",
            json!({ "timeline": id.0, "clip": clip, "time": tick.tick_of(45 * i64::try_from(clip).unwrap()).0 }),
        );
    }
    window.app.select(Selection::Timeline(id));
    let _ = window.settle_media();
    println!(
        "{} clips, {:.2} s, {} audio tracks",
        window.app.timeline_clips(id).len(),
        window.app.timeline_seconds(id),
        window.app.session.project.timelines[&id].audio.len()
    );
    println!(
        "from (s) {:.2?}",
        window
            .app
            .timeline_clips(id)
            .iter()
            .map(|clip| (clip.start, clip.source, clip.duration))
            .skip(1)
            .take(3)
            .collect::<Vec<_>>()
    );
    let ctx = window.ctx.clone();
    // The sound on an output that writes down where it is silent, with a buffer of so many frames (0: the device's own).
    let sound = std::env::var("DISCCRAFT_JOIN_SOUND").map(|buffer| buffer.parse().unwrap());
    let rounds = std::env::var("DISCCRAFT_JOIN_ROUNDS").map_or(2, |rounds| rounds.parse().unwrap());
    for round in 0..rounds {
        let device = crate::audio_out::written::Written {
            buffer: *sound.as_ref().unwrap_or(&0),
            ..Default::default()
        };
        crate::audio_out::written::open_on(sound.is_ok().then_some(&device));
        let opened = disccraft_transcode::files_opened();
        window.app.start_playback_at(&ctx, id, 0.0);
        let started = Instant::now();
        let mut last: Option<(i64, i64, Instant)> = None;
        let (mut joins, mut left_out, mut starts) = (Vec::new(), Vec::new(), Vec::new());
        while let Some(playback) = window.app.playback.as_ref() {
            let end = frame(playback.clip_end);
            let poll = Instant::now();
            // (A pass as the app's, which also takes the pictures from egui: they would pile up.)
            let _ = window.pass(Vec::new());
            starts.push(poll.elapsed().as_secs_f64() * 1000.0);
            let now = Instant::now();
            if window.app.playback.is_some()
                && let Some((_, key, _)) = &window.app.monitor_frame
                && last.is_none_or(|(before, ..)| before != *key)
            {
                if let Some((before, before_end, at)) = last {
                    if before_end == end {
                        if *key != before + 1 {
                            left_out.push(*key - before - 1);
                        }
                    } else {
                        let late = (now - at).as_secs_f64() * 1000.0 - 1000.0 / FPS;
                        joins.push(late.round() as i64);
                    }
                }
                last = Some((*key, end, now));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut sorted = joins.clone();
        sorted.sort_unstable();
        starts.sort_by(f64::total_cmp);
        println!(
            "round {round}: {:.2} s; late at the joins (ms) middle {:?}, most {:?}: {joins:?}; left out {left_out:?}; opened {}; \
             longest polls (ms) {:.0?}",
            started.elapsed().as_secs_f64(),
            sorted.get(sorted.len() / 2),
            sorted.last(),
            disccraft_transcode::files_opened() - opened,
            &starts[starts.len().saturating_sub(5)..],
        );
        let played = device.played.lock().unwrap();
        let silences = played.silences();
        println!(
            "sound: {} outputs, silences (ms) {:.0?}",
            played.opened,
            silences
                .iter()
                .map(|frames| *frames as f64 / 48.0)
                .collect::<Vec<_>>()
        );
    }
}

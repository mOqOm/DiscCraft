//! M6.1380: the sound of a program stream or a QuickTime movie that goes on after its pictures is heard to its end, as Encore
//! CS6 has it (docs/encore-behavior.md 9.103): its audio clip is as long as its sound, the title goes on in black under it,
//! and a video put after it goes after its sound, a gap in front. An MP4's ends with its pictures, as Encore cuts it, and so
//! does a sound that goes on for less than a second (a recording's own end). A video of a project from before keeps ending
//! its sound with its pictures. M6.1393: a QuickTime movie's clip is as long as its sound, its last picture held there (in
//! the Monitor and on the disc), and a video put after it goes right after it. ffmpeg makes the files and reads the disc;
//! skipped without it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use disccraft_engine::Session;
use disccraft_project::{AssetId, TimelineId};
use disccraft_test_support::{TempDir, ffmpeg, ffprobe};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

/// 6 s of pictures and `sound` seconds of a tone in `name`, its extension picking the form: a DVD's MPEG-2 and Dolby Digital in
/// a program stream (`.mpg`), H.264 and AAC in a QuickTime movie (`.mov`) or an MP4 (`.mp4`).
fn made(ffmpeg: &Path, dir: &Path, name: &str, sound: f64) -> PathBuf {
    let path = dir.join(name);
    let stream = name.ends_with(".mpg");
    let size = if stream { "720x480" } else { "320x240" };
    let coding = match stream {
        true => {
            "-c:v mpeg2video -b:v 5M -maxrate 8M -bufsize 1835k -g 15 -bf 2 -aspect 4:3 -c:a ac3 -b:a 192k -f dvd"
        }
        false => "-c:v libx264 -pix_fmt yuv420p -c:a aac",
    };
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=s={size}:r=30000/1001:d=6"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!(
            "sine=frequency=440:sample_rate=48000:duration={sound}"
        ))
        .args(coding.split_whitespace())
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success(), "{name}");
    path
}

fn run(session: &mut Session, command: &str, params: Value) -> Value {
    session
        .execute(command, &params)
        .unwrap_or_else(|error| panic!("{command}: {error}"))
}

/// The timeline `timeline.import` makes of `path`, and its asset.
fn imported(session: &mut Session, path: &Path) -> (TimelineId, AssetId) {
    let made = run(
        session,
        "timeline.import",
        json!({"paths": [path.to_string_lossy()]}),
    );
    (
        TimelineId(made["timelines"][0].as_u64().unwrap()),
        AssetId(made["assets"][0].as_u64().unwrap()),
    )
}

/// The frame the sound of `timeline` ends at.
fn sound_end(session: &Session, timeline: TimelineId) -> Option<u32> {
    let found = session.project.timeline(timeline).unwrap();
    disccraft_dvd::sound_end_frame(&session.project, found)
}

/// The luma of each picture of `file`'s video, 64 x 48, as ffmpeg decodes it.
fn lumas(ffmpeg: &Path, file: &Path) -> Vec<Vec<u8>> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-map", "0:v:0", "-fps_mode", "passthrough"])
        .args(["-vf", "scale=64:48,format=gray", "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{file:?}");
    output
        .stdout
        .as_chunks::<{ 64 * 48 }>()
        .0
        .iter()
        .map(|picture| picture.to_vec())
        .collect()
}

/// The mean difference of two pictures' samples.
fn difference(one: &[u8], other: &[u8]) -> f64 {
    let sum: u64 = one
        .iter()
        .zip(other)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    sum as f64 / one.len().max(1) as f64
}

/// M6.1393: that the movie's pictures in `file` (a title's video) hold the last of its 180 on, as Encore holds it, up to
/// frame `until` (its sound's end): the frames after it are that picture, not black.
fn holds_its_last_picture(ffmpeg: &Path, file: &Path, until: usize, name: &str) {
    let shown = lumas(ffmpeg, file);
    assert!(shown.len() >= until, "{name}: {} frames", shown.len());
    let last = &shown[179];
    for at in [200, 300, 450, until - 1] {
        let off = difference(&shown[at], last);
        assert!(
            off < 3.0,
            "{name}: frame {at} is {off:.1} from the last picture"
        );
    }
}

/// How long stream `kind` (`v` or `a`) of `file` plays when it is decoded (seconds), as ffprobe counts its packets' times.
fn decoded_seconds(ffprobe: &Path, file: &Path, kind: &str) -> f64 {
    let out = Command::new(ffprobe)
        .args(["-v", "error", "-select_streams", &format!("{kind}:0")])
        .args([
            "-show_entries",
            "packet=pts_time,duration_time",
            "-of",
            "csv=p=0",
        ])
        .arg(file)
        .output()
        .unwrap();
    let times: Vec<(f64, f64)> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(',');
            let at = fields.next()?.trim().parse::<f64>().ok()?;
            let length = fields.next()?.trim().parse::<f64>().unwrap_or(0.0);
            Some((at, length))
        })
        .collect();
    let first = times
        .iter()
        .map(|(at, _)| *at)
        .fold(f64::INFINITY, f64::min);
    let last = times
        .iter()
        .map(|(at, length)| at + length)
        .fold(f64::NEG_INFINITY, f64::max);
    last - first
}

#[test]
fn sound_after_the_pictures_plays_to_its_end() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("sound-past-pictures").unwrap();
    let ps = made(&ffmpeg, &dir, "long.mpg", 20.0);
    let mov = made(&ffmpeg, &dir, "long.mov", 20.0);
    let mp4 = made(&ffmpeg, &dir, "long.mp4", 20.0);
    let short = made(&ffmpeg, &dir, "short.mpg", 6.5);

    // What the files say: the program stream's sound from its first picture (its Dolby Digital starts a frame before it).
    let near =
        |seconds: Option<f64>, want: f64| seconds.is_some_and(|got| (got - want).abs() < 0.05);
    let past = disccraft_transcode::sound_past_pictures;
    assert!(near(past(&ps), 20.0), "{:?}", past(&ps));
    assert!(near(past(&mov), 20.0), "{:?}", past(&mov));
    assert_eq!(past(&mp4), None, "an MP4's sound ends with its pictures");
    assert_eq!(
        past(&short),
        None,
        "0.5 s more sound ends with the pictures"
    );

    let mut session = Session::new();
    let _ = run(
        &mut session,
        "file.new",
        json!({"kind": "dvd", "standard": "ntsc"}),
    );
    let (ps_line, ps_asset) = imported(&mut session, &ps);
    let (mov_line, mov_asset) = imported(&mut session, &mov);
    let (mp4_line, mp4_asset) = imported(&mut session, &mp4);
    let (short_line, short_asset) = imported(&mut session, &short);
    // Imported now, a program stream and a QuickTime movie are marked to play their sound on; an MP4 is not, nor (M6.1394)
    // one whose sound does not go on so: its project stays one alpha.30 reads.
    let marked = |asset: AssetId| session.project.assets[&asset].sound_past_pictures;
    assert_eq!(
        [ps_asset, mov_asset, mp4_asset, short_asset].map(marked),
        [true, true, false, false]
    );
    let probe = run(
        &mut session,
        "asset.probe",
        json!({"asset": ps_asset.0, "wait": true}),
    );
    assert!(near(probe["soundSeconds"].as_f64(), 20.0), "{probe}");
    assert!(near(probe["seconds"].as_f64(), 6.006), "{probe}");
    let probe = run(
        &mut session,
        "asset.probe",
        json!({"asset": mp4_asset.0, "wait": true}),
    );
    assert_eq!(probe.get("soundSeconds"), None, "{probe}");
    // M6.1393: the movie is as long as its sound, its last picture held (Encore's Duration and clip of it, 19;29).
    let probe = run(
        &mut session,
        "asset.probe",
        json!({"asset": mov_asset.0, "wait": true}),
    );
    assert!(near(probe["seconds"].as_f64(), 20.0), "{probe}");

    // The title goes on under the sound to its whole frames (Encore's 19;29 for 19.995 s), black after the 180 pictures.
    assert_eq!(sound_end(&session, ps_line), Some(599));
    assert_eq!(sound_end(&session, mov_line), Some(599));
    assert_eq!(sound_end(&session, mp4_line), Some(180));
    assert_eq!(sound_end(&session, short_line), Some(180));

    // A video put after the program stream's goes after its sound, with a gap in front and a chapter at its head; the sound
    // before it is not cut.
    let appended = run(
        &mut session,
        "timeline.appendVideo",
        json!({"timeline": ps_line.0, "asset": mp4_asset.0}),
    );
    let rate = session.project.settings.frame_rate();
    assert_eq!(appended["time"].as_i64(), Some(rate.tick_of(599).0));
    let found = session.project.timeline(ps_line).unwrap();
    assert_eq!(found.video_gaps, [0, 419]);
    assert!(
        found
            .chapters
            .iter()
            .any(|chapter| chapter.time == rate.tick_of(599))
    );
    let clips = found.audio[0].clips();
    assert_eq!(clips.len(), 2);
    assert_eq!((clips[0].1.trim_end, clips[1].1.start), (None, 599));
    assert_eq!(sound_end(&session, ps_line), Some(779));

    as_before(&session, ps_asset, [mov_line, short_line]);

    // M6.1393: the movie's clip is as long as its sound (its last picture held), and a video put after it goes right after
    // it, without a gap.
    let clips = run(
        &mut session,
        "timeline.clips",
        json!({"timeline": mov_line.0}),
    );
    assert_eq!(
        clips["clips"][0]["duration"].as_i64(),
        Some(rate.tick_of(599).0),
        "{clips}"
    );
    let appended = run(
        &mut session,
        "timeline.appendVideo",
        json!({"timeline": mov_line.0, "asset": mp4_asset.0}),
    );
    assert_eq!(appended["time"].as_i64(), Some(rate.tick_of(599).0));
    let found = session.project.timeline(mov_line).unwrap();
    assert!(!found.has_video_gaps(), "{:?}", found.video_gaps);
    assert_eq!(sound_end(&session, mov_line), Some(779));

    // (The movie's title has the MP4 after it, M6.1393: 599 frames of the movie and 180 of the MP4, 26 s of sound.)
    let vobs = the_dvd_plays_it(
        &session,
        &dir,
        &ffprobe,
        [
            (ps_line, 779, 26.0),
            (mov_line, 779, 26.0),
            (mp4_line, 180, 6.0),
            (short_line, 180, 6.0),
        ],
    );
    holds_its_last_picture(&ffmpeg, &vobs[1], 599, "the DVD");
}

/// A video of a project from before ends its sound with its pictures, as it did (`lines` hold the movie's and the short
/// sound's), and the estimate counts the sound to its end; `asset` is written and read with its mark.
fn as_before(session: &Session, asset: AssetId, lines: [TimelineId; 2]) {
    let [mov_line, short_line] = lines;
    let mut before = session.project.clone();
    for each in before.assets.values_mut() {
        each.sound_past_pictures = false;
    }
    let old = |timeline: TimelineId| {
        disccraft_dvd::sound_end_frame(&before, before.timeline(timeline).unwrap())
    };
    assert_eq!((old(mov_line), old(short_line)), (Some(180), Some(180)));
    // The estimate counts the sound to its end (14 s more of it, and of what multiplexing adds).
    let bytes = |project: &disccraft_project::Project| {
        let estimate = disccraft_dvd::estimate(project).unwrap();
        let found = estimate.timelines.iter().find(|(id, _)| *id == mov_line);
        found.map(|(_, bytes)| *bytes).unwrap()
    };
    let (now, then) = (bytes(&session.project), bytes(&before));
    assert!(now > then + 200_000, "{now} bytes, {then} before");
    let saved = serde_json::to_value(&session.project.assets[&asset]).unwrap();
    assert_eq!(saved["soundPastPictures"], json!(true));
    let mut written = saved.clone();
    let _ = written.as_object_mut().unwrap().remove("soundPastPictures");
    let read: disccraft_project::Asset = serde_json::from_value(written).unwrap();
    assert!(!read.sound_past_pictures, "a project file from before");
}

/// The DVD of `session`: each title (timeline, frames, seconds of sound) as long as the sound (and the clip after it), all
/// of the sound in its VOBs, which are given in the order of `titles`.
fn the_dvd_plays_it(
    session: &Session,
    dir: &Path,
    ffprobe: &Path,
    titles: [(TimelineId, u32, f64); 4],
) -> Vec<PathBuf> {
    let out = dir.join("disc");
    let cache = dir.join("cache");
    let report =
        disccraft_dvd::build_video_ts_with(&session.project, &out, &cache, &mut |_, _| {}).unwrap();
    let frame = 90_000.0 * 1_001.0 / 30_000.0;
    let mut vobs = Vec::new();
    for (timeline, frames, sound) in titles {
        let title = report
            .titles
            .iter()
            .find(|title| title.timeline == timeline.0)
            .unwrap();
        let length = f64::from(title.duration_90k) / frame;
        assert!(
            (length - f64::from(frames)).abs() <= 1.0,
            "{timeline:?}: {length} frames"
        );
        let vob = out.join(format!("VIDEO_TS/VTS_{:02}_1.VOB", title.vts));
        let heard = decoded_seconds(ffprobe, &vob, "a");
        assert!(
            (heard - sound).abs() < 0.1,
            "{timeline:?}: {heard} s of sound"
        );
        let shown = decoded_seconds(ffprobe, &vob, "v");
        assert!(
            (shown - f64::from(frames) / 29.97).abs() < 0.1,
            "{timeline:?}: {shown} s of pictures"
        );
        vobs.push(vob);
    }
    vobs
}

/// The same on a Blu-ray Disc, SD (where the program stream's MPEG-2 goes as it is and the movie is converted) and HD (both
/// converted): each title as long as its sound, black after the pictures (M6.1393: the movie's last picture held), all of
/// the sound in its clips.
#[test]
fn sound_after_the_pictures_plays_to_its_end_on_a_blu_ray() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("sound-past-pictures-bd").unwrap();
    let ps = made(&ffmpeg, &dir, "long.mpg", 20.0);
    let mov = made(&ffmpeg, &dir, "long.mov", 20.0);
    for hd in [false, true] {
        let mut session = Session::new();
        let _ = run(
            &mut session,
            "file.new",
            json!({"kind": "bluRay", "standard": "ntsc"}),
        );
        if hd {
            let _ = session.project.settings.take_blu_ray_defaults();
        }
        assert_eq!(session.project.settings.bd_video.hd().is_some(), hd);
        let (ps_line, _) = imported(&mut session, &ps);
        let (mov_line, _) = imported(&mut session, &mov);
        assert_eq!(sound_end(&session, ps_line), Some(599));
        assert_eq!(sound_end(&session, mov_line), Some(599));
        let out = dir.join(format!("disc {hd}"));
        let options = disccraft_build::BuildOptions {
            output: disccraft_build::OutputKind::Folder,
            path: out.clone(),
            cache: Some(dir.join("cache")),
            audio_language: None,
            project_cache: None,
        };
        let _ = disccraft_build::build(&session.project, &options).unwrap();
        let frame = 1_001.0 / 30_000.0;
        let mut lengths = Vec::new();
        let mut clips = Vec::new();
        for list in ["00001", "00002"] {
            let path = out.join(format!("BDMV/PLAYLIST/{list}.mpls"));
            let list = disccraft_bdmv::mpls::read_mpls(&std::fs::read(path).unwrap()).unwrap();
            let clip = String::from_utf8_lossy(&list.items[0].clip).into_owned();
            clips.push(out.join(format!("BDMV/STREAM/{clip}.m2ts")));
            let ticks: u32 = list
                .items
                .iter()
                .map(|item| item.out_time - item.in_time)
                .sum();
            lengths.push((f64::from(ticks) / 45_000.0 / frame).round() as i64);
        }
        assert_eq!(lengths, [599, 599], "hd {hd}");
        holds_its_last_picture(&ffmpeg, &clips[1], 599, &format!("hd {hd}"));
        let mut heard = 0.0;
        for clip in std::fs::read_dir(out.join("BDMV/STREAM")).unwrap() {
            heard += decoded_seconds(&ffprobe, &clip.unwrap().path(), "a");
        }
        assert!((heard - 40.0).abs() < 0.2, "hd {hd}: {heard} s of sound");
    }
}

/// M6.1394: the window does not wait for the sound of a program stream it imports to be read: the video is marked once it is,
/// before the next command, and a save waits for it. A file put in an asset's place is read for the mark again.
#[test]
fn a_video_is_marked_once_its_sound_is_read() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("sound-marked-later").unwrap();
    let (ps, other, mp4) = (
        made(&ffmpeg, &dir, "later.mpg", 20.0),
        made(&ffmpeg, &dir, "saved.mpg", 20.0),
        made(&ffmpeg, &dir, "plain.mp4", 20.0),
    );
    let mut session = Session::new();
    let _ = run(
        &mut session,
        "file.new",
        json!({"kind": "dvd", "standard": "ntsc"}),
    );
    let window = disccraft_transcode::NoWait::begin(true);
    let (line, asset) = imported(&mut session, &ps);
    let found = &session.project.assets[&asset];
    assert!(
        !found.sound_past_pictures && found.sound_unknown,
        "not known yet"
    );
    assert_eq!(sound_end(&session, line), Some(180));
    let waited = std::time::Instant::now();
    while disccraft_transcode::looking_at_sound_end(&ps) {
        assert!(
            waited.elapsed() < disccraft_test_support::LONGEST_WAIT,
            "the sound is read"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let _ = run(&mut session, "asset.list", json!({}));
    let found = &session.project.assets[&asset];
    assert!(found.sound_past_pictures && !found.sound_unknown);
    assert_eq!(sound_end(&session, line), Some(599));

    // Saved at once, the project waits for the sound of one imported just now.
    let (_, saved) = imported(&mut session, &other);
    assert!(session.project.assets[&saved].sound_unknown);
    let file = dir.join("saved.dcproj");
    let _ = session.save(Some(&file)).unwrap();
    drop(window);
    assert!(session.project.assets[&saved].sound_past_pictures);
    let read = disccraft_project::load(&file).unwrap();
    assert!(read.assets[&saved].sound_past_pictures);

    // Another file in its place: an MP4's sound ends with its pictures, and the program stream's plays on again.
    let set = |session: &mut Session, path: &Path| {
        let _ = run(
            session,
            "asset.setPath",
            json!({"asset": asset.0, "path": path.to_string_lossy()}),
        );
        session.project.assets[&asset].sound_past_pictures
    };
    assert!(!set(&mut session, &mp4));
    assert!(set(&mut session, &ps));
}

/// M6.1393: the Monitor plays a QuickTime movie whose sound goes on after its pictures past its pictures, to the end of its
/// clip, its last picture held (it ended with its pictures, and the playback went on to the clip after it).
#[test]
fn the_monitor_holds_a_movies_last_picture() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("monitor-held-picture").unwrap();
    let mov = made(&ffmpeg, &dir, "held.mov", 20.0);
    let fps = 30_000.0 / 1001.0;
    let player = disccraft_engine::Player::start_held(
        (mov.clone(), None),
        (5.5, 8.0),
        (fps, None),
        (Some((64, 48)), 4.0),
    );
    let started = std::time::Instant::now();
    let mut latest = None;
    loop {
        if let Some(frame) = player.take_frame() {
            latest = Some(frame);
        }
        match player.status() {
            disccraft_engine::PlayerStatus::Playing => {}
            disccraft_engine::PlayerStatus::Ended => break,
            disccraft_engine::PlayerStatus::Failed(message) => panic!("{message}"),
        }
        assert!(
            started.elapsed() < disccraft_test_support::LONGEST_WAIT,
            "the playback ends"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let latest = player.take_frame().or(latest).unwrap();
    assert!(latest.seconds > 7.5, "it ended at {} s", latest.seconds);
    // The picture it holds is the movie's last.
    let source = disccraft_engine::FrameSource::open(&mov)
        .unwrap()
        .at_disc_fps(fps);
    let last = source.frame(5.99, (64, 48)).unwrap();
    let off = difference(&latest.rgb, &last.rgb);
    assert!(off < 1.0, "{off:.2} from the last picture");
}

//! M6.1456: a recording whose sound moved to another PID on the way while its pictures went on (M6.1449) is imported as one
//! sound: its video says so (`Asset::joins_moved_sound`), a timeline made of it has one audio track, heard all along (it had
//! a track of each stream, each silent half the time), and `asset.probe` names the streams heard as one. A project from
//! before keeps its two tracks. The mark follows a file put in the asset's place (not while a timeline plays the stream the
//! sound moved to) and stays with the file when it changes, with the project saved elsewhere and with a timeline copied. The
//! window waits for whether the sound moved before it makes a timeline of the file. ffmpeg makes the recordings; skipped
//! without it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use disccraft_build::{NoWait, PutOff, unread};
use disccraft_engine::{STILL_READING, Session};
use disccraft_project::{AssetId, AudioTrack, TimelineId};
use disccraft_test_support::{LONGEST_WAIT, TempDir, ffmpeg};
use serde_json::{Value, json};

/// How long a part of a recording is (seconds).
const PART: u32 = 2;

fn made(ffmpeg: &Path, path: &Path, pitch: u32, more: &[&str]) -> Vec<u8> {
    let picture = format!("testsrc2=s=720x576:r=25:d={PART}");
    let tone = format!("sine=f={pitch}:r=48000:d={PART}");
    let coded = "-map 0:v -map 1:a -c:v mpeg2video -b:v 6M -maxrate 8M -bufsize 1835k -g 12 -bf 0 -aspect 4:3 -c:a ac3 -ac 2 -b:a 192k";
    let status = Command::new(ffmpeg)
        .args([
            "-v", "error", "-y", "-f", "lavfi", "-i", &picture, "-f", "lavfi", "-i", &tone,
        ])
        .args(coded.split(' '))
        .args(more)
        .args(["-f", "mpegts"])
        .arg(path)
        .status();
    assert!(status.unwrap().success(), "{}", path.display());
    std::fs::read(path).unwrap()
}

/// A PAL recording at `dir`/`name`: a part of a tone of `first`, then (`then`) one of another whose sound is on another PID,
/// its tables of the next version and its times going on from the first's; without it, two parts of `first` on one PID.
fn recording(ffmpeg: &Path, dir: &Path, name: &str, first: u32, then: Option<u32>) -> PathBuf {
    let one = made(ffmpeg, &dir.join("first.ts"), first, &[]);
    // (ffmpeg starts the pictures of a stream that it gives an offset a frame sooner.)
    let offset = format!("{PART}.04");
    let mut more = vec!["-output_ts_offset", &offset];
    if then.is_some() {
        more.extend(["-tables_version", "1", "-streamid", "1:0x102"]);
    }
    let other = made(ffmpeg, &dir.join("then.ts"), then.unwrap_or(first), &more);
    let path = dir.join(name);
    std::fs::write(&path, [one, other].concat()).unwrap();
    path
}

fn run(session: &mut Session, command: &str, params: Value) -> Value {
    session
        .execute(command, &params)
        .unwrap_or_else(|error| panic!("{command}: {error}"))
}

/// A session of a new PAL DVD project.
fn pal_dvd() -> Session {
    let mut session = Session::new();
    let _ = run(
        &mut session,
        "file.new",
        json!({"kind": "dvd", "standard": "pal"}),
    );
    session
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

/// The sound streams the audio tracks of `timeline` play.
fn streams(session: &Session, timeline: TimelineId) -> Vec<u32> {
    let found = session.project.timeline(timeline).unwrap();
    found.audio.iter().map(|track| track.stream).collect()
}

/// Whether the video `asset` says its sound that moved is heard as one.
fn joins(session: &Session, asset: AssetId) -> bool {
    session.project.assets[&asset].joins_moved_sound
}

/// The first sound stream of `path` as the media reader hears it now, the left side (48 kHz).
fn heard(path: &Path) -> Vec<f32> {
    let reader = disccraft_transcode::AudioReader::open_stream(path, 0).unwrap();
    let frames = usize::try_from(2 * PART * 48_000).unwrap();
    let stereo = reader.read_stereo(0, frames, 48_000).unwrap();
    stereo.iter().step_by(2).copied().collect()
}

/// Whether `samples` have the tone `pitch` alone in the half second from `seconds` on (`None`: they are silent there).
fn has_tone(samples: &[f32], seconds: f64, pitch: Option<u32>) -> bool {
    const LENGTH: usize = 24_000;
    let level = |frequency: u32| {
        let from = (seconds * 48_000.0) as usize;
        let step = std::f64::consts::TAU * f64::from(frequency) / 48_000.0;
        let (mut re, mut im) = (0.0, 0.0);
        for at in 0..LENGTH {
            let sample = f64::from(samples.get(from + at).copied().unwrap_or(0.0));
            re += sample * (step * at as f64).cos();
            im += sample * (step * at as f64).sin();
        }
        2.0 * re.hypot(im) / LENGTH as f64
    };
    [400, 700]
        .iter()
        .all(|tone| (level(*tone) > 0.02) == (Some(*tone) == pitch))
}

#[test]
fn a_recording_whose_sound_moved_has_one_track_heard_all_along() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("moved-sound-engine").unwrap();
    let path = recording(&ffmpeg, &dir, "moved.ts", 400, Some(700));
    let mut session = pal_dvd();
    let (timeline, asset) = imported(&mut session, &path);
    assert!(joins(&session, asset));
    assert_eq!(streams(&session, timeline), [0]);
    let probe = run(&mut session, "asset.probe", json!({"asset": asset.0}));
    assert_eq!(probe["audioStreams"], 2);
    assert_eq!(probe["joinedStreams"], json!([[0, 1]]));
    let sound = heard(&path);
    assert!(has_tone(&sound, 0.5, Some(400)) && has_tone(&sound, 2.5, Some(700)));
    // A copy of the timeline is the same; a timeline of the video made on an empty one too.
    let copy = run(
        &mut session,
        "project.duplicate",
        json!({"kind": "timeline", "id": timeline.0}),
    );
    assert_eq!(
        streams(&session, TimelineId(copy["id"].as_u64().unwrap())),
        [0]
    );
    // Saved elsewhere, the project needs schema 3 and is read back so; once nothing says so, the file is heard as it was.
    let file = dir.join("moved.dcproj");
    let _ = run(
        &mut session,
        "file.saveAs",
        json!({"path": file.to_string_lossy()}),
    );
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved["version"], 3);
    assert_eq!(
        saved["project"]["assets"][asset.0.to_string()]["joinsMovedSound"],
        true
    );
    drop(session);
    assert!(has_tone(&heard(&path), 2.5, None));
    let opened = Session::open(&file).unwrap();
    assert!(joins(&opened, asset));
    assert!(has_tone(&heard(&path), 2.5, Some(700)));
    drop(opened);

    // A project from before: its video says nothing, and its timeline has a track of each stream. Opened and edited, it
    // stays so.
    let mut project = disccraft_project::Project::default();
    project.settings.standard = disccraft_project::VideoStandard::Pal;
    let old = project.add_asset(&path).unwrap();
    let timeline = project.add_timeline(old, None).unwrap();
    let both = [0, 1].map(|stream| AudioTrack {
        stream,
        ..AudioTrack::of(old)
    });
    project.timeline_mut(timeline).unwrap().audio = both.to_vec();
    let mut session = Session::of(project, None);
    let _ = run(&mut session, "asset.list", json!({}));
    assert!(!joins(&session, old));
    assert_eq!(streams(&session, timeline), [0, 1]);
    let probe = run(&mut session, "asset.probe", json!({"asset": old.0}));
    assert!(probe.get("joinedStreams").is_none(), "{probe}");
    assert!(has_tone(&heard(&path), 2.5, None));
}

#[test]
fn the_mark_follows_the_file_in_the_assets_place() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("moved-sound-replaced").unwrap();
    let moved = recording(&ffmpeg, &dir, "moved.ts", 400, Some(700));
    let other = recording(&ffmpeg, &dir, "other.ts", 400, Some(700));
    let plain = recording(&ffmpeg, &dir, "plain.ts", 400, None);
    let mut session = pal_dvd();
    let (timeline, asset) = imported(&mut session, &moved);
    let put = |session: &mut Session, path: &Path| {
        let _ = run(
            session,
            "asset.setPath",
            json!({"asset": asset.0, "path": path.to_string_lossy()}),
        );
        joins(session, asset)
    };
    // Another file in its place: one whose sound did not move says nothing, one whose sound moved says so again.
    assert!(!put(&mut session, &plain));
    assert!(put(&mut session, &other));
    // Not while a timeline plays the stream its sound moved to.
    let _ = run(
        &mut session,
        "timeline.addAudioTrack",
        json!({"timeline": timeline.0, "asset": asset.0, "stream": 1}),
    );
    assert_eq!(streams(&session, timeline), [0, 1]);
    assert!(!put(&mut session, &moved));
    let _ = run(
        &mut session,
        "timeline.removeAudioTrack",
        json!({"timeline": timeline.0, "track": 1}),
    );
    assert!(put(&mut session, &moved));

    // The file changes where it is: the mark stays, and the sound is heard as the file has it now. (Its files closed first,
    // as the window closes them for another project.)
    session.close_media_for(&disccraft_project::Project::default());
    std::fs::write(&moved, std::fs::read(&plain).unwrap()).unwrap();
    let _ = run(&mut session, "asset.list", json!({}));
    assert!(joins(&session, asset));
    let probe = run(&mut session, "asset.probe", json!({"asset": asset.0}));
    assert!(probe.get("joinedStreams").is_none(), "{probe}");
    let sound = heard(&moved);
    assert!(has_tone(&sound, 0.5, Some(400)) && has_tone(&sound, 2.5, Some(400)));
}

/// M6.1480: a file is heard one way for all the videos that show it, so a video of a file that the project shows already says
/// what that one says. The recording of a project from before (a track of each stream) imported again has a track of each
/// too, and they stay as they were when the video from before goes (the first track was then heard all along, and the second
/// one beside it was its later part again). Put in the place of a file whose timeline plays the second stream, a recording
/// that is heard as one stays so (its one track fell silent where the sound moved).
#[test]
fn a_file_shown_twice_is_heard_one_way() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("moved-sound-twice").unwrap();
    let path = recording(&ffmpeg, &dir, "moved.ts", 400, Some(700));
    let mut project = disccraft_project::Project::default();
    project.settings.standard = disccraft_project::VideoStandard::Pal;
    let old = project.add_asset(&path).unwrap();
    let before = project.add_timeline(old, None).unwrap();
    let both = [0, 1].map(|stream| AudioTrack {
        stream,
        ..AudioTrack::of(old)
    });
    project.timeline_mut(before).unwrap().audio = both.to_vec();
    let mut session = Session::of(project, None);
    let (timeline, asset) = imported(&mut session, &path);
    assert_ne!(asset, old);
    assert_eq!(streams(&session, timeline), [0, 1]);
    assert!(has_tone(&heard(&path), 2.5, None));
    let _ = run(
        &mut session,
        "project.remove",
        json!({"kind": "timeline", "id": before.0}),
    );
    let _ = run(
        &mut session,
        "project.remove",
        json!({"kind": "asset", "id": old.0}),
    );
    assert!(!session.project.assets.contains_key(&old));
    assert_eq!(streams(&session, timeline), [0, 1]);
    // (The media reader is told how the files are heard before each command.)
    let _ = run(&mut session, "asset.list", json!({}));
    assert!(has_tone(&heard(&path), 2.5, None), "as it was");
    drop(session);

    let other = recording(&ffmpeg, &dir, "other.ts", 400, Some(700));
    let mut session = pal_dvd();
    let (one, _) = imported(&mut session, &path);
    assert_eq!(streams(&session, one), [0]);
    let (timeline, second) = imported(&mut session, &other);
    let _ = run(
        &mut session,
        "timeline.addAudioTrack",
        json!({"timeline": timeline.0, "asset": second.0, "stream": 1}),
    );
    let _ = run(
        &mut session,
        "asset.setPath",
        json!({"asset": second.0, "path": path.to_string_lossy()}),
    );
    assert_eq!(streams(&session, one), [0]);
    let _ = run(&mut session, "asset.list", json!({}));
    assert!(has_tone(&heard(&path), 2.5, Some(700)), "as it was");
}

#[test]
fn the_window_waits_for_whether_the_sound_moved() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("moved-sound-window").unwrap();
    let path = recording(&ffmpeg, &dir, "Moved later.ts", 400, Some(700));
    // (Until the test lets it go; this long at the most, against a hang.)
    disccraft_transcode::slow_opens_for_tests("Moved later", LONGEST_WAIT);
    let mut session = pal_dvd();
    let import = json!({"paths": [path.to_string_lossy()]});
    {
        let _pass = NoWait::begin(true);
        let _edit = PutOff::begin(true);
        let said = session.execute("timeline.import", &import);
        assert_eq!(said, Err(STILL_READING.to_owned()));
        assert!(session.project.assets.is_empty());
        let named = unread();
        assert!(
            named.iter().any(|one| one.ends_with("Moved later.ts")),
            "{named:?}"
        );
    }
    disccraft_transcode::slow_opens_for_tests("Moved later", Duration::ZERO);
    // Made again once the file is open, as the window makes an edit it put off (which may wait for it again, opened to hear
    // its sound as one).
    let waited = std::time::Instant::now();
    let made = loop {
        while disccraft_build::warming(&path) || disccraft_build::reading_groups(&path) {
            assert!(waited.elapsed() < LONGEST_WAIT, "the file is opened");
            std::thread::sleep(Duration::from_millis(20));
        }
        let _pass = NoWait::begin(true);
        let _edit = PutOff::begin(true);
        match session.execute("timeline.import", &import) {
            Err(said) if said == STILL_READING => {
                assert!(waited.elapsed() < LONGEST_WAIT, "made at last");
            }
            said => break said.unwrap(),
        }
    };
    let timeline = TimelineId(made["timelines"][0].as_u64().unwrap());
    let asset = AssetId(made["assets"][0].as_u64().unwrap());
    assert!(joins(&session, asset));
    assert_eq!(streams(&session, timeline), [0]);
}

/// M6.1477: more recordings than indexes were kept of (8) come in at one time in the window too: the import, made again
/// each time their files are read, was put off for good, as some index it asked for was always gone.
#[test]
fn the_window_takes_many_recordings_whose_sound_moved() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("moved-sound-many").unwrap();
    let first = recording(&ffmpeg, &dir, "Many 0.ts", 400, Some(700));
    let mut paths = vec![first.clone()];
    for number in 1..12 {
        let path = dir.join(format!("Many {number}.ts"));
        let _ = std::fs::copy(&first, &path).unwrap();
        paths.push(path);
    }
    let mut session = pal_dvd();
    let given: Vec<_> = paths.iter().map(|path| path.to_string_lossy()).collect();
    let import = json!({ "paths": given });
    let waited = std::time::Instant::now();
    let mut tries = 0;
    let made = loop {
        while paths
            .iter()
            .any(|path| disccraft_build::warming(path) || disccraft_build::reading_groups(path))
        {
            assert!(waited.elapsed() < LONGEST_WAIT, "the files are opened");
            std::thread::sleep(Duration::from_millis(5));
        }
        tries += 1;
        assert!(tries < 200, "the import is never made");
        let _pass = NoWait::begin(true);
        let _edit = PutOff::begin(true);
        match session.execute("timeline.import", &import) {
            Err(said) if said == STILL_READING => {}
            said => break said.unwrap(),
        }
    };
    for (timeline, asset) in made["timelines"]
        .as_array()
        .unwrap()
        .iter()
        .zip(made["assets"].as_array().unwrap())
    {
        assert!(joins(&session, AssetId(asset.as_u64().unwrap())));
        let timeline = TimelineId(timeline.as_u64().unwrap());
        assert_eq!(streams(&session, timeline), [0]);
    }
}

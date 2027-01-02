//! M6.1779: the window's thread reads no recording through with the media cache of an earlier version: one whose index
//! craft-media's index store kept, and of which the cache remembers neither the kinds of its pictures nor the forms of its
//! Dolby Digital (the versions before M6.1772 saw nothing of them in a run with the cache). A transport stream of MPEG-2 with
//! Dolby Digital of stereo, then 5.1, then stereo is put on another video's audio track alone (what its sound is, asked
//! first), then made into a timeline of its own, and the project is checked and its usage worked out, as on screen. What the
//! window's thread reads of each file in each pass and each gesture is counted ([`disccraft_transcode::reads_here_for_tests`]):
//! none reads the recording through. It is read through once, on a thread of its own, and what that tells is remembered:
//! the file's sound is converted, as without the cache. The cache is the process's: each run is this test program again, in
//! a process of its own. ffmpeg makes the sources (skipped without it).
//!
//! M6.1788: the recording is put on the audio track while it is still to be opened on a thread of its own (as it is opened
//! later than that on a busy machine): the edit is put off until it is open, and made then. The window's thread opened it
//! for the edit itself, and took its Dolby Digital out, one unit after the other (248 MB of the 42 MB file), when no other
//! thread had begun to open it; it failed so in a run of all the tests (and waited for the thread that opened it, else).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::ui_test::Window;
use disccraft_project::AssetId;
use disccraft_test_support::{LONGEST_WAIT, TempDir, ffmpeg};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Where the files of a run of its own are, and which run it is ([`Step`]).
const DIR: &str = "DISCCRAFT_EARLIER_CACHE_DIR";
const STEP: &str = "DISCCRAFT_EARLIER_CACHE_STEP";

/// The name of the recording.
const RECORDING: &str = "m1779-earlier-cache.ts";

/// From how many bytes the window's thread reading more than half of a file in one pass (or one gesture) is reading it
/// through (as `crate::window_reads_tests`), and how much of a file's head it may read to look at it.
const THROUGH_FROM: u64 = 1 << 20;
const HEAD_MOST: u64 = 17 << 20;

/// The runs of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// The version of now, which reads the recording for its index (kept in the cache's index store) and remembers it.
    Fill,
    /// The window, with the cache as an earlier version left it.
    Window,
}

impl Step {
    fn name(self) -> &'static str {
        match self {
            Self::Fill => "fill",
            Self::Window => "window",
        }
    }
}

fn run(ffmpeg: &Path, args: &[&str]) -> bool {
    Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y"])
        .args(args)
        .status()
        .is_ok_and(|status| status.success())
}

/// A minute of MPEG-2 at 720×576 and 25 a second (some 40 MB, more than twice the head of a file the window looks at) with
/// Dolby Digital of stereo, then 5.1, then stereo, in the transport stream `out`; and four seconds of video for a DVD, in
/// the program stream `pictures`.
fn sources(ffmpeg: &Path, dir: &Path, out: &Path, pictures: &Path) -> bool {
    let mut bytes = Vec::new();
    for channels in ["2", "6", "2"] {
        let part = dir.join("part.ac3");
        let made = run(
            ffmpeg,
            &[
                "-f",
                "lavfi",
                "-i",
                "sine=f=500:r=48000:d=20",
                "-ac",
                channels,
                "-b:a",
                "384k",
                "-c:a",
                "ac3",
                "-f",
                "ac3",
                part.to_str().unwrap(),
            ],
        );
        if !made {
            return false;
        }
        bytes.extend(std::fs::read(&part).unwrap());
    }
    let sound = dir.join("sound.ac3");
    std::fs::write(&sound, bytes).unwrap();
    let video = |seconds: &str| format!("testsrc2=s=720x576:r=25:d={seconds}");
    run(
        ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            &video("60"),
            "-i",
            sound.to_str().unwrap(),
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-c:v",
            "mpeg2video",
            "-b:v",
            "5M",
            "-maxrate",
            "8M",
            "-bufsize",
            "1835k",
            "-g",
            "12",
            "-aspect",
            "4:3",
            "-c:a",
            "copy",
            "-f",
            "mpegts",
            out.to_str().unwrap(),
        ],
    ) && run(
        ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            &video("4"),
            "-c:v",
            "mpeg2video",
            "-b:v",
            "5M",
            "-g",
            "12",
            "-aspect",
            "4:3",
            "-f",
            "dvd",
            pictures.to_str().unwrap(),
        ],
    )
}

/// Makes the media cache `cache` say what the versions before M6.1772 remembered of its files: the kinds of their pictures
/// as some of their key pictures said, and neither what the reading of the index saw of them nor where their Dolby Digital
/// changes its form.
fn as_before(cache: &Path) {
    let facts = cache.join("media-facts.tsv");
    let text = std::fs::read_to_string(&facts).unwrap();
    let mut lines = Vec::new();
    for line in text.lines() {
        if line.contains("kinds seen\t") || line.contains("ac3 runs 1\t") {
            continue;
        }
        match line.find("other pictures ") {
            Some(at) => {
                let (key, _) = line.rsplit_once('\t').unwrap();
                let (_, file) = key[at..].split_once('\t').unwrap();
                lines.push(format!("{}other pictures 2\t{file}\t", &key[..at]));
            }
            None => lines.push(line.to_owned()),
        }
    }
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(&facts, text).unwrap();
}

/// The kinds of the facts among `kinds` that the media cache `cache` remembers of the recording.
fn facts_of(cache: &Path, kinds: &[&str]) -> Vec<String> {
    let text = std::fs::read_to_string(cache.join("media-facts.tsv")).unwrap_or_default();
    let remembered = |kind: &str| {
        text.lines()
            .any(|line| line.starts_with(&format!("{kind}\t")) && line.contains(RECORDING))
    };
    kinds
        .iter()
        .filter(|kind| remembered(kind))
        .map(|kind| (*kind).to_owned())
        .collect()
}

/// [`steps_here`] in this program run again for this test alone, with the files in `dir`, as `step`.
fn in_another_program(dir: &Path, step: Step) {
    let name = module_path!()
        .split_once("::")
        .map_or_else(String::new, |(_, path)| path.to_owned());
    let test = format!("{name}::the_window_reads_no_recording_through_with_an_earlier_cache");
    let ran = Command::new(std::env::current_exe().unwrap())
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(DIR, dir)
        .env(STEP, step.name())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(
        ran.status.success() && said.contains("test result: ok. 1 passed"),
        "{:?}: {}: {said}{}",
        step,
        ran.status,
        String::from_utf8_lossy(&ran.stderr)
    );
    for line in said.lines() {
        if let Some(at) = line.find("the window's thread read") {
            println!("{}", &line[at..]);
        }
    }
}

fn import(window: &mut Window, path: &Path) -> AssetId {
    AssetId(
        window.run("asset.import", json!({ "path": path }))["asset"]
            .as_u64()
            .unwrap(),
    )
}

/// Whether the window still reads or works something out.
fn busy(window: &Window) -> bool {
    let app = &window.app;
    app.refresh_job.is_some()
        || !app.put_off.is_empty()
        || !app.pending_reads.is_empty()
        || app.usage_dirty
        || app.check_dirty
        || app.transcode_dirty
        || disccraft_build::any_still_looked_at()
        || disccraft_transcode::looking_at_any_ac3_runs()
        || disccraft_transcode::looking_at_any_kinds()
}

/// The window, with what its thread read through in a pass or a gesture.
struct Watched {
    window: Window,
    through: Vec<(String, PathBuf, u64)>,
    /// All it read of the recording.
    read: u64,
}

impl Watched {
    /// `gesture`, as the window's pass makes it (what is worked out of the media files not waited for).
    fn gesture(&mut self, name: &str, gesture: impl FnOnce(&mut Window)) {
        let _ = disccraft_transcode::traced_reads_for_tests();
        {
            let _media = disccraft_build::NoWait::begin(true);
            let _photos = disccraft_photo::NoWait::begin(true);
            gesture(&mut self.window);
        }
        // (The recording's: the other video, smaller than the head of a file the window looks at, is read whole on its
        // import, as `crate::window_reads_tests` leaves for later.)
        let reads = disccraft_transcode::traced_reads_for_tests().into_iter();
        for read in reads.filter(|read| read.path.ends_with(RECORDING)) {
            self.read += read.bytes;
            let size = std::fs::metadata(&read.path).map_or(0, |file| file.len());
            let head = size > HEAD_MOST && read.bytes <= HEAD_MOST;
            if read.bytes > THROUGH_FROM && read.bytes > size / 2 && !head {
                self.through.push((name.to_owned(), read.path, read.bytes));
            }
        }
    }

    /// Passes until nothing is read or worked out ([`busy`]), at least three.
    fn passes(&mut self, name: &str) {
        let started = Instant::now();
        let mut passes = 0;
        while passes < 3 || busy(&self.window) {
            assert!(started.elapsed() < LONGEST_WAIT, "{name}: still busy");
            self.gesture(name, |window| {
                let _ = window.pass(Vec::new());
            });
            passes += 1;
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The project checked and its usage worked out, as the window asks them.
    fn checked(&mut self, name: &str) {
        self.gesture(name, |window| {
            let _ = window.app.refresh_usage();
            let ctx = window.ctx.clone();
            window.app.check_project(&ctx);
        });
        self.passes(name);
    }
}

/// The steps of a run of its own, in this program ([`in_another_program`]).
fn steps_here(dir: &Path, step: &str) {
    let cache = dir.join("cache");
    disccraft_engine::enable_media_cache(&cache);
    let recording = dir.join(RECORDING);
    if step == Step::Fill.name() {
        let _ = disccraft_transcode::other_kinds(&recording);
        let _ = disccraft_transcode::ac3_runs(&recording, 1);
        return;
    }
    disccraft_transcode::count_reads_for_tests();
    disccraft_transcode::trace_reads_for_tests(true);
    let mut window = Window::new();
    for _ in 0..3 {
        let _ = window.pass(Vec::new());
    }
    window.app.wait_reads = false;
    window.app.wait_refresh = false;
    window.app.build_path = dir.join("disc").display().to_string();
    let mut watched = Watched {
        window,
        through: Vec::new(),
        read: 0,
    };
    let mut sound = None;
    let mut audio_track = None;
    let mut put_off = false;
    // M6.1788: not opened meanwhile by the thread that is to open it.
    disccraft_transcode::slow_opens_for_tests(RECORDING, LONGEST_WAIT);
    watched.gesture("on an audio track alone", |window| {
        let _ = window.run("disc.setStandard", json!({ "standard": "pal" }));
        let pictures_file = dir.join("pictures.mpg");
        let pictures = import(window, &pictures_file);
        // (M6.1788: the window puts off an edit of a program stream not open yet, until it is: here it is open first.)
        Window::open(&pictures_file);
        let made = window.run("timeline.create", json!({ "asset": pictures.0 }));
        let timeline = made["timeline"].as_u64().unwrap();
        let recording = import(window, &recording);
        // (M6.1788: as the window asks them, which are made later when they are put off.)
        let added = window.app.run_command_for(
            "timeline.addAudioTrack",
            json!({ "timeline": timeline, "asset": recording.0 }),
        );
        put_off = added == Err(disccraft_engine::STILL_READING.to_owned());
        let _ = window.app.run_command_for(
            "nav.setFirstPlay",
            json!({ "target": { "timeline": timeline, "chapter": 0 } }),
        );
        sound = Some(recording);
        audio_track = Some(disccraft_project::TimelineId(timeline));
    });
    disccraft_transcode::slow_opens_for_tests(RECORDING, Duration::ZERO);
    watched.passes("on an audio track alone");
    // (Made once the file was open.)
    let on_track = |window: &Window| {
        let project = &window.app.session.project;
        let timeline = audio_track.and_then(|id| project.timeline(id));
        timeline.map_or(0, |timeline| {
            (timeline.audio.iter())
                .filter(|track| Some(track.asset) == sound)
                .count()
        })
    };
    let tracks = on_track(&watched.window);
    watched.checked("checked with it on an audio track");
    let sound = sound.unwrap();
    watched.gesture("a timeline of its own", |window| {
        let _ = window.run("timeline.create", json!({ "asset": sound.0 }));
    });
    watched.passes("a timeline of its own");
    watched.checked("checked with its timeline");
    let remembered = facts_of(&cache, &["ac3 runs 1", "kinds seen"]);
    let size = std::fs::metadata(&recording).unwrap().len();
    println!(
        "the window's thread read {} of the recording's {size} bytes",
        watched.read
    );
    assert!(size > 2 * HEAD_MOST, "{size}");
    assert_eq!(
        (
            watched.through,
            (put_off, tracks),
            remembered,
            watched.window.app.sound_reasons.contains_key(&sound.0)
        ),
        (
            Vec::new(),
            (true, 1),
            vec!["ac3 runs 1".to_owned(), "kinds seen".to_owned()],
            true
        )
    );
}

/// M6.1779: the window's thread reads no recording through with an earlier version's media cache (above). Skipped without
/// ffmpeg.
#[test]
fn the_window_reads_no_recording_through_with_an_earlier_cache() {
    if let (Some(dir), Ok(step)) = (std::env::var_os(DIR), std::env::var(STEP)) {
        steps_here(Path::new(&dir), &step);
        return;
    }
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("m1779-earlier-cache").unwrap();
    if !sources(
        &ffmpeg,
        &dir,
        &dir.join(RECORDING),
        &dir.join("pictures.mpg"),
    ) {
        eprintln!("ffmpeg cannot make the sources; skipping");
        return;
    }
    in_another_program(&dir, Step::Fill);
    let cache = dir.join("cache");
    assert_eq!(
        facts_of(&cache, &["ac3 runs 1", "kinds seen"]),
        ["ac3 runs 1", "kinds seen"]
    );
    as_before(&cache);
    assert_eq!(
        facts_of(&cache, &["ac3 runs 1", "kinds seen"]),
        Vec::<String>::new()
    );
    in_another_program(&dir, Step::Window);
}

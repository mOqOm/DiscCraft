//! M6.604: every command of the engine, given what a careless or hostile caller could send (AGENTS.md rule 1: numbers
//! from the input are hostile), answers with a result or an error and never panics.
//!
//! A project with something of every kind is made first (timelines with sound, subtitles and chapters, menus with
//! buttons and links, a slideshow, a playlist, a chapter playlist). Then each command (`commands()`) runs with no
//! parameters, with the project's own ids for the keys its description names, and with each of those keys in turn
//! set to a hostile value (huge, negative, fractional, of the wrong type, missing items, odd paths). A panic is
//! noted with the command and its parameters; the run goes on with a new project. A command that takes more than a
//! minute stops the run with its name. Files go to a temporary folder only (the working folder too: a bare name is a
//! file there).
//!
//! Then random mixes of careful and hostile values for all of a command's keys, so that the runs reach past the
//! first checks (seeded: a run repeats). `DISCCRAFT_SWEEP=deep` runs many more of them, `DISCCRAFT_SWEEP_SEED=<n>`
//! other ones (M6.1453); `DISCCRAFT_SWEEP_TRACE=1` prints each command before it runs (to find one that aborts the
//! process).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use disccraft_engine::{Session, commands};
use serde_json::{Map, Value, json};

/// The panics while a command runs (any thread: a command's own threads too).
static CAUGHT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The sweeps change the working folder (a bare name is a file there): one at a time.
static WORKING_FOLDER: Mutex<()> = Mutex::new(());

fn install_panic_note() {
    std::panic::set_hook(Box::new(|info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".to_owned());
        let place = info
            .location()
            .map(|at| format!("{}:{}", at.file(), at.line()))
            .unwrap_or_default();
        if let Ok(mut caught) = CAUGHT.lock() {
            caught.push(format!("{message} (at {place})"));
        }
    }));
}

/// The sweep's files: a video that is not one, a second of sound, a picture, subtitles, and the project's place.
fn write_files(dir: &Path) -> Vec<PathBuf> {
    std::fs::create_dir_all(dir).unwrap();
    let samples = 48_000_u32 * 2;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + samples * 2).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&48_000_u32.to_le_bytes());
    wav.extend_from_slice(&(48_000_u32 * 4).to_le_bytes());
    wav.extend_from_slice(&4_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(samples * 2).to_le_bytes());
    wav.resize(wav.len() + (samples * 2) as usize, 0);
    let sound = dir.join("sound.wav");
    std::fs::write(&sound, wav).unwrap();
    let picture = dir.join("picture.png");
    {
        let file = std::fs::File::create(&picture).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 64, 48);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let pixels: Vec<u8> = (0..64 * 48 * 3).map(|n| (n % 251) as u8).collect();
        writer.write_image_data(&pixels).unwrap();
    }
    let subtitles = dir.join("subtitles.srt");
    std::fs::write(
        &subtitles,
        "1\n00:00:00,500 --> 00:00:02,000\nHello\n\n2\n00:00:02,500 --> 00:00:04,000\nSecond line\n",
    )
    .unwrap();
    let video = dir.join("video.mp4");
    std::fs::write(&video, b"not a video").unwrap();
    vec![video, sound, picture, subtitles]
}

/// The number under `key` in a command's answer (else the first number in it).
fn id_of(value: &Value, key: &str) -> u64 {
    value
        .get(key)
        .and_then(Value::as_u64)
        .or_else(|| {
            value
                .as_object()
                .and_then(|object| object.values().find_map(Value::as_u64))
        })
        .unwrap_or_else(|| panic!("no {key} in {value}"))
}

/// A session with the sweep's project, and the ids of its items by the parameter names that take them.
fn project(dir: &Path) -> (Session, BTreeMap<&'static str, Value>) {
    let files = write_files(dir);
    let mut session = Session::new();
    let mut run = |id: &str, params: Value| -> Value {
        session
            .execute(id, &params)
            .unwrap_or_else(|error| panic!("{id} {params}: {error}"))
    };
    let _ = run("file.saveAs", json!({ "path": dir.join("sweep.dcproj") }));
    let assets: Vec<u64> = files
        .iter()
        .map(|file| id_of(&run("asset.import", json!({ "path": file })), "asset"))
        .collect();
    let (video, sound, picture, subtitles) = (assets[0], assets[1], assets[2], assets[3]);
    let timeline = id_of(
        &run("timeline.create", json!({ "asset": video, "name": "Main" })),
        "timeline",
    );
    let _ = run(
        "timeline.addAudioTrack",
        json!({ "timeline": timeline, "asset": sound, "language": "ja" }),
    );
    let _ = run(
        "timeline.addSubtitleTrack",
        json!({ "timeline": timeline, "asset": subtitles, "language": "ja" }),
    );
    let menu = id_of(&run("menu.create", json!({ "name": "Main Menu" })), "menu");
    let other = id_of(&run("menu.create", json!({ "name": "Chapters" })), "menu");
    let _ = run(
        "menu.addButton",
        json!({ "menu": menu, "label": "Play", "target": { "timeline": timeline, "chapter": 0 } }),
    );
    let _ = run(
        "menu.addButton",
        json!({ "menu": menu, "label": "Chapters", "target": { "menu": other } }),
    );
    let _ = run(
        "menu.addButton",
        json!({ "menu": other, "label": "Back", "target": { "menu": menu } }),
    );
    let slideshow = id_of(
        &run("slideshow.create", json!({ "name": "Photos" })),
        "slideshow",
    );
    let _ = run(
        "slideshow.addSlide",
        json!({ "slideshow": slideshow, "asset": picture }),
    );
    let playlist = id_of(
        &run(
            "playlist.create",
            json!({ "name": "All", "items": [timeline] }),
        ),
        "playlist",
    );
    let chapter_playlist = id_of(
        &run(
            "chapterplaylist.create",
            json!({ "timeline": timeline, "name": "Highlights" }),
        ),
        "chapterPlaylist",
    );
    let _ = run("nav.setFirstPlay", json!({ "target": { "menu": menu } }));
    let mut ids = BTreeMap::new();
    for (key, id) in [
        ("menu", menu),
        ("pageOf", menu),
        ("timeline", timeline),
        ("asset", picture),
        ("video", video),
        ("sound", sound),
        ("slideshow", slideshow),
        ("playlist", playlist),
        ("chapterPlaylist", chapter_playlist),
    ] {
        let _ = ids.insert(key, json!(id));
    }
    for index in [
        "button", "chapter", "track", "index", "entry", "slide", "at", "item", "page", "layer",
        "clip", "cue", "guide", "stream", "from", "to",
    ] {
        let _ = ids.insert(index, json!(0));
    }
    let _ = ids.insert("path", json!(dir.join("picture.png")));
    let _ = ids.insert("target", json!({ "menu": menu }));
    (session, ids)
}

/// The keys a command's parameter description names (`"menu": id, "path"?: string`).
fn keys(params: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = params;
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else {
            break;
        };
        let name = &after[..end];
        let tail = after[end + 1..].trim_start();
        let tail = tail.strip_prefix('?').unwrap_or(tail).trim_start();
        if tail.starts_with(':')
            && !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric())
            && !out.iter().any(|known| known == name)
        {
            out.push(name.to_owned());
        }
        rest = &after[end + 1..];
    }
    out
}

/// What a hostile caller sends for a parameter (`dir`: the sweep's folder, for paths).
fn hostile(dir: &Path) -> Vec<Value> {
    vec![
        Value::Null,
        json!(true),
        json!(-1),
        json!(1),
        json!(2),
        json!(7),
        json!(255),
        json!(65_535),
        json!(4_294_967_295_u64),
        json!(u64::MAX),
        json!(i64::MIN),
        json!(1.5),
        json!(-0.000_1),
        json!(1e308),
        json!(-1e308),
        json!(""),
        json!("x"),
        json!("-1"),
        json!("NaN"),
        json!("99:99:99;99"),
        json!("x".repeat(20_000)),
        json!("日本語\u{0}\u{202e}"),
        json!([]),
        json!([0]),
        json!([-1, u64::MAX]),
        json!(vec![0; 2_000]),
        json!({}),
        json!({ "menu": u64::MAX, "timeline": -1, "chapter": 1e308 }),
        json!(dir.join("missing").join("nothing.psd")),
        json!(dir),
        json!(dir.join("sweep.dcproj")),
    ]
}

/// Values a careful caller sends (for the random mixes that reach past the first checks).
fn plausible(ids: &BTreeMap<&'static str, Value>) -> Vec<Value> {
    let mut out: Vec<Value> = ids.values().cloned().collect();
    out.extend([
        json!(0),
        json!(1),
        json!(3),
        json!(10),
        json!(100),
        json!(0.5),
        json!("x"),
        json!("ja"),
        json!("en"),
        json!(true),
        json!(false),
        json!("00:00:01;00"),
        json!("#ff8000"),
        json!([0]),
        json!([0, 1]),
        json!({ "x": 0, "y": 0, "w": 100, "h": 50 }),
        json!({ "timeline": ids.get("timeline"), "chapter": 0 }),
        json!("stop"),
    ]);
    out
}

/// A small random number source (xorshift), seeded so a run can be repeated.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// The commands running now, one for each test's thread, and since when (M6.1482: one watchdog for every run,
/// [`watch`]).
static RUNNING: Mutex<Vec<(std::thread::ThreadId, Instant, String)>> = Mutex::new(Vec::new());

/// Starts the one watchdog of the runs (once): a command that runs for longer than
/// [`disccraft_test_support::LONGEST_WAIT`] stops the process with its name. (M6.1482: each run started a watchdog
/// thread of its own and waited for it to end; on a busy machine each of them waited for a processor, and the sweeps
/// took ten times as long: the run-twice one 184 s, where its runs take 11 to 20.)
fn watch() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let _ = std::thread::spawn(|| {
            loop {
                std::thread::sleep(Duration::from_millis(200));
                let late = RUNNING.lock().ok().and_then(|running| {
                    let late = running.iter().find(|(_, started, _)| {
                        started.elapsed() >= disccraft_test_support::LONGEST_WAIT
                    });
                    late.map(|(_, _, name)| name.clone())
                });
                if let Some(name) = late {
                    eprintln!(
                        "command sweep: {name} has run for {} s",
                        disccraft_test_support::LONGEST_WAIT.as_secs()
                    );
                    std::process::exit(101);
                }
            }
        });
    });
}

/// Runs `id` with `params`, at most [`disccraft_test_support::LONGEST_WAIT`] (M6.1369: it was a minute, which a busy
/// machine can take; [`watch`]): the panics it made, or that it did not end.
fn run_one(session: &mut Session, id: &str, params: &Value) -> Result<(), String> {
    if std::env::var_os("DISCCRAFT_SWEEP_TRACE").is_some() {
        eprintln!("{id} {}", truncated(params));
    }
    if let Ok(mut caught) = CAUGHT.lock() {
        caught.clear();
    }
    watch();
    let thread = std::thread::current().id();
    if let Ok(mut running) = RUNNING.lock() {
        running.push((
            thread,
            Instant::now(),
            format!("{id} {}", truncated(params)),
        ));
    }
    let result = catch_unwind(AssertUnwindSafe(|| session.execute(id, params)));
    if let Ok(mut running) = RUNNING.lock() {
        running.retain(|(on, _, _)| *on != thread);
    }
    let caught = CAUGHT
        .lock()
        .map(|caught| caught.clone())
        .unwrap_or_default();
    match result {
        Err(_) => Err(caught.join(" / ")),
        Ok(_) if !caught.is_empty() => Err(format!("caught: {}", caught.join(" / "))),
        Ok(_) => Ok(()),
    }
}

fn truncated(value: &Value) -> String {
    let text = value.to_string();
    if text.len() > 160 {
        format!("{}…", text.chars().take(160).collect::<String>())
    } else {
        text
    }
}

#[test]
fn every_command_takes_hostile_parameters_without_a_panic() {
    let _one = WORKING_FOLDER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    install_panic_note();
    let dir = std::env::temp_dir().join(format!("disccraft-command-sweep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // A command given a bare name ("NaN", "-1") writes it in the working folder: the sweep's folder, not the repository.
    std::env::set_current_dir(&dir).unwrap();
    let started = Instant::now();
    let values = hostile(&dir);
    let deep = std::env::var("DISCCRAFT_SWEEP").is_ok_and(|value| value == "deep");
    let seed: u64 = std::env::var("DISCCRAFT_SWEEP_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(0);
    let mut problems: BTreeMap<String, String> = BTreeMap::new();
    let mut runs = 0_usize;
    for spec in commands() {
        let (mut session, ids) = project(&dir);
        let names = keys(spec.params);
        // The project's own ids for the keys that take them.
        let mut base = Map::new();
        for name in &names {
            if let Some(value) = ids.get(name.as_str()) {
                let _ = base.insert(name.clone(), value.clone());
            }
        }
        let mut tries = vec![
            json!({}),
            Value::Object(base.clone()),
            Value::Null,
            json!([1, 2]),
        ];
        for name in &names {
            for value in &values {
                let mut params = base.clone();
                let _ = params.insert(name.clone(), value.clone());
                tries.push(Value::Object(params));
            }
        }
        // Random mixes of careful and hostile values for all the keys (`DISCCRAFT_SWEEP=deep`: many more).
        let careful = plausible(&ids);
        let mixes = if deep { 3_000 } else { 120 };
        // M6.1453: `DISCCRAFT_SWEEP_SEED=<n>` (else 0) gives other mixes (never a state of 0, where xorshift stays).
        let mut dice = Dice(
            (0x9e37_79b9_7f4a_7c15
                ^ spec.id.len() as u64
                ^ (runs as u64) << 20
                ^ seed.wrapping_mul(0x2545_f491_4f6c_dd1d))
            .max(1),
        );
        for _ in 0..mixes {
            let mut params = Map::new();
            for name in &names {
                match dice.below(10) {
                    0 => continue,
                    1..=2 => {
                        let _ =
                            params.insert(name.clone(), values[dice.below(values.len())].clone());
                    }
                    _ => {
                        let _ =
                            params.insert(name.clone(), careful[dice.below(careful.len())].clone());
                    }
                }
            }
            tries.push(Value::Object(params));
        }
        for (n, params) in tries.into_iter().enumerate() {
            // What earlier runs removed comes back now and then.
            if n % 60 == 59 {
                session = project(&dir).0;
            }
            runs += 1;
            if let Err(panic) = run_one(&mut session, spec.id, &params) {
                let _ = problems
                    .entry(format!("{}: {panic}", spec.id))
                    .or_insert_with(|| truncated(&params));
                // The project may be half changed: go on with a new one.
                session = project(&dir).0;
            }
        }
    }
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let mut text = format!(
        "command sweep: {} commands, {runs} runs in {:.0} s\n",
        commands().len(),
        started.elapsed().as_secs_f64()
    );
    for (what, params) in &problems {
        text.push_str(&format!("- {what}\n    {params}\n"));
    }
    println!("{text}");
    assert!(problems.is_empty(), "{text}");
}

/// Where `was` and `now` first differ (a JSON pointer and the two values), for a sweep's note.
fn difference(was: &disccraft_project::Project, now: &disccraft_project::Project) -> String {
    fn first(was: &Value, now: &Value, at: &str) -> Option<String> {
        match (was, now) {
            (Value::Object(a), Value::Object(b)) => a
                .keys()
                .chain(b.keys().filter(|key| !a.contains_key(*key)))
                .find_map(|key| {
                    let none = Value::Null;
                    first(
                        a.get(key).unwrap_or(&none),
                        b.get(key).unwrap_or(&none),
                        &format!("{at}/{key}"),
                    )
                }),
            (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a
                .iter()
                .zip(b)
                .enumerate()
                .find_map(|(n, (a, b))| first(a, b, &format!("{at}/{n}"))),
            _ if was == now => None,
            _ => Some(format!("{at}: {} → {}", truncated(was), truncated(now))),
        }
    }
    let was = serde_json::to_value(was).unwrap_or(Value::Null);
    let now = serde_json::to_value(now).unwrap_or(Value::Null);
    first(&was, &now, "").unwrap_or_else(|| "(the same in JSON)".to_owned())
}

/// M6.1473: what one command run twice with the same parameters (a double click on a control, the same value typed
/// again) did to the undo steps, as `problems` notes it (`params`: the command's parameters, for the note): whether
/// the first run and the second changed the project.
fn check_twice(
    session: &mut Session,
    id: &str,
    params: &Value,
    problems: &mut BTreeMap<String, String>,
) -> Result<(bool, bool), String> {
    let mut note = |what: String| {
        let _ = problems
            .entry(format!("{id}: {what}"))
            .or_insert_with(|| truncated(params));
    };
    let document = session.document();
    let s0 = session.project.clone();
    let d0 = session.undo_depth();
    run_one(session, id, params)?;
    let s1 = session.project.clone();
    let d1 = session.undo_depth();
    run_one(session, id, params)?;
    let s2 = session.project.clone();
    let d2 = session.undo_depth();
    let changed = (s1 != s0, s2 != s1);
    // Another project (New, Open), or an undo: nothing of this to check.
    if session.document() != document || d1 < d0 || d2 < d1 {
        return Ok(changed);
    }
    // A step for each run that changed the project, none for one that did not.
    for (run, (was, now), steps) in [(1, (&s0, &s1), d1 - d0), (2, (&s1, &s2), d2 - d1)] {
        let differs = was != now;
        if steps != usize::from(differs) {
            note(format!(
                "run {run} made {steps} steps, changing the project {differs} ({})",
                difference(was, now)
            ));
            return Ok(changed);
        }
    }
    // Undone a run at a time, back to after the first and to before both; redone, after both.
    for (undos, wanted, what) in [
        (d2 - d1, &s1, "after the first run"),
        (d1 - d0, &s0, "before"),
    ] {
        for _ in 0..undos {
            let was = session.project.clone();
            if let Err(error) = session.undo() {
                note(format!("an undo failed: {error}"));
                return Ok(changed);
            }
            if session.project == was {
                note("an undo changed nothing (an empty step)".to_owned());
            }
        }
        if session.project != *wanted {
            note(format!(
                "undone, not as {what}: {}",
                difference(wanted, &session.project)
            ));
            return Ok(changed);
        }
    }
    for _ in d0..d2 {
        if let Err(error) = session.redo() {
            note(format!("a redo failed: {error}"));
            return Ok(changed);
        }
    }
    if session.project != s2 {
        note(format!(
            "redone, not as after both: {}",
            difference(&s2, &session.project)
        ));
        return Ok(changed);
    }
    // In one undo group (the window's pass: a double click), the two runs are one step at most: one undo takes them back.
    for _ in d0..d2 {
        let _ = session.undo();
    }
    session.begin_undo_group();
    let twice = run_one(session, id, params).and_then(|()| run_one(session, id, params));
    session.end_undo_group();
    twice?;
    let grouped = session.project.clone();
    let steps = session.undo_depth().saturating_sub(d0);
    if session.document() != document || session.undo_depth() < d0 {
        return Ok(changed);
    }
    if steps != usize::from(grouped != s0) {
        note(format!(
            "in one group, {steps} steps, changing the project {}",
            grouped != s0
        ));
        return Ok(changed);
    }
    if steps == 1 {
        let _ = session.undo();
        if session.project != s0 {
            note(format!(
                "in one group, undone, not as before: {}",
                difference(&s0, &session.project)
            ));
            return Ok(changed);
        }
        let _ = session.redo();
        if session.project != grouped {
            note(format!(
                "in one group, redone, not as after: {}",
                difference(&grouped, &session.project)
            ));
        }
    }
    Ok(changed)
}

/// M6.1473: every command that edits the project (`journal`), run twice with the same parameters, makes a step for
/// each run that changed it and none for one that did not, its first undo brings back the project after the first run,
/// the second the one before both, and redo the one after both; in one undo group (the window's pass) the two runs are
/// one step, undone at once. The parameters: the project's own ids, each key given each careful value in turn, then
/// random mixes of careful values (`DISCCRAFT_SWEEP=deep`: many more; `DISCCRAFT_SWEEP_SEED=<n>`: other ones).
#[test]
fn a_command_run_twice_is_undone_a_run_at_a_time() {
    let _one = WORKING_FOLDER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    install_panic_note();
    let dir = std::env::temp_dir().join(format!("disccraft-command-twice-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_current_dir(&dir).unwrap();
    let started = Instant::now();
    let deep = std::env::var("DISCCRAFT_SWEEP").is_ok_and(|value| value == "deep");
    let seed: u64 = std::env::var("DISCCRAFT_SWEEP_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(0);
    let mut problems: BTreeMap<String, String> = BTreeMap::new();
    let (mut runs, mut checked) = (0_usize, 0_usize);
    // The runs whose first run changed the project, and those whose second did too.
    let (mut once, mut again) = (0_usize, 0_usize);
    for spec in commands().iter().filter(|spec| spec.journal) {
        let (mut session, ids) = project(&dir);
        let names = keys(spec.params);
        let mut base = Map::new();
        for name in &names {
            if let Some(value) = ids.get(name.as_str()) {
                let _ = base.insert(name.clone(), value.clone());
            }
        }
        let mut tries = vec![json!({}), Value::Object(base.clone())];
        let careful = plausible(&ids);
        // One key at a time given careful values, the others the project's own (most of these run): a few of them (each
        // key others), all of them deep.
        let stride = if deep {
            1
        } else {
            careful.len().div_ceil(4).max(1)
        };
        for (k, name) in names.iter().enumerate() {
            for value in careful.iter().skip(k % stride).step_by(stride) {
                let mut params = base.clone();
                let _ = params.insert(name.clone(), value.clone());
                tries.push(Value::Object(params));
            }
        }
        let mut dice = Dice(
            (0x5851_f42d_4c95_7f2d
                ^ spec.id.len() as u64
                ^ (runs as u64) << 20
                ^ seed.wrapping_mul(0x2545_f491_4f6c_dd1d))
            .max(1),
        );
        for _ in 0..if deep { 400 } else { 24 } {
            let mut params = base.clone();
            for name in &names {
                match dice.below(4) {
                    0 => {
                        let _ = params.remove(name);
                    }
                    1 => {}
                    _ => {
                        let _ =
                            params.insert(name.clone(), careful[dice.below(careful.len())].clone());
                    }
                }
            }
            tries.push(Value::Object(params));
        }
        for (n, params) in tries.into_iter().enumerate() {
            // Room for the steps (a full history drops its oldest), and now and then what earlier runs removed.
            if n % 20 == 19 || session.undo_depth() + 4 > disccraft_engine::UNDO_LIMIT {
                session = project(&dir).0;
            }
            runs += 1;
            let before = problems.len();
            match check_twice(&mut session, spec.id, &params, &mut problems) {
                // A panic is the other sweep's to note: go on with a new project.
                Err(_) => session = project(&dir).0,
                Ok((first, second)) => {
                    once += usize::from(first);
                    again += usize::from(first && second);
                    checked += usize::from(problems.len() == before);
                }
            }
        }
    }
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let mut text = format!(
        "commands run twice: {runs} runs ({checked} without a problem; {once} changed the project, {again} of them \
         again the second time) in {:.0} s\n",
        started.elapsed().as_secs_f64()
    );
    for (what, params) in &problems {
        text.push_str(&format!("- {what}\n    {params}\n"));
    }
    println!("{text}");
    assert!(problems.is_empty(), "{text}");
}

#[test]
fn the_keys_are_read_from_a_description() {
    assert_eq!(
        keys(r#"{"menu": id, "path"?: "menu.psd", "preset"?: string, "spec"?: MenuSpec}"#),
        ["menu", "path", "preset", "spec"]
    );
    assert_eq!(keys(r#"{"target": Link}"#), ["target"]);
    assert_eq!(keys("{}"), Vec::<String>::new());
}

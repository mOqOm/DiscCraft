//! M6.1772 check: where the pictures of a program or transport stream change their kind ([`disccraft_transcode::other_kinds`])
//! is the same with the media cache as without it. Each run of DiscCraft (the window, the command line, MCP) has the cache,
//! and craft-media's index store, which it turns on, looks at a few places of a file before the index reads all of it in
//! turn: the reading that sees every sequence header and parameter set (M6.1410) took that for a reading out of turn and saw
//! nothing, and a short part of another kind among many key pictures was missed, as before M6.1410. What an earlier version
//! remembered of such a file (nothing of another kind) is looked at again. The cache is the process's: each run is the test
//! program again, in a process of its own. ffmpeg makes the streams; skipped without it.
//!
//! M6.1779: of a recording with Dolby Digital whose index was kept from before, what its sound and its pictures ask is read
//! in one reading of the file; and what is found of a file that changes while it is read is not remembered.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use disccraft_test_support::{TempDir, ffmpeg};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where the run of its own keeps its cache, and which files it asks about.
const CACHE: &str = "DISCCRAFT_TEST_KINDS_CACHE";
const FILES: &str = "DISCCRAFT_TEST_KINDS_FILES";
/// M6.1779: what the run of its own asks of each file ([`Asks`]), and from which of the readings of a file whose findings
/// are remembered on (counted from 1) the file changes at each (none when not set).
const ASKS: &str = "DISCCRAFT_TEST_KINDS_ASKS";
const CHANGE_AT: &str = "DISCCRAFT_TEST_KINDS_CHANGE_AT";
/// The start of each line the run of its own tells an answer on.
const TOLD: &str = "kinds of the file: ";
/// M6.1779: the start of each line it tells the forms of a file's Dolby Digital on, with what it read of the file.
const SOUND_TOLD: &str = "sound of the file: ";

/// Runs ffmpeg; `false` when it fails.
fn run(ffmpeg: &Path, args: &str, files: &[&Path]) -> bool {
    let mut files = files.iter();
    let args = args.split_whitespace().map(|arg| match arg {
        "@" => files.next().unwrap().as_os_str().to_owned(),
        arg => arg.into(),
    });
    Command::new(ffmpeg)
        .args(["-v", "error", "-y"])
        .args(args.collect::<Vec<_>>())
        .status()
        .is_ok_and(|status| status.success())
}

/// `count` white key pictures of `size` in the shape `aspect`, coded as `coding` says, in the transport stream `name`.
fn keys(
    ffmpeg: &Path,
    dir: &TempDir,
    (size, aspect): (&str, &str),
    count: usize,
    coding: &str,
    name: &str,
) -> PathBuf {
    let out = dir.join(name);
    let args = format!(
        "-f lavfi -i color=white:size={size}:rate=25 -frames:v {count} -pix_fmt yuv420p {coding} -aspect {aspect} \
         -f mpegts @"
    );
    assert!(run(ffmpeg, &args, &[&out]), "{name}");
    out
}

/// `parts` one after the other in the file `name`, on one clock.
fn joined(ffmpeg: &Path, dir: &TempDir, parts: &[PathBuf], name: &str) -> PathBuf {
    let list = dir.join("list.txt");
    let lines = parts.iter().map(|part| {
        let name = part.file_name().unwrap().to_string_lossy();
        format!("file '{name}'\n")
    });
    std::fs::write(&list, lines.collect::<String>()).unwrap();
    let out = dir.join(name);
    assert!(
        run(ffmpeg, "-f concat -i @ -c copy @", &[&list, &out]),
        "{name}"
    );
    out
}

/// `parts` as a line, and back.
fn told(parts: &[(f64, f64)]) -> String {
    let parts = parts.iter().map(|(from, to)| format!("{from} {to}"));
    parts.collect::<Vec<_>>().join(",")
}

fn heard(line: &str) -> Vec<(f64, f64)> {
    let part = |part: &str| {
        let (from, to) = part.split_once(' ').unwrap();
        (from.parse().unwrap(), to.parse().unwrap())
    };
    line.split(',')
        .filter(|part| !part.is_empty())
        .map(part)
        .collect()
}

/// What a run of its own (the test program again, in a process of its own) with the media cache `cache` says of `files`.
fn in_a_run(cache: &Path, files: &[PathBuf]) -> Vec<Vec<(f64, f64)>> {
    let text = run_of_its_own(cache, files, Asks::Kinds, None);
    let answers = text.lines().filter_map(|line| line.strip_prefix(TOLD));
    answers.map(heard).collect()
}

/// What a run of its own asks of each file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asks {
    /// The kinds of its pictures.
    Kinds,
    /// M6.1779: the forms of its Dolby Digital, then the kinds of its pictures, and both again, counting what it reads.
    SoundFirst,
    /// M6.1779: the forms of its Dolby Digital alone.
    Sound,
}

impl Asks {
    fn name(self) -> &'static str {
        match self {
            Self::Kinds => "kinds",
            Self::SoundFirst => "sound first",
            Self::Sound => "sound",
        }
    }
}

/// What the run of its own with the media cache `cache` printed, asked `asks` of `files` (which change at each reading of
/// them from the reading `change_at` on, [`CHANGE_AT`]).
fn run_of_its_own(cache: &Path, files: &[PathBuf], asks: Asks, change_at: Option<usize>) -> String {
    let mut command = Command::new(std::env::current_exe().unwrap());
    let _ = command
        .args(["--exact", "a_run_of_its_own", "--nocapture"])
        .env(CACHE, cache)
        .env(FILES, std::env::join_paths(files).unwrap())
        .env(ASKS, asks.name());
    if let Some(at) = change_at {
        let _ = command.env(CHANGE_AT, at.to_string());
    }
    let out = command.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The forms of the Dolby Digital of `file`, as [`disccraft_transcode::ac3_runs`] tells them of its first streams.
fn sound_of(file: &Path) -> String {
    let streams = (0..4).map(|stream| format!("{:?}", disccraft_transcode::ac3_runs(file, stream)));
    streams.collect::<Vec<_>>().join(";")
}

/// How many readings of each file whose findings are remembered began in this run ([`changes`]).
static READINGS: std::sync::Mutex<Vec<(PathBuf, usize)>> = std::sync::Mutex::new(Vec::new());

/// M6.1779: changes the file at `path` at each reading of it from the one [`CHANGE_AT`] says on (as a recording still being
/// written grows while it is read): a transport stream grows by a packet of nothing, another file is a few seconds newer.
fn changes(path: &Path) {
    let at: usize = std::env::var(CHANGE_AT).unwrap().parse().unwrap();
    let reading = {
        let mut readings = READINGS.lock().unwrap();
        let place = readings.iter().position(|(file, _)| file == path);
        let place = place.unwrap_or_else(|| {
            readings.push((path.to_path_buf(), 0));
            readings.len() - 1
        });
        readings[place].1 += 1;
        readings[place].1
    };
    if reading < at {
        return;
    }
    let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    if path.extension().is_some_and(|extension| extension == "ts") {
        let mut nothing = [0xFF_u8; 188];
        nothing[..4].copy_from_slice(&[0x47, 0x1F, 0xFF, 0x10]);
        std::io::Write::write_all(&mut file, &nothing).unwrap();
    } else {
        let modified = file.metadata().unwrap().modified().unwrap();
        file.set_modified(modified + std::time::Duration::from_secs(3))
            .unwrap();
    }
}

/// A run of its own ([`in_a_run`]); nothing in the test program's own run.
#[test]
fn a_run_of_its_own() {
    let (Some(cache), Some(files)) = (std::env::var_os(CACHE), std::env::var_os(FILES)) else {
        return;
    };
    disccraft_transcode::enable_probe_cache(Path::new(&cache));
    if std::env::var_os(CHANGE_AT).is_some() {
        disccraft_transcode::change_files_while_read_for_tests("", Some(changes));
    }
    let asks = std::env::var(ASKS).unwrap_or_default();
    disccraft_transcode::count_reads_for_tests();
    for file in std::env::split_paths(&files) {
        let read = disccraft_transcode::reads_here_for_tests().bytes;
        if asks == Asks::Kinds.name() {
            let others = disccraft_transcode::other_kinds(&file);
            println!("{TOLD}{}", told(&others));
            continue;
        }
        let sound = sound_of(&file);
        if asks == Asks::SoundFirst.name() {
            let others = disccraft_transcode::other_kinds(&file);
            // (Asked again, as a project's check and its estimate do.)
            assert_eq!(sound_of(&file), sound);
            assert_eq!(disccraft_transcode::other_kinds(&file), others);
            println!("{TOLD}{}", told(&others));
        }
        let read = disccraft_transcode::reads_here_for_tests().bytes - read;
        println!("{SOUND_TOLD}{read} {sound}");
    }
}

/// Makes the media cache `cache` say what the versions before M6.1772 remembered of its files: the kinds of their pictures
/// as some of their key pictures said (the short parts missed), and not what the reading of the index saw.
fn as_before(cache: &Path) {
    let facts = cache.join("media-facts.tsv");
    let text = std::fs::read_to_string(&facts).unwrap();
    let mut lines = Vec::new();
    for line in text.lines() {
        if line.contains("kinds seen\t") {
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

/// M6.1779: [`as_before`], and what the versions before M6.1772 remembered of where the Dolby Digital of a file changes its
/// form: nothing, in a run with the media cache (the reading of the index saw nothing of it either).
fn as_before_sound(cache: &Path) {
    as_before(cache);
    let facts = cache.join("media-facts.tsv");
    let text = std::fs::read_to_string(&facts).unwrap();
    let lines = text.lines().filter(|line| !line.contains("ac3 runs 1\t"));
    let text: String = lines.map(|line| format!("{line}\n")).collect();
    std::fs::write(&facts, text).unwrap();
}

/// Of the facts the media cache `cache` remembers of the file named `name`, the kinds of those among `kinds`.
fn facts_of(cache: &Path, name: &str, kinds: &[&str]) -> Vec<String> {
    let text = std::fs::read_to_string(cache.join("media-facts.tsv")).unwrap_or_default();
    let mut found: Vec<String> = kinds
        .iter()
        .filter(|kind| {
            text.lines().any(|line| {
                line.starts_with(&format!("{kind}\t")) && line.contains(&format!("{name}\t"))
            })
        })
        .map(|kind| (*kind).to_owned())
        .collect();
    found.sort();
    found
}

/// M6.1779: `seconds` seconds of a white picture of 352×288 at 25 a second in MPEG-2, with Dolby Digital of stereo, then
/// 5.1, then stereo (a third of the time each, as a broadcast's film between its advertisements), in the file `name` of the
/// `format` ffmpeg says.
fn recording(
    ffmpeg: &Path,
    dir: &TempDir,
    seconds: u32,
    format: &str,
    name: &str,
) -> Option<PathBuf> {
    let sound = dir.join(format!("{name}.ac3"));
    let mut bytes = Vec::new();
    for channels in ["2", "6", "2"] {
        let part = dir.join(format!("{name}-part.ac3"));
        let args = format!(
            "-f lavfi -i sine=f=500:r=48000:d={} -ac {channels} -b:a 384k -c:a ac3 -f ac3 @",
            f64::from(seconds) / 3.0
        );
        if !run(ffmpeg, &args, &[&part]) {
            return None;
        }
        bytes.extend(std::fs::read(&part).unwrap());
    }
    std::fs::write(&sound, bytes).unwrap();
    let out = dir.join(name);
    let args = format!(
        "-f lavfi -i testsrc2=size=352x288:rate=25:d={seconds} -i @ -map 0:v -map 1:a -c:v mpeg2video -b:v 1M -g 12 \
         -c:a copy -f {format} @"
    );
    run(ffmpeg, &args, &[&sound, &out]).then_some(out)
}

/// The forms of the Dolby Digital said on a line [`SOUND_TOLD`], and how much of its file the run read for them.
fn sound_heard(text: &str) -> Vec<(u64, String)> {
    let lines = text
        .lines()
        .filter_map(|line| line.strip_prefix(SOUND_TOLD));
    let heard = lines.map(|line| {
        let (read, sound) = line.split_once(' ').unwrap();
        (read.parse().unwrap(), sound.to_owned())
    });
    heard.collect()
}

/// M6.1779: of a recording with Dolby Digital whose index is kept from before (an earlier version's media cache, which
/// remembered neither the kinds of its pictures nor the forms of its sound), the forms of its sound asked first (the
/// recording on another video's audio track alone) and then the kinds of its pictures, and both again, read the file once,
/// and tell what a run without the cache tells. Before, each of its units of Dolby Digital was read for the forms one by one
/// (some three and a half times the file), and the file was read through again for the kinds of its pictures. Also when the
/// cache cannot remember the facts between runs (its file cannot be written): each run reads the file once (and again in
/// the next one), not again for each question.
#[test]
fn a_recording_kept_from_before_is_read_once_for_its_sound_and_its_pictures() {
    if std::env::var_os(CACHE).is_some() {
        return;
    }
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("kinds-cached-sound").unwrap();
    let (Some(ts), Some(ps)) = (
        recording(&ffmpeg, &dir, 48, "mpegts", "m1779-sound.ts"),
        recording(&ffmpeg, &dir, 48, "vob", "m1779-sound.mpg"),
    ) else {
        eprintln!("ffmpeg cannot make the recordings; skipping");
        return;
    };
    let files = [ts, ps];
    // Without the cache (this program has none).
    let without: Vec<(String, Vec<(f64, f64)>)> = files
        .iter()
        .map(|file| {
            (
                sound_of(file),
                disccraft_transcode::other_kinds(file).to_vec(),
            )
        })
        .collect();
    for (file, (sound, _)) in files.iter().zip(&without) {
        assert!(
            sound.matches("Some(").count() == 1 && sound.matches("acmod").count() == 3,
            "{}: {sound}",
            file.display()
        );
    }
    let cache = dir.join("cache");
    let _ = in_a_run(&cache, &files);
    let facts = ReadOnly(cache.join("media-facts.tsv"));
    let asked = |read_only: bool| {
        facts.set(read_only);
        let text = run_of_its_own(&cache, &files, Asks::SoundFirst, None);
        let kinds: Vec<Vec<(f64, f64)>> = text
            .lines()
            .filter_map(|line| line.strip_prefix(TOLD))
            .map(heard)
            .collect();
        let sound = sound_heard(&text);
        assert_eq!(sound.len(), files.len(), "{text}");
        for (((file, (read, sound)), kinds), (sound_without, kinds_without)) in
            files.iter().zip(&sound).zip(&kinds).zip(&without)
        {
            let size = std::fs::metadata(file).unwrap().len();
            assert_eq!(
                (sound, kinds),
                (sound_without, kinds_without),
                "{}",
                file.display()
            );
            assert!(
                *read < size + size / 2,
                "{}: {read} bytes read of {size} (read only: {read_only})",
                file.display()
            );
        }
    };
    as_before_sound(&cache);
    asked(false);
    // (Remembered: nothing is read through.)
    let text = run_of_its_own(&cache, &files, Asks::SoundFirst, None);
    for ((file, (read, _)), size) in files.iter().zip(sound_heard(&text)).zip(
        files
            .iter()
            .map(|file| std::fs::metadata(file).unwrap().len()),
    ) {
        assert!(
            read < size / 2,
            "{}: {read} bytes read of {size} once remembered",
            file.display()
        );
    }
    as_before_sound(&cache);
    asked(true);
    asked(true);
}

/// A file that may be made read only, and is not once this goes (also when the test fails before: the folder it is in goes).
struct ReadOnly(PathBuf);

impl ReadOnly {
    fn set(&self, on: bool) {
        let mut permissions = std::fs::metadata(&self.0).unwrap().permissions();
        permissions.set_readonly(on);
        std::fs::set_permissions(&self.0, permissions).unwrap();
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        if let Ok(metadata) = std::fs::metadata(&self.0) {
            let mut permissions = metadata.permissions();
            let on = false;
            permissions.set_readonly(on);
            let _ = std::fs::set_permissions(&self.0, permissions);
        }
    }
}

/// M6.1779: what is found of a file that changes while it is read (a recording still being written, which grows) is not
/// remembered: the kinds of its pictures and the forms of its sound seen in the reading of its index, in the reading of a
/// file whose index was kept from before, and what the kinds of its pictures are found to be. Before, it was remembered as
/// of the file as it was once read (its size and time then), what was written meanwhile not looked at, and taken for that
/// file in the next runs. What is found of it once it stays as it is, is.
#[test]
fn what_is_found_of_a_file_that_changes_while_it_is_read_is_not_remembered() {
    if std::env::var_os(CACHE).is_some() {
        return;
    }
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("kinds-cached-change").unwrap();
    let (Some(ts), Some(ps)) = (
        recording(&ffmpeg, &dir, 6, "mpegts", "m1779-change.ts"),
        recording(&ffmpeg, &dir, 6, "vob", "m1779-change.mpg"),
    ) else {
        eprintln!("ffmpeg cannot make the recordings; skipping");
        return;
    };
    let files = [ts, ps];
    let kinds = ["ac3 runs 1", "kinds seen", "other pictures 3"];
    let facts = |cache: &Path| -> Vec<Vec<String>> {
        let names = files
            .iter()
            .map(|file| file.file_name().unwrap().to_string_lossy().into_owned());
        names.map(|name| facts_of(cache, &name, &kinds)).collect()
    };
    let none: Vec<Vec<String>> = vec![Vec::new(); files.len()];
    let cache = dir.join("cache");
    // The readings of its index (the first of the file's readings its sound asks, and the next, of the file grown).
    let _ = run_of_its_own(&cache, &files, Asks::Sound, Some(1));
    assert_eq!(facts(&cache), none, "the reading of the index");
    // The reading of all of a file whose index was kept from before (the second, after its index).
    as_before_sound(&cache);
    let _ = run_of_its_own(&cache, &files, Asks::Sound, Some(2));
    assert_eq!(
        facts(&cache),
        none,
        "the reading of a file whose index was kept"
    );
    // What the kinds of its pictures are found to be (the first reading of the file they ask, around those of its index).
    let _ = run_of_its_own(&cache, &files, Asks::Kinds, Some(1));
    assert_eq!(facts(&cache), none, "the kinds of the pictures");
    // Once it stays as it is.
    let without: Vec<(String, Vec<(f64, f64)>)> = files
        .iter()
        .map(|file| {
            (
                sound_of(file),
                disccraft_transcode::other_kinds(file).to_vec(),
            )
        })
        .collect();
    let text = run_of_its_own(&cache, &files, Asks::SoundFirst, None);
    let heard: Vec<(String, Vec<(f64, f64)>)> = sound_heard(&text)
        .into_iter()
        .map(|(_, sound)| sound)
        .zip(
            text.lines()
                .filter_map(|line| line.strip_prefix(TOLD))
                .map(heard),
        )
        .collect();
    assert_eq!(heard, without);
    let all: Vec<Vec<String>> =
        vec![kinds.iter().map(|kind| (*kind).to_owned()).collect(); files.len()];
    assert_eq!(facts(&cache), all, "once it stays as it is");
}

/// M6.1772: a part of two pictures of another shape or size among 3000 key pictures (a broadcast's advertisement in a
/// recording of hours) is seen with the media cache as without it: in the run that first reads the file, in the next one
/// (which takes its index from the cache), and after an earlier version, which remembered nothing of another kind. Before,
/// with the cache, nothing was (`[]`): the file went on a DVD as it was, two pictures of 16:9 in a title of 4:3, or of HD.
#[test]
fn the_kinds_are_the_same_with_the_cache_or_without() {
    if std::env::var_os(CACHE).is_some() {
        return;
    }
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("kinds-cached").unwrap();
    let mpeg2 = "-c:v mpeg2video -b:v 1M -g 1 -bf 0";
    // (Sampling some of the key pictures, the pictures 1522, 1525 and 1528 of 2999 were looked at: M6.1410.)
    let parts = |coding: &str, kinds: [(&str, &str); 2], name: &str| {
        let before = keys(&ffmpeg, &dir, kinds[0], 1526, coding, "before.ts");
        let short = keys(&ffmpeg, &dir, kinds[1], 2, coding, "between.ts");
        let after = keys(&ffmpeg, &dir, kinds[0], 1472, coding, "after.ts");
        joined(&ffmpeg, &dir, &[before, short, after], name)
    };
    let narrow = ("352x288", "4:3");
    let mut files = Vec::new();
    for name in ["short.ts", "short.vob", "short.mpg", "short.m2ts"] {
        files.push(parts(mpeg2, [narrow, ("352x288", "16:9")], name));
    }
    files.push(parts(mpeg2, [narrow, ("1440x1080", "16:9")], "hd.ts"));
    let h264 = "-c:v libx264 -preset ultrafast -crf 30 -x264-params keyint=1:aud=1";
    if run(
        &ffmpeg,
        "-f lavfi -i color=white:size=352x288 -frames:v 1 -c:v libx264 -f null -",
        &[],
    ) {
        files.push(parts(h264, [narrow, ("704x576", "4:3")], "h264.ts"));
    } else {
        eprintln!("ffmpeg cannot make H.264 (no libx264?); skipping its part");
    }
    // Without the cache (this program has none).
    let without: Vec<Vec<(f64, f64)>> = files
        .iter()
        .map(|file| disccraft_transcode::other_kinds(file).to_vec())
        .collect();
    for (file, others) in files.iter().zip(&without) {
        assert!(
            matches!(others[..], [(from, to)] if (from - 61.04).abs() < 0.05 && (to - 61.12).abs() < 0.05),
            "{}: {others:?}",
            file.display()
        );
    }
    let cache = dir.join("cache");
    assert_eq!(in_a_run(&cache, &files), without, "the run that reads them");
    assert_eq!(in_a_run(&cache, &files), without, "the next run");
    as_before(&cache);
    assert_eq!(
        in_a_run(&cache, &files),
        without,
        "the run after an earlier version"
    );
    assert_eq!(in_a_run(&cache, &files), without, "the run after that");
}

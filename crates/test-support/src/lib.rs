//! What DiscCraft's tests that compare with ffmpeg share (AGENTS.md rule 9, M9.67): where ffmpeg and ffprobe are, and
//! where the fixtures they make are kept, made whole before any test reads them ([`make_fixture`], M6.1281); and a
//! folder of the temporary folder that goes when the test ends
//! ([`TempDir`], M6.629); and a Blu-ray clip's transport stream written by hand ([`m2ts`], M6.736); and
//! the captions of a television recording ([`broadcast`], M6.1126); and the
//! files of a small `VIDEO_TS` folder ([`dvd_files`], M6.900); and what a reader costs of the processor ([`Effort`],
//! M6.1101); and pictures written by hand, a PNG of stored rows and a BMP ([`pictures`], M6.1284); and what the tests
//! that pin the encoders' output share ([`pins`], M6.1564); and the libraries a Windows program file loads
//! ([`windows_imports`], M6.1607); and the video and the sound of the tests that read a file but compare it with
//! nothing, made without ffmpeg ([`made`], M6.1617), and how a test says what it skipped ([`skipped`], M6.1617) and that it
//! found no ffmpeg ([`NOT_FOUND_IN`], M6.1625). A dev-dependency only; nothing in the product uses it.
//!
//! A tool is looked for as the tests always have, `DISCCRAFT_FFMPEG` / `DISCCRAFT_FFPROBE` first; without one, through
//! craft-libs' oracle-test search ([`craft_media_testkit::tool`]: `CRAFT_MEDIA_FFMPEG` / `CRAFT_MEDIA_FFPROBE`, the
//! `PATH`, then the usual install folders). It counts only when it answers `-version`; without it, a test skips only
//! the part that compares.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// ffmpeg, when there is one that runs (found once for the test program). M6.1625: when there is none, the test says so on
/// the test program's standard error ([`NOT_FOUND_IN`]).
pub fn ffmpeg() -> Option<PathBuf> {
    said_when_missing(ffmpeg_found(), "ffmpeg")
}

/// M6.1625: [`ffmpeg`], without a word when there is none: for a tool that says itself where it is (`cargo xtask test`).
pub fn ffmpeg_found() -> Option<PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| find(std::env::var_os("DISCCRAFT_FFMPEG"), "ffmpeg"))
        .clone()
}

/// ffprobe, when there is one that runs (found once for the test program); when there is none, said as for [`ffmpeg`].
pub fn ffprobe() -> Option<PathBuf> {
    said_when_missing(ffprobe_found(), "ffprobe")
}

fn ffprobe_found() -> Option<PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| find(std::env::var_os("DISCCRAFT_FFPROBE"), "ffprobe"))
        .clone()
}

/// M6.1625: how the line begins that a test writes on the test program's standard error when it looked for a tool ([`ffmpeg`],
/// [`ffprobe`], [`ffmpeg_dvd`], [`ffprobe_dvd`], [`ffmpeg_from`]) and found none: then its name, `: ` and the tool. Once for
/// each test (its thread) and tool. `cargo xtask test` counts the tests that did, in its last line, as it counts those that
/// said what they skipped ([`SKIPPED_IN`]): the test harness keeps what a passing test prints to itself.
pub const NOT_FOUND_IN: &str = "wanted but not found in ";

/// M6.1625: how the line begins that [`skipped`] writes: then the test's name, `: ` and what it skipped.
pub const SKIPPED_IN: &str = "skipped in ";

/// `found`, said ([`NOT_FOUND_IN`]) when it is `None`: `tool` was looked for.
fn said_when_missing(found: Option<PathBuf>, tool: &str) -> Option<PathBuf> {
    if found.is_none() {
        not_found(tool);
    }
    found
}

/// Says that the test looked for `tool` and found none ([`NOT_FOUND_IN`]), unless it has said so already (on this thread).
fn not_found(tool: &str) {
    if first_on_this_thread(tool) {
        say(NOT_FOUND_IN, tool);
    }
}

/// Whether `tool` was not said yet on this thread (now it is).
fn first_on_this_thread(tool: &str) -> bool {
    thread_local! {
        static SAID: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    SAID.with(|said| {
        let mut said = said.borrow_mut();
        let first = !said.iter().any(|told| told == tool);
        if first {
            said.push(tool.to_owned());
        }
        first
    })
}

/// Writes `begins`, the test's name (its thread's), `: ` and `what` as one line on the test program's standard error itself, in
/// one write (a line in pieces could have another thread's output between them).
fn say(begins: &str, what: &str) {
    use std::io::Write;
    let current = std::thread::current();
    let line = said_line(begins, current.name(), what);
    let _ = std::io::stderr().write_all(line.as_bytes());
}

/// The line [`say`] writes for the test `test` (its thread's name; a thread without one is "a test").
fn said_line(begins: &str, test: Option<&str>, what: &str) -> String {
    format!("{begins}{}: {what}\n", test.unwrap_or("a test"))
}

/// M6.972: [`ffmpeg`], when it also plays a DVD's titles through the disc's navigation: its `dvdvideo` demuxer and that
/// one's `-title`, which ffmpeg has from 7.0 on, built with libdvdread and libdvdnav (Ubuntu 24.04's 6.1 has not). When
/// it does not, that is printed, the test says it found none ([`NOT_FOUND_IN`]), and it skips the comparison, as it does
/// without ffmpeg.
pub fn ffmpeg_dvd() -> Option<PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    let found = FOUND
        .get_or_init(|| ffmpeg_found().filter(|tool| plays_dvds(tool)))
        .clone();
    said_when_missing(found, "ffmpeg that plays DVDs")
}

/// [`ffprobe`], when it also reads a DVD's titles, as [`ffmpeg_dvd`].
pub fn ffprobe_dvd() -> Option<PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    let found = FOUND
        .get_or_init(|| ffprobe_found().filter(|tool| plays_dvds(tool)))
        .clone();
    said_when_missing(found, "ffprobe that reads DVDs")
}

/// M6.972: [`ffmpeg`], when it is of the release `least` (major, minor) or later, for a comparison with something older
/// ones do otherwise. When it is older, the test says so ([`NOT_FOUND_IN`]) and skips the comparison, as it does without
/// ffmpeg.
pub fn ffmpeg_from(least: (u32, u32)) -> Option<PathBuf> {
    match of_release(least) {
        Ok(tool) => tool,
        Err(older) => {
            not_found(&older);
            None
        }
    }
}

/// [`ffmpeg_from`] without a word when it is older: `Err` with what is wanted and what it is; `Ok(None)` without ffmpeg (said).
fn of_release(least: (u32, u32)) -> Result<Option<PathBuf>, String> {
    static RELEASE: OnceLock<Option<(u32, u32)>> = OnceLock::new();
    let Some(tool) = ffmpeg() else {
        return Ok(None);
    };
    let release = *RELEASE.get_or_init(|| {
        let told = Command::new(&tool)
            .arg("-version")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        release(&String::from_utf8_lossy(&told.stdout))
    });
    if release.is_some_and(|release| release >= least) {
        return Ok(Some(tool));
    }
    let told = release.map_or_else(
        || "an unknown version".to_owned(),
        |(major, minor)| format!("ffmpeg {major}.{minor}"),
    );
    Err(format!(
        "ffmpeg {}.{} or later ({} is {told})",
        least.0,
        least.1,
        tool.display()
    ))
}

/// The release (major, minor) `ffmpeg -version` tells: `ffmpeg version 8.1.2-full_build…`, `n7.1`, `6.1.1-3ubuntu5`. A
/// build from between two releases (`N-118000-g…`, a date) counts as the one before it, by its libavformat, whose major
/// number is 54 more than ffmpeg's.
fn release(version: &str) -> Option<(u32, u32)> {
    let word = version.strip_prefix("ffmpeg version ")?.split(' ').next()?;
    let mut numbers = word
        .strip_prefix('n')
        .unwrap_or(word)
        .split(|c: char| !c.is_ascii_digit())
        .map(|digits| digits.parse().ok());
    if let (Some(Some(major @ 0..1000)), Some(Some(minor))) = (numbers.next(), numbers.next()) {
        return Some((major, minor));
    }
    let library = version
        .lines()
        .find_map(|line| line.strip_prefix("libavformat"))?;
    let major: u32 = library.trim_start().split('.').next()?.parse().ok()?;
    Some((major.checked_sub(54)?, 0))
}

/// M6.1617: says that the test skipped `what` (the part that compares with ffmpeg, or all of a test whose file only
/// ffmpeg makes), with the test's name, on the test program's standard error itself: the test harness keeps what a
/// passing test prints with `println!` and `eprintln!` to itself, so a skip was not in the logs of `cargo xtask test`
/// (which keeps each test program's output, without `--nocapture`).
pub fn skipped(what: &str) {
    say(SKIPPED_IN, what);
}

/// The workspace's `target/fixtures`, where the tests keep the material they make with ffmpeg and look for the
/// material other tests made. Not created here.
pub fn fixtures() -> PathBuf {
    workspace().join("target/fixtures")
}

/// The workspace's folder, two above this crate's: without `..`, which Linux does not follow out of a folder that is
/// not there (M6.970).
fn workspace() -> &'static Path {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    own.ancestors().nth(2).unwrap_or(own)
}

/// A name beside the fixture `out` that no other test thread or process uses, with `out`'s extension (ffmpeg picks
/// its muxer from it): a fixture is made there and then moved to `out`, so a test never reads one another test is
/// still writing (craft-media-testkit's).
pub use craft_media_testkit::temp_path;

/// M9.160: moves `part`, just made, to `path`. When another test has made `path` meanwhile (and may be reading it: Windows
/// moves no file over one that is open), that one stands and `part` is removed.
///
/// # Errors
///
/// When `part` cannot be moved and there is no file at `path`.
pub fn into_place(part: &Path, path: &Path) -> std::io::Result<()> {
    let Err(error) = std::fs::rename(part, path) else {
        return Ok(());
    };
    if !path.is_file() {
        return Err(error);
    }
    let _ = std::fs::remove_file(part);
    Ok(())
}

/// M6.1281: makes the fixture `path` with `make` when it is not there yet. `make` writes the file to the name it is
/// given, beside `path` ([`temp_path`]), and tells whether it made it; that file then becomes `path` ([`into_place`]).
/// So no test, of this program or of another one, reads a fixture that is still being written (a test of the build
/// once read an MP4 that ffmpeg had not finished: "no moov box found"). When another test has made `path` meanwhile,
/// that one stands. What `make` wrote goes when it fails or panics. The folder of `path` is made when it is missing.
///
/// # Errors
///
/// When the folder cannot be made, when `make` fails or writes no file, and when its file cannot be moved into place.
pub fn make_fixture(path: &Path, make: impl FnOnce(&Path) -> bool) -> std::io::Result<()> {
    if path.is_file() {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = Part(temp_path(path));
    if !make(&part.0) || !part.0.is_file() {
        return Err(std::io::Error::other(format!(
            "the fixture {} could not be made",
            path.display()
        )));
    }
    if path.is_file() {
        return Ok(());
    }
    into_place(&part.0, path)
}

/// M6.1281: writes `contents` to the fixture `path` as [`make_fixture`] makes one: beside it, then moved into place, so
/// a test that reads it meanwhile reads all of the old or all of the new. When it holds `contents` already, it is left
/// as it is (another test may be reading it). For the small files a test writes each time (subtitles, a tone), and the
/// copies of a fixture that are assets of their own.
///
/// # Errors
///
/// When the folder or the file beside `path` cannot be written, or that file cannot be moved into place and `path`
/// does not hold `contents` either.
pub fn write_fixture(path: &Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    let contents = contents.as_ref();
    let holds = || std::fs::read(path).is_ok_and(|held| held == contents);
    if holds() {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = Part(temp_path(path));
    std::fs::write(&part.0, contents)?;
    match std::fs::rename(&part.0, path) {
        // Windows moves no file over one that is open: another test has written the same and is reading it.
        Err(_) if holds() => Ok(()),
        moved => moved,
    }
}

/// A file being made beside a fixture: removed when the value goes and the file is still there (after a failure or a
/// panic; once moved into place, there is nothing left to remove).
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

mod dvd;
mod effort;
#[cfg(windows)]
pub mod held;
mod links;
pub use dvd::dvd_files;
pub use effort::{Effort, LONGEST_WAIT};
pub mod broadcast;
pub use links::{link_file, link_folder};
pub mod hostile;
pub mod m2ts;
pub mod made;
pub mod pictures;
pub mod pins;
pub mod windows_imports;

/// A new, empty folder of the temporary folder for a test (`disccraft-<name>-<process>-<n>`), removed with what is in
/// it when the value is dropped: at the end of the test, and when it fails as well (M6.629: the tests used to leave
/// thousands of folders behind). It reads as the folder's path (`dir.join("a.mp4")`, `&dir` where a `&Path` is
/// asked for).
#[derive(Debug)]
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// Makes the folder (what an earlier run of the same process number left there goes first).
    ///
    /// # Errors
    ///
    /// When the folder cannot be made.
    pub fn new(name: &str) -> std::io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("disccraft-{name}-{}-{number}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    /// The folder.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl std::ops::Deref for TempDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// `explicit` (the DISCCRAFT_ variable) when it is set, else the tool craft-libs' search finds, else `name` for the
/// system to look up; `None` when that does not answer `-version`.
fn find(explicit: Option<OsString>, name: &str) -> Option<PathBuf> {
    let path = match explicit.filter(|path| !path.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => craft_media_testkit::tool(name).unwrap_or_else(|| PathBuf::from(name)),
    };
    answers(&path).then_some(path)
}

/// Whether `tool` (an ffmpeg or ffprobe that runs) has the `dvdvideo` demuxer and its `-title`, as its help says.
fn plays_dvds(tool: &Path) -> bool {
    let plays = Command::new(tool)
        .args(["-v", "error", "-h", "demuxer=dvdvideo"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|help| lists_option(&String::from_utf8_lossy(&help.stdout), "-title"));
    if !plays {
        eprintln!(
            "{} does not play DVDs (its dvdvideo demuxer, ffmpeg 7.0 and later, is missing); skipping what is \
             compared through it",
            tool.display()
        );
    }
    plays
}

/// Whether ffmpeg's help `text` of a demuxer lists the option `name`.
fn lists_option(text: &str, name: &str) -> bool {
    text.lines()
        .any(|line| line.split_whitespace().next() == Some(name))
}

fn answers(program: &Path) -> bool {
    Command::new(program)
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    /// M6.1625: a tool a test looks for and does not find is said once for the test (its thread) and that tool, in one
    /// line: the start `cargo xtask test` counts, the test's name, and the tool.
    #[test]
    fn a_tool_not_found_is_said_once_for_each_test() {
        assert!(first_on_this_thread("ffmpeg"));
        assert!(!first_on_this_thread("ffmpeg"), "said once");
        assert!(first_on_this_thread("ffprobe"), "another tool");
        let other = std::thread::Builder::new()
            .name("another::test".to_owned())
            .spawn(|| first_on_this_thread("ffmpeg"))
            .unwrap();
        assert!(other.join().unwrap(), "another test");
        assert_eq!(
            said_line(NOT_FOUND_IN, Some("commands::tests::a_test"), "ffmpeg"),
            "wanted but not found in commands::tests::a_test: ffmpeg\n"
        );
        assert_eq!(
            said_line(SKIPPED_IN, None, "the H.264 file"),
            "skipped in a test: the H.264 file\n"
        );
    }

    #[test]
    fn a_tool_that_does_not_run_is_none() {
        let missing = std::env::temp_dir()
            .join("disccraft-no-such-tool")
            .join("ffmpeg.exe");
        assert_eq!(find(Some(missing.into_os_string()), "ffmpeg"), None);
        assert_eq!(find(None, "disccraft-no-such-tool"), None);
    }

    #[test]
    fn the_variable_wins_over_the_search() {
        let Some(ffmpeg) = ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        // A name the search finds nothing for: the variable's tool is still used.
        assert_eq!(
            find(
                Some(ffmpeg.clone().into_os_string()),
                "disccraft-no-such-tool"
            ),
            Some(ffmpeg)
        );
        // An empty variable counts as not set.
        assert!(find(Some(OsString::new()), "ffmpeg").is_some());
    }

    /// M6.972: what ffmpeg 9.0 and ffmpeg 6.1 answer when asked for the DVD demuxer's options; a program that says
    /// nothing plays no DVDs.
    #[test]
    fn the_dvd_demuxer_is_known_by_its_title_option() {
        let with = "Demuxer dvdvideo [DVD-Video]:\nDVD-Video demuxer AVOptions:\n  \
                    -region            <int>        .D......... playback region number (0=free)\n  \
                    -title             <int>        .D......... title number (0=auto) (from 0 to 99) (default 0)\n";
        assert!(lists_option(with, "-title"));
        assert!(!lists_option(with, "-chapter"));
        assert!(!lists_option("Unknown format 'dvdvideo'.\n", "-title"));
        assert!(!plays_dvds(Path::new("disccraft-no-such-tool")));
    }

    /// M6.972: the release in the first line of `ffmpeg -version`; a build from between releases is told by its
    /// libavformat.
    #[test]
    fn the_release_is_read_from_the_version() {
        for (word, told) in [
            ("9.0.2-full_build-www.gyan.dev", (9, 0)),
            ("6.1.1-3ubuntu5", (6, 1)),
            ("n8.1", (8, 1)),
            ("7.1.1", (7, 1)),
            ("N-121000-g1234abcdef", (8, 0)),
            ("2026-03-01-git-1234abcdef-full_build", (8, 0)),
        ] {
            let version = format!(
                "ffmpeg version {word} Copyright (c) 2000-2026 the FFmpeg developers\n\
                 libavcodec     62. 11.100 / 62. 11.100\nlibavformat    62.  3.100 / 62.  3.100\n"
            );
            assert_eq!(release(&version), Some(told), "{word}");
        }
        assert_eq!(release("something else"), None);
        // (M6.1625: not `ffmpeg_from`, which would say that this test found no ffmpeg of that release.)
        match ffmpeg() {
            Some(_) => assert!(of_release((u32::MAX, 0)).is_err()),
            None => assert_eq!(of_release((u32::MAX, 0)), Ok(None)),
        }
        assert_eq!(ffmpeg_from((0, 0)), ffmpeg());
    }

    #[test]
    fn a_temp_dir_goes_when_dropped_even_after_a_panic() {
        let dir = TempDir::new("temp-dir").unwrap();
        let other = TempDir::new("temp-dir").unwrap();
        assert_ne!(dir.path(), other.path());
        std::fs::write(dir.join("a.txt"), b"a").unwrap();
        let path = dir.path().to_path_buf();
        assert!(path.join("a.txt").is_file());
        drop(dir);
        assert!(!path.exists());
        // A test that fails unwinds through its values.
        let failed = other.path().to_path_buf();
        let result = std::panic::catch_unwind(move || {
            let _kept = other;
            panic!("the test fails");
        });
        assert!(result.is_err());
        assert!(!failed.exists());
    }

    /// M9.160: a part becomes the file; a second one finds it there, open or not, and goes; with nowhere to go it stays.
    #[test]
    fn a_part_is_moved_into_place() {
        let dir = TempDir::new("into-place").unwrap();
        let (part, path) = (dir.path().join("a.part"), dir.path().join("a"));
        std::fs::write(&part, b"one").unwrap();
        into_place(&part, &path).unwrap();
        let open = std::fs::File::open(&path).unwrap();
        std::fs::write(&part, b"one").unwrap();
        into_place(&part, &path).unwrap();
        drop(open);
        assert!(!part.exists());
        assert_eq!(std::fs::read(&path).unwrap(), b"one");
        std::fs::write(&part, b"two").unwrap();
        assert!(into_place(&part, &dir.path().join("none/b")).is_err());
        assert!(part.exists());
    }

    /// The names in `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// M6.1281: several threads ask for the same fixture at once and make it side by side, slowly, in pieces, as
    /// ffmpeg writes a file; every one of them, and every reader meanwhile, sees all of it, and no part is left.
    /// Written straight to its name (as the build's `transcoded_clips.mp4` was), a thread that found the name there
    /// read a part of it.
    #[test]
    fn a_fixture_asked_for_by_several_threads_at_once_is_whole_for_each() {
        use std::io::Write as _;
        use std::sync::Barrier;
        use std::sync::atomic::{AtomicBool, AtomicUsize};

        const MAKERS: usize = 6;
        let dir = TempDir::new("make-fixture").unwrap();
        let path = dir.join("made.mp4");
        let whole: Vec<u8> = (0..1_000_000_u32)
            .map(|i| u8::try_from(i % 251).unwrap())
            .collect();
        let made = AtomicUsize::new(0);
        let done = AtomicBool::new(false);
        let start = Barrier::new(MAKERS + 2);
        std::thread::scope(|scope| {
            let makers: Vec<_> = (0..MAKERS)
                .map(|_| {
                    scope.spawn(|| {
                        let _ = start.wait();
                        make_fixture(&path, |part| {
                            assert_eq!(part.extension(), path.extension());
                            let _ = made.fetch_add(1, Ordering::Relaxed);
                            let mut file = std::fs::File::create(part).unwrap();
                            for piece in whole.chunks(50_000) {
                                file.write_all(piece).unwrap();
                                file.flush().unwrap();
                                std::thread::sleep(std::time::Duration::from_millis(2));
                            }
                            true
                        })
                        .unwrap();
                        let read = std::fs::read(&path).unwrap();
                        assert!(read == whole, "{} bytes of {}", read.len(), whole.len());
                    })
                })
                .collect();
            for _ in 0..2 {
                let _ = scope.spawn(|| {
                    let _ = start.wait();
                    while !done.load(Ordering::Relaxed) {
                        if let Ok(read) = std::fs::read(&path) {
                            assert!(read == whole, "{} bytes of {}", read.len(), whole.len());
                        }
                    }
                });
            }
            // The readers stop before a maker's failure is told, so the test cannot hang on them.
            let ended: Vec<_> = makers.into_iter().map(|maker| maker.join()).collect();
            done.store(true, Ordering::Relaxed);
            for maker in ended {
                maker.unwrap();
            }
        });
        assert!(made.load(Ordering::Relaxed) >= 1);
        assert_eq!(names(&dir), ["made.mp4"]);
        // Once there, it is not made again.
        make_fixture(&path, |_| panic!("made again")).unwrap();
    }

    /// M6.1281: what a failed or panicking make wrote goes, and nothing takes the fixture's name; one made meanwhile
    /// by another test stands; the folder is made.
    #[test]
    fn a_fixture_that_fails_leaves_nothing_and_one_made_meanwhile_stands() {
        let dir = TempDir::new("make-fixture-fails").unwrap();
        let path = dir.join("more").join("a.m2v");
        let failed = make_fixture(&path, |part| {
            std::fs::write(part, b"half").unwrap();
            false
        });
        assert!(failed.is_err());
        assert!(make_fixture(&path, |_| true).is_err(), "no file written");
        let panicked = std::panic::catch_unwind(|| {
            make_fixture(&path, |part| {
                std::fs::write(part, b"half").unwrap();
                panic!("ffmpeg could not make it");
            })
        });
        assert!(panicked.is_err());
        assert!(names(&dir.join("more")).is_empty());
        make_fixture(&path, |part| {
            std::fs::write(&path, b"theirs").unwrap();
            std::fs::write(part, b"ours").unwrap();
            true
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"theirs");
        assert_eq!(names(&dir.join("more")), ["a.m2v"]);
    }

    /// M6.1281: a written fixture is replaced whole when it changes and left as it is when it does not, also while
    /// another test holds it open (as ffmpeg does, letting no one rename it); several threads write it at once and
    /// read all of it.
    #[test]
    fn a_written_fixture_is_whole_and_left_alone_when_the_same() {
        let dir = TempDir::new("write-fixture").unwrap();
        let path = dir.join("sub").join("a.srt");
        write_fixture(&path, "one").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"one");
        write_fixture(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        #[cfg(windows)]
        {
            let held =
                held::hold(&path, held::share::READ, std::time::Duration::from_secs(60)).unwrap();
            write_fixture(&path, b"two").unwrap();
            assert!(write_fixture(&path, b"three").is_err());
            held.release();
        }
        let whole: Vec<u8> = (0..500_000_u32)
            .map(|i| u8::try_from(i % 241).unwrap())
            .collect();
        std::thread::scope(|scope| {
            for _ in 0..6 {
                let _ = scope.spawn(|| {
                    write_fixture(&path, &whole).unwrap();
                    let read = std::fs::read(&path).unwrap();
                    assert!(read == whole, "{} bytes of {}", read.len(), whole.len());
                });
            }
        });
        assert_eq!(names(&dir.join("sub")), ["a.srt"]);
    }

    #[test]
    fn the_fixtures_are_the_workspaces() {
        let fixtures = fixtures();
        assert!(fixtures.ends_with("target/fixtures"));
        assert!(!fixtures.components().any(|part| part.as_os_str() == ".."));
        // The fixtures' folder is there only once a test has made something in it.
        let manifest = std::fs::read_to_string(workspace().join("Cargo.toml")).unwrap();
        assert!(manifest.contains("[workspace]"));
    }
}

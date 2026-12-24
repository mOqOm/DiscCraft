//! The log and the crash records ([`install_crash_log`]), so that a tester's file says which DiscCraft it was, on what,
//! and where in it something went wrong, and does not say who the tester is.
//!
//! craft-platform writes both (M9.73). M6.1360 adds to them:
//!
//! - under each crash record, the build, the system and the calls as places in the program's file
//!   ([`disccraft_platform::crash`]): the names and lines in the record itself are there only where the symbols are;
//! - records of the ends that are no panics (Windows);
//! - the name of the user's folder taken out of everything that goes into the files ([`without_user`]).

use crate::help::{LOG_FILE, logs_dir};
use craft_platform::logs::{AppLogger, Filter, LogNames, crash};
use disccraft_platform::crash::{Place, places, symbols_id};
use disccraft_project::version;
use std::borrow::Cow;
use std::fmt::Write as _;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};

const NAMES: LogNames = LogNames::new("disccraft");

/// The log and the crash log: DiscCraft's records and the libraries' warnings go to `disccraft.log` in [`logs_dir`] from
/// the start of the run (the two runs before stay as `.1` and `.2`), and a panic is written with its backtrace to a crash
/// log there. Called once by the application at start (not by tests).
pub fn install_crash_log() {
    let logger = install_logger();
    // (M6.1170: a crash record said 0.1.0 of every release.)
    crash::install("DiscCraft", version::text(), None);
    record_places();
    #[cfg(windows)]
    disccraft_platform::crash::record_faults(|fault| {
        if let Some(path) = crash::log_path() {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_secs());
            add(
                &path,
                &format!(
                    "=== DiscCraft {} (unix {now})\n{}\n{}",
                    version::text(),
                    fault.what,
                    about()
                ),
            );
            add(&path, &listed(&fault.places()));
        }
    });
    let (Some(logger), Some(dir)) = (logger, logs_dir()) else {
        return;
    };
    match logger.attach_dir(&dir) {
        Ok(path) => {
            log::info!("{}", build());
            let _ = LOG_FILE.set(path);
        }
        Err(error) => log::warn!("no log file: {error}"),
    }
    crash::install("DiscCraft", version::text(), Some(dir));
    // Asking the system takes a moment: beside the start, not in it.
    let _ = std::thread::Builder::new()
        .name("system details".to_owned())
        .spawn(|| log::info!("{}", SYSTEM.get_or_init(system)));
}

/// The last line of the log of a run that ended as it should: a log without it is of one that did not.
pub fn log_the_end() {
    log::info!("DiscCraft was closed");
}

/// craft-platform's logger, as `logs::install` makes it, behind [`WithoutUser`].
fn install_logger() -> Option<&'static AppLogger> {
    static LOGGER: OnceLock<WithoutUser> = OnceLock::new();
    let filter = std::env::var("RUST_LOG")
        .ok()
        .filter(|directives| !directives.trim().is_empty())
        .unwrap_or_else(|| NAMES.default_filter());
    let filter = Filter::parse(&filter);
    let most = filter.max();
    let logger = LOGGER.get_or_init(|| WithoutUser(AppLogger::new(NAMES, filter, true)));
    log::set_logger(logger).ok()?;
    log::set_max_level(most);
    Some(&logger.0)
}

/// Gives the logger every record without the name of the user's folder.
struct WithoutUser(AppLogger);

impl log::Log for WithoutUser {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        self.0.enabled(metadata)
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.0.enabled(record.metadata()) {
            return;
        }
        let text = record.args().to_string();
        self.0.log(
            &log::Record::builder()
                .metadata(record.metadata().clone())
                .args(format_args!("{}", without_user(&text)))
                .module_path(record.module_path())
                .file(record.file())
                .line(record.line())
                .build(),
        );
    }

    fn flush(&self) {
        self.0.flush();
    }
}

/// Which DiscCraft this is, and which symbols its places are looked up in: their number and the file they are of (`cargo
/// xtask symbolicate` reads both).
fn build() -> String {
    let commit = version::commit().map_or_else(String::new, |commit| format!(", commit {commit}"));
    let program = std::env::current_exe().unwrap_or_default();
    let program = program.file_name().unwrap_or_default().to_string_lossy();
    format!(
        "DiscCraft {}{commit} on {} ({}), symbols {} ({program})",
        version::text(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        symbols_id().unwrap_or("unknown")
    )
}

static SYSTEM: OnceLock<String> = OnceLock::new();

/// The system's version, the processor and how much memory there is.
fn system() -> String {
    let mut text = "system:".to_owned();
    if let Some(found) = craft_platform::diagnostics::collect(Default::default()) {
        let _ = write!(text, " {}", found.os);
        // (Windows' version has the build's number, which is also the kernel's.)
        for version in [found.os_version, found.kernel_version]
            .into_iter()
            .flatten()
        {
            if !text.contains(&version) {
                let _ = write!(text, " {version}");
            }
        }
        if let Some(model) = found.cpu_model {
            let _ = write!(text, ", {}", model.trim());
        }
        if let Some(count) = found.logical_cpus {
            let _ = write!(text, ", {count} threads");
        }
        if let Some(memory) = found.memory_gib {
            let _ = write!(text, ", {memory} GiB");
        }
    }
    text
}

/// What stands under a crash record, before the places: the build and the system.
fn about() -> String {
    let system = SYSTEM.get().map_or("system: unknown", String::as_str);
    format!("build: {}\n{system}\n", build())
}

/// The most lines of places, and how many of them are the outermost calls: who called a function that fills the stack.
const MOST_PLACES: usize = 200;
const OUTERMOST: usize = 60;

/// The places as a crash record has them.
fn listed(places: &[Place]) -> String {
    let mut text = "places (cargo xtask symbolicate finds their lines):\n".to_owned();
    // (A function that calls itself is there thousands of times.)
    let lines: Vec<&[Place]> = places.chunk_by(|a, b| a == b).collect();
    let left_out = lines.len().saturating_sub(MOST_PLACES);
    let first = MOST_PLACES - OUTERMOST;
    for (n, same) in lines.iter().enumerate() {
        if left_out > 0 && n == first {
            let _ = writeln!(text, "  ({left_out} more)");
        }
        if left_out > 0 && (first..first + left_out).contains(&n) {
            continue;
        }
        if let Some(place) = same.first() {
            let _ = write!(text, "  {place}");
        }
        if same.len() > 1 {
            let _ = write!(text, " ({} times)", same.len());
        }
        text.push('\n');
    }
    text.push('\n');
    text
}

/// From now on, [`about`] and [`listed`] follow what craft-platform's hook writes of a panic.
fn record_places() {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let _mine = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let places = places();
        let path = crash::log_path();
        let length = path
            .as_deref()
            .and_then(|path| std::fs::metadata(path).ok())
            .map_or(0, |file| file.len());
        before(panic);
        if let Some(path) = path {
            leave_out_the_user(&path, length);
            add(&path, &format!("{}{}", about(), listed(&places)));
        }
    }));
}

/// Takes the user's folder out of what the crash log at `path` has from `start` on: the paths of the source files in the
/// backtrace of a DiscCraft built on this computer, or a path in the panic's message.
fn leave_out_the_user(path: &Path, start: u64) {
    let rewrite = || -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)?;
        file.seek(SeekFrom::Start(start))?;
        let mut text = Vec::new();
        file.read_to_end(&mut text)?;
        let text = String::from_utf8_lossy(&text);
        if let Cow::Owned(less) = without_user(&text) {
            file.set_len(start)?;
            file.seek(SeekFrom::Start(start))?;
            file.write_all(less.as_bytes())?;
        }
        Ok(())
    };
    let _ = rewrite();
}

fn add(path: &Path, text: &str) {
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(without_user(text).as_bytes()));
}

/// `text` with `~` where a path names a user's folder: `C:\Users\~\Videos\film.mp4`, `/home/~/film.mp4`. The logs and the
/// compatibility report are made to be sent with a report of a problem, where everyone can read them.
pub(crate) fn without_user(text: &str) -> Cow<'_, str> {
    static HOME: OnceLock<Option<String>> = OnceLock::new();
    let home = HOME.get_or_init(|| {
        let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        std::env::var(name).ok()
    });
    leave_out(text, home.as_deref())
}

/// [`without_user`] for the user whose folder is `home`: what stands where its last part does, and in the folders where the
/// systems keep their users' (`Users`, `home`), whatever the name (Windows also writes it short, `JOSMIT~1`).
fn leave_out<'a>(text: &'a str, home: Option<&str>) -> Cow<'a, str> {
    let (parent, name) = home
        .map(|home| home.trim_end_matches(['/', '\\']))
        .and_then(|home| home.split_at_checked(home.rfind(['/', '\\'])?.checked_add(1)?))
        .unwrap_or_default();
    let mut parents: Vec<Cow<'_, str>> = [r"\Users\", r"\\Users\\", "/Users/", "/home/"]
        .map(Cow::from)
        .into();
    // A user's folder elsewhere (`D:\People\Jo`), but not in the root itself (`/root`).
    if parent.len() > 3 {
        parents.push(parent.into());
        parents.push(parent.replace('\\', r"\\").into());
        parents.push(parent.replace('\\', "/").into());
    }
    let mut less = String::new();
    let mut from = 0;
    while let Some((start, end)) = parents
        .iter()
        .filter_map(|parent| user_after(text, from, parent, name))
        .min()
    {
        less.push_str(text.get(from..start).unwrap_or_default());
        less.push('~');
        from = end;
    }
    if from == 0 {
        return Cow::Borrowed(text);
    }
    less.push_str(text.get(from..).unwrap_or_default());
    Cow::Owned(less)
}

/// Where the first name after `parent` is in `text`, looked for from the byte `from` on: `name`, or up to what ends a part
/// of a path (names have spaces in them).
fn user_after(text: &str, from: usize, parent: &str, name: &str) -> Option<(usize, usize)> {
    let mut look = from;
    loop {
        let at = text
            .as_bytes()
            .get(look..)?
            .windows(parent.len())
            .position(|part| part.eq_ignore_ascii_case(parent.as_bytes()))?
            .checked_add(look)?;
        let start = at.checked_add(parent.len())?;
        let rest = text.get(start..)?;
        let length = rest
            .get(..name.len())
            .filter(|found| !name.is_empty() && found.eq_ignore_ascii_case(name))
            .filter(|_| {
                !rest
                    .get(name.len()..)
                    .is_some_and(|after| after.starts_with(char::is_alphanumeric))
            })
            .map(str::len)
            .or_else(|| rest.find(['/', '\\', '"', '\'', '`', '<', '>', '|', ':', '\n', '\r']))
            .unwrap_or(rest.len());
        // (`~`: it is left out already.)
        if length > 0 && !rest.starts_with('~') && at_a_root(text.get(..at)?, parent) {
            return Some((start, start.checked_add(length)?));
        }
        look = start;
    }
}

/// Whether `parent` after `before` is at the root of a drive or of the system, not a folder of the user's own that is
/// called `home` or `Users`.
fn at_a_root(before: &str, parent: &str) -> bool {
    let mut before = before.chars().rev();
    match before.next() {
        None | Some(':') => true,
        Some(_) if parent.contains(':') => true,
        // A path in a text, `file:///home/…`.
        Some(c) if c.is_whitespace() || "\"'`(=</".contains(c) => true,
        // Windows' drives in Linux: `/mnt/c/Users/…`.
        Some(c) => c.is_ascii_alphabetic() && before.next() == Some('/'),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::{about, build, leave_out, leave_out_the_user, listed, system};
    use disccraft_platform::crash::Place;
    use std::borrow::Cow;

    #[test]
    fn the_users_folder_has_no_name() {
        let windows = Some(r"C:\Users\Jo Smith");
        for (text, less) in [
            (
                r"Opened: C:\Users\Jo Smith\Videos\film.mp4",
                r"Opened: C:\Users\~\Videos\film.mp4",
            ),
            // Windows' short name, another drive's letter, both ways to write it, in JSON.
            (
                r"C:\Users\JOSMIT~1\AppData\Local\Temp",
                r"C:\Users\~\AppData\Local\Temp",
            ),
            ("d:/users/jo smith/a.mp4", "d:/users/~/a.mp4"),
            (
                r#"{"path":"C:\\Users\\Jo Smith\\a.mp4"}"#,
                r#"{"path":"C:\\Users\\~\\a.mp4"}"#,
            ),
            // Two in a line, and text after the folder itself.
            (
                r"C:\Users\Jo Smith\a to C:\Users\Jo Smith\b",
                r"C:\Users\~\a to C:\Users\~\b",
            ),
            (r"C:\Users\Jo Smith is full", r"C:\Users\~ is full"),
            ("at /home/jo/film.mp4:12", "at /home/~/film.mp4:12"),
            ("/Users/jo/Movies", "/Users/~/Movies"),
            ("file:///home/jo/x", "file:///home/~/x"),
            ("/mnt/c/Users/Jo Smith/x", "/mnt/c/Users/~/x"),
        ] {
            assert_eq!(leave_out(text, windows), less);
            // Done once, it stays.
            assert_eq!(leave_out(less, windows), less);
        }
        assert_eq!(
            leave_out(
                r"D:\People\jo\a.mp4 and D:/People/jo",
                Some(r"D:\People\jo")
            ),
            r"D:\People\~\a.mp4 and D:/People/~"
        );
    }

    /// What is no user's folder stays, and so does everything of a user without one.
    #[test]
    fn the_rest_stays() {
        for text in [
            "",
            "DiscCraft started",
            r"D:\Films\home\clip.mp4",
            r"E:\Films\Users\clip.mp4",
            "/media/home/clip.mp4",
            "/root/film.mp4",
            "映画を開きました: /srv/映画/夏.mp4",
            "/home/",
            r"C:\Users\",
        ] {
            for home in [
                None,
                Some(""),
                Some("/"),
                Some("/root"),
                Some(r"C:\Users\jo"),
            ] {
                assert!(matches!(leave_out(text, home), Cow::Borrowed(same) if same == text));
            }
        }
    }

    /// Only what was written since is looked at, and only when there is something to leave out is it written again.
    #[test]
    fn a_crash_record_is_cleaned_from_where_it_starts() {
        let folder = disccraft_test_support::TempDir::new("crash-record").unwrap();
        let path = folder.path().join("crash-1.log");
        let first = "=== DiscCraft\nC:\\Users\\jo\\first\n";
        let second = "=== DiscCraft\n  at C:\\Users\\jo\\.cargo\\registry\\src\\lib.rs:3:5\n";
        std::fs::write(&path, format!("{first}{second}")).unwrap();
        leave_out_the_user(&path, u64::try_from(first.len()).unwrap());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            format!("{first}{}", second.replace("jo", "~"))
        );
    }

    /// What the developers need to find the place: the build with its symbols' number, and each place on a line.
    #[test]
    fn a_record_names_the_build_and_the_places() {
        assert!(about().starts_with(&format!("build: {}\nsystem: ", build())));
        let build = build();
        let (id, program) = build
            .split_once(", symbols ")
            .and_then(|(_, symbols)| symbols.split_once(' '))
            .unwrap();
        assert!(id.len() >= 32, "{build}");
        assert!(program.starts_with("(disccraft"), "{build}");
        let system = system();
        assert!(
            system.starts_with("system: ") && system.contains("GiB"),
            "{system}"
        );
        let place = |offset| Place {
            file: Some("disccraft.exe".to_owned()),
            offset,
        };
        let nowhere = Place {
            file: None,
            offset: 7,
        };
        assert_eq!(
            listed(&[
                place(0x12ab),
                place(0x34),
                place(0x34),
                place(0x34),
                nowhere
            ]),
            "places (cargo xtask symbolicate finds their lines):\n  disccraft.exe+0x12ab\n  \
             disccraft.exe+0x34 (3 times)\n  ?+0x7\n\n"
        );
        // Two functions that call each other until the stack is full: the first calls and the last.
        let mut many: Vec<Place> = (0..10_000).map(|n| place(n % 2)).collect();
        many.push(place(0x99));
        let text = listed(&many);
        assert_eq!(text.lines().count(), 1 + 200 + 1 + 1, "{text}");
        assert!(text.contains("\n  (9801 more)\n"), "{text}");
        assert!(text.ends_with("\n  disccraft.exe+0x99\n\n"), "{text}");
    }
}

//! The temporary folder the test binaries get (M6.629). `cargo xtask test` and `cargo xtask coverage` point
//! `TMP`, `TEMP` and `TMPDIR` of each test binary at a folder of their own under `target/`, emptied before a run and
//! removed after it, so nothing a test makes there piles up in the user's temporary folder (3,400 folders had,
//! 2026-12-04). What a passing `cargo xtask test` leaves there under DiscCraft's names is a test that did not clean
//! up, and fails the run: such a test leaves the same in the temporary folder of a plain `cargo test`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Result;

/// What a test may leave: the program's own places in the temporary folder, which a test of the feature fills as the
/// program does (the mixdowns and renders of Craft documents, the sound taken out of transport streams and the cut
/// point indexes when no media cache is named, which the program prunes itself; `DiscCraft`, the subtitles and
/// menus of a project not saved yet). A name ending with `-` would be the start of names, the others are whole names.
/// M6.1426: the settings folders of the tests of `disccraft-ui-egui` (`disccraft-test-settings-*`) are no longer
/// kept: they go with their test's thread now, and as kept here, the 482 that `cargo test` had left in the user's
/// temporary folder by 2026-12-23 (one for each test process) went unseen, as this folder is emptied after a run.
/// M6.1499: the locks of the places builds write their discs to (`disccraft-writing`), which goes with the last build
/// that ends, but stays with the lock of a build still running when its test process ended (the next build takes it
/// away).
const KEPT: [&str; 5] = [
    "disccraft-sessions",
    "disccraft-ts-audio",
    "disccraft-cut-index",
    "disccraft-writing",
    "DiscCraft",
];

/// What a failing test leaves on purpose, to be looked at again: the histories of the windows in which the UI sweep
/// found a problem (`DISCCRAFT_SWEEP_REPLAY` replays one, M6.609). A binary that failed among others and passed when
/// run again alone leaves its first run's there (a busy machine made five sweeps' passes slow at once, 2026-12-09);
/// [`keep_records`] moves them beside the logs.
const RECORDS: [&str; 1] = ["disccraft-sweep-problems"];

/// Moves the [`RECORDS`] in `dir` into `logs` (replacing older ones) and returns where they went. One that cannot be
/// moved stays, and is a leftover.
pub fn keep_records(dir: &Path, logs: &Path) -> Vec<PathBuf> {
    let mut moved = Vec::new();
    for name in RECORDS {
        let from = dir.join(name);
        if !from.exists() {
            continue;
        }
        let to = logs.join(name);
        let _ = fs::remove_dir_all(&to);
        if fs::rename(&from, &to).is_ok() {
            moved.push(to);
        }
    }
    moved
}

/// Whether `name` is one of [`KEPT`], or `disccraft-<user number>`: on Linux and macOS the folder of the user's own
/// that the program makes in a temporary folder others may write in, the test's when that is not closed to them
/// (M6.1068, M6.1222).
fn kept(name: &str) -> bool {
    let users = name
        .strip_prefix("disccraft-")
        .is_some_and(|user| !user.is_empty() && user.bytes().all(|byte| byte.is_ascii_digit()));
    users
        || KEPT.iter().any(|kept| {
            if kept.ends_with('-') {
                name.starts_with(kept)
            } else {
                name == *kept
            }
        })
}

/// Empties `dir` (what an earlier run left) and makes it again.
pub fn prepare(dir: &Path) -> Result<()> {
    if dir.exists() {
        fs::remove_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    }
    fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))
}

/// Points the temporary folder of `command` at `dir`.
pub fn apply<'a>(command: &'a mut Command, dir: &Path) -> &'a mut Command {
    command.env("TMP", dir).env("TEMP", dir).env("TMPDIR", dir)
}

/// What the tests left in `dir` under DiscCraft's names (`disccraft-*`) that they should have removed, and how
/// many other things are there (made by libraries and tools, not by the tests' own code).
pub fn leftovers(dir: &Path) -> (Vec<String>, usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (Vec::new(), 0);
    };
    let mut ours = Vec::new();
    let mut others = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.to_ascii_lowercase().starts_with("disccraft") {
            others += 1;
        } else if !kept(&name) {
            ours.push(name);
        }
    }
    ours.sort();
    (ours, others)
}

/// Removes `dir` after a run (best effort: a file still open is left for the next run to remove).
pub fn remove(dir: &Path) {
    let _ = fs::remove_dir_all(dir);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leftovers_are_disccrafts_own_names_but_its_caches() -> std::result::Result<(), String> {
        let dir = std::env::temp_dir().join(format!("xtask-test-temp-{}", std::process::id()));
        prepare(&dir)?;
        for name in [
            "disccraft-engine-1-rename",
            "disccraft-sessions",
            "disccraft-sessions-old",
            "disccraft-test-settings-42",
            "disccraft-1000",
            "disccraft-",
            "DiscCraft",
            "wgpu-cache",
        ] {
            fs::create_dir_all(dir.join(name)).map_err(|error| error.to_string())?;
        }
        fs::write(dir.join("DiscCraft-crash.log"), b"x").map_err(|error| error.to_string())?;
        let found = leftovers(&dir);
        remove(&dir);
        assert_eq!(
            found,
            (
                vec![
                    "DiscCraft-crash.log".to_string(),
                    "disccraft-".to_string(),
                    "disccraft-engine-1-rename".to_string(),
                    "disccraft-sessions-old".to_string(),
                    "disccraft-test-settings-42".to_string()
                ],
                1
            )
        );
        assert!(!dir.exists());
        Ok(())
    }

    #[test]
    fn a_first_runs_records_go_beside_the_logs() -> std::result::Result<(), String> {
        let base = std::env::temp_dir().join(format!("xtask-test-records-{}", std::process::id()));
        let (dir, logs) = (base.join("tmp"), base.join("logs"));
        prepare(&dir)?;
        let record = dir.join("disccraft-sweep-problems");
        fs::create_dir_all(&record).map_err(|error| error.to_string())?;
        fs::write(record.join("Menu__the_window-1-1.txt"), b"Menu")
            .map_err(|error| error.to_string())?;
        // An older run's records there are replaced.
        let older = logs.join("disccraft-sweep-problems");
        fs::create_dir_all(&older).map_err(|error| error.to_string())?;
        fs::write(older.join("old.txt"), b"old").map_err(|error| error.to_string())?;
        let moved = keep_records(&dir, &logs);
        let left = leftovers(&dir);
        let kept = fs::read_to_string(older.join("Menu__the_window-1-1.txt")).unwrap_or_default();
        let old_gone = !older.join("old.txt").exists();
        let _ = fs::remove_dir_all(&base);
        assert_eq!(moved, vec![older]);
        assert_eq!(left, (Vec::new(), 0));
        assert_eq!(kept, "Menu");
        assert!(old_gone);
        Ok(())
    }
}

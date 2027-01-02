//! The program's caches in the system's temporary folder (M6.630): the sound taken out of transport streams when no
//! media cache is named, and the indexes of files asked for their cut points. They are kept between runs; a file not
//! changed for a month goes, looked for once a run, the first time the folder is used. (The mixdowns and renders of
//! Craft documents are pruned in the same way by `session`.) M6.1678: and at a start ([`tidy_temporary_caches`]).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// A file not changed for this long goes.
pub(crate) const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The most entries looked at.
const MAX_ENTRIES: usize = 100_000;

/// The folder of the sound taken out of transport streams when no media cache is named (or it is not written).
pub const TS_AUDIO: &str = "disccraft-ts-audio";

/// The folder of the indexes of files asked for their cut points.
pub const CUT_INDEX: &str = "disccraft-cut-index";

/// The folders tidied in this run.
static TIDIED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// Removes the files of `dir` not changed for a month, the first time it is asked in this run.
pub fn tidy(dir: &Path) {
    let first = TIDIED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_or_insert_with(HashSet::new)
        .insert(dir.to_path_buf());
    if first {
        let _ = remove_older(dir, SystemTime::now(), KEEP);
    }
}

/// M6.1678: tidies the program's caches in the temporary folder ([`TS_AUDIO`], [`CUT_INDEX`], the mixdowns and renders of
/// Craft documents), once at a start (the window's, on a thread of its own). They were tidied only when they were used
/// again: the sound taken out of a film (gigabytes) and a document's render stayed for as long as none was.
pub fn tidy_temporary_caches() {
    let temporary = disccraft_project::temporary_folder();
    for folder in [TS_AUDIO, CUT_INDEX] {
        tidy(&temporary.join(folder));
    }
    crate::session::tidy_documents();
}

/// M6.1686: makes the cache file `path` (if it is there) changed now, as it is used again: it stays for [`KEEP`] from then.
/// One last made a month ago went at the start of another DiscCraft while this one used it (a film's sound, a document's
/// render that a build or the playback opens again later), not only once nobody had used it for a month.
pub(crate) fn used(path: &Path) {
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// Removes the files of `dir` last changed more than `keep` before `now`; returns how many went. M6.1222: nothing when
/// `dir` is not a folder of this user's, or is a link (to a folder whose files would go).
fn remove_older(dir: &Path, now: SystemTime, keep: Duration) -> usize {
    if !disccraft_project::is_own_folder(dir) {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.filter_map(Result::ok).take(MAX_ENTRIES) {
        // (The entry's own: a link is no file.) M6.1686: the file's own time, as [`crate::session`] looks at it.
        let Ok(metadata) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let old = metadata.is_file()
            && metadata
                .modified()
                .ok()
                .and_then(|modified| now.duration_since(modified).ok())
                .is_some_and(|age| age > keep);
        if old && std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::{KEEP, remove_older, tidy, used};
    use std::error::Error;
    use std::time::{Duration, SystemTime};

    #[test]
    fn files_not_changed_for_a_month_go_once_a_run() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-temp-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder"))?;
        let now = SystemTime::now();
        let old = std::fs::File::create(dir.join("old.idx"))?;
        old.set_modified(now - KEEP - Duration::from_secs(60))?;
        drop(old);
        std::fs::write(dir.join("new.idx"), b"x")?;
        assert_eq!(remove_older(&dir, now, KEEP), 1);
        assert!(!dir.join("old.idx").exists() && dir.join("new.idx").is_file());
        assert!(dir.join("folder").is_dir());
        // Once a run: a second call looks at nothing.
        tidy(&dir);
        let late = std::fs::File::create(dir.join("late.idx"))?;
        late.set_modified(now - KEEP - Duration::from_secs(60))?;
        drop(late);
        tidy(&dir);
        assert!(dir.join("late.idx").is_file());
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    /// M6.1686: a file a month old that a program writes again, and one used again ([`used`]), stay: their age is the
    /// file's own, not the one the folder's entry kept on Windows from when it was opened (with which it went), and one
    /// used again is changed now.
    #[test]
    fn what_is_written_or_used_now_stays() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("temp-cache-used")?;
        let now = SystemTime::now();
        let month = KEEP + Duration::from_secs(24 * 60 * 60);
        for name in ["written.wav", "used.ac3", "old.idx"] {
            std::fs::File::create(dir.join(name))?.set_modified(now - month)?;
        }
        let mut writing = std::fs::OpenOptions::new()
            .append(true)
            .open(dir.join("written.wav"))?;
        std::io::Write::write_all(&mut writing, b"written now")?;
        used(&dir.join("used.ac3"));
        assert_eq!(remove_older(&dir, SystemTime::now(), KEEP), 1);
        assert!(dir.join("written.wav").is_file() && dir.join("used.ac3").is_file());
        assert!(!dir.join("old.idx").exists());
        drop(writing);
        Ok(())
    }

    /// M6.1222: a cache folder that is a link (another user could make one in a temporary folder all users share) is
    /// not tidied: the old files of the folder it leads to stay.
    #[test]
    fn a_linked_folder_is_not_tidied() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("temp-cache-linked")?;
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir(&elsewhere)?;
        let now = SystemTime::now();
        let old = std::fs::File::create(elsewhere.join("old.idx"))?;
        old.set_modified(now - KEEP - Duration::from_secs(60))?;
        drop(old);
        let link = dir.join("disccraft-cut-index");
        if disccraft_test_support::link_folder(&elsewhere, &link).is_err() {
            return Ok(());
        }
        assert_eq!(remove_older(&link, now, KEEP), 0);
        assert!(elsewhere.join("old.idx").is_file());
        assert_eq!(remove_older(&elsewhere, now, KEEP), 1);
        Ok(())
    }
}

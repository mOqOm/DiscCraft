//! The build's transcode cache (`disccraft-cache`), and taking out of it what a build no longer uses (M6.630).
//!
//! Every file of the cache is named through [`file`], which notes the name while a build of that cache is tracked
//! ([`track`]). A name starts with a key (a hash of the source and the settings, or a fixed word), up to its first
//! `.`, and the files of one key belong together (the data, its marker, its index, a file named from another with
//! another extension): a key the build named keeps all of its files. Once the build has gone through,
//! [`Tracking::prune`] removes the files of the other keys: transcodes made with settings that have changed since,
//! or of media the project no longer plays, which used to stay until the folder was deleted by hand.
//!
//! M6.1626: a sound with silence in front (`<key>….delay<samples>.wav`) goes as soon as the build has not named that very
//! file: builds before then made one for each clip of an audio track, each as long as the title up to the clip's end (37 GB
//! for 80 clips of a minute), of files the project still plays.
//!
//! Kept whatever their name: files made or changed while the build ran (a name not seen still belongs to the
//! build; the build's start is the time the cache's own file system gives a file made then, so a coarse clock does
//! not matter), and part files younger than a day (a transcode another program may still be making). Folders in the
//! cache are left as they are.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

/// A part file younger than this may be another program's transcode in progress.
const PART_KEPT: Duration = Duration::from_secs(24 * 60 * 60);
/// The file made in the cache when a build starts, for its time (removed at once).
const STAMP: &str = "build-started.stamp";
/// The most entries of the cache folder looked at.
const MAX_ENTRIES: usize = 1_000_000;

/// One build's tracking of a cache.
struct Tracked {
    id: u64,
    dir: PathBuf,
    keys: HashSet<String>,
}

static TRACKED: Mutex<Vec<Tracked>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// The lock of the cache file `path` while it is made (M6.368, there for a Blu-ray's HD encodes; M6.1188, for every
/// file made of sound too): titles made side by side may use the same clip, or the same cut of the same sound, whose
/// making the second waits for and then finds made, instead of making it again at the same time. One lock a file, for
/// as long as the process runs (a build names a few hundred).
#[must_use]
pub fn making(path: &Path) -> std::sync::Arc<Mutex<()>> {
    type Locks = std::collections::HashMap<PathBuf, std::sync::Arc<Mutex<()>>>;
    static MAKING: Mutex<Option<Locks>> = Mutex::new(None);
    let mut locks = MAKING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::sync::Arc::clone(
        locks
            .get_or_insert_with(Locks::new)
            .entry(path.to_path_buf())
            .or_default(),
    )
}

/// A part file no other build has written to for this long, and that nobody has open, was left by a build that ended with
/// its program (M6.1499).
const PART_LEFT: Duration = Duration::from_secs(60);

/// M6.1499: removes the part files that builds which ended with their program (closed, crashed, ended in the Task Manager)
/// left half made in `cache_dir`, and says how many went. They stayed for good: the next build made its own, and the
/// cache of a project kept the parts of the files it used (a build killed late in a long conversion, gigabytes). On Windows
/// one is left by such a build when nobody has it open and it has not changed for [`PART_LEFT`] (another program's build
/// that makes the same file now has its part open); elsewhere, where that cannot be told, when it has not changed for
/// [`PART_KEPT`]. Only files of this user's, not links, in a cache folder of this user's that is no link (M6.1222: a
/// cache shared with others, or a link to another folder, keeps what is there).
#[must_use]
pub fn remove_stale_parts(cache_dir: &Path) -> Pruned {
    let mut removed = Pruned::default();
    if !disccraft_project::is_own_folder(cache_dir) {
        return removed;
    }
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return removed;
    };
    let now = SystemTime::now();
    for entry in entries.filter_map(Result::ok).take(MAX_ENTRIES) {
        if !entry.file_name().to_string_lossy().ends_with(".part") {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let age = metadata
            .modified()
            .ok()
            .and_then(|modified| now.duration_since(modified).ok());
        let path = entry.path();
        let left = metadata.is_file()
            && age.is_some_and(|age| {
                if cfg!(windows) {
                    age >= PART_LEFT && nobody_has_open(&path)
                } else {
                    age >= PART_KEPT
                }
            })
            // (Not another user's, nor a link.)
            && disccraft_project::open_own_file(&path, std::fs::OpenOptions::new().read(true))
                .is_some();
        if left && std::fs::remove_file(&path).is_ok() {
            removed.files = removed.files.saturating_add(1);
            removed.bytes = removed.bytes.saturating_add(metadata.len());
        }
    }
    removed
}

/// Whether no program has the file `path` open (it opens shared with nobody).
#[cfg(windows)]
fn nobody_has_open(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt as _;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path)
        .is_ok()
}

#[cfg(not(windows))]
fn nobody_has_open(_path: &Path) -> bool {
    false
}

/// [`making`]'s `lock`, held (a job that panicked while holding it did not leave it unusable).
pub(crate) fn alone(lock: &Mutex<()>) -> std::sync::MutexGuard<'_, ()> {
    lock.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The path of the cache file `name` in `cache_dir`, noting its key for the builds that track that cache.
#[must_use]
pub fn file(cache_dir: &Path, name: &str) -> PathBuf {
    let mut tracked = TRACKED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !tracked.is_empty() {
        let dir = comparable(cache_dir);
        for entry in tracked.iter_mut().filter(|entry| entry.dir == dir) {
            entry.keys.insert(key(name).to_string());
            if is_delayed_wav(name) {
                entry.keys.insert(name.to_string());
            }
        }
    }
    cache_dir.join(name)
}

/// The key of a cache file's name: up to its first `.`.
fn key(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

/// Whether `name` is that of a sound with silence in front, as [`crate::prepare`] makes it: `….delay<samples>.wav`.
fn is_delayed_wav(name: &str) -> bool {
    name.strip_suffix(".wav")
        .and_then(|name| name.rsplit_once(".delay"))
        .is_some_and(|(_, samples)| {
            !samples.is_empty() && samples.bytes().all(|byte| byte.is_ascii_digit())
        })
}

/// The same folder, however it was given (relative or not).
fn comparable(dir: &Path) -> PathBuf {
    std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf())
}

/// A build's tracking of the cache folder: the keys it names, from [`track`] until [`Tracking::prune`] (or its
/// drop, which prunes nothing: a build that failed or stopped has not named all it uses).
pub struct Tracking {
    id: u64,
    dir: PathBuf,
    started: SystemTime,
}

/// What [`Tracking::prune`] removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pruned {
    /// Files removed.
    pub files: usize,
    /// Their bytes.
    pub bytes: u64,
}

/// Starts noting which files of `cache_dir` a build names.
#[must_use]
pub fn track(cache_dir: &Path) -> Tracking {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = comparable(cache_dir);
    TRACKED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(Tracked {
            id,
            dir: dir.clone(),
            keys: HashSet::new(),
        });
    let started = stamp(&dir).unwrap_or_else(SystemTime::now);
    Tracking { id, dir, started }
}

/// The time the file system of `dir` gives a file made now. A cache not made yet is not made here (a build refused
/// before it starts leaves nothing): whatever is in it afterwards was made by the build.
fn stamp(dir: &Path) -> Option<SystemTime> {
    if !dir.is_dir() {
        return Some(SystemTime::UNIX_EPOCH);
    }
    let file = dir.join(STAMP);
    std::fs::write(&file, b"").ok()?;
    let time = std::fs::metadata(&file).and_then(|metadata| metadata.modified());
    let _ = std::fs::remove_file(&file);
    time.ok()
}

impl Tracking {
    /// The keys named so far, the tracking ended.
    fn take_keys(&self) -> HashSet<String> {
        let mut tracked = TRACKED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        tracked
            .iter()
            .position(|entry| entry.id == self.id)
            .map(|at| tracked.swap_remove(at).keys)
            .unwrap_or_default()
    }

    /// After a build that went through: removes the cache files of the keys it did not name (see the module).
    pub fn prune(self) -> Pruned {
        let keys = self.take_keys();
        prune_dir(&self.dir, &keys, self.started, SystemTime::now())
    }
}

impl Drop for Tracking {
    fn drop(&mut self) {
        let _ = self.take_keys();
    }
}

/// Removes the files of `dir` whose key is not one of `keys` (and the sounds with silence in front that are not named there), but those changed since `started` and the part files
/// younger than [`PART_KEPT`] at `now`.
fn prune_dir(dir: &Path, keys: &HashSet<String>, started: SystemTime, now: SystemTime) -> Pruned {
    let mut pruned = Pruned::default();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return pruned;
    };
    for entry in entries.filter_map(Result::ok).take(MAX_ENTRIES) {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if keys.contains(key(&name)) && (!is_delayed_wav(&name) || keys.contains(&name)) {
            continue;
        }
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if modified >= started {
            continue;
        }
        let part = name.ends_with(".part");
        if part
            && now
                .duration_since(modified)
                .is_ok_and(|age| age < PART_KEPT)
        {
            continue;
        }
        if std::fs::remove_file(entry.path()).is_ok() {
            pruned.files = pruned.files.saturating_add(1);
            pruned.bytes = pruned.bytes.saturating_add(metadata.len());
        }
    }
    pruned
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    fn dir(name: &str) -> Result<PathBuf, Box<dyn Error>> {
        let dir =
            std::env::temp_dir().join(format!("disccraft-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// Writes `name` in `dir`, last changed `age` ago.
    fn old_file(dir: &Path, name: &str, age: Duration) -> Result<(), Box<dyn Error>> {
        let file = std::fs::File::create(dir.join(name))?;
        file.set_modified(SystemTime::now() - age)?;
        Ok(())
    }

    /// M6.1499: the part files that builds which ended with their program left go at the start of the next build: on
    /// Windows one nobody has open that has not changed for a minute; not one another build has open now, nor one written a
    /// moment ago, nor a whole file. Before, they stayed for good.
    #[test]
    fn parts_left_by_builds_that_ended_with_their_program_go() -> Result<(), Box<dyn Error>> {
        let cache = dir("stale-parts")?;
        let long = if cfg!(windows) {
            Duration::from_secs(120)
        } else {
            PART_KEPT + Duration::from_secs(60)
        };
        old_file(&cache, "aaaa.m2v.5150-1.part", long)?;
        old_file(&cache, "bbbb.wav.5150-2.part", long)?;
        old_file(&cache, "cccc.m2v.6160-1.part", Duration::from_secs(5))?;
        old_file(&cache, "dddd.m2v", long)?;
        // Another build's, open now.
        let open = std::fs::File::options()
            .append(true)
            .open(cache.join("bbbb.wav.5150-2.part"))?;
        let removed = remove_stale_parts(&cache);
        let mut left: Vec<String> = std::fs::read_dir(&cache)?
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        let kept_open = if cfg!(windows) { 1 } else { 0 };
        assert_eq!(removed.files, 2 - kept_open);
        let mut expected = vec!["cccc.m2v.6160-1.part", "dddd.m2v"];
        if cfg!(windows) {
            expected.insert(0, "bbbb.wav.5150-2.part");
        }
        assert_eq!(left, expected);
        drop(open);
        let _ = std::fs::remove_dir_all(&cache);
        Ok(())
    }

    /// M6.1499: through a link to a cache folder (on Windows a junction), nothing is cleared away: the folder it leads to
    /// may be another user's, or one that is not a cache. Before, the old part files there went.
    #[test]
    fn no_part_goes_through_a_link() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("stale-parts-link")?;
        let real = dir.join("real");
        std::fs::create_dir(&real)?;
        let long = if cfg!(windows) {
            Duration::from_secs(120)
        } else {
            PART_KEPT + Duration::from_secs(60)
        };
        old_file(&real, "aaaa.m2v.5150-1.part", long)?;
        let link = dir.join("link");
        if disccraft_test_support::link_folder(&real, &link).is_ok() {
            assert!(link.join("aaaa.m2v.5150-1.part").is_file());
            assert_eq!(remove_stale_parts(&link).files, 0);
            assert!(real.join("aaaa.m2v.5150-1.part").is_file());
        }
        assert_eq!(remove_stale_parts(&real).files, 1);
        Ok(())
    }

    #[test]
    fn a_files_key_is_its_name_up_to_the_first_dot() {
        assert_eq!(key("0123abcd.demux.m2v"), "0123abcd");
        assert_eq!(key("hd-0123abcd.idx"), "hd-0123abcd");
        assert_eq!(key("stand-in.3.ntsc.full.m2v"), "stand-in");
        assert_eq!(key("plain"), "plain");
    }

    /// A tracked build keeps every file of the keys it named, and what it made; the files of other keys go, but a
    /// part file of the last day. A build that is not tracked, or whose tracking was dropped, notes nothing.
    #[test]
    fn a_build_keeps_what_it_named_and_made() -> Result<(), Box<dyn Error>> {
        let cache = dir("prune")?;
        let week = Duration::from_secs(7 * 24 * 60 * 60);
        for name in [
            "aaaa.m2v",
            "aaaa.ok",
            "aaaa.m2v.idx",
            "bbbb.m2v",
            "bbbb.ok",
            "cccc.1.m2v.part",
        ] {
            old_file(&cache, name, week)?;
        }
        old_file(&cache, "dddd.2.m2v.part", Duration::from_secs(60))?;
        std::fs::create_dir_all(cache.join("folder"))?;
        // Named before any tracking: not noted.
        let _ = file(&cache, "bbbb.m2v");
        let dropped = track(&cache);
        let _ = file(&cache, "bbbb.ok");
        drop(dropped);

        let tracking = track(&cache);
        let named = file(&cache, "aaaa.m2v");
        assert_eq!(named, cache.join("aaaa.m2v"));
        // Made by the build under a name it did not give through `file`.
        std::fs::write(cache.join("eeee.wav"), b"new")?;
        let pruned = tracking.prune();

        let mut left: Vec<String> = std::fs::read_dir(&cache)?
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        std::fs::remove_dir_all(&cache)?;
        assert_eq!(
            left,
            [
                "aaaa.m2v",
                "aaaa.m2v.idx",
                "aaaa.ok",
                "dddd.2.m2v.part",
                "eeee.wav",
                "folder"
            ]
        );
        assert_eq!(pruned.files, 3);
        assert!(
            TRACKED
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .all(|entry| entry.dir != comparable(&cache))
        );
        Ok(())
    }

    /// M6.1626: of the files a build's key keeps, a sound with silence in front goes when the build has not named it (builds
    /// made one for each clip of a track); the one it named stays, and so do the sounds made of them.
    #[test]
    fn sounds_with_silence_in_front_go_when_no_build_names_them() -> Result<(), Box<dyn Error>> {
        let cache = dir("delayed")?;
        let week = Duration::from_secs(7 * 24 * 60 * 60);
        for name in [
            "aaaa.wav",
            "aaaa.cut0-1000.wav",
            "aaaa.t0-30.delay0.wav",
            "aaaa.t30-60.delay48048.wav",
            "aaaa.t60-90.delay96096.wav",
            "aaaa.t30-60.delay48048.ac3-2.ac3",
            "aaaa.delay31f.ac3",
        ] {
            old_file(&cache, name, week)?;
        }
        let tracking = track(&cache);
        let _ = file(&cache, "aaaa.t60-90.delay96096.wav");
        let pruned = tracking.prune();
        let mut left: Vec<String> = std::fs::read_dir(&cache)?
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        std::fs::remove_dir_all(&cache)?;
        assert_eq!(
            left,
            [
                "aaaa.cut0-1000.wav",
                "aaaa.delay31f.ac3",
                "aaaa.t30-60.delay48048.ac3-2.ac3",
                "aaaa.t60-90.delay96096.wav",
                "aaaa.wav",
            ]
        );
        assert_eq!(pruned.files, 2);
        Ok(())
    }

    /// The same folder given as a relative path is the same cache.
    #[test]
    fn a_relative_cache_is_the_same_folder() {
        let relative = Path::new("target").join("disccraft-cache-relative");
        let tracking = track(&relative);
        let _ = file(&comparable(&relative), "ffff.m2v");
        let keys = tracking.take_keys();
        assert!(keys.contains("ffff"));
    }
}

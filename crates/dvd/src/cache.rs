//! The build's transcode cache (`disccraft-cache`), and taking out of it what a build no longer uses (M6.630).
//!
//! Every file of the cache is named through [`file`], which notes the name while a build of that cache is tracked
//! ([`track`]). A name starts with a key (a hash of the source and the settings, or a fixed word), up to its first
//! `.`, and the files of one key belong together (the data, its marker, its index, a file named from another with
//! another extension): a key the build named keeps all of its files. Once the build has gone through,
//! [`Tracking::prune`] removes the files of the other keys: transcodes made with settings that have changed since,
//! or of media the project no longer plays, which used to stay until the folder was deleted by hand.
//!
//! M6.1626: a sound with silence in front (`<key>….delay<samples>.wav`) goes as soon as the build has not named that
//! very file: builds before then made one for each clip of an audio track, each as long as the title up to the clip's
//! end (37 GB for 80 clips of a minute), of files the project still plays. M6.1642: so does the part of a sound a
//! trimmed clip plays (`<key>….cut<ms>-<ms>.wav`): builds before then made one for each trimmed clip of a track of
//! several, which is joined from the file it is in now.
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
/// cache shared with others, or a link to another folder, keeps what is there). M6.1679: and, by the same rules, the second
/// passes an earlier version left beside its part files ([`SECOND_OF_A_PART`]).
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
        if !is_half_made(&entry.file_name().to_string_lossy()) {
            continue;
        }
        // M6.1686: the file's own time (on Windows the folder's entry keeps the one a file had when it was opened, while it
        // is written: one written now is open too, and stays for that).
        let Ok(metadata) = std::fs::symlink_metadata(entry.path()) else {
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

/// M6.1679: the end of the name of the second pass an earlier version wrote beside a part file, when a video came out
/// over its bit rate (M6.1425 to M6.1671: alpha.31's hardware encoders, and its processor's after it, in the development
/// versions), and that a build which ended with its program left: named as the stream's key up to its first `.`, it
/// stayed in the cache for as long as a project used the video, the size of the video each.
const SECOND_OF_A_PART: &str = ".part.second";

/// Whether the cache file `name` is one a build writes before it puts it in its place ([`remove_stale_parts`]).
fn is_half_made(name: &str) -> bool {
    name.ends_with(".part") || name.ends_with(SECOND_OF_A_PART)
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
            if is_reshaped_wav(name) {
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

/// Whether `name` is that of a sound with silence in front, or of the part of one, as [`crate::prepare`] makes them:
/// `….delay<samples>.wav`, `….cut<ms>-<ms>.wav` (`….cut<ms>-.wav` to its end), or of a menu's (`….menu<samples>.wav`).
fn is_reshaped_wav(name: &str) -> bool {
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    let Some(name) = name.strip_suffix(".wav") else {
        return false;
    };
    let delayed = name
        .rsplit_once(".delay")
        .is_some_and(|(_, samples)| !samples.is_empty() && digits(samples));
    let cut = name
        .rsplit_once(".cut")
        .and_then(|(_, times)| times.split_once('-'))
        .is_some_and(|(from, to)| !from.is_empty() && digits(from) && digits(to));
    // M6.1657: a menu's sound, as long as the menu.
    let menu = name
        .rsplit_once(".menu")
        .is_some_and(|(_, samples)| !samples.is_empty() && digits(samples));
    delayed || cut || menu
}

/// The same folder, however it was given (relative or not).
pub(crate) fn comparable(dir: &Path) -> PathBuf {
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

/// Removes the files of `dir` whose key is not one of `keys` (and the sounds with silence in front, and parts of
/// sounds, that are not named there), but those changed since `started` and the part files younger than [`PART_KEPT`]
/// at `now`.
fn prune_dir(dir: &Path, keys: &HashSet<String>, started: SystemTime, now: SystemTime) -> Pruned {
    let mut pruned = Pruned::default();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return pruned;
    };
    for entry in entries.filter_map(Result::ok).take(MAX_ENTRIES) {
        // M6.1686: the file's own time, as [`remove_stale_parts`] looks at it: a part another build has written for more
        // than a day went, its folder's entry keeping the time it was opened at.
        let Ok(metadata) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if keys.contains(key(&name)) && (!is_reshaped_wav(&name) || keys.contains(&name)) {
            continue;
        }
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if modified >= started {
            continue;
        }
        // M6.1691: an earlier version's second pass beside its part file too, as [`remove_stale_parts`] has it: one
        // another DiscCraft of that version wrote a moment ago, for a video this build does not use, went at once.
        let part = is_half_made(&name);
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

    /// M6.1686: a part file another build of the same cache has written for more than a day stays while it writes it,
    /// when a build tidies its cache: its age is the file's own (made now as it is written), not the one the folder's entry
    /// kept on Windows from when it was opened (two days), with which it went. One left two days ago goes.
    #[test]
    fn a_part_written_now_stays_though_its_folder_says_it_is_old() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("prune-written-now")?;
        old_file(&dir, "aaaa.m2v.5150-1.part", PART_KEPT * 2)?;
        old_file(&dir, "bbbb.m2v.5150-2.part", PART_KEPT * 2)?;
        let mut writing = std::fs::OpenOptions::new()
            .append(true)
            .open(dir.join("bbbb.m2v.5150-2.part"))?;
        std::io::Write::write_all(&mut writing, b"written now")?;
        let now = SystemTime::now();
        let pruned = prune_dir(&dir, &HashSet::new(), now, now);
        let left = (
            dir.join("aaaa.m2v.5150-1.part").exists(),
            dir.join("bbbb.m2v.5150-2.part").exists(),
        );
        drop(writing);
        assert_eq!((pruned.files, left), (1, (false, true)));
        Ok(())
    }

    /// M6.1691: a build that tidies its cache leaves the second pass an earlier version writes beside its part file
    /// (`<part>.second`) as it leaves a part file: for a day, for a video it does not use too (another DiscCraft of that
    /// version may write it now). It went at once, and one of a day ago goes.
    #[test]
    fn a_second_an_earlier_version_writes_stays_as_a_part_does() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("prune-seconds")?;
        old_file(
            &dir,
            "hd-aaaa.h264.5150-1.part.second",
            Duration::from_secs(60),
        )?;
        old_file(&dir, "hd-bbbb.h264.5150-2.part.second", PART_KEPT * 2)?;
        old_file(&dir, "hd-cccc.h264.5150-3.part", Duration::from_secs(60))?;
        let now = SystemTime::now();
        let pruned = prune_dir(&dir, &HashSet::new(), now, now);
        let left = [
            "hd-aaaa.h264.5150-1.part.second",
            "hd-bbbb.h264.5150-2.part.second",
            "hd-cccc.h264.5150-3.part",
        ]
        .map(|name| dir.join(name).exists());
        assert_eq!((pruned.files, left), (1, [true, false, true]));
        Ok(())
    }

    /// M6.1679: the second passes an earlier version wrote beside its part files (`<part>.second`), left by builds that
    /// ended with their program, go as the part files do: not one written a moment ago, nor (on Windows) one a build of
    /// that version has open now, nor a whole file. Before, they stayed for as long as a project used the video.
    #[test]
    fn seconds_an_earlier_version_left_beside_its_parts_go_as_the_parts_do()
    -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("stale-seconds")?;
        let cache = dir.join("cache");
        std::fs::create_dir(&cache)?;
        let long = if cfg!(windows) {
            Duration::from_secs(120)
        } else {
            PART_KEPT + Duration::from_secs(60)
        };
        old_file(&cache, "hd-aaaa.h264.5150-1.part.second", long)?;
        old_file(&cache, "hd-aaaa.idx.5150-1.part.second", long)?;
        old_file(&cache, "hd-bbbb.h264.6160-1.part.second", long)?;
        old_file(
            &cache,
            "hd-cccc.h264.7170-1.part.second",
            Duration::from_secs(5),
        )?;
        old_file(&cache, "hd-dddd.h264", long)?;
        old_file(&cache, "hd-dddd.second.m2v", long)?;
        // A build of that version's, open now.
        let open = std::fs::File::options()
            .append(true)
            .open(cache.join("hd-bbbb.h264.6160-1.part.second"))?;
        let removed = remove_stale_parts(&cache);
        let mut left: Vec<String> = std::fs::read_dir(&cache)?
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        let mut expected = vec![
            "hd-cccc.h264.7170-1.part.second",
            "hd-dddd.h264",
            "hd-dddd.second.m2v",
        ];
        if cfg!(windows) {
            expected.insert(0, "hd-bbbb.h264.6160-1.part.second");
        }
        assert_eq!(left, expected);
        assert_eq!(removed.files, if cfg!(windows) { 2 } else { 3 });
        drop(open);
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

    /// M6.1626: of the files a build's key keeps, a sound with silence in front goes when the build has not named it
    /// (builds made one for each clip of a track); the one it named stays, and so do the sounds made of them. M6.1642:
    /// so does the part of a sound (builds made one for each trimmed clip of a track of several).
    #[test]
    fn sounds_with_silence_in_front_go_when_no_build_names_them() -> Result<(), Box<dyn Error>> {
        let cache = dir("delayed")?;
        let week = Duration::from_secs(7 * 24 * 60 * 60);
        for name in [
            "aaaa.wav",
            "aaaa.cut0-1000.wav",
            "aaaa.cut1000-.wav",
            "aaaa.beside-12ab.cut1001-2002.wav",
            "aaaa.cut0-1000.ac3",
            "aaaa.cut0-1000.ac3-2.ac3",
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
        let _ = file(&cache, "aaaa.beside-12ab.cut1001-2002.wav");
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
                "aaaa.beside-12ab.cut1001-2002.wav",
                "aaaa.cut0-1000.ac3",
                "aaaa.cut0-1000.ac3-2.ac3",
                "aaaa.delay31f.ac3",
                "aaaa.t30-60.delay48048.ac3-2.ac3",
                "aaaa.t60-90.delay96096.wav",
                "aaaa.wav",
            ]
        );
        assert_eq!(pruned.files, 4);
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

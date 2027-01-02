//! M6.1723: what [`BluRayFlac::probe`] finds of a FLAC file, found once for each file as it is (its path, size and time) and
//! kept, also with the media cache's facts (for the next runs). Finding it opens the file's decoder
//! (`open_decoder`), which read all of the file each time: the window's pass found it at each estimate of a Blu-ray
//! whose title plays a FLAC file whole, and at the start of the Project Preview, which M6.1723's measuring test saw as 7.5
//! times the file in one pass of the window and 33 times in one step (48 MB of a FLAC file of 1.4 MB and 12 seconds):
//! seconds for a long one, again at every edit. Its answer was not kept, also not by the media cache.
//!
//! A thread that does not wait ([`crate::NoWait`]: the window's) does not find it: it is found on a thread of its own, and
//! the thread is told that the file is converted meanwhile (`None`, which the build would do with a FLAC file it cannot take
//! as it is) and that it did not wait ([`crate::note_not_waited`]: the window works its estimate out again on a thread that
//! waits). A thread that waits (the estimate's and the check's, a build's, Transcode Now's, the command line's) and finds it
//! being found waits for that finding rather than read the file again. What could not be found (a file that cannot be
//! decoded, a reading of it that failed on the way, a file that changed meanwhile) is not kept: it is found again for a
//! thread that waits, as before, and not for one that does not (the window looks again and again).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};

use super::BluRayFlac;

/// The fact remembered of a FLAC file ([`crate::media_cache::remember`]): [`CONVERTED`], or the format it goes on a Blu-ray
/// in as it is ([`BluRayFlac::text`]).
const FACT: &str = "blu-ray flac 1";

/// The fact of a FLAC file that a Blu-ray does not take as it is.
const CONVERTED: &str = "-";

/// [`BluRayFlac::probe`] of the file at `path`.
pub(super) fn probe(path: &Path) -> Option<BluRayFlac> {
    let waits = crate::waits_for_answers();
    // (A file that is not there now: none.)
    let slot = slot(path)?;
    let mut found = lock(&slot.found);
    loop {
        match *found {
            Found::Known(known) => return known,
            Found::Finding if waits => {
                found = slot
                    .ended
                    .wait(found)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            Found::Finding => {
                drop(found);
                crate::note_not_waited();
                return None;
            }
            Found::Failed if !waits => return None,
            Found::Unasked | Found::Failed => {
                drop(found);
                match first_look(&slot, path) {
                    Look::Known(known) => return known,
                    Look::NotFlac => return None,
                    Look::Asked => {}
                }
                found = lock(&slot.found);
                if !matches!(*found, Found::Unasked | Found::Failed) {
                    // (Another thread began finding it meanwhile.)
                    continue;
                }
                *found = Found::Finding;
                drop(found);
                let counted = Counted::begin();
                if waits {
                    return find_into(&slot, path, counted);
                }
                find_ahead(&slot, path, counted);
                crate::note_not_waited();
                return None;
            }
        }
    }
}

/// M6.1723: starts finding [`BluRayFlac::probe`] of the file at `path` on a thread of its own when it is a FLAC file and
/// what it finds is not known, in memory or in the media cache; whether it is being found (what the user asks to be checked
/// now waits for it: `disccraft_dvd::still_looked_at`). One that could not be found is found again: the user asks for
/// something to be checked now.
#[must_use]
pub fn look_at_flac(path: &Path) -> bool {
    let Some(slot) = slot(path) else {
        return false;
    };
    let found = *lock(&slot.found);
    match found {
        Found::Known(_) => return false,
        Found::Finding => return true,
        Found::Unasked | Found::Failed => {}
    }
    if !matches!(first_look(&slot, path), Look::Asked) {
        return false;
    }
    let mut found = lock(&slot.found);
    match *found {
        Found::Known(_) => false,
        Found::Finding => true,
        Found::Unasked | Found::Failed => {
            *found = Found::Finding;
            drop(found);
            find_ahead(&slot, path, Counted::begin());
            true
        }
    }
}

/// M6.1723: whether what [`BluRayFlac::probe`] finds of the file at `path` (as it is now) is being found
/// ([`look_at_flac`]).
#[must_use]
pub fn looking_at_flac(path: &Path) -> bool {
    let Some((len, time)) = crate::media_cache::file_stamp(path) else {
        return false;
    };
    let slot = lock(&SLOTS).get(&(path.to_path_buf(), len, time)).cloned();
    slot.is_some_and(|slot| *lock(&slot.found) == Found::Finding)
}

/// M6.1723: whether that of any file is ([`looking_at_flac`]): the window looks again shortly.
#[must_use]
pub fn looking_at_any_flac() -> bool {
    FINDING.load(Ordering::Acquire) > 0
}

/// What is known of a file before it is read through ([`first_look`]).
enum Look {
    /// What [`BluRayFlac::probe`] finds, remembered.
    Known(Option<BluRayFlac>),
    /// It is no FLAC file (or it cannot be opened now: asked again next time).
    NotFlac,
    /// It is a FLAC file to be read.
    Asked,
}

/// What is known of the file at `path` for `slot` without reading it through: remembered (and so known in `slot` from now
/// on), no FLAC file, or one to read.
fn first_look(slot: &Slot, path: &Path) -> Look {
    if let Some(known) = remembered(path) {
        let mut found = lock(&slot.found);
        if matches!(*found, Found::Unasked | Found::Failed) {
            *found = Found::Known(known);
        }
        return Look::Known(known);
    }
    if super::is_flac(path) {
        Look::Asked
    } else {
        Look::NotFlac
    }
}

/// What the media cache's facts remember [`BluRayFlac::probe`] found of the file at `path` as it is now.
fn remembered(path: &Path) -> Option<Option<BluRayFlac>> {
    let text = crate::media_cache::fact(FACT, path)?;
    if text == CONVERTED {
        return Some(None);
    }
    BluRayFlac::from_text(&text).map(Some)
}

/// What is known of one file (as it is) for [`BluRayFlac::probe`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    /// Not asked yet (or the thread that was to find it could not be started).
    Unasked,
    /// A thread finds it.
    Finding,
    /// What it is: `None` when a Blu-ray does not take it as it is.
    Known(Option<BluRayFlac>),
    /// It could not be found.
    Failed,
}

/// Where what is known of one file (as it is) is kept, for every thread that asks of it.
struct Slot {
    found: Mutex<Found>,
    /// Told when a finding of it ends.
    ended: Condvar,
}

/// A file asked about: its path, size and time ([`crate::media_cache::file_stamp`]).
type Key = (PathBuf, u64, u64);

/// The files asked about.
static SLOTS: LazyLock<Mutex<HashMap<Key, Arc<Slot>>>> = LazyLock::new(Mutex::default);

/// How many files are being found ([`looking_at_any_flac`]).
static FINDING: AtomicUsize = AtomicUsize::new(0);

/// How many files are known at the most; past that, all but those being found are forgotten (a few numbers each).
const KEPT_FILES: usize = 10_000;

/// Counts a file being found while it lives ([`FINDING`]): from before its thread is started, so that a window that looks
/// then finds it being found.
struct Counted;

impl Counted {
    fn begin() -> Self {
        let _ = FINDING.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        let _ = FINDING.fetch_sub(1, Ordering::AcqRel);
    }
}

/// `mutex`, locked (also when a thread ended in a panic while it held it: what it holds is set at once).
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where what is known of the file at `path` as it is now is kept; `None` when it is not there.
fn slot(path: &Path) -> Option<Arc<Slot>> {
    let (len, time) = crate::media_cache::file_stamp(path)?;
    let key = (path.to_path_buf(), len, time);
    let mut slots = lock(&SLOTS);
    if slots.len() >= KEPT_FILES && !slots.contains_key(&key) {
        slots.retain(|_, slot| *lock(&slot.found) == Found::Finding);
    }
    let slot = slots.entry(key).or_insert_with(|| {
        Arc::new(Slot {
            found: Mutex::new(Found::Unasked),
            ended: Condvar::new(),
        })
    });
    Some(Arc::clone(slot))
}

/// Finds [`BluRayFlac::probe`] of the file at `path` on this thread for `slot` (counted while it does), remembers it (in the
/// media cache's facts too), and tells the threads that wait for it. A panic of the finding, a reading that failed on the
/// way and a file that changed meanwhile are a file that could not be found.
fn find_into(slot: &Slot, path: &Path, counted: Counted) -> Option<BluRayFlac> {
    let before = (
        crate::read_trouble::failures_for(path),
        crate::media_cache::file_stamp(path),
    );
    let found = if for_tests::read_from_the_file(path) {
        std::panic::catch_unwind(|| BluRayFlac::probe_now(path))
            .ok()
            .flatten()
    } else {
        None
    };
    let after = (
        crate::read_trouble::failures_for(path),
        crate::media_cache::file_stamp(path),
    );
    let found = found.filter(|_| after == before);
    if let Some(known) = found {
        let text = known.map_or_else(|| CONVERTED.to_owned(), BluRayFlac::text);
        crate::media_cache::remember(FACT, path, &text);
    }
    *lock(&slot.found) = found.map_or(Found::Failed, Found::Known);
    slot.ended.notify_all();
    for_tests::found(path);
    drop(counted);
    found.flatten()
}

/// Finds it for `slot` on a thread of its own.
fn find_ahead(slot: &Arc<Slot>, path: &Path, counted: Counted) {
    let (finding, owned) = (Arc::clone(slot), path.to_path_buf());
    let spawned = std::thread::Builder::new()
        .name("disccraft-flac-probe".to_owned())
        .spawn(move || {
            let _ = find_into(&finding, &owned, counted);
        });
    if spawned.is_err() {
        // (No thread: the next asker finds it.)
        *lock(&slot.found) = Found::Unasked;
        slot.ended.notify_all();
    }
}

pub use for_tests::{
    fail_flac_probes_for_tests, flac_probes_for_tests, slow_flac_probes_for_tests,
};

/// M6.1723: what tests change of how a FLAC file is found ([`probe`]): slower (a long file on a hard disk), failing (a drive
/// that went away on the way), and counted. The files of the other tests running beside are not touched (each test names its
/// own).
mod for_tests {
    use std::path::Path;
    use std::sync::{Mutex, PoisonError};
    use std::time::Duration;

    /// The marks whose files are found slower, and by how much.
    static SLOWER: Mutex<Vec<(String, Duration)>> = Mutex::new(Vec::new());
    /// The marks whose files are counted, and how many findings of them ended.
    static COUNTED: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());
    /// The marks whose files cannot be read.
    static FAILING: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Whether the path `path` has `mark` in it.
    fn marked(path: &Path, mark: &str) -> bool {
        path.to_string_lossy().contains(mark)
    }

    /// The file at `path` is about to be read: where a test says so, later (until the delay is over, or the test ends it);
    /// whether it can be read.
    pub(super) fn read_from_the_file(path: &Path) -> bool {
        let started = std::time::Instant::now();
        loop {
            let delay = {
                let slower = SLOWER.lock().unwrap_or_else(PoisonError::into_inner);
                slower
                    .iter()
                    .find(|(mark, _)| marked(path, mark))
                    .map(|(_, delay)| *delay)
            };
            let left = delay.map_or(Duration::ZERO, |delay| {
                delay.saturating_sub(started.elapsed())
            });
            if left.is_zero() {
                break;
            }
            std::thread::sleep(left.min(Duration::from_millis(10)));
        }
        let failing = FAILING.lock().unwrap_or_else(PoisonError::into_inner);
        !failing.iter().any(|mark| marked(path, mark))
    }

    /// A finding of the file at `path` ended.
    pub(super) fn found(path: &Path) {
        let mut counted = COUNTED.lock().unwrap_or_else(PoisonError::into_inner);
        for (mark, count) in counted.iter_mut() {
            if marked(path, mark) {
                *count = count.saturating_add(1);
            }
        }
    }

    /// M6.1723, for tests: the FLAC files whose path has `mark` in it are found `delay` later (a long file on a hard disk); a
    /// zero delay ends it, also for those waiting to be found.
    #[doc(hidden)]
    pub fn slow_flac_probes_for_tests(mark: &str, delay: Duration) {
        let mut slower = SLOWER.lock().unwrap_or_else(PoisonError::into_inner);
        slower.retain(|(known, _)| known != mark);
        if !delay.is_zero() {
            slower.push((mark.to_owned(), delay));
        }
    }

    /// M6.1723, for tests: the FLAC files whose path has `mark` in it cannot be read (`fails`) or can again.
    #[doc(hidden)]
    pub fn fail_flac_probes_for_tests(mark: &str, fails: bool) {
        let mut failing = FAILING.lock().unwrap_or_else(PoisonError::into_inner);
        failing.retain(|known| known != mark);
        if fails {
            failing.push(mark.to_owned());
        }
    }

    /// M6.1723, for tests: how many findings of the FLAC files whose path has `mark` in it have ended since a test first asked
    /// for `mark` (that first ask starts the count and says 0).
    #[doc(hidden)]
    pub fn flac_probes_for_tests(mark: &str) -> u64 {
        let mut counted = COUNTED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, count)) = counted.iter().find(|(known, _)| known == mark) {
            return *count;
        }
        counted.push((mark.to_owned(), 0));
        0
    }
}

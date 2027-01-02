//! Keeping large media quick to work with (ROADMAP M12.13). Opening a long Matroska or MP4 file reads the index of
//! the whole file: seconds for a file of tens of gigabytes, and every question about it (its length, a thumbnail,
//! the disc's size) used to open it again.
//!
//! - An opened source is kept and shared while the program runs ([`crate::source::Source`] opens through
//!   [`slot`]), the last few files.
//! - What a file was found to be (its length and picture size) is remembered, by the file's path, size and time: while
//!   the program runs (M6.1011), and on disk between runs once the application names a folder for it
//!   ([`enable_probe_cache`]). So are, between runs, the indexes craft-media builds of Matroska files and of transport
//!   and program streams.
//! - A file can be opened ahead on a thread of its own ([`warm`]) while the caller asks [`probe_ready`] instead
//!   of waiting.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use crate::source::Source;

/// How many opened sources that hold pictures are kept ([`Source::has_shown`]), and how many are kept however much they hold.
pub(crate) const MAX_OPEN: usize = 8;
/// M6.1486: the most opened sources kept, of files that were only asked what they are: each is a file the system has open (a
/// program on macOS may have 256).
const MOST_OPEN: usize = 64;
/// M6.1486: the memory that the tables of the opened sources kept may take, bytes ([`table_of`]).
const ROOM: u64 = 256 << 20;
/// The most files kept open for one that asks about them again ([`WANTED`]).
const MOST_WANTED: usize = 4;
/// The most remembered facts; the oldest are dropped when the file is next loaded. M6.1519: 20,000 (it was 4,000): a file
/// has five of them or more, and of a project of 1,000 files the facts of 600 were dropped at each start, which opened
/// them again.
const MAX_FACTS: usize = 20_000;

/// A file as it is now: its path, size and modification time.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FileKey {
    path: PathBuf,
    len: u64,
    modified_nanos: u128,
    /// M6.1449: whether its sound that moved to another PID is heard as one (`crate::moved_sound`): what is kept of it
    /// while the program runs is kept apart from what is of the file's streams as they are.
    joined: bool,
}

thread_local! {
    /// The files this thread has looked at while a [`OneLook`] is held.
    static LOOKED_AT: RefCell<Option<HashMap<PathBuf, Option<FileKey>>>> = const { RefCell::new(None) };
    /// How many times this thread has asked the system what a file is ([`file_stats`]).
    static STATS: Cell<u64> = const { Cell::new(0) };
    /// M6.1431: the number of the [`OneLook`] this thread holds ([`OneLook::current`]).
    static LOOK: Cell<Option<u64>> = const { Cell::new(None) };
    /// M6.1539: whether each path asked about while a [`OneLook`] is held is a file ([`is_a_file`]).
    static FILES: RefCell<HashMap<PathBuf, bool>> = RefCell::new(HashMap::new());
}

/// M6.1431: how many [`OneLook`]s have begun in this process (each is numbered by it).
static LOOKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// M6.1412: how many times this thread has asked the system for a media file's size and time (a stat), for tests and
/// measures: on a network drive or a disk that has gone to sleep one can take seconds, and the window's thread is to ask
/// none in a pass once the files are read.
#[must_use]
pub fn file_stats() -> u64 {
    STATS.get()
}

/// `std::fs::metadata` of `path`, counted ([`file_stats`]).
pub(crate) fn stat(path: &Path) -> Option<std::fs::Metadata> {
    STATS.set(STATS.get().saturating_add(1));
    std::fs::metadata(path).ok()
}

/// While one is held, this thread looks only once at whether a media file has changed (M6.1011). Held by a question
/// about a whole project, which no file changes in the middle of: the project check asked the system 9,000 times about
/// 300 files.
#[derive(Debug)]
pub struct OneLook {
    /// Whether it began the look (one inside another does not).
    began: bool,
}

impl OneLook {
    /// Starts the look; it ends when this is dropped.
    #[must_use]
    pub fn new() -> Self {
        let began = LOOKED_AT.with_borrow_mut(|looked| {
            let began = looked.is_none();
            if began {
                *looked = Some(HashMap::new());
            }
            began
        });
        if began {
            LOOK.set(Some(
                LOOKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            ));
        }
        Self { began }
    }

    /// M6.1431: the number of the look this thread holds, one of its own for each (one inside another is that one's);
    /// `None` without one. What is worked out of a whole project can be kept while it is the same: the estimate and the
    /// check that the window makes together asked the same of the project and its files (half a minute for 1,000 files).
    #[must_use]
    pub fn current() -> Option<u64> {
        LOOK.get()
    }

    /// M6.1441: what the look this thread holds has seen of the files so far, for other threads to go on looking at them
    /// as this one did ([`CarriedLook::hold`]); `None` without a look. A question about a whole project shared out among
    /// threads asks each file once on each, and sees it as the thread that shared it out saw it.
    #[must_use]
    pub fn carried() -> Option<CarriedLook> {
        let number = LOOK.get()?;
        let looked = LOOKED_AT.with_borrow(Clone::clone)?;
        Some(CarriedLook { number, looked })
    }
}

/// M6.1441: a [`OneLook`] taken to another thread ([`OneLook::carried`]).
#[derive(Clone, Debug)]
pub struct CarriedLook {
    /// The look's number ([`OneLook::current`]).
    number: u64,
    /// What it had seen of the files.
    looked: HashMap<PathBuf, Option<FileKey>>,
}

impl CarriedLook {
    /// Has this thread hold the look carried until what this gives is dropped: the files are as that look saw them, and
    /// its number is this thread's ([`OneLook::current`]). A thread that holds a look of its own goes on with that.
    #[must_use]
    pub fn hold(&self) -> OneLook {
        let began = LOOKED_AT.with_borrow_mut(|looked| {
            let began = looked.is_none();
            if began {
                *looked = Some(self.looked.clone());
            }
            began
        });
        if began {
            LOOK.set(Some(self.number));
        }
        OneLook { began }
    }
}

impl Default for OneLook {
    fn default() -> Self {
        Self::new()
    }
}

/// How many files not seen yet [`look_at_files`] looks at on threads of their own, at the least.
const MANY_FILES: usize = 64;
/// And on how many threads at the most (on this PC the system said what 1,000 files are in 22 to 35 ms on one thread, 7 to
/// 10 on 4, as long on 8).
const LOOKERS: usize = 4;

/// M6.1519: has the look this thread holds ([`OneLook`]) see the files `paths`, those it has not seen yet looked at a few at a
/// time on threads of their own when there are [`MANY_FILES`] of them; nothing without a look (each is looked at when it is
/// asked about, as it is then). The system takes some 25 µs to say what a file is on this PC, and `asset.pending`, which the
/// window asks in its passes while a project's files are read and once after each edit, looked at each of them one after
/// another: 25 ms of each such pass for 1,000 files (50 ms with their GOPs').
pub fn look_at_files<'a>(paths: impl IntoIterator<Item = &'a Path>) {
    let unseen: Vec<&Path> = LOOKED_AT.with_borrow(|looked| {
        let Some(looked) = looked.as_ref() else {
            return Vec::new();
        };
        let mut unseen: Vec<&Path> = paths
            .into_iter()
            .filter(|path| !looked.contains_key(*path))
            .collect();
        unseen.sort_unstable();
        unseen.dedup();
        unseen
    });
    if unseen.len() < MANY_FILES {
        return;
    }
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let part = unseen.len().div_ceil(threads.clamp(1, LOOKERS));
    let look = |paths: &[&Path]| -> Vec<(PathBuf, Option<FileKey>)> {
        paths
            .iter()
            .map(|path| (path.to_path_buf(), FileKey::now(path)))
            .collect()
    };
    let before = STATS.get();
    let seen: Vec<(PathBuf, Option<FileKey>)> = std::thread::scope(|scope| {
        let parts: Vec<_> = unseen
            .chunks(part.max(1))
            .map(|paths| {
                let looker = std::thread::Builder::new().name("disccraft-look".to_string());
                (paths, looker.spawn_scoped(scope, move || look(paths)))
            })
            .collect();
        // (A part whose thread could not be started, or ended without its answer, is looked at here.)
        parts
            .into_iter()
            .flat_map(|(paths, looker)| match looker.map(|looker| looker.join()) {
                Ok(Ok(seen)) => seen,
                _ => look(paths),
            })
            .collect()
    });
    // (All asked by this thread, [`file_stats`]: those looked at here are counted already.)
    let asked = u64::try_from(seen.len()).unwrap_or(u64::MAX);
    STATS.set(before.saturating_add(asked));
    LOOKED_AT.with_borrow_mut(|looked| {
        if let Some(looked) = looked {
            for (path, key) in seen {
                let _ = looked.entry(path).or_insert(key);
            }
        }
    });
}

/// M6.1539: the size and the time (nanoseconds since 1970: 0 when the system does not say, `u64::MAX` past 2554) of the
/// file at `path`, `None` when it cannot be read: during a [`OneLook`] as the look first saw it (the system is asked once
/// in the look), else as it is now. What is remembered of a file by its size and time is asked by them again and again
/// in a project's check: of 1,000 H.264 files on a Blu-ray, half of a check asked again was the system saying them.
#[must_use]
pub fn file_stamp(path: &Path) -> Option<(u64, u64)> {
    let held = LOOKED_AT.with_borrow(Option::is_some);
    let (len, nanos) = if held {
        FileKey::of(path)?.stamp()
    } else {
        // (Not counted in [`file_stats`], as what asked it before was not.)
        let metadata = std::fs::metadata(path).ok()?;
        let modified = metadata.modified().ok();
        let since = modified.and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
        (metadata.len(), since.map_or(0, |since| since.as_nanos()))
    };
    Some((len, u64::try_from(nanos).unwrap_or(u64::MAX)))
}

/// M6.1779: a file's size and time before it is read ([`file_stamp`]), so that what the reading finds of it is remembered only
/// when the file is still so once it is read ([`Before::still`]). A fact is remembered by the file's size and time when it is
/// remembered: of a recording still being written, which grows while it is read, what was found of it when it was shorter
/// was remembered as of the longer file (the pictures and the sound of the part written meanwhile not looked at), and was
/// taken for it in the next runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Before(Option<(u64, u64)>);

impl Before {
    /// The file at `path` as it is now.
    pub(crate) fn of(path: &Path) -> Self {
        let before = Self(file_stamp(path));
        changes::happen(path);
        before
    }

    /// Whether the file at `path` is still as it was: what was found of it may be remembered. (What the reading found is
    /// the caller's for this question either way.)
    pub(crate) fn still(self, path: &Path) -> bool {
        self.0.is_some() && file_stamp(path) == self.0
    }
}

pub use changes::change_files_while_read_for_tests;

/// M6.1779, for tests: the files that change while they are read ([`Before`]).
mod changes {
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, PoisonError};

    /// Whether a test asked for any ([`CHANGES`]): the others do not look.
    static ANY: AtomicBool = AtomicBool::new(false);

    /// The marks of the paths of the files that change, and how.
    static CHANGES: Mutex<Vec<(String, fn(&Path))>> = Mutex::new(Vec::new());

    /// Changes the file at `path` as a test asks, if it does.
    pub(super) fn happen(path: &Path) {
        if !ANY.load(Ordering::Acquire) {
            return;
        }
        let text = path.to_string_lossy();
        let change = CHANGES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(mark, _)| text.contains(mark.as_str()))
            .map(|(_, change)| *change);
        if let Some(change) = change {
            change(path);
        }
    }

    /// M6.1779, for tests: each time a reading of a file whose path has `mark` in it begins (one whose findings are
    /// remembered of the file), `change` changes the file (as a recording still being written grows while it is read);
    /// `None` ends it.
    #[doc(hidden)]
    pub fn change_files_while_read_for_tests(mark: &str, change: Option<fn(&Path)>) {
        let mut changes = CHANGES.lock().unwrap_or_else(PoisonError::into_inner);
        changes.retain(|(known, _)| known != mark);
        if let Some(change) = change {
            changes.push((mark.to_owned(), change));
            ANY.store(true, Ordering::Release);
        }
    }
}

/// M6.1539: whether `path` is a file (as [`Path::is_file`]): during a [`OneLook`] as the system first said it in the look
/// on this thread, else as it is now. A project's check asks it of each asset for each part of the project it checks
/// alone (what nothing leads to): a quarter of a check asked again of 1,000 files was the system saying them.
/// (Not counted in [`file_stats`], as `Path::is_file` was not.)
#[must_use]
pub fn is_a_file(path: &Path) -> bool {
    if LOOK.get().is_none() {
        return path.is_file();
    }
    if let Some(known) = FILES.with_borrow(|files| files.get(path).copied()) {
        return known;
    }
    let is = path.is_file();
    FILES.with_borrow_mut(|files| {
        let _ = files.insert(path.to_path_buf(), is);
    });
    is
}

impl Drop for OneLook {
    fn drop(&mut self) {
        if self.began {
            LOOKED_AT.set(None);
            LOOK.set(None);
            FILES.with_borrow_mut(HashMap::clear);
        }
    }
}

impl FileKey {
    /// The key of `path`; `None` when it cannot be read. (During a [`OneLook`], as it was when it was first asked.)
    pub(crate) fn of(path: &Path) -> Option<Self> {
        let known = LOOKED_AT.with_borrow(|looked| looked.as_ref()?.get(path).cloned());
        known.unwrap_or_else(|| {
            let key = Self::now(path);
            LOOKED_AT.with_borrow_mut(|looked| {
                if let Some(looked) = looked {
                    let _ = looked.insert(path.to_path_buf(), key.clone());
                }
            });
            key
        })
    }

    fn now(path: &Path) -> Option<Self> {
        let metadata = stat(path)?;
        let modified_nanos = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_nanos());
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        Some(Self {
            joined: crate::moved_sound::is_joined_file(&path),
            path,
            len: metadata.len(),
            modified_nanos,
        })
    }

    /// M6.1519: the file's size and time (nanoseconds since 1970; 0 when the system does not say).
    pub(crate) fn stamp(&self) -> (u64, u128) {
        (self.len, self.modified_nanos)
    }

    /// M6.1660: the file's whole path.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// M6.1477: the file whether or not its sound that moved is heard as one, for what is the same either way.
    pub(crate) fn apart(self) -> Self {
        Self {
            joined: false,
            ..self
        }
    }

    /// One line of text for the key (`None` when the path has a tab or a line break).
    pub(crate) fn text(&self) -> Option<String> {
        let path = self.path.to_str()?;
        if path.contains(['\t', '\n', '\r']) {
            return None;
        }
        Some(format!("{path}\t{}\t{}", self.len, self.modified_nanos))
    }
}

/// Where one file's opened source is kept: empty until it has been opened. Opening holds the slot, so a second
/// caller waits for the first instead of opening the file again.
pub(crate) type Slot = Arc<Mutex<Option<Source>>>;

static OPEN: Mutex<Vec<(FileKey, Slot)>> = Mutex::new(Vec::new());

/// The most opened sources kept: [`MOST_OPEN`], unless a test says fewer.
static MOST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(MOST_OPEN);

/// M6.1486, for tests of what is remembered of files that are no longer open: only [`MAX_OPEN`] stay open in this process, as
/// of files whose pictures were read.
#[doc(hidden)]
pub fn few_files_stay_open_for_tests() {
    MOST.store(MAX_OPEN, std::sync::atomic::Ordering::Relaxed);
}

/// M6.1486: about how much memory the table of the pictures and sound of `source` takes, bytes: 20 MB for an hour of a
/// transport or program stream or a Matroska file (measured), 12 for an MP4 file; taken as 24, and 4 at the least.
fn table_of(source: &Source) -> u64 {
    let ticks = u64::try_from(source.info().duration.0).unwrap_or(0);
    let hour = u64::try_from(crate::TICKS_PER_SECOND)
        .unwrap_or(1)
        .saturating_mul(3600)
        .max(1);
    let mb = (ticks / (hour / 1024)).saturating_mul(24) / 1024;
    mb.max(4) << 20
}

/// M6.1486: which of the opened sources to let go of next, if any: of `open`, the least recently used first, each whether it
/// holds pictures and how much its table takes (`None`: it is being opened, and stays), and whether it is [`WANTED`]. The last
/// [`MAX_OPEN`] stay. Of the others, one that holds pictures goes while more than [`MAX_OPEN`] do; any while there are more than
/// `most`, or their tables take more than [`ROOM`]. One wanted goes when no other can.
fn to_let_go(open: &[(Option<(bool, u64)>, bool)], most: usize) -> Option<usize> {
    if open.len() <= MAX_OPEN {
        return None;
    }
    let holds_pictures = |one: &Option<(bool, u64)>| one.is_some_and(|(shown, _)| shown);
    let shown = open.iter().filter(|(one, _)| holds_pictures(one)).count();
    let tables = open.iter().filter_map(|(one, _)| Some(one.as_ref()?.1));
    let is_full = open.len() > most || tables.fold(0, u64::saturating_add) > ROOM;
    if !is_full && shown <= MAX_OPEN {
        return None;
    }
    // (The last is the one asked for now.)
    let others = open.get(..open.len().saturating_sub(1))?;
    let first = |wanted: bool| {
        others.iter().position(|(one, is_wanted)| {
            (is_full && one.is_some() || holds_pictures(one)) && (wanted || !*is_wanted)
        })
    };
    first(false).or_else(|| first(true))
}

/// M6.1419: the last files opened ahead for their pictures ([`warm_to_show`]), the last last, at most [`MOST_WANTED`]: the
/// window asks for them again without waiting, and its pictures are made only of a file that is open. While other files
/// are opened, these are let go last: once a project's files were read, the window's check and transcode status opened all
/// of them again, more than stay open, and the window found its file let go again in every pass, and asked for it again.
static WANTED: Mutex<VecDeque<FileKey>> = Mutex::new(VecDeque::new());

/// The file `key` is opened ahead for its pictures ([`WANTED`]).
fn want(key: &FileKey) {
    let Ok(mut wanted) = WANTED.lock() else {
        return;
    };
    wanted.retain(|other| other != key);
    wanted.push_back(key.clone());
    while wanted.len() > MOST_WANTED {
        let _ = wanted.pop_front();
    }
}

/// The slot of the file `key`, the most recently used last; the least recently used are dropped as [`to_let_go`] says (whoever
/// still holds the source of one keeps it), M6.1419: one opened ahead for its pictures ([`WANTED`]) after the others. M6.1486:
/// the last 8 were kept, whatever was asked of them, and the build of a Blu-ray Disc of 12 opened each 3 to 5 times.
pub(crate) fn slot(key: &FileKey) -> Slot {
    let Ok(mut open) = OPEN.lock() else {
        return Arc::new(Mutex::new(None));
    };
    // M6.1490: one open already lets others go too: a timeline of 30 clips, all open since they were read, was played, and each
    // kept its decoder and pictures.
    let slot = if let Some(at) = open.iter().position(|(other, _)| other == key) {
        let entry = open.remove(at);
        let slot = Arc::clone(&entry.1);
        open.push(entry);
        slot
    } else {
        let slot: Slot = Arc::new(Mutex::new(None));
        open.push((key.clone(), Arc::clone(&slot)));
        slot
    };
    if open.len() > MAX_OPEN {
        let wanted = WANTED
            .lock()
            .map(|wanted| wanted.clone())
            .unwrap_or_default();
        let most = MOST.load(std::sync::atomic::Ordering::Relaxed);
        loop {
            let held: Vec<(Option<(bool, u64)>, bool)> = open
                .iter()
                .map(|(other, slot)| {
                    // (Locked while it is opened. An empty one could not be opened, or is about to be: several are asked for at
                    // once by a disc's estimate, and one let go of before it is opened would be opened again.)
                    let held = slot.try_lock().ok().map(|source| {
                        let source = source.as_ref();
                        source.map_or((false, 0), |source| (source.has_shown(), table_of(source)))
                    });
                    (held, wanted.contains(other))
                })
                .collect();
            let Some(at) = to_let_go(&held, most).filter(|at| *at < open.len()) else {
                break;
            };
            let _ = open.remove(at);
        }
    }
    slot
}

/// Lets the opened source of the file at `path` go (M6.1046: a still of many megapixels, which is decoded whole: eight
/// of 48 megapixels kept 1.2 GB).
pub(crate) fn let_go(path: &Path) {
    let Some(key) = FileKey::of(path) else {
        return;
    };
    if let Ok(mut open) = OPEN.lock() {
        open.retain(|(other, _)| *other != key);
    }
}

/// M6.1563: lets the opened sources of the files `keys` go whose readers hold pictures ([`Source::has_shown`]), but for those
/// the window opened ahead for its pictures ([`WANTED`]). What still reads one keeps it until it is done; asked for again, it
/// is opened again (its index is remembered). Returns those that were being opened or taken just then, to be let go of
/// the next time.
pub(crate) fn let_go_of_pictures(keys: &[FileKey]) -> Vec<FileKey> {
    let mut busy = Vec::new();
    if keys.is_empty() {
        return busy;
    }
    let wanted = WANTED
        .lock()
        .map(|wanted| wanted.clone())
        .unwrap_or_default();
    let mut gone = Vec::new();
    if let Ok(mut open) = OPEN.lock() {
        open.retain(|(key, slot)| {
            if !keys.contains(key) || wanted.contains(key) {
                return true;
            }
            let Ok(mut source) = slot.try_lock() else {
                busy.push(key.clone());
                return true;
            };
            if !source.as_ref().is_some_and(Source::has_shown) {
                return true;
            }
            gone.extend(source.take());
            false
        });
    }
    drop(gone);
    busy
}

/// M6.1563: whether an opened source of `path` holds pictures ([`Source::has_shown`]): what a build, Transcode Now and
/// File ▸ Render let go of when they end, of the files they converted (`let_go_of_converted_pictures`). One being
/// opened is not told.
#[must_use]
pub fn media_holds_pictures(path: &Path) -> bool {
    let Some(key) = FileKey::of(path) else {
        return false;
    };
    let Ok(open) = OPEN.lock() else {
        return false;
    };
    open.iter()
        .find(|(other, _)| *other == key)
        .is_some_and(|(_, slot)| {
            slot.try_lock()
                .is_ok_and(|source| source.as_ref().is_some_and(Source::has_shown))
        })
}

/// M6.1427: closes the media file `path` when it is kept open (the project that used it was closed): until DiscCraft quit, its
/// folder could not be moved or renamed, nor its drive ejected. What still reads it keeps it until it is done; asked for
/// again, it is opened again. By its path alone, whatever its size and time: the file is not looked at (on a network drive
/// or a disk gone to sleep that can take seconds, and a project closed may have hundreds).
pub fn close_media(path: &Path) {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let_go_by_path(&path);
    note_closed(path);
}

/// The opened sources of the file `path` (a whole path), let go by its path alone ([`close_media`]).
fn let_go_by_path(path: &Path) {
    if let Ok(mut open) = OPEN.lock() {
        open.retain(|(other, _)| other.path != path);
    }
}

/// M6.1733: lets the opened sources of the media file `path` go when it was closed since [`closes_so_far`] said `since`
/// ([`closed_since`]): what was opened for something asked before that close, and only after it, as a busy computer let it,
/// once it is done with it. What still reads it keeps it until it is done; asked for again, it is opened again.
///
/// M6.1739: it is not a close of its own. It was ([`close_media`]), and so each of the file's players made before it (a
/// menu's loop made ready to come next, the Monitor going from place to place) let go of it again as it ended, and the
/// next ones made before that: a file closed once (its project closed, the project preview closed, a build or Transcode Now
/// ended with the build's cache) was let go of and opened anew again and again while it played, and the closes kept
/// ([`MOST_CLOSES`]) were used up by those.
pub fn let_go_if_closed(since: u64, path: &Path) {
    if closed_since(since, path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let_go_by_path(&path);
    }
}

/// M6.1733: the closes of [`close_media`] and [`close_media_in`], the last [`MOST_CLOSES`], each numbered ([`closes_so_far`]) with
/// the file or the folder it closed: what was opened for something asked before a close of it, and only after it (on a busy
/// computer, a player's thread that opened its file once the player was let go), is let go of again ([`closed_since`]).
static CLOSES: Mutex<VecDeque<(u64, PathBuf)>> = Mutex::new(VecDeque::new());
/// M6.1733: how many closes there have been ([`CLOSES`]).
static CLOSED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// M6.1733: how many closes [`CLOSES`] keeps (a project closed closes each of its files, hundreds of them).
const MOST_CLOSES: usize = 4096;

/// M6.1733: notes a close of `path` (a file, or a folder and what is in it) ([`CLOSES`]).
fn note_closed(path: PathBuf) {
    let mut closes = CLOSES.lock().unwrap_or_else(PoisonError::into_inner);
    let at = CLOSED.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
    closes.push_back((at, path));
    while closes.len() > MOST_CLOSES {
        let _ = closes.pop_front();
    }
}

/// M6.1733: how many closes of media files kept open there have been ([`close_media`], [`close_media_in`]): what asks for a file
/// to be opened takes it, and lets the file go again once it is done with it, if [`closed_since`] says a close of it came
/// since.
#[must_use]
pub fn closes_so_far() -> u64 {
    CLOSED.load(std::sync::atomic::Ordering::Acquire)
}

/// M6.1733: whether the media file `path` was closed (by its path, or a folder it is in) since [`closes_so_far`] said `since`:
/// what was opened for something asked before that, and is open now, is let go of again ([`close_media`]). A player's thread
/// that opened its file only after the project preview closed the files of the build's cache, as a busy computer let it,
/// kept the file open until DiscCraft quit, and on Windows its folder could not be renamed, moved or deleted.
#[must_use]
pub fn closed_since(since: u64, path: &Path) -> bool {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let closes = CLOSES.lock().unwrap_or_else(PoisonError::into_inner);
    closes
        .iter()
        .rev()
        .take_while(|(at, _)| *at > since)
        .any(|(_, closed)| path.starts_with(closed))
}

/// M6.1673: closes the media files kept open in the folder `folder` and in the folders inside it, as [`close_media`] does
/// (by their paths alone): the files of a build's cache that DiscCraft read (the black a build made for a sound alone, the
/// menus rendered there that the project preview played) stayed open until it quit, and on Windows no folder can be renamed
/// or moved while a file in it is open: Save As did not take the project's transcodes along (the next build converted them
/// again), and the cache's folder, and the output folder with the cache of a project not saved yet in it, could not be moved
/// or deleted. What still reads one keeps it until it is done; asked for again, it is opened again.
pub fn close_media_in(folder: &Path) {
    let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
    let gone: Vec<(FileKey, Slot)> = {
        let Ok(mut open) = OPEN.lock() else {
            return;
        };
        let (gone, kept) = std::mem::take(&mut *open)
            .into_iter()
            .partition(|(key, _)| key.path.starts_with(&folder));
        *open = kept;
        gone
    };
    note_closed(folder);
    // (Let go of with the list not held: a source's decoder may take a moment to end.)
    drop(gone);
}

/// Whether `path` is open already (not being opened: that is not ready yet).
fn is_open(path: &Path) -> bool {
    FileKey::of(path).is_some_and(|key| is_open_file(&key))
}

/// [`is_open`] of the file `key`.
fn is_open_file(key: &FileKey) -> bool {
    let Ok(open) = OPEN.lock() else {
        return false;
    };
    open.iter()
        .find(|(other, _)| other == key)
        .is_some_and(|(_, slot)| slot.try_lock().is_ok_and(|source| source.is_some()))
}

/// The remembered facts, and the file they are kept in between runs (`None` until [`enable_probe_cache`] names its
/// folder).
#[derive(Default)]
struct Facts {
    file: Option<PathBuf>,
    values: HashMap<String, String>,
    /// M6.1519: the lines of the facts kept since they were last written to `file` ([`write_kept`]).
    unwritten: Vec<String>,
    /// M6.1634: the keys of the facts found while their file could not be read ([`may_be_remembered`]): kept while the
    /// program runs, so that what asks for them does not find them out over and over, but not written to `file`, and
    /// found out again once the file can be read. M6.1640: and of those found of a file reading of which failed on the way.
    unsure: HashMap<String, Doubt>,
}

/// Why a fact is not written to the facts' file ([`Facts::unsure`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doubt {
    /// M6.1634: the file could not be read when it was kept: it is given while it cannot, and found out again once it can.
    Unread,
    /// M6.1640: reading the file failed in this run ([`crate::read_trouble`]), the last time as of `failure`. It is given
    /// until `until`, then found out again, at most once each `wait`; `until` is `None` once it was found out again with no
    /// failure since: it is given while the program runs.
    Failed {
        failure: u64,
        until: Option<std::time::Instant>,
        wait: Duration,
    },
}

/// How a fact is kept ([`keep`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kept {
    /// Written to the facts' file.
    Sure,
    /// [`Doubt::Unread`].
    Unread,
    /// [`Doubt::Failed`], as of the failure numbered so.
    Failed(u64),
}

/// M6.1640: how long a fact found of a file reading of which failed is given before it is found out again, the first time
/// ([`Doubt::Failed`]); each time a reading fails again in the meantime, twice as long, up to [`MOST_FAILED_WAIT`]. A
/// network that went comes back in seconds or minutes; a disk with a place it cannot read fails each time, and each time
/// may be a reading of all of a long file.
const FAILED_WAIT: Duration = Duration::from_secs(10);

/// M6.1640: the longest wait of [`FAILED_WAIT`].
pub(crate) const MOST_FAILED_WAIT: Duration = Duration::from_secs(60 * 60);

/// M6.1011: kept without a folder too (the command line, the MCP server): only [`MAX_OPEN`] files stay open, and a
/// project of more had each of them read again for every question, hundreds of times for one check.
static FACTS: LazyLock<Mutex<Facts>> = LazyLock::new(Mutex::default);

/// M6.1519: held by the thread that writes the facts kept to their file ([`write_kept`]), one thread at a time, in the order
/// they were kept, without [`FACTS`] held meanwhile. The file was opened and written with them held, and the window's thread
/// waited for that to ask what was known (`asset.pending` in its passes): a third of the 4.4 s that it stood still while it
/// opened a project of 1,000 files on this PC, the threads that opened them keeping what they found.
static WRITING: Mutex<()> = Mutex::new(());

/// Remembers what media files were found to be (length, picture size, thumbnails) in `dir` from now on, between
/// runs of the program. Without this call nothing is written (tests and one-off tools), and what is found is known
/// until the program ends.
pub fn enable_probe_cache(dir: &Path) {
    // M6.1457: a folder that cannot be made or written is not used, without a word (the command line uses the
    // application's): what is found is known until the program ends, and sound taken out of a transport stream goes to
    // the temporary folder, as without one. (Taken out into a folder it could not write, it was not there.)
    if std::fs::create_dir_all(dir).is_err() || !can_write(dir) {
        return;
    }
    if may_write() {
        tidy_at_start(dir, std::time::SystemTime::now());
    }
    let file = dir.join("media-facts.tsv");
    // M6.997: one damaged byte costs its own line, not every file's facts.
    let bytes = std::fs::read(&file).unwrap_or_default();
    // M6.1566: nor is the last line taken when it does not end: it was cut where the disk was full or the program was
    // killed (or another program writes it now), and what is left of its value may be another (a length of 5400 seconds
    // cut to 54, a GOP of 18 pictures to 1). It was taken as it was, in each run until another line was added to it.
    let ended = bytes.iter().rposition(|byte| *byte == b'\n');
    let whole = ended.and_then(|end| bytes.get(..=end)).unwrap_or_default();
    // (The next line written starts on a line of its own.)
    let mut unwritten = Vec::new();
    if whole.len() < bytes.len() {
        unwritten.push("\n".to_owned());
    }
    let mut lines: Vec<(String, String)> = String::from_utf8_lossy(whole)
        .lines()
        .filter_map(|line| {
            let (key, value) = line.rsplit_once('\t')?;
            Some((key.to_string(), value.to_string()))
        })
        .collect();
    if lines.len() > MAX_FACTS {
        // Rewritten with the newest half.
        lines = lines.split_off(lines.len().saturating_sub(MAX_FACTS / 2));
        let text: String = lines
            .iter()
            .map(|(key, value)| format!("{key}\t{value}\n"))
            .collect();
        // M6.1457: written whole under another name first. (Written in place, a line another program added meanwhile,
        // the application and the command line keeping one cache, could go into the middle of it.)
        write_whole(&file, text.as_bytes());
    }
    if let Ok(mut facts) = FACTS.lock() {
        *facts = Facts {
            file: Some(file),
            values: lines.into_iter().collect(),
            unwritten,
            unsure: HashMap::new(),
        };
    }
    // M12.27: the sample tables of Matroska files are kept here too, so a large MKV is not scanned again each
    // run (craft-media reads most of the file to build them).
    craft_media::matroska::set_index_store(Some(std::sync::Arc::new(IndexFiles {
        dir: dir.join(MKV_INDEX_DIR),
    })));
    // M12.31: and the indexes of transport and program streams (`.m2ts`, `.ts`, `.mpg`, `.vob`), which
    // craft-media builds by reading the whole file.
    craft_media::mpegts::set_index_store(Some(std::sync::Arc::new(IndexFiles {
        dir: dir.join(TS_INDEX_DIR),
    })));
}

/// The name of the file [`can_write`] makes (as a part).
const WRITTEN: &str = "written";

/// Whether a file can be made in the folder `dir` (one is made and taken away again).
fn can_write(dir: &Path) -> bool {
    let probe = disccraft_project::part_of(&dir.join(WRITTEN));
    let written = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    written
}

/// Writes `bytes` to `file` under another name first, then puts it in place (M6.1457: the application and the command
/// line may keep one cache at the same time, and one of them reads what the other writes); nothing on an error.
fn write_whole(file: &Path, bytes: &[u8]) {
    let part = disccraft_project::part_of(file);
    if std::fs::write(&part, bytes).is_err() || disccraft_project::finish_file(&part, file).is_err()
    {
        let _ = std::fs::remove_file(&part);
    }
}

/// M6.1457: how many [`NoCacheWrites`] are held.
static UNWRITTEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// M6.1457: while one is held, on any thread, nothing is written to the probe cache's folder: what is found is known
/// until the program ends, as without a folder, and sound taken out of a transport stream goes to the temporary folder.
/// What is kept there is read as before. A tool that says it changes nothing holds one (the MCP server's
/// `disccraft_inspect`).
#[derive(Debug)]
pub struct NoCacheWrites(());

impl NoCacheWrites {
    /// Holds writes back until this is dropped.
    #[must_use]
    pub fn new() -> Self {
        let _ = UNWRITTEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Self(())
    }
}

impl Default for NoCacheWrites {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for NoCacheWrites {
    fn drop(&mut self) {
        let _ = UNWRITTEN.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Whether the probe cache's folder may be written now ([`NoCacheWrites`]).
fn may_write() -> bool {
    UNWRITTEN.load(std::sync::atomic::Ordering::SeqCst) == 0
}

/// The probe cache's folder, when it may be written now ([`NoCacheWrites`]).
pub(crate) fn writable_cache_dir() -> Option<PathBuf> {
    cache_dir().filter(|_| may_write())
}

/// The folder in the probe cache the Matroska indexes are kept in.
const MKV_INDEX_DIR: &str = "mkv-index";
/// The folder in the probe cache the transport and program stream indexes are kept in.
const TS_INDEX_DIR: &str = "ts-index";
/// The most bytes the indexes of one folder take: past it, the least lately used go.
const INDEX_BYTES: u64 = 1 << 30;
/// M6.1691: how long ago an index is written before a read makes it used now: the indexes go least lately used first
/// ([`IndexFiles::trim_to`]), and a day is as near as that needs to be told (an index read again within it is left as it is,
/// not written every time it is read).
const INDEX_USED_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// Indexes craft-media keeps between runs (its index stores: Matroska, M12.27; MPEG-2 transport and program
/// streams, M12.31), a file each in `dir`, named by the key craft-media gives (the file's length and hashes of
/// its start and end).
struct IndexFiles {
    dir: PathBuf,
}

impl IndexFiles {
    /// The file of `key`, when the key is one craft-media makes (letters, digits and dashes).
    fn file(&self, key: &str) -> Option<PathBuf> {
        (!key.is_empty()
            && key.len() <= 96
            && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .then(|| self.dir.join(format!("{key}.idx")))
    }

    /// Takes the least lately used indexes away until they take at most [`INDEX_BYTES`].
    fn trim(&self) {
        self.trim_to(INDEX_BYTES);
    }

    /// Takes the least lately used indexes away until they take at most `most` bytes. M6.1691: by the time of each file
    /// itself (not its folder's entry, which on Windows keeps the time a file was opened with while it is open, M6.1686),
    /// which [`IndexFiles::load_index`] makes now: they went least lately written first, so that one read every run but
    /// written long ago went before one written since and not read again (and the whole file it indexes was read again
    /// the next time it was opened).
    fn trim_to(&self, most: u64) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                let meta = std::fs::symlink_metadata(&path).ok()?;
                (meta.is_file() && path.extension().is_some_and(|ext| ext == "idx")).then(|| {
                    (
                        meta.modified().ok().unwrap_or(std::time::UNIX_EPOCH),
                        meta.len(),
                        path,
                    )
                })
            })
            .collect();
        let mut total: u64 = files.iter().map(|(_, len, _)| *len).sum();
        files.sort();
        for (_, len, path) in files {
            if total <= most {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }

    /// The index saved under `key`; M6.1691: one older than [`INDEX_USED_AFTER`] is used now ([`IndexFiles::trim_to`]).
    fn load_index(&self, key: &str) -> Option<Vec<u8>> {
        let file = self.file(key)?;
        let index = std::fs::read(&file).ok()?;
        let old = std::fs::symlink_metadata(&file)
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| std::time::SystemTime::now().duration_since(modified).ok())
            .is_some_and(|age| age > INDEX_USED_AFTER);
        if old && may_write() {
            crate::temp_cache::used(&file);
        }
        Some(index)
    }

    /// Keeps `index` under `key` (written whole under another name first), then trims the folder.
    fn save_index(&self, key: &str, index: &[u8]) {
        let Some(file) = self.file(key).filter(|_| may_write()) else {
            return;
        };
        if std::fs::create_dir_all(&self.dir).is_err() || index.len() as u64 > INDEX_BYTES {
            return;
        }
        // M6.1183: two threads keeping the same index at once write a part each.
        let part = disccraft_project::part_of(&file);
        if std::fs::write(&part, index).is_err()
            || disccraft_project::finish_file(&part, &file).is_err()
        {
            let _ = std::fs::remove_file(&part);
            return;
        }
        self.trim();
    }
}

impl craft_media::matroska::IndexStore for IndexFiles {
    fn load(&self, key: &str) -> Option<Vec<u8>> {
        self.load_index(key)
    }

    fn save(&self, key: &str, index: &[u8]) {
        self.save_index(key, index);
    }
}

impl craft_media::mpegts::IndexStore for IndexFiles {
    fn load(&self, key: &str) -> Option<Vec<u8>> {
        self.load_index(key)
    }

    fn save(&self, key: &str, index: &[u8]) {
        self.save_index(key, index);
    }
}

/// The folder what is remembered of media files is kept in ([`enable_probe_cache`]); `None` when nothing is kept.
#[must_use]
pub fn probe_cache_dir() -> Option<PathBuf> {
    cache_dir()
}

/// What [`clear_probe_cache`] did (M6.1502).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleaned {
    /// How many files went.
    pub removed: usize,
    /// How many of the cache's files could not be removed (another program had one open without letting it be deleted,
    /// or the folder may not be changed): what is remembered in them comes back at the next start.
    pub kept: usize,
    /// The system's word for the first of those.
    pub why: Option<String>,
}

impl Cleaned {
    /// Takes away the file `path`, counted.
    fn remove(&mut self, path: &Path) {
        match std::fs::remove_file(path) {
            Ok(()) => self.removed = self.removed.saturating_add(1),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                self.kept = self.kept.saturating_add(1);
                let _ = self.why.get_or_insert_with(|| error.to_string());
            }
        }
    }
}

/// Whether `name` is one of a file this cache writes in its folder: the facts, the sound taken out of a transport stream
/// (M6.366: `ts-audio-<16 hex digits>.<ext>`; M6.1766: and the Dolby Digital beside TrueHD and of a WAV file, `true-hd-…`
/// and `wave-…`, which Clean left, with their parts: [`crate::ts_audio::is_taken_out_file`]) and the blobs
/// (`<kind>-<16 hex digits>.bin`).
fn is_ours(name: &str) -> bool {
    let hex = |key: &str| key.len() == 16 && key.chars().all(|c| c.is_ascii_hexdigit());
    name == "media-facts.tsv"
        || crate::ts_audio::is_taken_out_file(name)
        || name.strip_suffix(".bin").is_some_and(|stem| {
            stem.rsplit_once('-').is_some_and(|(kind, key)| {
                !kind.is_empty() && kind.chars().all(|c| c.is_ascii_alphanumeric()) && hex(key)
            })
        })
}

/// Whether `name` is an index's (M12.27, M12.31) in its folder.
fn is_an_index(name: &str) -> bool {
    Path::new(name).extension().is_some_and(|ext| ext == "idx")
}

/// M6.1502: the file whose part `name` is (`<its name>.<process>-<number>.part`, [`disccraft_project::part_of`]).
fn part_for(name: &str) -> Option<&str> {
    let (whole, tag) = name.strip_suffix(".part")?.rsplit_once('.')?;
    let (process, number) = tag.split_once('-')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    (digits(process) && digits(number)).then_some(whole)
}

/// M6.1502: how long a part file of the cache has not changed before it is taken for one that a writer which ended with
/// its program left, when nobody has it open ([`disccraft_project::left_by_its_writer`]).
const PART_LEFT: std::time::Duration = std::time::Duration::from_secs(60);

/// The most entries of a folder of the cache looked at for its parts.
const MOST_LOOKED_AT: usize = 1_000_000;

/// M6.1502: takes away, in the cache's folder `dir` and its index folders, the parts of its files (written under another
/// name first, then put in place: M6.1457) that programs which ended while they wrote them (killed, a power cut) left
/// there: they stayed for good, and Clean took away only those of the sound taken out of a transport stream (as large as
/// that sound), also one that another DiscCraft was writing then. Not one that a program writes now.
fn remove_left_parts(dir: &Path, cleaned: &mut Cleaned) {
    tidy(dir, cleaned, None);
}

/// What a start takes away in the cache's folder `dir` (`now` being then): M6.1502, what programs that ended while they wrote
/// in it left ([`remove_left_parts`]); M6.1766, the files of sound taken out ([`crate::ts_audio::is_taken_out_file`]) that
/// were not used for a month ([`crate::temp_cache::KEEP`], as in the temporary folder: each is made used whenever it is
/// asked for, `crate::ts_audio::file_for`). Those stayed for good, until Clean (as large as the sound: 345 MB of a two-hour
/// recording's Dolby Digital at 384 kbit/s), and one more of a file was kept each time it was changed or moved. Not a part,
/// a folder, a link, nor any other file; none when `dir` is not this user's own folder, or is a link. One that goes is taken
/// out again when it is asked for again. (In the one look at the folder that a start took. Each one's time is asked: of a
/// folder of 22,000 files, 2,000 of them sound, the start took 0.12 s instead of 0.03 s.)
fn tidy_at_start(dir: &Path, now: std::time::SystemTime) {
    let unused_before = disccraft_project::is_own_folder(dir)
        .then(|| now.checked_sub(crate::temp_cache::KEEP))
        .flatten();
    tidy(dir, &mut Cleaned::default(), unused_before);
}

/// [`remove_left_parts`] in `dir`, and with `unused_before`, the files of sound taken out last used before then
/// ([`tidy_at_start`]).
fn tidy(dir: &Path, cleaned: &mut Cleaned, unused_before: Option<std::time::SystemTime>) {
    let folders: [(PathBuf, fn(&str) -> bool, bool); 3] = [
        // (And the file that tells whether the folder can be written, `can_write`.)
        (
            dir.to_path_buf(),
            |name| is_ours(name) || name == WRITTEN,
            true,
        ),
        (dir.join(MKV_INDEX_DIR), is_an_index, false),
        (dir.join(TS_INDEX_DIR), is_an_index, false),
    ];
    for (folder, whose, has_sound) in folders {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok).take(MOST_LOOKED_AT) {
            let path = entry.path();
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let left = part_for(name).is_some_and(whose)
                && disccraft_project::left_by_its_writer(&path, PART_LEFT);
            let unused = || {
                let before = unused_before.filter(|_| has_sound)?;
                if !crate::ts_audio::is_taken_out_file(name) {
                    return None;
                }
                // (The file's own time, as `crate::temp_cache` looks at it: on Windows the folder's entry keeps the time
                // a file was opened with while it is open, M6.1686.)
                let metadata = std::fs::symlink_metadata(&path).ok()?;
                let modified = metadata.modified().ok()?;
                (metadata.is_file() && modified < before).then_some(())
            };
            if left || unused().is_some() {
                cleaned.remove(&path);
            }
        }
    }
}

/// Forgets what was remembered of media files (Encore's Media Cache Database ▸ Clean): the facts and the
/// thumbnails in the cache folder, and (M6.1502) the parts of them that programs which ended while they wrote them left.
/// Files are read again when they are next asked about. Says how many files went, and how many stayed.
pub fn clear_probe_cache() -> Cleaned {
    if let Ok(mut facts) = FACTS.lock() {
        facts.values.clear();
        facts.unwritten.clear();
        facts.unsure.clear();
    }
    let mut cleaned = Cleaned::default();
    let Some(dir) = cache_dir() else {
        return cleaned;
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return cleaned;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        // Only what this cache wrote; not a part another program writes now (M6.1502: one of the sound taken out of a
        // transport stream was taken away, and that program had none).
        let ours = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| is_ours(name) && part_for(name).is_none());
        if ours && path.is_file() {
            cleaned.remove(&path);
        }
    }
    // The Matroska indexes (M12.27) and the transport and program stream indexes (M12.31).
    for folder in [MKV_INDEX_DIR, TS_INDEX_DIR] {
        let Ok(entries) = std::fs::read_dir(dir.join(folder)) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "idx") && path.is_file() {
                cleaned.remove(&path);
            }
        }
    }
    remove_left_parts(&dir, &mut cleaned);
    cleaned
}

/// The folder of the remembered facts, when [`enable_probe_cache`] named one.
fn cache_dir() -> Option<PathBuf> {
    let facts = FACTS.lock().ok()?;
    facts.file.as_ref()?.parent().map(Path::to_path_buf)
}

fn fact_key(kind: &str, path: &Path) -> Option<String> {
    fact_key_of_the_file(kind, path).map(|(key, _)| key)
}

/// [`fact_key`], with the file as it is now.
fn fact_key_of_the_file(kind: &str, path: &Path) -> Option<(String, FileKey)> {
    let file = FileKey::of(path)?;
    // M6.1151: what was remembered of the programme that was taken before is not true of the one that is.
    let which = match crate::programmes::was_another(&file, path) {
        true => "largest picture: ",
        false => "",
    };
    // M9.182: nor what was of a file whose colours or channels the media readers read otherwise now.
    let read = crate::read_otherwise::remembered_as(&file, path);
    let key = format!("{which}{read}{kind}\t{}", file.text()?);
    Some((key, file))
}

fn key_of_the_file(kind: &str, path: &Path) -> Option<String> {
    Some(format!("{kind}\t{}", FileKey::of(path)?.text()?))
}

/// The fact `kind` remembered of the file `path` as it is now.
pub(crate) fn fact(kind: &str, path: &Path) -> Option<String> {
    known_of(&fact_key(kind, path)?, path)
}

/// [`fact`] about the file as a whole (M6.1151: which of its programmes is taken), not about the programme that is.
pub(crate) fn fact_of_the_file(kind: &str, path: &Path) -> Option<String> {
    known_of(&key_of_the_file(kind, path)?, path)
}

fn known(key: &str) -> Option<String> {
    let facts = FACTS.lock().ok()?;
    facts.values.get(key).cloned()
}

/// [`known`] of the file `path`: not one found while the file could not be read, once it can (M6.1634), nor (M6.1640) one
/// found of a file reading of which failed, once its time is up ([`Doubt::Failed`]); M6.1653: but to a thread that does not
/// wait ([`given_late`]).
fn known_of(key: &str, path: &Path) -> Option<String> {
    let (value, doubt) = {
        let facts = FACTS.lock().ok()?;
        (
            facts.values.get(key).cloned()?,
            facts.unsure.get(key).copied(),
        )
    };
    let given = match doubt {
        None => true,
        Some(Doubt::Unread) => !readable_now(path),
        // (M6.1653: what is looked at again is found out again, however long it was given.)
        Some(Doubt::Failed { until: Some(_), .. }) if LOOKS_AGAIN.with(Cell::get) => false,
        Some(Doubt::Failed { until, .. }) => {
            until.is_none_or(|until| std::time::Instant::now() < until) || given_late(key, path)
        }
    };
    given.then_some(value)
}

/// M6.1653: whether the fact `key` of the file `path`, found while its reading failed and whose time is up
/// ([`Doubt::Failed`]), is given as it was: to a thread that does not wait ([`crate::waits_for_answers`]: the window's pass),
/// which found it out again itself. The window read the file in its pass, as a picture's turn or a probe asks, each reading
/// as long as a network drive that is going takes for it (seconds), every 10 seconds to an hour while it failed again. It is
/// found out again on a thread of its own ([`look_again`]: what [`warm`] asks), or by a thread that waits that asks for it
/// (the check, a build, the Monitor's pictures); meanwhile its time is put off twice as long, so that the window does not
/// look again at each pass.
fn given_late(key: &str, path: &Path) -> bool {
    if crate::waits_for_answers() {
        return false;
    }
    if let Ok(mut facts) = FACTS.lock()
        && let Some(Doubt::Failed { until, wait, .. }) = facts.unsure.get_mut(key)
    {
        *wait = wait.saturating_mul(2).min(MOST_FAILED_WAIT);
        *until = std::time::Instant::now().checked_add(*wait);
    }
    look_again(path);
    true
}

thread_local! {
    /// M6.1653: whether this thread asks again what was found of a file while its reading failed ([`look_again`]).
    static LOOKS_AGAIN: Cell<bool> = const { Cell::new(false) };
}

/// M6.1653: the files [`look_again`] asks about, one at a time for each.
static LOOKING_AGAIN: Mutex<Option<HashSet<FileKey>>> = Mutex::new(None);

/// M6.1653: asks again what [`warm`] asks of the media file `path` ([`open_and_ask`]: its length, picture, sound and
/// channels) on a thread of its own, one at a time for each file: what was found of it while its reading failed is found out
/// again there, however long it was given ([`given_late`]). Nothing waits for it: the file is not [`warming`] meanwhile.
fn look_again(path: &Path) {
    let Some(key) = FileKey::of(path) else {
        return;
    };
    {
        let Ok(mut looking) = LOOKING_AGAIN.lock() else {
            return;
        };
        if !looking.get_or_insert_with(HashSet::new).insert(key.clone()) {
            return;
        }
    }
    let path = path.to_path_buf();
    let done = key.clone();
    let spawned = std::thread::Builder::new()
        .name("media-again".to_string())
        .spawn(move || {
            LOOKS_AGAIN.with(|again| again.set(true));
            let _turn = disccraft_photo::Turn::to_open(&path);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| open_and_ask(&path)));
            looked_again(&done);
        });
    if spawned.is_err() {
        looked_again(&key);
    }
}

/// The file of `key` is not asked about again any more ([`look_again`]).
fn looked_again(key: &FileKey) {
    if let Ok(mut looking) = LOOKING_AGAIN.lock()
        && let Some(looking) = looking.as_mut()
    {
        let _ = looking.remove(key);
    }
}

/// M6.1653, for tests: whether the file `path` is asked about again ([`look_again`]).
#[cfg(test)]
pub(crate) fn looking_again_for_tests(path: &Path) -> bool {
    FileKey::of(path).is_some_and(|key| {
        LOOKING_AGAIN
            .lock()
            .ok()
            .is_some_and(|looking| looking.as_ref().is_some_and(|set| set.contains(&key)))
    })
}

/// Remembers the fact `kind` of the file `path` (a value without tabs or line breaks): while the program runs only when
/// the file cannot be read now ([`may_be_remembered`]).
pub(crate) fn remember(kind: &str, path: &Path, value: &str) {
    if let Some((key, file)) = fact_key_of_the_file(kind, path) {
        keep_of(key, value, &file);
    }
}

/// [`remember`] for [`fact_of_the_file`].
pub(crate) fn remember_of_the_file(kind: &str, path: &Path, value: &str) {
    if let Some(file) = FileKey::of(path)
        && let Some(text) = file.text()
    {
        keep_of(format!("{kind}\t{text}"), value, &file);
    }
}

/// [`keep`] of the file `file`: as [`Facts::unsure`] when it cannot be read now, or (M6.1640) reading it failed in this
/// run.
fn keep_of(key: String, value: &str, file: &FileKey) {
    let kept = FACTS.lock().is_ok_and(|facts| {
        facts.values.get(&key).is_some_and(|known| known == value)
            && !facts.unsure.contains_key(&key)
    });
    if kept {
        return;
    }
    let how = if !readable_now(&file.path) {
        Kept::Unread
    } else if let Some(failure) = crate::read_trouble::failures_of(&file.path, file.stamp()) {
        Kept::Failed(failure)
    } else {
        Kept::Sure
    };
    keep(key, value, how);
}

/// M6.1634: whether what was found of the file `path` may be remembered with its facts between runs (and its blobs): it
/// can be opened now, and [`warm`] did not find in this run that it cannot be opened as media. What was found of a file
/// that another program held, or on a shared folder that was not there for a while, was what is found of a file without
/// what was asked (no film, no sound of its own, a picture that does not decode, no thumbnail), and it stayed for as long
/// as the file did, in the next runs too. Such a fact is kept while the program runs and found out again once the file can
/// be read; a file that cannot be opened as media is asked about again in the next run.
///
/// M6.1640: nor one reading of which failed on the way in this run, as it is now ([`crate::read_trouble`]).
#[must_use]
pub fn may_be_remembered(path: &Path) -> bool {
    readable_now(path) && !crate::read_trouble::has_failed(path)
}

/// M6.1634: whether the file `path` can be opened now, and [`warm`] did not find in this run that it cannot be opened as
/// media.
fn readable_now(path: &Path) -> bool {
    if refused(path) {
        return false;
    }
    std::fs::File::open(path).is_ok() || path.is_dir()
}

/// M9.182: [`fact_of_the_file`] of the file that is `file` now (it is not asked about again).
pub(crate) fn fact_of(kind: &str, file: &FileKey) -> Option<String> {
    known_of(&format!("{kind}\t{}", file.text()?), &file.path)
}

/// [`remember_of_the_file`] for [`fact_of`].
pub(crate) fn remember_of(kind: &str, file: &FileKey, value: &str) {
    if let Some(text) = file.text() {
        keep_of(format!("{kind}\t{text}"), value, file);
    }
}

/// M6.1556: the answer of `kind` remembered about `about`, which is no file (what a menu's picture is coded in: `about` says
/// what the answer is made of, and its version). As the facts of files, it is kept between runs of the program once
/// [`enable_probe_cache`] names a folder, and until the program ends without one; [`clear_probe_cache`] forgets it. It is
/// read from a file as they are: whoever asks for it takes it as what may be damaged, or written by another program.
#[must_use]
pub fn remembered_answer(kind: &str, about: &str) -> Option<String> {
    known(&answer_key(kind, about)?)
}

/// Remembers `value` (without tabs or line breaks) as the answer of `kind` about `about` ([`remembered_answer`]).
pub fn remember_answer(kind: &str, about: &str, value: &str) {
    if let Some(key) = answer_key(kind, about) {
        keep(key, value, Kept::Sure);
    }
}

/// The key of an answer of `kind` (letters and digits) about `about` (without tabs or line breaks); `None` for others. (The
/// facts of files have their kind and the file's path, size and time.)
fn answer_key(kind: &str, about: &str) -> Option<String> {
    let kind_fits = !kind.is_empty() && kind.chars().all(|c| c.is_ascii_alphanumeric());
    (kind_fits && !about.contains(['\t', '\n', '\r'])).then(|| format!("answer {kind}\t{about}"))
}

/// Keeps `value` under `key`, and writes it to the facts' file when it is [`Kept::Sure`] ([`Facts::unsure`]).
fn keep(key: String, value: &str, how: Kept) {
    if value.contains(['\t', '\n', '\r']) {
        return;
    }
    {
        let Ok(mut facts) = FACTS.lock() else {
            return;
        };
        let was = facts.unsure.remove(&key);
        // M6.1640: what was found of a file that failed is not put in place of what was found of it before without a
        // failure.
        if matches!(how, Kept::Failed(_)) && was.is_none() && facts.values.contains_key(&key) {
            return;
        }
        let line = format!("{key}\t{value}\n");
        let doubt = match how {
            Kept::Sure => None,
            Kept::Unread => Some(Doubt::Unread),
            Kept::Failed(failure) => Some(failed_again(&key, was, failure)),
        };
        if let Some(doubt) = doubt {
            let _ = facts.unsure.insert(key.clone(), doubt);
        }
        if facts.values.insert(key, value.to_string()).as_deref() == Some(value)
            && !(how == Kept::Sure && was.is_some())
        {
            return;
        }
        if how != Kept::Sure || facts.file.is_none() || !may_write() {
            return;
        }
        facts.unwritten.push(line);
    }
    write_kept();
}

/// M6.1640: the doubt of a fact found of a file whose last failure is numbered `failure`, when it was `was` before: given
/// while the program runs once it was found out again with no failure since, else found out again after a wait twice as
/// long as the last ([`FAILED_WAIT`]).
fn failed_again(key: &str, was: Option<Doubt>, failure: u64) -> Doubt {
    let now = std::time::Instant::now();
    match was {
        Some(Doubt::Failed {
            failure: before,
            wait,
            ..
        }) if before == failure => Doubt::Failed {
            failure,
            until: None,
            wait,
        },
        Some(Doubt::Failed { wait, .. }) => {
            let wait = wait.saturating_mul(2).min(MOST_FAILED_WAIT);
            Doubt::Failed {
                failure,
                until: now.checked_add(wait),
                wait,
            }
        }
        _ => {
            let wait = failed_wait(key);
            Doubt::Failed {
                failure,
                until: now.checked_add(wait),
                wait,
            }
        }
    }
}

/// M6.1640, for tests: the first wait of the facts found of a file that failed ([`FAILED_WAIT`]) whose keys have `mark` in
/// them.
#[cfg(test)]
pub(crate) fn failed_waits_for_tests(mark: &str, wait: Duration) {
    let mut waits = tests::FAILED_WAITS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    waits.retain(|(of, _)| of != mark);
    waits.push((mark.to_string(), wait));
}

/// M6.1640, for tests: why the fact `kind` of the file `path` is not written to the facts' file: "unread" ([`Doubt::Unread`]),
/// "failed" or "kept" ([`Doubt::Failed`], given for a while or while the program runs), with how long it is given for;
/// `None` when it is, or is not known.
#[cfg(test)]
pub(crate) fn doubt_for_tests(kind: &str, path: &Path) -> Option<(&'static str, Duration)> {
    let key = fact_key(kind, path)?;
    let facts = FACTS.lock().ok()?;
    match facts.unsure.get(&key)? {
        Doubt::Unread => Some(("unread", Duration::ZERO)),
        Doubt::Failed {
            until: Some(_),
            wait,
            ..
        } => Some(("failed", *wait)),
        Doubt::Failed {
            until: None, wait, ..
        } => Some(("kept", *wait)),
    }
}

/// [`FAILED_WAIT`] of the fact `key`, or what a test asked for.
#[cfg_attr(not(test), allow(unused_variables))]
fn failed_wait(key: &str) -> Duration {
    #[cfg(test)]
    if let Some((_, wait)) = tests::FAILED_WAITS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|(mark, _)| key.contains(mark.as_str()))
    {
        return *wait;
    }
    FAILED_WAIT
}

/// Writes the lines of the facts kept ([`Facts::unwritten`]) to their file, unless another thread does ([`WRITING`]): that
/// one writes them too, those kept while it writes included.
fn write_kept() {
    use std::io::Write;
    loop {
        let writing = match WRITING.try_lock() {
            Ok(writing) => writing,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return,
        };
        loop {
            let (file, lines) = match FACTS.lock() {
                Ok(mut facts) => (facts.file.clone(), std::mem::take(&mut facts.unwritten)),
                Err(_) => return,
            };
            let Some(file) = file.filter(|_| !lines.is_empty()) else {
                break;
            };
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(file)
            {
                // M6.1457: the lines in one write, which the system puts at the end whole: written a part at a time, the
                // lines of two programs keeping one cache (the application and the command line) could go into one another.
                let _ = file.write_all(lines.concat().as_bytes());
            }
        }
        drop(writing);
        // (A line kept by a thread that found this one writing, after this one last looked.)
        if FACTS
            .lock()
            .map_or(true, |facts| facts.unwritten.is_empty())
        {
            return;
        }
    }
}

fn blob_path(kind: &str, path: &Path) -> Option<PathBuf> {
    let key = fact_key(kind, path)?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    Some(cache_dir()?.join(format!("{kind}-{:016x}.bin", hasher.finish())))
}

/// Bytes remembered of the file `path` under `kind` (a thumbnail), when the probe cache is on.
#[must_use]
pub fn cached_blob(kind: &str, path: &Path) -> Option<Vec<u8>> {
    std::fs::read(blob_path(kind, path)?).ok()
}

/// Remembers `bytes` of the file `path` under `kind` (letters and digits), when the probe cache is on and the file can be
/// read now ([`may_be_remembered`]).
pub fn store_blob(kind: &str, path: &Path, bytes: &[u8]) {
    if !kind.chars().all(|c| c.is_ascii_alphanumeric()) || !may_be_remembered(path) {
        return;
    }
    if let Some(file) = blob_path(kind, path).filter(|_| may_write()) {
        // M6.1457: whole (another program reading it does not find it half written).
        write_whole(&file, bytes);
    }
}

/// Whether the facts of the media file `path` can be given at once: it is open, or they are remembered. A Craft
/// document (a SoundCraft session, an EffectCraft project) always counts as ready: it is made on demand.
#[must_use]
pub fn probe_ready(path: &Path) -> bool {
    crate::session::is_document(path)
        || is_open(path)
        || fact("video", path).is_some()
        || fact("audio", path).is_some()
        || refused(path)
        // A Matroska file's header answers without the file being opened as media.
        || crate::mkv_probe::quick(path).is_some()
}

/// Whether the media file `path` is open, so its pictures can be read without the wait of opening it.
#[must_use]
pub fn media_open(path: &Path) -> bool {
    if crate::session::is_document(path) {
        return true;
    }
    // (A file that is not there has nothing to wait for.)
    FileKey::of(path).is_none_or(|key| is_open_file(&key) || refused_file(&key))
}

static WARMING: Mutex<Option<HashSet<FileKey>>> = Mutex::new(None);
/// Files [`warm`] could not open as media: asked about again, they fail at once as before, and are not opened
/// ahead over and over. M6.1660: with when each is opened again ([`Again`]), if it could not be read then.
static REFUSED: Mutex<Option<HashMap<FileKey, Option<Again>>>> = Mutex::new(None);

/// M6.1660: when a file [`warm`] could not open as media, because it could not be read then (a reading of it failed, or it
/// could not be opened as a file), is opened again ([`open_once_more`]), and how long it waited for that. It stayed one that
/// cannot be opened for as long as DiscCraft ran, also once it could be read (a network drive back, a disk that woke up):
/// only one that another program had held was opened again when it let go (M6.1062), and one that went with its drive was
/// not even when it was found again.
#[derive(Clone, Copy, Debug)]
struct Again {
    at: std::time::Instant,
    wait: Duration,
}

thread_local! {
    /// M6.1660: the file this thread opens again ([`open_once_more`]): it is not one refused here.
    static OPENS_AGAIN: RefCell<Option<FileKey>> = const { RefCell::new(None) };
}

/// M6.1660: the files opened again ([`open_once_more`]), told by [`opened_again`]. M6.1667: to each who asks, those since it
/// last asked: the first window of a program of several (as tests are) to ask took them all, and another stayed without
/// what was found of its file (its timeline without its length).
static OPENED_AGAIN: Mutex<OpenedAgain> = Mutex::new(OpenedAgain {
    last: 0,
    files: Vec::new(),
});

/// M6.1667: the files opened again ([`OPENED_AGAIN`]), each with the number of the last time it was.
struct OpenedAgain {
    /// The number of the last time a file was opened again.
    last: u64,
    /// The files, the one opened again longest ago first (at most [`MOST_OPENED_AGAIN`]).
    files: Vec<(u64, PathBuf)>,
}

/// M6.1667: the most files [`OPENED_AGAIN`] keeps (one is kept once, by its last time; the oldest go first).
const MOST_OPENED_AGAIN: usize = 4096;

impl OpenedAgain {
    /// Notes that the file `path` was opened again.
    fn note(&mut self, path: PathBuf) {
        self.last = self.last.saturating_add(1);
        self.files.retain(|(_, file)| *file != path);
        if self.files.len() >= MOST_OPENED_AGAIN {
            let _ = self.files.remove(0);
        }
        self.files.push((self.last, path));
    }
}

/// M6.1667: how far one who asks [`opened_again`] (a window) has been told of the files opened again: each has its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenedAgainTold(u64);

/// M6.1667: the files being opened again ([`open_once_more`]; M6.1666: their whole paths, one for each opening): the window
/// is drawn again shortly meanwhile, if it wants one of them ([`open_again_when_due`]).
static OPENING_AGAIN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// M6.1666: notes that the file `path` is being opened again (`on`), or is no longer ([`OPENING_AGAIN`]).
fn opening_again(path: &Path, on: bool) {
    let Ok(mut opening) = OPENING_AGAIN.lock() else {
        return;
    };
    if on {
        opening.push(path.to_path_buf());
    } else if let Some(at) = opening.iter().position(|other| other == path) {
        let _ = opening.swap_remove(at);
    }
}

/// M6.1667: how soon the window looks again while a file is being opened again ([`OPENING_AGAIN`]).
const LOOK_WHILE_OPENED_AGAIN: Duration = Duration::from_millis(250);

fn refused(path: &Path) -> bool {
    let Some(key) = FileKey::of(path) else {
        // A file that is not there has nothing to wait for.
        return true;
    };
    refused_file(&key)
}

/// Whether [`warm`] found that the file `key` cannot be opened as media. M6.1660: one that could not be read then is opened
/// again once its time is up ([`Again`]), on a thread of its own; it is refused meanwhile.
pub(crate) fn refused_file(key: &FileKey) -> bool {
    if OPENS_AGAIN.with_borrow(|again| again.as_ref() == Some(key)) {
        return false;
    }
    let due = {
        let Ok(mut refused) = REFUSED.lock() else {
            return false;
        };
        let Some(again) = refused.as_mut().and_then(|refused| refused.get_mut(key)) else {
            return false;
        };
        again.as_mut().is_some_and(put_off_again)
    };
    if due {
        open_once_more(key.clone());
    }
    true
}

/// M6.1660: whether the time of `again` is up; then the next is twice as long after now (up to [`MOST_FAILED_WAIT`]).
fn put_off_again(again: &mut Again) -> bool {
    let now = std::time::Instant::now();
    if now < again.at {
        return false;
    }
    again.wait = again.wait.saturating_mul(2).min(MOST_FAILED_WAIT);
    again.at = now.checked_add(again.wait).unwrap_or(now);
    true
}

/// M6.1660: notes that the file `key` could not be opened as media by [`warm`] (whose opening began after the reading
/// failure numbered `before`, [`crate::read_trouble`]): if it could not be read then, it is opened again in a while
/// ([`FAILED_WAIT`] the first time, twice as long as the last after that); else not in this run.
fn refuse(key: &FileKey, before: Option<u64>) {
    let unread = crate::read_trouble::last_failure_of(&key.path) != before
        || std::fs::File::open(&key.path).is_err();
    let Ok(mut refused) = REFUSED.lock() else {
        return;
    };
    let refused = refused.get_or_insert_with(HashMap::new);
    let was = refused.get(key).copied().flatten();
    let again = unread.then(|| {
        let now = std::time::Instant::now();
        let wait = was.map_or_else(|| again_wait(&key.path), |was| was.wait);
        Again {
            at: now.checked_add(wait).unwrap_or(now),
            wait,
        }
    });
    let _ = refused.insert(key.clone(), again);
}

/// M6.1660: opens the media file `key` again, on a thread of its own, unless it is being opened: if it opens as media, it
/// is no longer refused, and is among those [`opened_again`] tells; else it is refused again ([`refuse`]). Meanwhile it is
/// [`warming`], and refused to others.
fn open_once_more(key: FileKey) {
    {
        let Ok(mut warming) = WARMING.lock() else {
            return;
        };
        if !warming.get_or_insert_with(HashSet::new).insert(key.clone()) {
            return;
        }
    }
    let done = key.clone();
    opening_again(&key.path, true);
    let spawned = std::thread::Builder::new()
        .name("media-open-again".to_string())
        .spawn(move || {
            let path = key.path.clone();
            OPENS_AGAIN.with_borrow_mut(|again| *again = Some(key.clone()));
            // (What was found of it while it could not be read is found out again.)
            LOOKS_AGAIN.with(|again| again.set(true));
            let _turn = disccraft_photo::Turn::to_open(&path);
            slower_opens::wait(&path);
            let now = FileKey::of(&path);
            let before = crate::read_trouble::last_failure_of(&path);
            let opened = now.as_ref() == Some(&key)
                && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| open_and_ask(&path)))
                    .unwrap_or(false);
            // (One that changed since is another file, opened as any other when it is asked for.)
            let other = now.as_ref().is_some_and(|now| *now != key);
            if opened || other {
                if let Ok(mut refused) = REFUSED.lock()
                    && let Some(refused) = refused.as_mut()
                {
                    let _ = refused.remove(&key);
                }
                if let Ok(mut opened) = OPENED_AGAIN.lock() {
                    opened.note(path);
                }
            } else {
                refuse(&key, before);
            }
            warmed(&key);
            opening_again(&key.path, false);
        });
    if spawned.is_err() {
        warmed(&done);
        opening_again(&done.path, false);
    }
}

/// M6.1660: opens again the media files [`warm`] could not open because they could not be read then, whose time is up
/// ([`Again`]), each on a thread of its own; how long until the next one's time is up (`None` when there is none). For the
/// window, which shows what it finds of them anew once they are opened ([`opened_again`]). Nothing of a file is read here.
/// M6.1667: while one is being opened, a moment ([`LOOK_WHILE_OPENED_AGAIN`]): a window with nothing else to do was drawn
/// again only when the next one's time was up (twice the wait, up to an hour), or at the user's next move.
/// M6.1666: only those `wanted` (whose whole paths it is given: the window's, those of its project), and the moment only
/// while one of those is being opened. The files of a project closed meanwhile were opened again for as long as DiscCraft
/// ran (10, 30, 70 and 150 seconds after, then every hour: a network drive that went, a disk with a place it cannot read),
/// and the window was drawn again every quarter of a second while one was (for good, on a drive that does not answer); one
/// asked about again is opened again then ([`refused_file`]), or here once it is wanted again.
#[must_use]
pub fn open_again_when_due(wanted: &dyn Fn(&Path) -> bool) -> Option<Duration> {
    let (due, next) = {
        let Ok(mut refused) = REFUSED.lock() else {
            return None;
        };
        let refused = refused.as_mut()?;
        let mut due = Vec::new();
        let mut waiting = Vec::new();
        for (key, again) in refused.iter_mut() {
            let Some(again) = again.as_mut().filter(|_| wanted(&key.path)) else {
                continue;
            };
            if put_off_again(again) {
                due.push(key.clone());
            }
            waiting.push(again.at);
        }
        let now = std::time::Instant::now();
        let next = waiting
            .into_iter()
            .map(|at| at.saturating_duration_since(now))
            .min();
        (due, next)
    };
    for key in due {
        open_once_more(key);
    }
    let opening = OPENING_AGAIN
        .lock()
        .is_ok_and(|opening| opening.iter().any(|path| wanted(path)));
    if opening {
        let look = LOOK_WHILE_OPENED_AGAIN;
        return Some(next.map_or(look, |next| next.min(look)));
    }
    next
}

/// M6.1660: the media files (their whole paths) [`warm`] could not open because they could not be read then, and that
/// opened when they were opened again in a while ([`open_again_when_due`]), since this was last asked: what was found of
/// them (their pictures, their length) is found anew. M6.1667: since the one who asks, by `told`, was last told (each
/// window its own).
#[must_use]
pub fn opened_again(told: &mut OpenedAgainTold) -> Vec<PathBuf> {
    let Ok(opened) = OPENED_AGAIN.lock() else {
        return Vec::new();
    };
    let since = told.0;
    told.0 = opened.last;
    let new = opened.files.iter().filter(|(at, _)| *at > since);
    new.map(|(_, file)| file.clone()).collect()
}

/// M6.1660: [`FAILED_WAIT`] of a file refused ([`refuse`]) or asked about ahead ([`crate::ask_ahead`]) while it could not be
/// read, or what a test asked for ([`again_waits_for_tests`]).
pub(crate) fn again_wait(path: &Path) -> Duration {
    let path = path.to_string_lossy();
    let waits = tests_waits::REFUSED_WAITS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    waits
        .iter()
        .find(|(mark, _)| path.contains(mark.as_str()))
        .map_or(FAILED_WAIT, |(_, wait)| *wait)
}

/// M6.1660, for tests: the first wait of the files whose paths have `mark` in them, refused ([`refuse`]) or asked about ahead
/// ([`crate::ask_ahead`]) while they could not be read, in place of [`FAILED_WAIT`]; `None` ends it.
#[doc(hidden)]
pub fn again_waits_for_tests(mark: &str, wait: Option<Duration>) {
    let mut waits = tests_waits::REFUSED_WAITS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    waits.retain(|(of, _)| of != mark);
    if let Some(wait) = wait {
        waits.push((mark.to_string(), wait));
    }
}

/// M6.1660: what tests asked of [`again_wait`].
mod tests_waits {
    /// The marks of the paths, with their first waits.
    pub(super) static REFUSED_WAITS: std::sync::Mutex<Vec<(String, std::time::Duration)>> =
        std::sync::Mutex::new(Vec::new());
}

/// Forgets that the media file `path` could not be opened: another program held it, and it has let go (M6.1062; the file
/// itself is the one it was). M6.1660: or it came back with its drive, or it was chosen again (Replace Asset). Nothing of
/// the file is read (it was looked at by its size and time, on the window's thread too).
pub fn open_again(path: &Path) {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if let Ok(mut refused) = REFUSED.lock()
        && let Some(refused) = refused.as_mut()
    {
        refused.retain(|key, _| key.path != path);
    }
}

/// Opens the media file `path` on a thread of its own and remembers what it is, so that asking about it later
/// does not wait. Does nothing when it is open, being opened, or cannot be read.
pub fn warm(path: &Path) {
    warm_file(path, false);
}

/// M6.1419: [`warm`] for pictures of the file, asked for again once it is open ([`media_open`]): it stays open while others
/// are opened (one of the last few: [`WANTED`]), also when it was being opened already.
pub fn warm_to_show(path: &Path) {
    warm_file(path, true);
}

fn warm_file(path: &Path, to_show: bool) {
    if media_open(path) {
        return;
    }
    let Some(key) = FileKey::of(path) else {
        return;
    };
    if to_show {
        want(&key);
    }
    {
        let Ok(mut warming) = WARMING.lock() else {
            return;
        };
        if !warming.get_or_insert_with(HashSet::new).insert(key.clone()) {
            return;
        }
    }
    let path = path.to_path_buf();
    let done = key.clone();
    let closes = closes_so_far();
    let spawned = std::thread::Builder::new()
        .name("media-open".to_string())
        .spawn(move || {
            // (A timeline of photos asks for all of them at once.)
            let _turn = disccraft_photo::Turn::to_open(&path);
            slower_opens::wait(&path);
            open_guarded(&done, || {
                let usable = open_and_ask(&path);
                // M6.1733: closed while it was opened (the project preview that asked for it closed the files of the build's
                // cache): not kept open. It stayed open until DiscCraft quit. (M6.1739: not as a close of its own.)
                let_go_if_closed(closes, &path);
                usable
            });
        });
    if spawned.is_err() {
        warmed(&key);
    }
}

/// M6.1660: [`warm`] on this thread: opens the media file `path` and asks what it is, unless it is open or found not to open;
/// while another thread opens it, waits for that.
pub(crate) fn warm_here(path: &Path) {
    loop {
        if media_open(path) {
            return;
        }
        let Some(key) = FileKey::of(path) else {
            return;
        };
        let mine = WARMING.lock().ok().is_some_and(|mut warming| {
            warming.get_or_insert_with(HashSet::new).insert(key.clone())
        });
        if mine {
            let _turn = disccraft_photo::Turn::to_open(path);
            slower_opens::wait(path);
            open_guarded(&key, || open_and_ask(path));
            return;
        }
        while_warmed(path);
    }
}

/// M6.1660: waits while the media file `path` is opened by [`warm`] (on another thread).
pub(crate) fn while_warmed(path: &Path) {
    let Some(key) = FileKey::of(path) else {
        return;
    };
    let opened = || {
        WARMING
            .lock()
            .ok()
            .and_then(|warming| warming.as_ref().map(|set| set.contains(&key)))
            .unwrap_or(false)
    };
    while opened() {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

pub use slower_opens::slow_opens_for_tests;

/// M6.1416, for tests: an opening by [`warm`] (M6.1422: or a fact found by [`find_fact`]) that takes as long as a long file's
/// on a network drive or a busy machine.
mod slower_opens {
    use std::path::Path;
    use std::sync::{Mutex, PoisonError};
    use std::time::{Duration, Instant};

    /// The marks of the files opened slower, and how much.
    static SLOWER: Mutex<Vec<(String, Duration)>> = Mutex::new(Vec::new());

    /// The delay a test asked for the file at `path` (its path has the mark in it).
    fn delay(path: &Path) -> Option<Duration> {
        let slower = SLOWER.lock().unwrap_or_else(PoisonError::into_inner);
        if slower.is_empty() {
            return None;
        }
        let path = path.to_string_lossy();
        let found = slower.iter().find(|(mark, _)| path.contains(mark.as_str()));
        found.map(|(_, delay)| *delay)
    }

    /// Before `path` is opened: as much later as a test says (until the delay is over, or the test ends it).
    pub(super) fn wait(path: &Path) {
        let started = Instant::now();
        while let Some(left) = delay(path).map(|delay| delay.saturating_sub(started.elapsed())) {
            if left.is_zero() {
                break;
            }
            std::thread::sleep(left.min(Duration::from_millis(10)));
        }
    }

    /// M6.1416, for tests: the files whose path has `mark` in it are opened `delay` later by [`super::warm`] (M6.1422: and
    /// their facts found so by [`super::find_fact`]); a zero delay ends it, also for those being opened.
    #[doc(hidden)]
    pub fn slow_opens_for_tests(mark: &str, delay: Duration) {
        let mut slower = SLOWER.lock().unwrap_or_else(PoisonError::into_inner);
        slower.retain(|(known, _)| known != mark);
        if !delay.is_zero() {
            slower.push((mark.to_owned(), delay));
        }
    }
}

/// The file of `key` is not being opened any more.
fn warmed(key: &FileKey) {
    if let Ok(mut warming) = WARMING.lock()
        && let Some(warming) = warming.as_mut()
    {
        let _ = warming.remove(key);
    }
    ended();
}

/// M6.1704: how many times a media file stopped being opened on a thread of its own ([`warm`]) or a fact of it being found
/// ([`find_fact`]), told to whoever waits for one ([`wait_for_an_end`]).
static ENDS: (Mutex<u64>, std::sync::Condvar) = (Mutex::new(0), std::sync::Condvar::new());

/// M6.1704: one more of [`ENDS`].
fn ended() {
    let mut ends = ENDS.0.lock().unwrap_or_else(PoisonError::into_inner);
    *ends = ends.wrapping_add(1);
    drop(ends);
    ENDS.1.notify_all();
}

/// M6.1704: how many times so far a media file stopped being opened on a thread of its own ([`warm`]) or a fact of it being
/// found there ([`find_fact`], [`find_fact_at`]), for [`wait_for_an_end`].
pub(crate) fn ends() -> u64 {
    *ENDS.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// M6.1704: waits until one more ended than `seen` ([`ends`]), or for `most`.
pub(crate) fn wait_for_an_end(seen: u64, most: Duration) {
    let ends = ENDS.0.lock().unwrap_or_else(PoisonError::into_inner);
    drop(ENDS.1.wait_timeout_while(ends, most, |ends| *ends == seen));
}

/// Opens the file of `key` by `open`, which answers whether it is one to wait for. M6.997: a damaged file that a
/// reader panics on is left alone like one that does not open; it was "being opened" for as long as DiscCraft ran.
fn open_guarded(key: &FileKey, open: impl FnOnce() -> bool) {
    let before = crate::read_trouble::last_failure_of(&key.path);
    let usable = std::panic::catch_unwind(std::panic::AssertUnwindSafe(open)).unwrap_or(false);
    if !usable {
        refuse(key, before);
    }
    warmed(key);
}

/// Opens the media file `path` (its facts may be known from its header alone) and asks what it is, which fills the
/// caches. False for a file that does not open: there is nothing to wait for, also when its header alone told its
/// facts.
fn open_and_ask(path: &Path) -> bool {
    // (M6.1073: that of DTS, which is not opened, may be counted frame by frame.)
    let _ = crate::dts_seconds(path);
    let source =
        crate::source::Source::open(path).or_else(|_| crate::source::Source::open_audio(path));
    let opened = source.is_ok();
    // M6.1431: what follows is asked of the source opened here, also when other files opened meanwhile let it go.
    let _held = source.ok().and_then(crate::source::Held::new);
    // M6.1431: what a Blu-ray's playlist told of a file (`crate::tell_video`) is not the file's: one that does not open
    // is not waited for. Its pictures were "being opened" for as long as DiscCraft ran.
    let video = crate::probe_video(path).is_ok() && !crate::is_told("video", path);
    let audio = crate::probe_audio_seconds(path).is_ok() && !crate::is_told("audio", path);
    // M6.1441: what the project check asks of each file once it is read is found while it is open: the check opened each
    // again for it, twice (whether its sound decodes, and how many channels it is converted to), 2,000 times for 1,000
    // files just imported.
    if opened {
        let _ = crate::undecoded_streams(path);
        let _ = crate::converted_channels(path, 0);
        // (M6.1477: and what an edit that makes a timeline of it asks.)
        let _ = crate::audio_stream_count(path);
    }
    // M6.1660: and what the window tells of it (`asset.probe`), which read its headers on the window's thread.
    crate::ask_ahead::ask_while_opened(path);
    opened
        || ((video || audio)
            && crate::mkv_probe::quick(path).is_none()
            && !crate::ts_probe::looks_like_ts(path))
}

/// Whether the media file `path` is being opened by [`warm`], or (M6.1415) a fact of it is being found by [`find_fact`].
#[must_use]
pub fn warming(path: &Path) -> bool {
    let Some(key) = FileKey::of(path) else {
        return false;
    };
    let opening = WARMING
        .lock()
        .ok()
        .and_then(|warming| warming.as_ref().map(|set| set.contains(&key)))
        .unwrap_or(false);
    opening
        || FINDING
            .lock()
            .ok()
            .and_then(|finding| {
                let finding = finding.as_ref()?;
                Some(finding.iter().any(|(found, _)| *found == key))
            })
            .unwrap_or(false)
}

/// M6.1415: the files a fact is being found of by [`find_fact`], with the fact's kind.
static FINDING: Mutex<Option<HashSet<(FileKey, &'static str)>>> = Mutex::new(None);

/// M6.1415: finds the fact `kind` of the media file `path` by `find` on a thread of its own, once at a time for each file
/// and kind: for the window, whose pass does not wait on a file. [`warming`] is true of the file meanwhile, so what waits
/// for the files being read waits for it too. `find` remembers what it found ([`remember`]); a panic in it is caught.
/// False when there is nothing to find it of (no such file): then nothing is begun.
pub(crate) fn find_fact(path: &Path, kind: &'static str, find: fn(&Path)) -> bool {
    let Some(fact) = Fact::asked(path, kind, find) else {
        return false;
    };
    let Some(fact) = fact else {
        return true;
    };
    let found = fact.found.clone();
    let spawned = std::thread::Builder::new()
        .name("media-fact".to_string())
        .spawn(move || fact.find());
    if spawned.is_err() {
        fact_found(&found);
        return false;
    }
    true
}

/// M6.1663: how many facts of the files of one place [`find_fact_at`] finds at a time.
const PLACE_THREADS: usize = 16;

/// M6.1663: [`find_fact`], on at most [`PLACE_THREADS`] threads at a time for the files of `place` (as [`place_of`] tells it),
/// in the order they were asked; [`warming`] is true of the file from when it is asked. Each file had a thread of its own:
/// as many as were imported at once, each reading its file, and a drive that does not answer held all of them. A place's
/// threads do not wait for another place's files.
pub(crate) fn find_fact_at(
    path: &Path,
    kind: &'static str,
    find: fn(&Path),
    place: String,
) -> bool {
    let Some(fact) = Fact::asked(path, kind, find) else {
        return false;
    };
    let Some(fact) = fact else {
        return true;
    };
    let mut places = PLACES.lock().unwrap_or_else(PoisonError::into_inner);
    let at = places
        .get_or_insert_with(HashMap::new)
        .entry(place.clone())
        .or_default();
    at.waiting.push_back(fact);
    if at.running >= PLACE_THREADS {
        return true;
    }
    at.running += 1;
    drop(places);
    let from = place.clone();
    let spawned = std::thread::Builder::new()
        .name("media-fact-place".to_string())
        .spawn(move || find_at(&from));
    if spawned.is_err() {
        // (None of its threads is left to find them: they are found no more.)
        let mut places = PLACES.lock().unwrap_or_else(PoisonError::into_inner);
        let left: Vec<Fact> = places
            .as_mut()
            .and_then(|places| places.get_mut(&place))
            .map(|at| {
                at.running = at.running.saturating_sub(1);
                if at.running == 0 {
                    at.waiting.drain(..).collect()
                } else {
                    Vec::new()
                }
            })
            .unwrap_or_default();
        drop(places);
        for fact in &left {
            fact_found(&fact.found);
        }
        return false;
    }
    true
}

/// M6.1663: the place of the file `path` for [`find_fact_at`]: its drive (`C:`) or network share (`\\server\share`), or
/// elsewhere the device it is on; one place for a path that tells none.
pub(crate) fn place_of(path: &Path) -> String {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return device_of(path);
    };
    match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            format!("{}:", char::from(letter.to_ascii_uppercase()))
        }
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => format!(
            "\\\\{}\\{}",
            server.to_string_lossy(),
            share.to_string_lossy()
        )
        .to_lowercase(),
        _ => prefix.as_os_str().to_string_lossy().to_lowercase(),
    }
}

/// The device the file `path` is on, for [`place_of`].
#[cfg(unix)]
fn device_of(path: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).map_or_else(|_| String::new(), |file| format!("device {}", file.dev()))
}

/// The device the file `path` is on, for [`place_of`] (none told here).
#[cfg(not(unix))]
fn device_of(_path: &Path) -> String {
    String::new()
}

/// M6.1663: the facts [`find_fact_at`] finds, by place.
static PLACES: Mutex<Option<HashMap<String, Place>>> = Mutex::new(None);

/// M6.1663: the facts of the files of a place ([`PLACES`]): those still to be found, and how many of its threads find them.
#[derive(Default)]
struct Place {
    waiting: VecDeque<Fact>,
    running: usize,
}

/// A thread of `place` ([`find_fact_at`]): finds its facts in their order until none is left.
fn find_at(place: &str) {
    loop {
        let next = {
            let mut places = PLACES.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(places) = places.as_mut() else {
                return;
            };
            let Some(at) = places.get_mut(place) else {
                return;
            };
            match at.waiting.pop_front() {
                Some(fact) => fact,
                None => {
                    at.running = at.running.saturating_sub(1);
                    if at.running == 0 {
                        let _ = places.remove(place);
                    }
                    return;
                }
            }
        };
        next.find();
    }
}

/// A fact to find ([`find_fact`], [`find_fact_at`]).
struct Fact {
    path: PathBuf,
    found: (FileKey, &'static str),
    find: fn(&Path),
}

impl Fact {
    /// The fact `kind` of the file `path`, to find by `find`, noted as being found ([`FINDING`]): `Some(None)` when it is
    /// being found already, `None` when there is nothing to find it of (no such file).
    fn asked(path: &Path, kind: &'static str, find: fn(&Path)) -> Option<Option<Self>> {
        let key = FileKey::of(path)?;
        let found = (key, kind);
        let mut finding = FINDING.lock().ok()?;
        if !finding
            .get_or_insert_with(HashSet::new)
            .insert(found.clone())
        {
            return Some(None);
        }
        Some(Some(Self {
            path: path.to_path_buf(),
            found,
            find,
        }))
    }

    /// Finds it (a panic in it is caught), and notes that it is not being found any more.
    fn find(self) {
        slower_opens::wait(&self.path);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.find)(&self.path)));
        fact_found(&self.found);
    }
}

/// M6.1503: whether the fact `kind` of `path` is being found ([`find_fact`]).
pub(crate) fn finding(path: &Path, kind: &'static str) -> bool {
    let Some(key) = FileKey::of(path) else {
        return false;
    };
    FINDING.lock().ok().is_some_and(|finding| {
        finding
            .as_ref()
            .is_some_and(|finding| finding.contains(&(key, kind)))
    })
}

/// M6.1503: whether the fact `kind` of any file is being found ([`find_fact`]).
pub(crate) fn finding_any(kind: &str) -> bool {
    FINDING.lock().ok().is_some_and(|finding| {
        finding
            .as_ref()
            .is_some_and(|finding| finding.iter().any(|(_, found)| *found == kind))
    })
}

/// A fact of [`find_fact`] is not being found any more.
fn fact_found(found: &(FileKey, &'static str)) {
    if let Ok(mut finding) = FINDING.lock()
        && let Some(finding) = finding.as_mut()
    {
        let _ = finding.remove(found);
    }
    ended();
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::{
        FileKey, OPEN, WARMING, close_media, file_stats, open_again, open_guarded, refused_file,
        slot, warming,
    };
    use std::collections::HashSet;
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    /// M6.1766: writes `name` in `dir`, last changed `days` ago.
    fn written(dir: &Path, name: &str, days: u64) -> std::path::PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, b"sound").unwrap();
        let then = SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(then).unwrap();
        path
    }

    /// M6.1766: a start takes away the sound taken out (of a transport stream, beside TrueHD, of a WAV file, and with frames
    /// ahead) that was not used for a month, and leaves what was used within it, what is being written, the facts, the blobs,
    /// the indexes, folders, and the files that are none of the cache's. (They stayed for good, until Clean.)
    #[test]
    fn sound_taken_out_and_not_used_for_a_month_goes_at_a_start() {
        let dir = disccraft_test_support::TempDir::new("unused-sound").unwrap();
        let key = |n: u8| format!("{:016x}", u64::from(n) * 0x1111_1111);
        let gone = [
            written(&dir, &format!("ts-audio-{}.ac3", key(1)), 31),
            written(&dir, &format!("ts-audio-{}.1234.ac3", key(2)), 31),
            written(&dir, &format!("ts-audio-{}.wav", key(3)), 400),
            written(&dir, &format!("true-hd-{}.ac3", key(4)), 31),
            written(&dir, &format!("wave-{}.ac3", key(5)), 31),
        ];
        let index = dir.join("ts-index");
        std::fs::create_dir_all(&index).unwrap();
        let folder = dir.join(format!("ts-audio-{}.ac3", key(6)));
        std::fs::create_dir_all(&folder).unwrap();
        let kept = [
            written(&dir, &format!("ts-audio-{}.ac3", key(7)), 29),
            written(&dir, &format!("true-hd-{}.ac3", key(8)), 0),
            // (A part another program writes is not one of them: `remove_left_parts` looks at it.)
            written(
                &dir,
                &format!("ts-audio-{}.ac3.{}-0.part", key(9), std::process::id()),
                0,
            ),
            written(&dir, "media-facts.tsv", 400),
            written(&dir, &format!("thumb-{}.bin", key(10)), 400),
            written(&dir, &format!("wave-{}.bin", key(11)), 400),
            written(&dir, "ts-audio-not-a-key.ac3", 400),
            written(&dir, &format!("ts-audio-{}", key(12)), 400),
            written(&dir, "notes.txt", 400),
            written(&index, &format!("ts-audio-{}.ac3", key(13)), 400),
            written(&folder, "inside.ac3", 400),
        ];
        super::tidy_at_start(&dir, SystemTime::now());
        let there = |paths: &[std::path::PathBuf]| {
            paths
                .iter()
                .filter(|path| path.exists())
                .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(there(&gone), Vec::<String>::new());
        assert_eq!(there(&kept).len(), kept.len(), "{:?}", there(&kept));
    }

    /// M6.1766: sound taken out that is asked for again (each time, `crate::ts_audio::file_for`) is used now, and stays a
    /// month from then.
    #[test]
    fn sound_taken_out_that_is_used_again_stays() {
        let dir = disccraft_test_support::TempDir::new("used-sound").unwrap();
        let file = written(&dir, &format!("ts-audio-{:016x}.ac3", 7), 40);
        crate::temp_cache::used(&file);
        super::tidy_at_start(&dir, SystemTime::now());
        assert!(file.is_file());
        // A month after that, it goes.
        super::tidy_at_start(
            &dir,
            SystemTime::now() + Duration::from_secs(31 * 24 * 60 * 60),
        );
        assert!(!file.exists());
    }

    /// M6.1766: Clean takes away the Dolby Digital taken out beside TrueHD and of a WAV file as it takes the other sound
    /// taken out, and a start the parts of them that programs which ended left. (Both stayed, as files of none of the cache's.)
    #[test]
    fn clean_and_a_start_take_away_all_the_sound_taken_out() {
        for name in [
            "ts-audio-0123456789abcdef.ac3",
            "ts-audio-0123456789abcdef.12.ac3",
            "true-hd-0123456789abcdef.ac3",
            "wave-0123456789abcdef.ac3",
        ] {
            assert!(super::is_ours(name), "{name}");
        }
        for name in [
            "true-hd-0123.ac3",
            "wave-0123456789abcdef",
            "waves-0123456789abcdef.ac3",
        ] {
            assert!(!super::is_ours(name), "{name}");
        }
        let dir = disccraft_test_support::TempDir::new("left-sound-parts").unwrap();
        // (Parts of a writer that ended: not changed for a while, and nobody has them open.)
        let left = [
            written(&dir, "true-hd-0123456789abcdef.ac3.1-0.part", 1),
            written(&dir, "wave-0123456789abcdef.ac3.1-0.part", 1),
        ];
        super::tidy_at_start(&dir, SystemTime::now());
        let there: Vec<_> = left.iter().filter(|path| path.exists()).collect();
        assert!(there.is_empty(), "{there:?}");
    }

    /// M6.1640: the first waits of [`super::FAILED_WAIT`] tests ask for, of the facts whose keys have the marks in them
    /// ([`super::failed_waits_for_tests`]).
    pub(super) static FAILED_WAITS: std::sync::Mutex<Vec<(String, std::time::Duration)>> =
        std::sync::Mutex::new(Vec::new());

    /// M6.1691: past their bytes, the indexes kept between runs go least lately used first: one written long ago and read
    /// again now stays, and one written since and not read again goes. (The one read again went, as they went least
    /// lately written first.) One read again within a day of when it was written is left as it is.
    #[test]
    fn an_index_read_again_stays_past_one_written_since() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = disccraft_test_support::TempDir::new("index-trim")?;
        let store = super::IndexFiles {
            dir: dir.to_path_buf(),
        };
        let now = std::time::SystemTime::now();
        let hour = std::time::Duration::from_secs(60 * 60);
        let ages = [
            ("read-again", hour * 72),
            ("written-since", hour * 48),
            ("newest", hour),
        ];
        for (key, age) in ages {
            let file = dir.join(format!("{key}.idx"));
            std::fs::write(&file, [7; 100])?;
            std::fs::OpenOptions::new()
                .write(true)
                .open(&file)?
                .set_modified(now - age)?;
        }
        assert_eq!(store.load_index("read-again"), Some(vec![7; 100]));
        assert_eq!(store.load_index("newest"), Some(vec![7; 100]));
        store.trim_to(250);
        let kept = ages.map(|(key, _)| dir.join(format!("{key}.idx")).is_file());
        assert_eq!(kept, [true, false, true]);
        let newest = std::fs::metadata(dir.join("newest.idx"))?.modified()?;
        assert_eq!(newest, now - hour, "the newest, read again within a day");
        Ok(())
    }

    /// M6.1486: the files only asked what they are stay open, up to 64 and to the memory their tables may take; those whose
    /// pictures were read, up to 8. The least recently used go first, one wanted after the others, the last 8 and those being
    /// opened not at all.
    #[test]
    fn files_that_hold_pictures_are_let_go_first() {
        use super::{MOST_OPEN, to_let_go};
        const MB: u64 = 1 << 20;
        let known = (Some((false, 4 * MB)), false);
        let shown = (Some((true, 4 * MB)), false);
        let opening = (None, false);
        assert_eq!(to_let_go(&[known; MOST_OPEN], MOST_OPEN), None);
        assert_eq!(to_let_go(&[known; MOST_OPEN + 1], MOST_OPEN), Some(0));
        assert_eq!(to_let_go(&[shown; 8], MOST_OPEN), None);
        assert_eq!(to_let_go(&[shown; 9], MOST_OPEN), Some(0));
        let mut open = vec![known; 5];
        open.extend([shown; 9]);
        assert_eq!(to_let_go(&open, MOST_OPEN), Some(5));
        open.get_mut(5).unwrap().1 = true;
        assert_eq!(to_let_go(&open, MOST_OPEN), Some(6), "one wanted stays");
        // Long files: their tables take too much, but the last 8 stay.
        let long = (Some((false, 100 * MB)), false);
        assert_eq!(to_let_go(&[long; 9], MOST_OPEN), Some(0));
        assert_eq!(to_let_go(&[long; 8], MOST_OPEN), None);
        assert_eq!(to_let_go(&[opening; 40], 8), None);
    }

    /// M6.1427: a file closed goes from those kept open by its path, also when it has changed since it was opened, and
    /// without a look at it (a project closed may have hundreds, on a drive that takes seconds to answer).
    #[test]
    fn a_closed_file_goes_from_those_kept_open_without_a_look_at_it() {
        let dir = disccraft_test_support::TempDir::new("close-media").unwrap();
        let file = dir.path().join("clip.mkv");
        std::fs::write(&file, b"one").unwrap();
        let _ = slot(&FileKey::of(&file).unwrap());
        let absolute = std::path::absolute(&file).unwrap();
        let kept = || {
            OPEN.lock()
                .unwrap()
                .iter()
                .any(|(other, _)| other.path == absolute)
        };
        assert!(kept());
        std::fs::write(&file, b"changed since").unwrap();
        let stats = file_stats();
        close_media(&file);
        assert_eq!(file_stats(), stats, "looked at");
        assert!(!kept());
    }

    /// M6.1733: a file opened ahead ([`super::warm`]) while its folder is closed ([`super::close_media_in`]: the project preview
    /// that asked for it closed the files of the build's cache) is not kept open once it is opened (held so, as on a busy
    /// computer); one opened ahead after that is, as before. It stayed open until DiscCraft quit. M6.1739: and letting it go
    /// is no close of it ([`super::let_go_if_closed`]).
    #[test]
    fn a_file_opened_ahead_while_its_folder_is_closed_is_not_kept_open() {
        let dir = disccraft_test_support::TempDir::new("m1733-warm-closed").unwrap();
        let file = dir.path().join("m1733-warm-closed.wav");
        // A tenth of a second of silence, 48 kHz stereo.
        let samples = vec![0_u8; 19_200];
        let mut wav = Vec::new();
        wav.extend(b"RIFF");
        wav.extend((36 + samples.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16_u32.to_le_bytes());
        wav.extend([1, 0, 2, 0]);
        wav.extend(48_000_u32.to_le_bytes());
        wav.extend(192_000_u32.to_le_bytes());
        wav.extend([4, 0, 16, 0]);
        wav.extend(b"data");
        wav.extend((samples.len() as u32).to_le_bytes());
        wav.extend(samples);
        std::fs::write(&file, wav).unwrap();
        let opened = |file: &std::path::Path| {
            let started = std::time::Instant::now();
            while warming(file) && started.elapsed() < disccraft_test_support::LONGEST_WAIT {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            super::media_open(file)
        };
        super::slow_opens_for_tests("m1733-warm-closed", disccraft_test_support::LONGEST_WAIT);
        super::warm(&file);
        let meanwhile = (warming(&file), super::media_open(&file));
        super::close_media_in(dir.path());
        let then = super::closes_so_far();
        super::slow_opens_for_tests("m1733-warm-closed", std::time::Duration::ZERO);
        let closed = opened(&file);
        // M6.1739: letting it go is no close of it (what asks for it after the close keeps it open as it ends).
        let closed_again = super::closed_since(then, &file);
        super::warm(&file);
        let after = opened(&file);
        close_media(&file);
        assert_eq!(
            (meanwhile, closed, closed_again, after),
            ((true, false), false, false, true)
        );
    }

    #[test]
    fn a_file_whose_reader_panics_is_not_opened_for_ever() {
        let dir = disccraft_test_support::TempDir::new("warm-panic").unwrap();
        let file = dir.path().join("damaged.mkv");
        std::fs::write(&file, b"damaged").unwrap();
        let key = FileKey::of(&file).unwrap();
        let begin = || {
            let mut warming = WARMING.lock().unwrap();
            let _ = warming.get_or_insert_with(HashSet::new).insert(key.clone());
        };
        begin();
        assert!(warming(&file));
        let worker = std::thread::spawn({
            let key = key.clone();
            move || open_guarded(&key, || panic!("a damaged file"))
        });
        assert!(worker.join().is_ok());
        assert!(!warming(&file), "still being opened");
        assert!(refused_file(&key), "waited for");
        // M6.1062: one that another program held is asked about again.
        open_again(&file);
        assert!(!refused_file(&key));
        // One that opens is neither.
        let good = dir.path().join("good.mkv");
        std::fs::write(&good, b"good").unwrap();
        let key = FileKey::of(&good).unwrap();
        open_guarded(&key, || true);
        assert!(!warming(&good) && !refused_file(&key));
    }

    /// M6.1634: what is found of a file that cannot be read now (another program holds it) is not remembered between runs:
    /// it was what is found of a file without what was asked, and it stayed for as long as the file did. It is kept while
    /// the program runs (what asks for it does not find it out over and over), until the file can be read. So is what is
    /// found of one that could not be opened as media in this run (held while [`warm`] opened it), until it is asked about
    /// again ([`open_again`]).
    #[cfg(windows)]
    #[test]
    fn what_is_found_of_a_file_that_cannot_be_read_is_not_remembered() {
        use super::{
            FACTS, fact, fact_key, fact_of, fact_of_the_file, remember, remember_of,
            remember_of_the_file,
        };
        use std::os::windows::fs::OpenOptionsExt;
        let unsure = |key: &str| FACTS.lock().unwrap().unsure.contains_key(key);
        let dir = disccraft_test_support::TempDir::new("held-facts").unwrap();
        let file = dir.path().join("held.mov");
        std::fs::write(&file, b"held").unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        assert!(std::fs::File::open(&file).is_err(), "not held");
        remember("m1634 fact", &file, "0");
        remember_of_the_file("m1634 whole", &file, "0");
        let key = FileKey::of(&file).unwrap();
        remember_of("m1634 of", &key, "0");
        // Kept while it is held, not to be written.
        let the_fact = fact_key("m1634 fact", &file).unwrap();
        assert!(unsure(&the_fact));
        assert_eq!(fact("m1634 fact", &file).as_deref(), Some("0"));
        assert_eq!(fact_of_the_file("m1634 whole", &file).as_deref(), Some("0"));
        assert_eq!(fact_of("m1634 of", &key).as_deref(), Some("0"));
        // Held while it was opened as media: refused in this run, and what is found of it is not written.
        open_guarded(&key, || false);
        assert!(refused_file(&key));
        drop(held);
        assert_eq!(fact("m1634 fact", &file).as_deref(), Some("0"), "refused");
        remember("m1634 other", &file, "0");
        assert!(unsure(&fact_key("m1634 other", &file).unwrap()));
        // Let go and asked about again: found out again, and remembered.
        open_again(&file);
        assert_eq!(fact("m1634 fact", &file), None);
        assert_eq!(fact_of_the_file("m1634 whole", &file), None);
        assert_eq!(fact_of("m1634 of", &key), None);
        remember("m1634 fact", &file, "1");
        remember_of_the_file("m1634 whole", &file, "1");
        remember_of("m1634 of", &key, "1");
        assert_eq!(fact("m1634 fact", &file).as_deref(), Some("1"));
        assert_eq!(fact_of_the_file("m1634 whole", &file).as_deref(), Some("1"));
        assert_eq!(fact_of("m1634 of", &key).as_deref(), Some("1"));
        assert!(!unsure(&the_fact));
        // The same value found once it can be read is written too.
        remember("m1634 other", &file, "0");
        assert!(!unsure(&fact_key("m1634 other", &file).unwrap()));
    }

    /// M6.1640: what is found of a file reading of which failed on the way in this run (the network went, the disk gave an
    /// error) is not written to the facts' file, nor put in place of what was found of it before without a failure. It is
    /// given for a while, then found out again; while readings fail meanwhile, after twice as long each time, else it is
    /// given while the program runs. A file that changed is one reading of which did not fail.
    #[test]
    fn what_is_found_of_a_file_whose_reading_failed_is_not_written() {
        use super::{doubt_for_tests, fact, failed_waits_for_tests, remember};
        use std::io::Read;
        use std::time::Duration;
        let dir = disccraft_test_support::TempDir::new("m1640-cache").unwrap();
        let file = dir.path().join("m1640-kept.mov");
        std::fs::write(&file, [1u8; 64]).unwrap();
        let fail = || {
            crate::read_trouble::fail_reads_for_tests("m1640-kept", Some(0));
            let mut reading = crate::read_trouble::open_file(&file).unwrap();
            assert!(reading.read(&mut [0; 8]).is_err());
            crate::read_trouble::fail_reads_for_tests("m1640-kept", None);
        };
        remember("m1640 sure", &file, "1");
        assert!(crate::may_be_remembered(&file));
        fail();
        assert!(!crate::may_be_remembered(&file));
        // Not in place of what was found before.
        remember("m1640 sure", &file, "0");
        assert_eq!(fact("m1640 sure", &file).as_deref(), Some("1"));
        assert_eq!(doubt_for_tests("m1640 sure", &file), None);
        // Given for a while, not written.
        remember("m1640 failed", &file, "0");
        assert_eq!(fact("m1640 failed", &file).as_deref(), Some("0"));
        assert_eq!(
            doubt_for_tests("m1640 failed", &file),
            Some(("failed", super::FAILED_WAIT))
        );
        // Found out again once its time is up: after twice as long while readings fail, else kept.
        failed_waits_for_tests("m1640 again", Duration::from_millis(1));
        remember("m1640 again", &file, "0");
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(fact("m1640 again", &file), None);
        fail();
        remember("m1640 again", &file, "0");
        assert_eq!(
            doubt_for_tests("m1640 again", &file),
            Some(("failed", Duration::from_millis(2)))
        );
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(fact("m1640 again", &file), None);
        remember("m1640 again", &file, "1");
        assert_eq!(
            doubt_for_tests("m1640 again", &file),
            Some(("kept", Duration::from_millis(2)))
        );
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(fact("m1640 again", &file).as_deref(), Some("1"));
        // A failure on another thread (a reading ahead) counts as well.
        let other = dir.path().join("m1640-ahead.mov");
        std::fs::write(&other, [1u8; 64]).unwrap();
        crate::read_trouble::fail_reads_for_tests("m1640-ahead", Some(16));
        let reader = std::sync::Arc::new(crate::read_trouble::file_reader(&other).unwrap());
        let ahead = std::sync::Arc::clone(&reader);
        let read = std::thread::spawn(move || {
            filmcraft_media::reader::ByteReader::read_at(&*ahead, 8, &mut [0; 16]).is_err()
        });
        assert!(read.join().unwrap());
        crate::read_trouble::fail_reads_for_tests("m1640-ahead", None);
        remember("m1640 failed", &other, "0");
        assert_eq!(
            doubt_for_tests("m1640 failed", &other).map(|(how, _)| how),
            Some("failed")
        );
        // Once the file changes, what is found of it is written.
        std::fs::write(&file, [2u8; 65]).unwrap();
        assert!(crate::may_be_remembered(&file));
        remember("m1640 failed", &file, "1");
        assert_eq!(doubt_for_tests("m1640 failed", &file), None);
    }

    /// An MPEG-2 video stream of `pictures` grey pictures (NTSC), as a file holds it.
    fn grey_stream(pictures: usize) -> Vec<u8> {
        use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
        let mut encoder = Encoder::new(EncoderConfig {
            standard: disccraft_mpeg2venc::Standard::Ntsc,
            gop_size: 6,
            bitrate: 4_000_000,
            max_bitrate: 8_000_000,
            wide: false,
            format: Format::Sd,
            pulldown: false,
        })
        .unwrap();
        let frame = disccraft_mpeg2venc::Frame420 {
            width: 720,
            height: 480,
            y: vec![100; 720 * 480],
            cb: vec![128; 360 * 240],
            cr: vec![128; 360 * 240],
        };
        let mut stream: Vec<u8> = (0..pictures)
            .flat_map(|_| encoder.encode_frame(&frame).unwrap())
            .collect();
        stream.extend(encoder.finish());
        stream
    }

    /// M6.1653: what was found of a file while its reading failed, once its time is up, is given as it was to a thread that
    /// does not wait (the window's pass), which does not read the file for it: it read it again itself, each reading as long
    /// as a network drive that is going takes for it. It is found out again on a thread of its own, and kept while the
    /// program runs once its reading does not fail.
    #[test]
    fn what_was_found_while_reading_failed_is_found_again_off_the_windows_thread() {
        use super::{doubt_for_tests, failed_waits_for_tests, looking_again_for_tests};
        use crate::read_trouble::{
            fail_reads_for_tests, troubled_reads_for_tests, troubled_reads_here_for_tests,
        };
        use std::io::Read;
        use std::time::{Duration, Instant};
        let dir = disccraft_test_support::TempDir::new("m1653-again").unwrap();
        let file = dir.path().join("m1653-again.m2v");
        std::fs::write(&file, grey_stream(6)).unwrap();
        // Reading it failed on the way (the network went for a while): what is found of it now is given for a while.
        fail_reads_for_tests("m1653-again", Some(0));
        let mut reading = crate::read_trouble::open_file(&file).unwrap();
        assert!(reading.read(&mut [0; 8]).is_err());
        drop(reading);
        fail_reads_for_tests("m1653-again", None);
        failed_waits_for_tests("m1653-again", Duration::from_millis(1));
        let probe = crate::probe_video(&file).unwrap();
        let how = || doubt_for_tests("video", &file).map(|(how, _)| how);
        assert_eq!(how(), Some("failed"));
        std::thread::sleep(Duration::from_millis(20));
        // Its time is up: the window's pass is given it as it was, without reading the file (its readings counted).
        troubled_reads_for_tests("m1653-again", Duration::ZERO, Some(u64::MAX));
        let read = troubled_reads_here_for_tests();
        let given = {
            let _pass = crate::NoWait::begin(true);
            crate::probe_video(&file).map(|probe| probe.seconds)
        };
        let read = troubled_reads_here_for_tests() - read;
        troubled_reads_for_tests("m1653-again", Duration::ZERO, None);
        assert_eq!((given.ok(), read), (Some(probe.seconds), 0));
        // Found out again on a thread of its own.
        let began = Instant::now();
        while looking_again_for_tests(&file) || how() != Some("kept") {
            assert!(
                began.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "{:?}",
                how()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        close_media(&file);
    }

    /// M6.1660: a file that could not be opened as media because its reading failed (a network drive that went while it was
    /// opened) is opened again in a while, once it can be read, and told as opened again: it stayed one that cannot be opened
    /// for as long as DiscCraft ran. One that is no media is refused again, and not opened again after that; one chosen
    /// again ([`open_again`]) is opened when it is asked for.
    #[test]
    fn a_file_whose_reading_failed_is_opened_again_once_it_reads() {
        use crate::read_trouble::fail_reads_for_tests;
        use std::time::{Duration, Instant};
        let mark = "opened-again-once-read";
        let dir = disccraft_test_support::TempDir::new(mark).unwrap();
        let (file, none) = (
            dir.path().join(format!("{mark}.m2v")),
            dir.path().join(format!("{mark}-none.mpg")),
        );
        std::fs::write(&file, grey_stream(6)).unwrap();
        std::fs::write(&none, vec![0x5a_u8; 64 * 1024]).unwrap();
        let until = |done: &dyn Fn() -> bool| {
            let began = Instant::now();
            while !done() {
                assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
                let _ = super::open_again_when_due(&|path| path.to_string_lossy().contains(mark));
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        super::again_waits_for_tests(mark, Some(Duration::from_millis(50)));
        fail_reads_for_tests(mark, Some(0));
        super::warm(&file);
        super::warm(&none);
        until(&|| !warming(&file) && !warming(&none));
        let (key, none_key) = (FileKey::of(&file).unwrap(), FileKey::of(&none).unwrap());
        let refused_now = (refused_file(&key), refused_file(&none_key));
        fail_reads_for_tests(mark, None);
        let again = |key: &FileKey| {
            super::REFUSED
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|refused| refused.get(key).copied())
        };
        until(&|| !refused_file(&key) && !warming(&file));
        let mine = |told: &mut super::OpenedAgainTold| {
            let opened = super::opened_again(told).into_iter();
            opened
                .filter(|path| path.to_string_lossy().contains(mark))
                .collect::<Vec<_>>()
        };
        let opened = mine(&mut super::OpenedAgainTold::default());
        // The one that is no media, read whole: refused for good.
        until(&|| again(&none_key).is_some_and(|again| again.is_none()) && !warming(&none));
        let probe = crate::probe_video(&file).map(|probe| probe.width);
        super::again_waits_for_tests(mark, None);
        assert_eq!(refused_now, (true, true), "while they could not be read");
        assert_eq!(opened, vec![std::path::absolute(&file).unwrap()]);
        assert_eq!(probe.ok(), Some(720));
        assert!(refused_file(&none_key));
        let mut told = super::OpenedAgainTold::default();
        assert_eq!(mine(&mut told), opened, "told to another who asks");
        assert!(mine(&mut told).is_empty(), "told once");
        // Chosen again: asked about anew.
        open_again(&none);
        assert!(!refused_file(&none_key));
        close_media(&file);
    }

    /// M6.1666: only the files the window wants (those of its project) are opened again in a while, and only while one of those
    /// is being opened again is it to look again in a moment (M6.1667): one of a project closed since, being opened again on a
    /// drive that does not answer, had it drawn again every quarter of a second for as long as that went on.
    #[test]
    fn only_the_files_wanted_are_opened_again_and_looked_at_soon() {
        use crate::read_trouble::fail_reads_for_tests;
        use std::time::{Duration, Instant};
        let mark = "opened-again-if-wanted";
        let dir = disccraft_test_support::TempDir::new(mark).unwrap();
        let file = dir.path().join(format!("{mark}.m2v"));
        std::fs::write(&file, grey_stream(6)).unwrap();
        let ours = |path: &std::path::Path| path.to_string_lossy().contains(mark);
        let being_opened = || {
            let opening = super::OPENING_AGAIN.lock().unwrap();
            opening.iter().any(|path| ours(path))
        };
        let until = |done: &dyn Fn() -> bool, wanted: &dyn Fn(&std::path::Path) -> bool| {
            let began = Instant::now();
            while !done() {
                assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
                let _ = super::open_again_when_due(wanted);
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        // (Long enough to tell the next time from the moment.)
        super::again_waits_for_tests(mark, Some(Duration::from_secs(1)));
        fail_reads_for_tests(mark, Some(0));
        super::warm(&file);
        until(&|| !warming(&file), &|_| false);
        fail_reads_for_tests(mark, None);
        // Its opening again does not end (a drive that does not answer).
        crate::slow_opens_for_tests(mark, Duration::from_secs(60));
        let began = Instant::now();
        while began.elapsed() < Duration::from_millis(1500) {
            let _ = super::open_again_when_due(&|_| false);
            std::thread::sleep(Duration::from_millis(10));
        }
        let not_wanted = (being_opened(), super::open_again_when_due(&|_| false));
        until(&being_opened, &ours);
        let wanted = super::open_again_when_due(&ours);
        let other = super::open_again_when_due(&|_| false);
        crate::slow_opens_for_tests(mark, Duration::ZERO);
        until(&|| !warming(&file), &|_| false);
        super::again_waits_for_tests(mark, None);
        close_media(&file);
        assert_eq!(not_wanted, (false, None), "not wanted");
        let soon = Duration::from_millis(250);
        assert!(wanted.is_some_and(|wanted| wanted <= soon), "{wanted:?}");
        assert_eq!(other, None, "another's");
    }

    /// M6.1667: each who asks what was opened again (each window of a program of several, as tests are) is told of it once:
    /// the first to ask took it all. A file is kept once, by the last time it was opened again, and at most
    /// [`super::MOST_OPENED_AGAIN`] of them.
    #[test]
    fn each_who_asks_is_told_of_the_files_opened_again() {
        let file = std::path::PathBuf::from("told-to-each-who-asks.m2v");
        let mine = |told: &mut super::OpenedAgainTold| {
            let opened = super::opened_again(told).into_iter();
            opened.filter(|path| *path == file).count()
        };
        let (mut first, mut second) = Default::default();
        let _ = (
            super::opened_again(&mut first),
            super::opened_again(&mut second),
        );
        super::OPENED_AGAIN.lock().unwrap().note(file.clone());
        let told = (mine(&mut first), mine(&mut second), mine(&mut first));
        assert_eq!(told, (1, 1, 0), "the first, the second, the first again");
        let mut kept = super::OpenedAgain {
            last: 0,
            files: Vec::new(),
        };
        for at in 0..super::MOST_OPENED_AGAIN + 10 {
            kept.note(std::path::PathBuf::from(format!("{at}.m2v")));
            kept.note(file.clone());
        }
        let last = kept.files.last().map(|(at, path)| (*at, path.clone()));
        let length = kept.files.len();
        let first_kept = kept.files.first().map(|(_, path)| path.clone());
        assert_eq!(
            (length, last),
            (super::MOST_OPENED_AGAIN, Some((kept.last, file)))
        );
        assert_eq!(first_kept, Some(std::path::PathBuf::from("11.m2v")));
    }

    /// M6.1653: a file found not to open as media is not read again by a thread that does not wait (the window's pass) to be
    /// probed: the edits of a timeline of it read its head on the window's thread (8 times for a chapter and a trim). A
    /// thread that waits asks as before (M6.1660: and finds what it asks of the file's head kept since it was opened, so it
    /// reads nothing of it either).
    #[test]
    fn a_file_that_does_not_open_is_not_read_again_on_the_windows_thread() {
        use crate::read_trouble::{troubled_reads_for_tests, troubled_reads_here_for_tests};
        use std::time::Duration;
        let dir = disccraft_test_support::TempDir::new("m1653-refused").unwrap();
        let file = dir.path().join("m1653-refused.mpg");
        std::fs::write(&file, vec![0x5a_u8; 64 * 1024]).unwrap();
        super::warm(&file);
        let began = std::time::Instant::now();
        while warming(&file) {
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(refused_file(&FileKey::of(&file).unwrap()));
        troubled_reads_for_tests("m1653-refused", Duration::ZERO, Some(u64::MAX));
        let probed = |waits: bool| {
            let read = troubled_reads_here_for_tests();
            let _pass = crate::NoWait::begin(!waits);
            let probe = crate::probe_video(&file);
            (probe.is_ok(), troubled_reads_here_for_tests() - read)
        };
        let (window, waiting) = (probed(false), probed(true));
        troubled_reads_for_tests("m1653-refused", Duration::ZERO, None);
        assert_eq!(window, (false, 0), "the window's");
        assert!(!waiting.0, "{waiting:?}");
    }

    /// M6.1431: a file a Blu-ray's playlist told the length of (a damaged clip) that does not open is not waited for: its
    /// pictures were "being opened" for as long as DiscCraft ran.
    #[test]
    fn a_told_file_that_does_not_open_is_not_waited_for() {
        let dir = disccraft_test_support::TempDir::new("warm-told").unwrap();
        let file = dir.path().join("00001.m2ts");
        std::fs::write(&file, vec![0x5a_u8; 64 * 1024]).unwrap();
        crate::tell_video(
            &file,
            &crate::VideoProbe {
                seconds: 10.0,
                width: 1920,
                height: 1080,
                fps: 29.97,
                wide: true,
                has_audio: false,
            },
        );
        assert!(crate::probe_video(&file).is_ok(), "told");
        super::warm(&file);
        let began = std::time::Instant::now();
        while warming(&file) {
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(super::media_open(&file), "its pictures are waited for");
        assert!(refused_file(&FileKey::of(&file).unwrap()));
    }

    /// M6.1441: while a thread holds the first source it opens, its file is asked of that source, also once it has been
    /// let go of those kept open (the others opened meanwhile); and opened again once it is not held.
    #[test]
    fn the_first_source_opened_is_held() {
        use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
        let dir = disccraft_test_support::TempDir::new("held-first").unwrap();
        let file = dir.path().join("clip.m2v");
        let mut encoder = Encoder::new(EncoderConfig {
            standard: disccraft_mpeg2venc::Standard::Ntsc,
            gop_size: 6,
            bitrate: 4_000_000,
            max_bitrate: 8_000_000,
            wide: false,
            format: Format::Sd,
            pulldown: false,
        })
        .unwrap();
        let frame = disccraft_mpeg2venc::Frame420 {
            width: 720,
            height: 480,
            y: vec![100; 720 * 480],
            cb: vec![128; 360 * 240],
            cr: vec![128; 360 * 240],
        };
        let mut stream: Vec<u8> = (0..6)
            .flat_map(|_| encoder.encode_frame(&frame).unwrap())
            .collect();
        stream.extend(encoder.finish());
        std::fs::write(&file, stream).unwrap();
        let opened = || crate::source::OPENED_HERE.get();
        let before = opened();
        {
            let _held = crate::source::Held::first();
            assert!(crate::source::Source::open(&file).is_ok());
            close_media(&file);
            assert!(crate::source::Source::open(&file).is_ok());
            assert_eq!(opened() - before, 1, "held");
        }
        close_media(&file);
        assert!(crate::source::Source::open(&file).is_ok());
        assert_eq!(opened() - before, 2, "let go");
    }

    /// M6.1441: a look carried to another thread sees the files there as it saw them, without asking the system again,
    /// and has its number; a thread with a look of its own goes on with that one, and one without a look sees the files as
    /// they are.
    #[test]
    fn a_look_carried_to_another_thread_sees_the_files_as_it_did() {
        let dir = disccraft_test_support::TempDir::new("carried-look").unwrap();
        let file = dir.path().join("clip.m2v");
        std::fs::write(&file, b"one").unwrap();
        let look = super::OneLook::new();
        let seen = FileKey::of(&file).unwrap();
        std::fs::write(&file, b"longer").unwrap();
        let carried = super::OneLook::carried().unwrap();
        let number = super::OneLook::current();
        std::thread::scope(|scope| {
            let held = scope.spawn(|| {
                let _look = carried.hold();
                let stats = file_stats();
                let key = FileKey::of(&file).unwrap();
                (key, file_stats() - stats, super::OneLook::current())
            });
            assert_eq!(held.join().unwrap(), (seen.clone(), 0, number));
            let own = scope.spawn(|| {
                let _own = super::OneLook::new();
                let mine = super::OneLook::current();
                let _carried = carried.hold();
                (
                    FileKey::of(&file).unwrap(),
                    super::OneLook::current() == mine,
                )
            });
            let (key, mine) = own.join().unwrap();
            assert!(key != seen && mine, "its own look");
            let without = scope.spawn(|| FileKey::of(&file).unwrap());
            assert!(without.join().unwrap() != seen);
        });
        drop(look);
        assert!(super::OneLook::carried().is_none());
    }

    /// M6.1539: a file's size and time are asked of the system once while a look is held, and are as the look first saw
    /// them; without a look, as the file is then.
    #[test]
    fn a_files_stamp_is_asked_once_in_a_look() {
        let dir = disccraft_test_support::TempDir::new("stamp-in-a-look").unwrap();
        let file = dir.path().join("clip.m2v");
        std::fs::write(&file, b"one").unwrap();
        let look = super::OneLook::new();
        let stats = file_stats();
        let first = super::file_stamp(&file).unwrap();
        std::fs::write(&file, b"longer").unwrap();
        for _ in 0..10 {
            assert_eq!(super::file_stamp(&file), Some(first));
        }
        assert_eq!(first.0, 3);
        assert_eq!(file_stats() - stats, 1);
        drop(look);
        assert_eq!(super::file_stamp(&file).map(|(len, _)| len), Some(6));
        std::fs::write(&file, b"longer still").unwrap();
        assert_eq!(super::file_stamp(&file).map(|(len, _)| len), Some(12));
        assert_eq!(super::file_stamp(&dir.path().join("gone.m2v")), None);
        // (The next look, as the next check of the same run, sees the file as it is then.)
        std::fs::write(&file, b"and longer still").unwrap();
        let _look = super::OneLook::new();
        assert_eq!(super::file_stamp(&file).map(|(len, _)| len), Some(16));
    }

    /// M6.1556: an answer about what is no file is remembered under its kind and what it is about, and a kind of other than
    /// letters and digits, or what it is about or a value with a tab or a line break, is not.
    #[test]
    fn an_answer_is_remembered_by_what_it_is_about() {
        let about = "3 Dvd { standard: Ntsc } 720x480 00ff";
        assert_eq!(super::remembered_answer("m1556test", about), None);
        super::remember_answer("m1556test", about, "1 2 3 4 5");
        assert_eq!(
            super::remembered_answer("m1556test", about).as_deref(),
            Some("1 2 3 4 5")
        );
        assert_eq!(super::remembered_answer("m1556other", about), None);
        assert_eq!(super::remembered_answer("m1556test", "3"), None);
        super::remember_answer("m1556test", about, "6 7 8 9 10");
        assert_eq!(
            super::remembered_answer("m1556test", about).as_deref(),
            Some("6 7 8 9 10")
        );
        super::remember_answer("m1556test", about, "a\tb");
        super::remember_answer("m1556test", "a\tb", "1");
        super::remember_answer("m1556 test", "c", "1");
        super::remember_answer("", "d", "1");
        assert_eq!(
            super::remembered_answer("m1556test", about).as_deref(),
            Some("6 7 8 9 10")
        );
        for (kind, about) in [("m1556test", "a\tb"), ("m1556 test", "c"), ("", "d")] {
            assert_eq!(
                super::remembered_answer(kind, about),
                None,
                "{kind} {about}"
            );
        }
    }

    /// M6.1539: whether a path is a file is as a look held first saw it; without a look, as it is then. A folder is no
    /// file.
    #[test]
    fn whether_a_path_is_a_file_is_asked_once_in_a_look() {
        let dir = disccraft_test_support::TempDir::new("file-in-a-look").unwrap();
        let file = dir.path().join("clip.m2v");
        std::fs::write(&file, b"one").unwrap();
        let look = super::OneLook::new();
        for _ in 0..10 {
            assert!(super::is_a_file(&file));
            assert!(!super::is_a_file(dir.path()));
        }
        std::fs::remove_file(&file).unwrap();
        assert!(super::is_a_file(&file));
        drop(look);
        assert!(!super::is_a_file(&file));
        // (A look after it asks again.)
        let look = super::OneLook::new();
        assert!(!super::is_a_file(&file));
        std::fs::write(&file, b"two").unwrap();
        assert!(!super::is_a_file(&file));
        drop(look);
        assert!(super::is_a_file(&file));
    }

    /// M6.1663: the facts of a place's files (a drive's) are found a few at a time, in their order, and a place whose files
    /// are not answered does not hold another's. Each file had a thread of its own: as many reading at once as there were
    /// files imported.
    #[test]
    fn the_facts_of_a_places_files_are_found_a_few_at_a_time() {
        use super::{PLACE_THREADS, PLACES, find_fact_at, finding};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};
        static HOLD: AtomicBool = AtomicBool::new(true);
        /// Found once the test lets it (of the held files): a drive that does not answer.
        fn found(path: &std::path::Path) {
            let held = path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("held"));
            let began = Instant::now();
            while held
                && HOLD.load(Ordering::Relaxed)
                && began.elapsed() < disccraft_test_support::LONGEST_WAIT
            {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let mark = "places-a-few-at-a-time";
        let dir = disccraft_test_support::TempDir::new(mark).unwrap();
        let files = |name: &str, count: usize| -> Vec<std::path::PathBuf> {
            (0..count)
                .map(|n| {
                    let file = dir.path().join(format!("{name}-{n}.m2v"));
                    std::fs::write(&file, b"m1663").unwrap();
                    file
                })
                .collect()
        };
        let (held, other) = (files("held", 3 * PLACE_THREADS), files("other", 3));
        let kind = "m1663 place";
        let place = |name: &str| format!("{mark} {name}");
        for file in &held {
            assert!(find_fact_at(file, kind, found, place("held")));
        }
        for file in &other {
            assert!(find_fact_at(file, kind, found, place("other")));
        }
        let counts = |name: &str| {
            let places = PLACES.lock().unwrap();
            let at = places.as_ref().and_then(|places| places.get(&place(name)));
            at.map_or((0, 0), |at| (at.running, at.waiting.len()))
        };
        let until = |done: &dyn Fn() -> bool, wait: Duration| {
            let began = Instant::now();
            while !done() && began.elapsed() < wait {
                std::thread::sleep(Duration::from_millis(5));
            }
            done()
        };
        // (M6.1748: and its threads ended: the last fact is found a moment before its thread is.)
        let others = until(
            &|| !other.iter().any(|file| finding(file, kind)) && counts("other") == (0, 0),
            disccraft_test_support::LONGEST_WAIT,
        );
        let expected = (PLACE_THREADS, held.len() - PLACE_THREADS);
        let _ = until(&|| counts("held") == expected, Duration::from_secs(10));
        let held_counts = counts("held");
        let still = held.iter().filter(|file| finding(file, kind)).count();
        HOLD.store(false, Ordering::Relaxed);
        let ended = until(
            &|| !held.iter().any(|file| finding(file, kind)) && counts("held") == (0, 0),
            disccraft_test_support::LONGEST_WAIT,
        );
        assert!(others, "the other place's, while the held ones wait");
        assert_eq!(
            still,
            held.len(),
            "being found (warming), also those waiting"
        );
        assert_eq!(
            held_counts, expected,
            "threads, and the files waiting for them"
        );
        assert!(ended, "all found, and its threads ended");
        assert_eq!(counts("other"), (0, 0));
    }
}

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
use std::sync::{Arc, LazyLock, Mutex};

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
    if let Ok(mut open) = OPEN.lock() {
        open.retain(|(other, _)| other.path != path);
    }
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
}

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
    // M6.1502: what programs that ended while they wrote in it left.
    if may_write() {
        remove_left_parts(dir, &mut Cleaned::default());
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
/// The most bytes the indexes of one folder take: past it, the least lately written go.
const INDEX_BYTES: u64 = 1 << 30;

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

    /// Takes the least lately written indexes away until they take at most [`INDEX_BYTES`].
    fn trim(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let meta = entry.metadata().ok()?;
                let path = entry.path();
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
            if total <= INDEX_BYTES {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }

    /// The index saved under `key`.
    fn load_index(&self, key: &str) -> Option<Vec<u8>> {
        std::fs::read(self.file(key)?).ok()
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
/// (M6.366: `ts-audio-<16 hex digits>.<ext>`) and the blobs (`<kind>-<16 hex digits>.bin`).
fn is_ours(name: &str) -> bool {
    let hex = |key: &str| key.len() == 16 && key.chars().all(|c| c.is_ascii_hexdigit());
    name == "media-facts.tsv"
        || name
            .strip_prefix("ts-audio-")
            .and_then(|rest| rest.split_once('.'))
            .is_some_and(|(key, _)| hex(key))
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
    let folders: [(PathBuf, fn(&str) -> bool); 3] = [
        // (And the file that tells whether the folder can be written, `can_write`.)
        (dir.to_path_buf(), |name| is_ours(name) || name == WRITTEN),
        (dir.join(MKV_INDEX_DIR), is_an_index),
        (dir.join(TS_INDEX_DIR), is_an_index),
    ];
    for (folder, whose) in folders {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok).take(MOST_LOOKED_AT) {
            let path = entry.path();
            let name = entry.file_name();
            let left = name.to_str().and_then(part_for).is_some_and(whose)
                && disccraft_project::left_by_its_writer(&path, PART_LEFT);
            if left {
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
    let file = FileKey::of(path)?;
    // M6.1151: what was remembered of the programme that was taken before is not true of the one that is.
    let which = match crate::programmes::was_another(&file, path) {
        true => "largest picture: ",
        false => "",
    };
    // M9.182: nor what was of a file whose colours or channels the media readers read otherwise now.
    let read = crate::read_otherwise::remembered_as(&file, path);
    Some(format!("{which}{read}{kind}\t{}", file.text()?))
}

fn key_of_the_file(kind: &str, path: &Path) -> Option<String> {
    Some(format!("{kind}\t{}", FileKey::of(path)?.text()?))
}

/// The fact `kind` remembered of the file `path` as it is now.
pub(crate) fn fact(kind: &str, path: &Path) -> Option<String> {
    known(&fact_key(kind, path)?)
}

/// [`fact`] about the file as a whole (M6.1151: which of its programmes is taken), not about the programme that is.
pub(crate) fn fact_of_the_file(kind: &str, path: &Path) -> Option<String> {
    known(&key_of_the_file(kind, path)?)
}

fn known(key: &str) -> Option<String> {
    let facts = FACTS.lock().ok()?;
    facts.values.get(key).cloned()
}

/// Remembers the fact `kind` of the file `path` (a value without tabs or line breaks).
pub(crate) fn remember(kind: &str, path: &Path, value: &str) {
    if let Some(key) = fact_key(kind, path) {
        keep(key, value);
    }
}

/// [`remember`] for [`fact_of_the_file`].
pub(crate) fn remember_of_the_file(kind: &str, path: &Path, value: &str) {
    if let Some(key) = key_of_the_file(kind, path) {
        keep(key, value);
    }
}

/// M9.182: [`fact_of_the_file`] of the file that is `file` now (it is not asked about again).
pub(crate) fn fact_of(kind: &str, file: &FileKey) -> Option<String> {
    known(&format!("{kind}\t{}", file.text()?))
}

/// [`remember_of_the_file`] for [`fact_of`].
pub(crate) fn remember_of(kind: &str, file: &FileKey, value: &str) {
    if let Some(text) = file.text() {
        keep(format!("{kind}\t{text}"), value);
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
        keep(key, value);
    }
}

/// The key of an answer of `kind` (letters and digits) about `about` (without tabs or line breaks); `None` for others. (The
/// facts of files have their kind and the file's path, size and time.)
fn answer_key(kind: &str, about: &str) -> Option<String> {
    let kind_fits = !kind.is_empty() && kind.chars().all(|c| c.is_ascii_alphanumeric());
    (kind_fits && !about.contains(['\t', '\n', '\r'])).then(|| format!("answer {kind}\t{about}"))
}

fn keep(key: String, value: &str) {
    if value.contains(['\t', '\n', '\r']) {
        return;
    }
    {
        let Ok(mut facts) = FACTS.lock() else {
            return;
        };
        let line = format!("{key}\t{value}\n");
        if facts.values.insert(key, value.to_string()).as_deref() == Some(value) {
            return;
        }
        if facts.file.is_none() || !may_write() {
            return;
        }
        facts.unwritten.push(line);
    }
    write_kept();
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

/// Remembers `bytes` of the file `path` under `kind` (letters and digits), when the probe cache is on.
pub fn store_blob(kind: &str, path: &Path, bytes: &[u8]) {
    if !kind.chars().all(|c| c.is_ascii_alphanumeric()) {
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
/// ahead over and over.
static REFUSED: Mutex<Option<HashSet<FileKey>>> = Mutex::new(None);

fn refused(path: &Path) -> bool {
    let Some(key) = FileKey::of(path) else {
        // A file that is not there has nothing to wait for.
        return true;
    };
    refused_file(&key)
}

/// Whether [`warm`] found that the file `key` cannot be opened as media.
pub(crate) fn refused_file(key: &FileKey) -> bool {
    REFUSED
        .lock()
        .ok()
        .and_then(|refused| refused.as_ref().map(|set| set.contains(key)))
        .unwrap_or(false)
}

/// Forgets that the media file `path` could not be opened: another program held it, and it has let go (M6.1062; the file
/// itself is the one it was).
pub fn open_again(path: &Path) {
    if let Some(key) = FileKey::of(path)
        && let Ok(mut refused) = REFUSED.lock()
        && let Some(refused) = refused.as_mut()
    {
        let _ = refused.remove(&key);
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
    let spawned = std::thread::Builder::new()
        .name("media-open".to_string())
        .spawn(move || {
            // (A timeline of photos asks for all of them at once.)
            let _turn = disccraft_photo::Turn::to_open(&path);
            slower_opens::wait(&path);
            open_guarded(&done, || open_and_ask(&path));
        });
    if spawned.is_err() {
        warmed(&key);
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
}

/// Opens the file of `key` by `open`, which answers whether it is one to wait for. M6.997: a damaged file that a
/// reader panics on is left alone like one that does not open; it was "being opened" for as long as DiscCraft ran.
fn open_guarded(key: &FileKey, open: impl FnOnce() -> bool) {
    let usable = std::panic::catch_unwind(std::panic::AssertUnwindSafe(open)).unwrap_or(false);
    if !usable && let Ok(mut refused) = REFUSED.lock() {
        let _ = refused.get_or_insert_with(HashSet::new).insert(key.clone());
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
    let Some(key) = FileKey::of(path) else {
        return false;
    };
    let found = (key, kind);
    {
        let Ok(mut finding) = FINDING.lock() else {
            return false;
        };
        if !finding
            .get_or_insert_with(HashSet::new)
            .insert(found.clone())
        {
            return true;
        }
    }
    let path = path.to_path_buf();
    let done = found.clone();
    let spawned = std::thread::Builder::new()
        .name("media-fact".to_string())
        .spawn(move || {
            slower_opens::wait(&path);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| find(&path)));
            fact_found(&done);
        });
    if spawned.is_err() {
        fact_found(&found);
        return false;
    }
    true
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
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::{
        FileKey, OPEN, WARMING, close_media, file_stats, open_again, open_guarded, refused_file,
        slot, warming,
    };
    use std::collections::HashSet;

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
}

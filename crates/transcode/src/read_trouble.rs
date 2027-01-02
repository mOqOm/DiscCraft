//! M6.1640: whether reading a media file failed on the way, told in one place. The readers of the files open them through
//! [`open_file`], [`file_reader`] and [`read_file`], which note a failure here, from any thread (a reading ahead, an index
//! made on a thread of its own, a decoder). What was found of a file reading of which failed in this run, as it is now
//! (its size and time), is not remembered between runs ([`crate::media_cache::may_be_remembered`]): a reading that broke
//! off (the network went, the disk gave an error, another program locked the file) made what is found of a file without
//! what was asked ("0", "none", no sound of its own), and it stayed as long as the file did, in the next runs too.
//!
//! A damaged file (one that is read, but holds what it should not) is remembered as before: reading it does not fail
//! (past its end is no failure: [`counts`]), what is made of it does. That a file cannot be opened is not noted here:
//! M6.1634 looks at whether it can be when what was found of it is kept.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use filmcraft_media::reader::{ByteReader, FileReader};

/// Whether reading any file failed in this run (in most runs none did, and nothing is looked up).
static ANY: AtomicBool = AtomicBool::new(false);

/// How many failures there were in this run.
static FAILURES: AtomicU64 = AtomicU64::new(0);

/// The most files whose failures are kept one by one; past them, a failure counts for all files ([`ALL`]).
const MOST_FILES: usize = 4096;

/// Whether more files failed than [`MOST_FILES`]: then all count as having failed.
static ALL: AtomicBool = AtomicBool::new(false);

/// The files reading of which failed, by their absolute path.
static FAILED: LazyLock<Mutex<HashMap<PathBuf, Failed>>> = LazyLock::new(Mutex::default);

thread_local! {
    /// M6.1681: how many readings failed on this thread ([`failures_for`]).
    static FAILED_HERE: Cell<u64> = const { Cell::new(0) };
}

/// How reading one file failed.
#[derive(Clone, Copy, Debug)]
struct Failed {
    /// The file's size and time (nanoseconds since 1970) as it was read; `None` when they could not be told (it counts for
    /// the file however it is now).
    stamp: Option<(u64, u128)>,
    /// The number of the last failure ([`FAILURES`]).
    last: u64,
}

/// Whether `error` says that reading failed: not that what was read ends sooner than was asked (a damaged or cut file, or
/// a reader looking past the end), nor that it asked for what cannot be (a place past any file's end, which a damaged file
/// can name), nor that what was read is not text, nor that it is a folder (which opens to be read on Linux and macOS: a
/// Blu-ray Disc's folder is asked about as media is).
fn counts(error: &io::Error) -> bool {
    !matches!(
        error.kind(),
        io::ErrorKind::UnexpectedEof
            | io::ErrorKind::InvalidInput
            | io::ErrorKind::InvalidData
            | io::ErrorKind::IsADirectory
    )
}

/// Notes that reading the file `path`, of `stamp` (its size and time as it was read, when they can be told), failed.
fn failed(path: &Path, stamp: Option<(u64, u128)>) {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let last = FAILURES.fetch_add(1, Ordering::AcqRel).saturating_add(1);
    FAILED_HERE.with(|here| here.set(here.get().wrapping_add(1)));
    {
        let mut failed = FAILED.lock().unwrap_or_else(PoisonError::into_inner);
        if failed.len() >= MOST_FILES && !failed.contains_key(&path) {
            ALL.store(true, Ordering::Relaxed);
        } else {
            // (Of the file as it was at the last failure: one that changed since an earlier failure is another file.)
            let _ = failed.insert(path, Failed { stamp, last });
        }
    }
    ANY.store(true, Ordering::Release);
}

/// [`failed`] when `result` is a failure that [`counts`].
fn noted<T>(
    result: io::Result<T>,
    path: &Path,
    stamp: impl FnOnce() -> Option<(u64, u128)>,
) -> io::Result<T> {
    if let Err(error) = &result
        && counts(error)
    {
        failed(path, stamp());
    }
    result
}

/// M6.1646: what `read` answers, asked again while a signal interrupts it (which is no failure of the file, and some
/// readers take any error for one; `read_exact` and `read_to_end` ask again themselves).
fn uninterrupted(mut read: impl FnMut() -> io::Result<usize>) -> io::Result<usize> {
    loop {
        match read() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            other => return other,
        }
    }
}

/// Nanoseconds since 1970 of `time` (0 when it is not known), as the media cache's keys have them.
fn nanos(time: Option<std::time::SystemTime>) -> u128 {
    time.and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos())
}

/// The size and time of the file `path` as it is now, when they can be told.
fn stamp_of(path: &Path) -> Option<(u64, u128)> {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.len(), nanos(metadata.modified().ok())))
}

/// The number of the last failure to read the file at the absolute path `path` as it is of `stamp` (its size and time),
/// in this run; `None` when there was none.
pub(crate) fn failures_of(path: &Path, stamp: (u64, u128)) -> Option<u64> {
    if !ANY.load(Ordering::Acquire) {
        return None;
    }
    if ALL.load(Ordering::Relaxed) {
        return Some(FAILURES.load(Ordering::Relaxed));
    }
    let failed = FAILED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(path)
        .copied()?;
    failed
        .stamp
        .is_none_or(|was| was == stamp)
        .then_some(failed.last)
}

/// M6.1660: how many readings of files failed in this run so far (of any file, on any thread).
pub(crate) fn failures() -> u64 {
    FAILURES.load(Ordering::Acquire)
}

/// M6.1681: where the failures to read stand for what this thread finds out of the file `path` now: what it found was read
/// whole when they stand where they stood as it began ([`crate::Answers::of_read`], [`crate::ask_ahead`]). They are the
/// failures of the readings made on this thread (of the file, and of any other it read for it), and the last of the file's
/// own, on any thread (where more files failed than [`MOST_FILES`], of any file). (M6.1660 looked at every failure, of any
/// file on any thread: while the files of one drive failed, what was found of those of the others was not kept, and was
/// found again each time it was asked; with the tests' failing readings, a test's file was read again.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Failures {
    here: u64,
    of_file: u64,
}

/// M6.1681: [`Failures`] of the file `path` now, told without looking at the file.
pub(crate) fn failures_for(path: &Path) -> Failures {
    Failures {
        here: FAILED_HERE.with(Cell::get),
        of_file: last_at(path),
    }
}

/// M6.1681: the number of the last failure to read the file `path` (however it is now; 0: none), of any file once more
/// failed than [`MOST_FILES`].
fn last_at(path: &Path) -> u64 {
    if !ANY.load(Ordering::Acquire) {
        return 0;
    }
    if ALL.load(Ordering::Relaxed) {
        return FAILURES.load(Ordering::Relaxed);
    }
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    FAILED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&absolute)
        .map_or(0, |failed| failed.last)
}

/// M6.1660: the number of the last failure to read the file `path` as it is now, in this run ([`failures_of`]); `None` when
/// there was none, or it cannot be looked at.
pub(crate) fn last_failure_of(path: &Path) -> Option<u64> {
    if !ANY.load(Ordering::Acquire) {
        return None;
    }
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    failures_of(&absolute, stamp_of(path)?)
}

/// M6.1663: how many readings of files failed in this run so far, of any file on any thread: with [`reading_failed_since`],
/// whether reading a file failed after a moment.
#[must_use]
pub fn reading_failures() -> u64 {
    failures()
}

/// M6.1663: whether reading the file `path` as it is now failed after `since` of [`reading_failures`] had: the window's edit
/// put off until the file is read waits for it no more once it is opened (what is still asked of it fails too, and is
/// asked again later). Told without looking at the file while no reading failed since.
#[must_use]
pub fn reading_failed_since(path: &Path, since: u64) -> bool {
    failures() > since && last_failure_of(path).is_some_and(|last| last > since)
}

/// Whether reading the file `path` as it is now failed in this run.
pub(crate) fn has_failed(path: &Path) -> bool {
    if !ANY.load(Ordering::Acquire) {
        return false;
    }
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    match stamp_of(path) {
        Some(stamp) => failures_of(&absolute, stamp).is_some(),
        // (One that cannot be looked at now: M6.1634 does not remember what was found of it either.)
        None => true,
    }
}

/// What can tell the size and time of the file it reads.
pub(crate) trait Stamped {
    /// The size and time (nanoseconds since 1970) of the file as it is read; `None` when they cannot be told.
    fn stamp(&self) -> Option<(u64, u128)>;

    /// For tests ([`troubled_reads_for_tests`]): where in the file it reads next, when that can be told.
    fn position(&self) -> Option<u64> {
        None
    }
}

impl Stamped for std::fs::File {
    fn stamp(&self) -> Option<(u64, u128)> {
        let metadata = self.metadata().ok()?;
        Some((metadata.len(), nanos(metadata.modified().ok())))
    }

    fn position(&self) -> Option<u64> {
        let mut file = self;
        Seek::stream_position(&mut file).ok()
    }
}

impl Stamped for FileReader {
    /// (`None` when it cannot tell its time: the file's may say one.)
    fn stamp(&self) -> Option<(u64, u128)> {
        let modified = ByteReader::modified(self)?;
        Some((ByteReader::len(self), nanos(Some(modified))))
    }
}

/// A file being read, whose failures are noted ([`failed`]). It reads as the reader it holds does (and is that reader to
/// what takes one).
#[derive(Debug)]
pub(crate) struct Reading<R> {
    inner: R,
    path: Arc<Path>,
}

/// A file opened by [`open_file`].
pub(crate) type ReadFile = Reading<std::fs::File>;

impl<R> Reading<R> {
    /// The reader it holds, whose failures are not noted from now on.
    pub(crate) fn into_inner(self) -> R {
        self.inner
    }
}

impl<R: Stamped> Reading<R> {
    /// `result` of a reading, noted when it failed.
    fn noted<T>(&self, result: io::Result<T>) -> io::Result<T> {
        noted(result, &self.path, || self.inner.stamp())
    }

    /// For tests: a reading of `len` bytes from `from` (at the next place when `from` is `None`) as a test asks
    /// ([`troubled_reads_for_tests`]): later, or failed (noted).
    fn troubled(&self, from: Option<u64>, len: usize) -> io::Result<()> {
        if !troubles::ANY.load(Ordering::Relaxed) {
            return Ok(());
        }
        let from = || from.or_else(|| self.inner.position());
        self.noted(troubles::reading(&self.path, from, len))
    }
}

impl<R> std::ops::Deref for Reading<R> {
    type Target = R;

    fn deref(&self) -> &R {
        &self.inner
    }
}

impl<R> std::ops::DerefMut for Reading<R> {
    fn deref_mut(&mut self) -> &mut R {
        &mut self.inner
    }
}

impl<R: Read + Stamped> Read for Reading<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.troubled(None, buf.len())?;
        let counted = counting::start();
        let read = uninterrupted(|| self.inner.read(buf));
        counting::read(counted, read.as_ref().map_or(0, |read| *read), &self.path);
        self.noted(read)
    }

    fn read_exact(&mut self, buf: &mut [u8]) -> io::Result<()> {
        self.troubled(None, buf.len())?;
        let counted = counting::start();
        let read = self.inner.read_exact(buf);
        counting::read(counted, read.as_ref().map_or(0, |()| buf.len()), &self.path);
        self.noted(read)
    }

    fn read_to_end(&mut self, buf: &mut Vec<u8>) -> io::Result<usize> {
        self.troubled(None, usize::MAX)?;
        let counted = counting::start();
        let read = self.inner.read_to_end(buf);
        counting::read(counted, read.as_ref().map_or(0, |read| *read), &self.path);
        self.noted(read)
    }

    fn read_to_string(&mut self, buf: &mut String) -> io::Result<usize> {
        self.troubled(None, usize::MAX)?;
        let counted = counting::start();
        let read = self.inner.read_to_string(buf);
        counting::read(counted, read.as_ref().map_or(0, |read| *read), &self.path);
        self.noted(read)
    }

    fn read_vectored(&mut self, bufs: &mut [io::IoSliceMut<'_>]) -> io::Result<usize> {
        self.troubled(None, bufs.iter().map(|buf| buf.len()).sum())?;
        let counted = counting::start();
        let read = uninterrupted(|| self.inner.read_vectored(bufs));
        counting::read(counted, read.as_ref().map_or(0, |read| *read), &self.path);
        self.noted(read)
    }
}

impl<R: Seek + Stamped> Seek for Reading<R> {
    fn seek(&mut self, pos: io::SeekFrom) -> io::Result<u64> {
        let sought = self.inner.seek(pos);
        self.noted(sought)
    }
}

impl<R: ByteReader + Stamped> ByteReader for Reading<R> {
    fn len(&self) -> u64 {
        self.inner.len()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.troubled(Some(offset), buf.len())?;
        let counted = counting::start();
        let read = self.inner.read_at(offset, buf);
        counting::read(counted, read.as_ref().map_or(0, |()| buf.len()), &self.path);
        self.noted(read)
    }

    fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    fn modified(&self) -> Option<std::time::SystemTime> {
        self.inner.modified()
    }
}

impl<R: craft_media::ByteSource + Stamped> craft_media::ByteSource for Reading<R> {
    fn len(&self) -> u64 {
        self.inner.len()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.troubled(Some(offset), buf.len())?;
        let counted = counting::start();
        let read = self.inner.read_at(offset, buf);
        counting::read(counted, read.as_ref().map_or(0, |()| buf.len()), &self.path);
        self.noted(read)
    }

    fn content_version(&self) -> Option<Vec<u8>> {
        self.inner.content_version()
    }
}

/// Opens the file `path` to read it, its failures noted ([`Reading`]). (That it cannot be opened is not noted: M6.1634.)
pub(crate) fn open_file(path: &Path) -> io::Result<Reading<std::fs::File>> {
    let counted = counting::start();
    let inner = std::fs::File::open(path);
    counting::opened(counted);
    Ok(Reading {
        inner: inner?,
        path: Arc::from(path),
    })
}

/// [`open_file`] with the media readers' reader.
pub(crate) fn file_reader(path: &Path) -> io::Result<Reading<FileReader>> {
    let counted = counting::start();
    let inner = FileReader::open(path);
    counting::opened(counted);
    Ok(Reading {
        inner: inner?,
        path: Arc::from(path),
    })
}

/// All of the file `path` (`std::fs::read`), a failure on the way noted.
pub(crate) fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    let mut file = open_file(path)?;
    let mut bytes = Vec::new();
    let _ = file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// For tests: fails the readings of the files whose paths have `mark` in them, from `after` bytes into each on, as a
/// network that went or a disk that gave an error does (`None` lets them be read again).
#[cfg(test)]
pub(crate) fn fail_reads_for_tests(mark: &str, after: Option<u64>) {
    troubled_reads_for_tests(mark, std::time::Duration::ZERO, after);
}

/// M6.1653, for tests: each reading of the files whose paths have `mark` in them takes `delay` longer, and from `fail_after`
/// bytes into each file on fails (as a network drive that is going does: an answer seconds late, or none); a `fail_after`
/// of `u64::MAX` only counts them ([`troubled_reads_here_for_tests`]). A zero delay and no `fail_after` let them be read
/// again, also those waiting meanwhile. Readings of other files do not look.
#[doc(hidden)]
pub fn troubled_reads_for_tests(mark: &str, delay: std::time::Duration, fail_after: Option<u64>) {
    let mut marks = troubles::MARKS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    marks.retain(|trouble| trouble.mark != mark);
    if !delay.is_zero() || fail_after.is_some() {
        marks.push(troubles::Trouble {
            mark: mark.to_string(),
            delay,
            fail_after,
        });
        troubles::ANY.store(true, Ordering::Relaxed);
    }
}

/// M6.1653, for tests: how many readings of the files a test troubles ([`troubled_reads_for_tests`]) this thread made.
#[doc(hidden)]
#[must_use]
pub fn troubled_reads_here_for_tests() -> u64 {
    troubles::HERE.with(std::cell::Cell::get)
}

/// M6.1723, for tests: what this thread read of media files through the readers of this crate ([`Reading`]) since it
/// started: how many bytes, how many files it opened, and how long the openings and readings took (also those that
/// failed). Counted only from the first [`count_reads_for_tests`] on (in a program that does not call it, a reading looks
/// at one flag and goes on); all of a thread's readings are counted, those of what is not a media file too (a cache's).
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadsHere {
    /// The bytes read.
    pub bytes: u64,
    /// The files opened (or tried).
    pub opens: u64,
    /// How long the openings and the readings took on the clock on the wall.
    pub waited: std::time::Duration,
}

/// M6.1723, for tests: the readings of media files are counted on every thread from now on ([`reads_here_for_tests`]).
#[doc(hidden)]
pub fn count_reads_for_tests() {
    counting::ON.store(true, Ordering::Relaxed);
}

/// M6.1723, for tests: what this thread read of media files so far ([`ReadsHere`]; nothing before
/// [`count_reads_for_tests`]).
#[doc(hidden)]
#[must_use]
pub fn reads_here_for_tests() -> ReadsHere {
    counting::HERE.with(Cell::get)
}

/// M6.1723, for tests (finding runs): a file this thread read through [`Reading`] since [`traced_reads_for_tests`] was last
/// asked: how many bytes in how many readings, and the calls under way when its bytes passed a megabyte.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TracedReads {
    pub path: std::path::PathBuf,
    pub bytes: u64,
    pub readings: u64,
    pub calls: Option<String>,
}

/// M6.1723, for tests: whether the readings counted ([`count_reads_for_tests`]) are also noted by their files
/// ([`traced_reads_for_tests`]; with [`trace_read_calls_for_tests`], the calls that read a megabyte of one).
#[doc(hidden)]
pub fn trace_reads_for_tests(on: bool) {
    counting::TRACE.store(on, Ordering::Relaxed);
}

/// M6.1723, for tests: whether the calls that read a megabyte of a file are noted with it ([`trace_reads_for_tests`]).
#[doc(hidden)]
pub fn trace_read_calls_for_tests(on: bool) {
    counting::CALLS.store(on, Ordering::Relaxed);
}

/// M6.1723, for tests: the files this thread read since it was last asked ([`trace_reads_for_tests`]), the most read first.
#[doc(hidden)]
#[must_use]
pub fn traced_reads_for_tests() -> Vec<TracedReads> {
    let mut traced = counting::TRACED.with(std::cell::RefCell::take);
    traced.sort_by_key(|read| std::cmp::Reverse(read.bytes));
    traced
}

/// M6.1723: the readings counted for tests ([`count_reads_for_tests`]).
mod counting {
    use super::{ReadsHere, TracedReads};
    use std::cell::{Cell, RefCell};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    /// Whether readings are counted.
    pub(super) static ON: AtomicBool = AtomicBool::new(false);
    /// Whether they are noted by their files too.
    pub(super) static TRACE: AtomicBool = AtomicBool::new(false);
    /// Whether the calls that read a megabyte of a file are noted with it.
    pub(super) static CALLS: AtomicBool = AtomicBool::new(false);
    /// From how many bytes of a file the calls that read it are noted.
    const CALLS_FROM: u64 = 1 << 20;

    thread_local! {
        /// The files this thread read, while they are noted.
        pub(super) static TRACED: RefCell<Vec<TracedReads>> = const { RefCell::new(Vec::new()) };
    }

    thread_local! {
        /// What this thread read.
        pub(super) static HERE: Cell<ReadsHere> = const {
            Cell::new(ReadsHere {
                bytes: 0,
                opens: 0,
                waited: Duration::ZERO,
            })
        };
    }

    /// When a reading or an opening that is counted began (`None`: not counted).
    pub(super) fn start() -> Option<Instant> {
        ON.load(Ordering::Relaxed).then(Instant::now)
    }

    /// Counts a reading of `bytes` of `path` begun at `started`.
    pub(super) fn read(started: Option<Instant>, bytes: usize, path: &Path) {
        let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
        add(started, bytes, 0);
        if started.is_some() && TRACE.load(Ordering::Relaxed) {
            note(path, bytes);
        }
    }

    /// Notes a reading of `bytes` of `path` ([`TRACE`]).
    fn note(path: &Path, bytes: u64) {
        TRACED.with(|traced| {
            let mut traced = traced.borrow_mut();
            if !traced.iter().any(|read| read.path == path) {
                traced.push(TracedReads {
                    path: path.to_path_buf(),
                    bytes: 0,
                    readings: 0,
                    calls: None,
                });
            }
            if let Some(read) = traced.iter_mut().find(|read| read.path == path) {
                read.bytes = read.bytes.saturating_add(bytes);
                read.readings = read.readings.saturating_add(1);
                if read.calls.is_none() && read.bytes >= CALLS_FROM && CALLS.load(Ordering::Relaxed)
                {
                    read.calls = Some(std::backtrace::Backtrace::force_capture().to_string());
                }
            }
        });
    }

    /// Counts an opening begun at `started`.
    pub(super) fn opened(started: Option<Instant>) {
        add(started, 0, 1);
    }

    fn add(started: Option<Instant>, bytes: u64, opens: u64) {
        let Some(started) = started else {
            return;
        };
        HERE.with(|here| {
            let was = here.get();
            here.set(ReadsHere {
                bytes: was.bytes.saturating_add(bytes),
                opens: was.opens.saturating_add(opens),
                waited: was.waited.saturating_add(started.elapsed()),
            });
        });
    }
}

/// M6.1653: the readings tests trouble ([`troubled_reads_for_tests`]).
mod troubles {
    use std::io;
    use std::path::Path;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Mutex, PoisonError};
    use std::time::{Duration, Instant};

    /// Whether a test troubled any readings ([`MARKS`]): the others do not look.
    pub(super) static ANY: AtomicBool = AtomicBool::new(false);

    /// The marks of the paths whose readings are troubled.
    pub(super) static MARKS: Mutex<Vec<Trouble>> = Mutex::new(Vec::new());

    thread_local! {
        /// How many troubled readings this thread made.
        pub(super) static HERE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

    /// How the readings of the files with `mark` in their paths are troubled.
    pub(super) struct Trouble {
        pub(super) mark: String,
        pub(super) delay: Duration,
        pub(super) fail_after: Option<u64>,
    }

    /// The trouble asked for the file `path`: its delay and where its readings fail from.
    fn trouble_of(path: &Path) -> Option<(Duration, Option<u64>)> {
        let marks = MARKS.lock().unwrap_or_else(PoisonError::into_inner);
        if marks.is_empty() {
            return None;
        }
        let text = path.to_string_lossy();
        let trouble = marks
            .iter()
            .find(|trouble| text.contains(trouble.mark.as_str()))?;
        Some((trouble.delay, trouble.fail_after))
    }

    /// A reading of `len` bytes from `from` (`None`: not known) of the file `path`, as a test asks: as much later (until the
    /// delay is over, or the test ends it), and failed when it goes past where the test says.
    pub(super) fn reading(
        path: &Path,
        from: impl FnOnce() -> Option<u64>,
        len: usize,
    ) -> io::Result<()> {
        let Some((_, fail_after)) = trouble_of(path) else {
            return Ok(());
        };
        HERE.with(|here| here.set(here.get().saturating_add(1)));
        let started = Instant::now();
        while let Some((delay, _)) = trouble_of(path) {
            let left = delay.saturating_sub(started.elapsed());
            if left.is_zero() {
                break;
            }
            std::thread::sleep(left.min(Duration::from_millis(10)));
        }
        let Some(after) = fail_after.filter(|after| *after < u64::MAX) else {
            return Ok(());
        };
        let len = u64::try_from(len).unwrap_or(u64::MAX);
        match from().is_none_or(|from| from.saturating_add(len) > after) {
            true => Err(io::Error::other("the reading failed for a test")),
            false => Ok(()),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    #[test]
    fn a_failure_on_the_way_is_noted_and_the_end_of_a_file_is_not() {
        let dir = disccraft_test_support::TempDir::new("m1640-noted").unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [7u8; 100]).unwrap();
        let absolute = std::path::absolute(&path).unwrap();
        let stamp = stamp_of(&path).unwrap();

        // Past the end, and a place past any end: a damaged file's, not a failure.
        let reader = file_reader(&path).unwrap();
        assert!(reader.read_at(90, &mut [0; 20]).is_err());
        let mut file = open_file(&path).unwrap();
        let mut bytes = [0; 200];
        assert!(file.read_exact(&mut bytes).is_err());
        assert!(file.seek(io::SeekFrom::Current(-1000)).is_err());
        assert!(read_file(&path).is_ok());
        assert_eq!(failures_of(&absolute, stamp), None);
        assert!(!has_failed(&path));
        // Nor a folder, which opens to be read on Linux and macOS.
        if let Ok(mut folder) = open_file(dir.path()) {
            assert!(folder.read(&mut [0; 4]).is_err());
        }
        assert!(!has_failed(dir.path()));

        // A failure on the way, through each.
        let failure = || -> io::Result<()> { Err(io::Error::other("the network went")) };
        let _ = file.noted(failure());
        let first = failures_of(&absolute, stamp).unwrap();
        assert!(has_failed(&path));
        let _ = reader.noted(failure());
        let second = failures_of(&absolute, stamp).unwrap();
        assert!(second > first);

        // Not of the file as it is once it changes.
        std::fs::write(&path, [7u8; 101]).unwrap();
        assert!(!has_failed(&path));
        assert_eq!(failures_of(&absolute, stamp_of(&path).unwrap()), None);
    }

    /// M6.1681: what tells whether a reading failed while this thread found something out of a file ([`failures_for`])
    /// changes with a failure of the file's own, on another thread, and with a failure of another file on this thread (read
    /// for it); not with a failure of another file on another thread. (Any failure of any file on any thread changed it.)
    #[test]
    fn a_failure_for_a_file_is_one_of_its_own_or_of_this_thread() {
        let dir = disccraft_test_support::TempDir::new("m1681-failures-for").unwrap();
        let (file, other) = (dir.path().join("a.bin"), dir.path().join("b.bin"));
        let elsewhere = |path: &Path| {
            std::thread::scope(|scope| scope.spawn(|| failed(path, None)).join().unwrap())
        };
        let before = failures_for(&file);
        elsewhere(&other);
        let another_elsewhere = failures_for(&file);
        elsewhere(&file);
        let its_own_elsewhere = failures_for(&file);
        failed(&other, None);
        let another_here = failures_for(&file);
        assert_eq!(
            (
                another_elsewhere == before,
                its_own_elsewhere == another_elsewhere,
                another_here == its_own_elsewhere
            ),
            (true, false, false),
            "another file's elsewhere, the file's own elsewhere, another file's here"
        );
    }

    /// A file whose readings a signal interrupts first, each once (as a network drive's on Linux can be).
    struct Interrupted {
        file: std::fs::File,
        again: bool,
    }

    impl Interrupted {
        fn first(&mut self) -> io::Result<()> {
            self.again = !self.again;
            match self.again {
                true => Err(io::ErrorKind::Interrupted.into()),
                false => Ok(()),
            }
        }
    }

    impl Read for Interrupted {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.first()?;
            self.file.read(buf)
        }

        fn read_vectored(&mut self, bufs: &mut [io::IoSliceMut<'_>]) -> io::Result<usize> {
            self.first()?;
            self.file.read_vectored(bufs)
        }
    }

    impl Stamped for Interrupted {
        fn stamp(&self) -> Option<(u64, u128)> {
            self.file.stamp()
        }
    }

    /// M6.1646: a reading that was interrupted is made again: it is neither a failure of the file nor its reader's answer
    /// (some take any error for one).
    #[test]
    fn an_interrupted_reading_is_made_again() {
        let dir = disccraft_test_support::TempDir::new("m1646-interrupted").unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [7u8; 100]).unwrap();
        let mut reading = Reading {
            inner: Interrupted {
                file: std::fs::File::open(&path).unwrap(),
                again: false,
            },
            path: Arc::from(path.as_path()),
        };
        let one = reading.read(&mut [0; 40]).map_err(|error| error.kind());
        let mut part = [0; 40];
        let more = reading
            .read_vectored(&mut [io::IoSliceMut::new(&mut part)])
            .map_err(|error| error.kind());
        assert_eq!((one, more, has_failed(&path)), (Ok(40), Ok(40), false));
    }
}

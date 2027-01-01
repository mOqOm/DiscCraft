//! The index of a program or transport stream (`.m2ts`, `.ts`, `.mpg`, `.vob`), made once.
//!
//! Indexing such a file reads all of it (every packet says which stream it belongs to), which for a camcorder's
//! or a recorder's file of many gigabytes takes as long as copying it. One import and one build asked for the
//! index several times over: the probe, the test of whether the video goes on the disc as it is, the key
//! pictures for trimming, and the demux of the video and of each sound stream each read the whole file again.
//! Here the index is kept while the file stays as it is (its size and modification time), so all of them share
//! one reading; two threads that ask at the same time wait for the same one.
//!
//! M6.776: the clock of the index given runs on where recordings were joined end to end ([`crate::ts_clock`]). M6.783: a
//! recording that stops in the middle of a picture ends with the last whole one ([`crate::cut_ends`]).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use craft_media::mpegts::File;

/// M6.1480: the most memory the indexes kept take, bytes: an index is a table of a file's access units, 64 bytes for each
/// picture and each frame of sound, which comes to some 14 MB for an hour of recording. So those of 18 hours are kept, in
/// however many files. (The last 8 indexes were kept, however large: a disc of more files than that was read through again
/// for nearly each question its build asked, 11 times a file for a Blu-ray Disc of 12.)
const ROOM: usize = 256 << 20;
/// The indexes kept however large they are, the most lately used: a build may go back and forth between two long files.
const ALWAYS_KEPT: usize = 2;
/// The most indexes kept, however small.
const MOST: usize = 4096;

/// A file as it was when its index was made: its path, size and modification time.
type Key = (PathBuf, u64, u128);
/// A file's index.
#[derive(Clone)]
struct Made {
    /// With the times the file states.
    as_clocked: Arc<File>,
    /// With those of a clock that runs on (the same index, when the file's does).
    file: Arc<File>,
    /// The units of the video stream at which the file's clock is set anew.
    joints: Arc<[usize]>,
    /// Whether pictures that a recording is cut at were left out.
    is_cut: bool,
    /// Whether the file states when each picture is shown (a DVD's says it once a packet, which may hold several).
    says_all: bool,
    /// M6.1410: the parts of the video whose pictures are of another kind than its first ones, as the reading that made the
    /// index saw them ([`crate::kinds_seen`]); `None` when it did not see them all.
    seen: Option<Arc<[(f64, f64)]>>,
    /// M6.1769: where the Dolby Digital of each of its streams of it changes its form, as that reading saw it
    /// ([`crate::ac3_runs`]); `None` when it did not see it all.
    sound: Option<Arc<[(usize, Vec<(f64, crate::Ac3Form)>)]>>,
    /// M6.1772: whether it holds recordings joined end to end ([`crate::ts_clock::recordings`]), and whether it was kept
    /// from before (craft-media's index store: the file was not read for it, and nothing was seen).
    is_joined: bool,
    kept: bool,
    /// M6.1779: what a reading of all of the file in turn saw, when the index was kept from before ([`read_through`]): once
    /// for both what the kinds of its pictures ask and what the forms of its Dolby Digital ask, whichever asks first (one
    /// that failed is made again when it is asked again).
    read_through: Arc<Mutex<Option<SeenThrough>>>,
}

/// M6.1779: what a reading of all of a file whose index was kept from before saw ([`read_through`]): as [`Made::seen`] and
/// [`Made::sound`].
#[derive(Clone)]
struct SeenThrough {
    parts: Option<Arc<[(f64, f64)]>>,
    sound: Option<Arc<[(usize, Vec<(f64, crate::Ac3Form)>)]>>,
}
/// An index being made or made (`None`: not such a stream, or unreadable).
type Slot = Arc<OnceLock<Option<Made>>>;

/// An index kept.
#[derive(Default)]
struct Entry {
    slot: Slot,
    /// When it was last asked for ([`Kept::asked`]).
    used: u64,
    /// The memory it takes, bytes; 0 until it is made.
    bytes: usize,
}

#[derive(Default)]
struct Kept {
    entries: HashMap<Key, Entry>,
    /// How many times an index was asked for.
    asked: u64,
}

impl Kept {
    /// The slot of `key`, marked as the most lately used.
    fn slot(&mut self, key: &Key) -> Slot {
        self.asked = self.asked.saturating_add(1);
        let entry = self.entries.entry(key.clone()).or_default();
        entry.used = self.asked;
        Arc::clone(&entry.slot)
    }

    /// The index of `key` is made, and takes `bytes`: the least lately used ones go while all of them take more than `room`,
    /// or are more than [`MOST`]. Not one still being made (who asks for it meanwhile waits for it), nor the last
    /// [`ALWAYS_KEPT`]. (Who still reads by one that goes keeps it until it is done.)
    fn make_room(&mut self, (key, bytes): (&Key, usize), room: usize) {
        if let Some(entry) = self.entries.get_mut(key) {
            entry.bytes = bytes;
        }
        let all = self.entries.values();
        let mut taken = all.fold(0_usize, |sum, entry| sum.saturating_add(entry.bytes));
        while taken > room || self.entries.len() > MOST {
            let made = self.entries.iter();
            let made = made.filter(|(_, entry)| entry.slot.get().is_some());
            let mut made: Vec<(u64, &Key, usize)> = made
                .map(|(key, entry)| (entry.used, key, entry.bytes))
                .collect();
            made.sort_unstable_by_key(|(used, _, _)| *used);
            let Some((_, oldest, bytes)) = made
                .get(..made.len().saturating_sub(ALWAYS_KEPT))
                .and_then(<[_]>::first)
            else {
                break;
            };
            taken = taken.saturating_sub(*bytes);
            let oldest = (*oldest).clone();
            let _ = self.entries.remove(&oldest);
        }
    }
}

/// The memory an index takes, bytes.
fn bytes_of(made: Option<&Made>) -> usize {
    let one = |file: &File| {
        let units = file.streams.iter().map(|stream| {
            stream
                .units
                .capacity()
                .saturating_mul(std::mem::size_of::<craft_media::mpegts::Unit>())
        });
        units.fold(0, usize::saturating_add)
    };
    made.map_or(0, |made| {
        let clocked = match Arc::ptr_eq(&made.as_clocked, &made.file) {
            true => 0,
            false => one(&made.as_clocked),
        };
        one(&made.file).saturating_add(clocked)
    })
}

fn kept() -> &'static Mutex<Kept> {
    static KEPT_INDEXES: OnceLock<Mutex<Kept>> = OnceLock::new();
    KEPT_INDEXES.get_or_init(Mutex::default)
}

/// How many times a file was read through to make its index (for tests, in a process of their own, and logs).
static SCANS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The number of whole-file readings made so far in this process.
#[must_use]
pub fn scans() -> u64 {
    SCANS.load(std::sync::atomic::Ordering::Relaxed)
}

/// M6.1416: whether the index of `path` as it is now has been made in this process (for tests; M6.1462: of other crates too).
#[must_use]
pub fn is_made(path: &Path) -> bool {
    let Some(key) = key_of(path) else {
        return false;
    };
    let kept = kept().lock().ok();
    kept.and_then(|kept| {
        let entry = kept.entries.get(&key);
        entry.map(|entry| entry.slot.get().is_some())
    })
    .unwrap_or(false)
}

fn key_of(path: &Path) -> Option<Key> {
    let metadata = fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    // One file, however its path is written (relative, with `..`, through a link).
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Some((path, metadata.len(), modified))
}

/// Opens the program or transport stream `path`: the file to read its units from, and its index. `None` when the
/// file cannot be read or is not such a stream.
#[must_use]
pub fn open(path: &Path) -> Option<(fs::File, Arc<File>)> {
    made(path).map(|(source, made)| (source.into_inner(), made.file))
}

/// M6.1640: [`open`], with a file whose failures to read are noted ([`crate::read_trouble`]).
pub(crate) fn opened(path: &Path) -> Option<(crate::read_trouble::ReadFile, Arc<File>)> {
    made(path).map(|(source, made)| (source, made.file))
}

/// [`open`] with the times the file states, where others name them (a Blu-ray's playlists, M6.776).
pub(crate) fn open_as_clocked(path: &Path) -> Option<(crate::read_trouble::ReadFile, Arc<File>)> {
    made(path).map(|(source, made)| (source, made.as_clocked))
}

/// M6.776: the units of the video stream of `path` at which its clock is set anew: what follows is another recording,
/// joined to the one before it. Empty for most files.
#[must_use]
pub fn joints(path: &Path) -> Arc<[usize]> {
    made(path).map_or_else(|| Arc::from([]), |(_, made)| made.joints)
}

/// M6.1124: the units of the sound stream `stream` of the index of `path` at which the recordings after the first start.
pub(crate) fn joints_beside(path: &Path, stream: usize) -> Vec<usize> {
    made(path).map_or_else(Vec::new, |(source, made)| {
        crate::ts_clock::joints_beside(&source, &made.as_clocked, stream, &made.joints)
    })
}

/// M6.776: whether `path` is a transport stream (M6.783: or a program stream) of recordings joined end to end. Before,
/// its pictures were shown in the order of their times, one recording's between another's: what was made of such a file
/// is made again. The answer is remembered.
#[must_use]
pub fn is_joined(path: &Path) -> bool {
    // (M6.784: recordings whose times are near each other too.)
    const FACT: &str = "joined 2";
    if !crate::ts_probe::looks_like_ts(path) && !crate::ts_probe::looks_like_ps(path) {
        return false;
    }
    if let Some(known) = crate::media_cache::fact(FACT, path) {
        return known == "1";
    }
    let joined = !joints(path).is_empty();
    crate::media_cache::remember(FACT, path, if joined { "1" } else { "0" });
    joined
}

/// M6.783: whether the program stream `path` holds recordings joined end to end, or one that stops in the middle of a
/// picture: its streams are right only as its index has them. The answer is remembered.
#[must_use]
pub fn is_in_pieces(path: &Path) -> bool {
    const FACT: &str = "in pieces 3";
    if !crate::ts_probe::looks_like_ps(path) {
        return false;
    }
    if let Some(known) = crate::media_cache::fact(FACT, path) {
        return known == "1";
    }
    let pieces = made(path).is_some_and(|(_, made)| made.is_cut || !made.joints.is_empty());
    crate::media_cache::remember(FACT, path, if pieces { "1" } else { "0" });
    pieces
}

/// M6.1124: whether the program stream `path` holds recordings joined end to end that were read by the times the file states,
/// one's pictures between another's, as not all of its sounds could be taken out (DTS, or LPCM of 24 bits): what was made of
/// it is made again. The answer is remembered.
#[must_use]
pub fn was_read_as_clocked(path: &Path) -> bool {
    const FACT: &str = "read as clocked";
    if !crate::ts_probe::looks_like_ps(path) {
        return false;
    }
    if let Some(known) = crate::media_cache::fact(FACT, path) {
        return known == "1";
    }
    let was = made(path).is_some_and(|(_, made)| {
        made.says_all && !made.joints.is_empty() && !crate::ts_audio::were_all_taken_out(&made.file)
    });
    crate::media_cache::remember(FACT, path, if was { "1" } else { "0" });
    was
}

/// The remembered fact of [`kinds_seen`].
const SEEN: &str = "kinds seen";

/// M6.1410: the parts of the video of `path` whose pictures are of another kind than its first ones
/// ([`crate::other_kinds`]), as the reading that made its index saw them ([`crate::kinds_seen`]), in this run or (remembered)
/// before; `None` when it did not see them all (the file was not read in turn).
///
/// M6.1772: when its index was kept from before and what was seen then is not remembered (the versions before M6.1772 saw
/// nothing in a run with the media cache, each run of DiscCraft), the file is read through for it once, as long as reading it
/// takes ([`crate::programmes::seen_by_reading`]).
pub(crate) fn kinds_seen(path: &Path) -> Option<Arc<[(f64, f64)]>> {
    let made = made(path);
    if let Some(seen) = made.as_ref().and_then(|(_, made)| made.seen.clone()) {
        return Some(seen);
    }
    if let Some(text) = crate::media_cache::fact(SEEN, path) {
        return crate::picture_kinds::parts_in(&text).map(Arc::from);
    }
    let (source, made) = made.filter(|(_, made)| made.kept)?;
    read_through(path, &source, &made)?.parts
}

/// M6.1769: where the Dolby Digital of each stream of the index of `path` changes its form, as the reading that made it in
/// this run saw it ([`crate::ac3_runs`]); `None` when it did not see all of it.
///
/// M6.1779: when the index was kept from before, as a reading of all of the file in turn sees it ([`read_through`]), which
/// tells the kinds of its pictures too. Each of its units of Dolby Digital was read for it one by one (as much as three and
/// a half times the file, where they lie apart), and the file was read through again for the kinds of its pictures when they
/// were asked next (of a recording put on another video's audio track alone, with the media cache of a version before
/// M6.1772).
pub(crate) fn ac3_seen(path: &Path) -> Option<Arc<[(usize, Vec<(f64, crate::Ac3Form)>)]>> {
    let (source, made) = made(path)?;
    if made.sound.is_some() || !made.kept {
        return made.sound;
    }
    read_through(path, &source, &made)?.sound
}

/// M6.1772: what the reading of the index of `path` would have seen of the file, when the index (`made`) was kept from
/// before: the file read through in turn for it ([`crate::programmes::seen_by_reading`]), once for the kinds of its pictures
/// and the forms of its Dolby Digital both (M6.1779), and remembered of it (what is not remembered yet), unless the file
/// changed meanwhile ([`crate::media_cache::Before`]). `None` when it cannot be read.
fn read_through(
    path: &Path,
    source: &crate::read_trouble::ReadFile,
    made: &Made,
) -> Option<SeenThrough> {
    // (Held while the file is read: another thread that asks waits for this reading.)
    let mut held = made
        .read_through
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(seen) = &*held {
        return Some(seen.clone());
    }
    let before = crate::media_cache::Before::of(path);
    let (seen, sound) = crate::programmes::seen_by_reading(path, source)?;
    let sound = crate::ac3_runs::placed(&made.file, &made.as_clocked, &sound, made.is_joined);
    let parts =
        crate::picture_kinds::parts_seen(&made.file, &made.as_clocked, &seen, made.is_joined);
    if before.still(path) {
        if let Some(found) = &sound {
            crate::ac3_runs::remember_unless_known(path, found);
        }
        if let Some(parts) = &parts
            && crate::media_cache::fact(SEEN, path).is_none()
        {
            crate::media_cache::remember(SEEN, path, &crate::picture_kinds::text(parts));
        }
    }
    let seen = SeenThrough {
        parts: parts.map(Arc::from),
        sound: sound.map(Arc::from),
    };
    *held = Some(seen.clone());
    Some(seen)
}

/// M6.783: whether the index of `path` leaves out pictures at which a recording in it is cut.
pub(crate) fn is_cut(path: &Path) -> bool {
    made(path).is_some_and(|(_, made)| made.is_cut)
}

/// The kind of [`crate::media_cache::find_fact`] while an index is made for an edit put off ([`made`]).
const MAKING: &str = "index";

fn made(path: &Path) -> Option<(crate::read_trouble::ReadFile, Made)> {
    let key = key_of(path)?;
    let source = crate::read_trouble::open_file(path).ok()?;
    let slot = kept().lock().ok()?.slot(&key);
    // M6.1428: an edit the window puts off (`crate::PutOff`) does not wait for the index of a program or transport stream to
    // be made, a reading of all of it (1.1 to 1.5 seconds for a 30-minute MPEG-2 transport stream, at the first chapter on
    // its DVD timeline): it is made on a thread of its own (`crate::warming` is true of the file meanwhile), and the edit
    // is made again once it is.
    if slot.get().is_none()
        && crate::puts_off()
        && (crate::ts_probe::looks_like_ts(path) || crate::ts_probe::looks_like_ps(path))
        && crate::media_cache::find_fact(path, MAKING, make_ahead)
    {
        crate::note_unread(path);
        return None;
    }
    let mut is_new = false;
    let made = slot
        .get_or_init(|| {
            is_new = true;
            let _ = SCANS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // M6.1779: what is seen is remembered only of the file as it was read ([`crate::media_cache::Before`]).
            let before = crate::media_cache::Before::of(path);
            slower::read(path);
            let (mut file, seen, kept) = crate::programmes::index_of(path, &source)?;
            // (Where recordings are joined is looked up first: without its last pictures, one may overlap the next one
            // by too little to tell.)
            let mut joints = crate::ts_clock::recordings(&mut file);
            let is_joined = !joints.is_empty();
            let says_all = !crate::ts_clock::fill_in(&mut file, &joints);
            let is_cut = crate::cut_ends::take_out(path, &source, &mut file, &mut joints);
            // (Grown while the file was read, they may have twice the room they need.)
            for stream in &mut file.streams {
                stream.units.shrink_to_fit();
            }
            let as_clocked = Arc::new(file);
            let (file, joints) = match crate::ts_clock::run_on(&source, &as_clocked, &joints) {
                Some(file) => (Arc::new(file), joints),
                None => (Arc::clone(&as_clocked), Vec::new()),
            };
            let (seen, sound) = seen.unzip();
            let seen = seen
                .and_then(|seen| {
                    crate::picture_kinds::parts_seen(&file, &as_clocked, &seen, is_joined)
                })
                .map(Arc::<[(f64, f64)]>::from);
            // M6.1769: and where its Dolby Digital changes its form.
            let sound = sound
                .and_then(|sound| crate::ac3_runs::placed(&file, &as_clocked, &sound, is_joined));
            if before.still(path) {
                if let Some(parts) = &seen {
                    crate::media_cache::remember(SEEN, path, &crate::picture_kinds::text(parts));
                }
                if let Some(found) = &sound {
                    crate::ac3_runs::remember(path, found);
                }
            }
            Some(Made {
                as_clocked,
                file,
                joints: joints.into(),
                is_cut,
                says_all,
                seen,
                sound: sound.map(Arc::from),
                is_joined,
                kept,
                read_through: Arc::default(),
            })
        })
        .clone();
    if is_new && let Ok(mut kept) = kept().lock() {
        kept.make_room((&key, bytes_of(made.as_ref())), ROOM);
    }
    Some((source, made?))
}

pub use slower::slow_indexes_for_tests;

/// M6.1468, for tests: an index that takes as long to make as a long file's on a busy machine (as the GOPs' in
/// `crate::mpeg2_groups`).
mod slower {
    use std::path::Path;
    use std::sync::{Mutex, PoisonError};
    use std::time::{Duration, Instant};

    /// The marks of the files whose indexes are made slower, and how much.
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

    /// Before the index of `path` is made: as much later as a test says (until the delay is over, or the test ends it).
    pub(super) fn read(path: &Path) {
        let started = Instant::now();
        while let Some(left) = delay(path).map(|delay| delay.saturating_sub(started.elapsed())) {
            if left.is_zero() {
                break;
            }
            std::thread::sleep(left.min(Duration::from_millis(10)));
        }
    }

    /// M6.1468, for tests: the indexes of the files whose path has `mark` in it are made `delay` later (a long file on a busy
    /// machine); a zero delay ends it, also for those being made.
    #[doc(hidden)]
    pub fn slow_indexes_for_tests(mark: &str, delay: Duration) {
        let mut slower = SLOWER.lock().unwrap_or_else(PoisonError::into_inner);
        slower.retain(|(known, _)| known != mark);
        if !delay.is_zero() {
            slower.push((mark.to_owned(), delay));
        }
    }
}

/// M6.1468: makes the index of the program or transport stream `path` on a thread of its own when this process has not
/// made it ([`crate::media_cache::find_fact`]: [`crate::warming`] is true of the file meanwhile), beside the media reader's
/// opening of a file not opened yet ([`crate::warm`]) and the reading of its GOPs (`crate::read_groups_ahead`), which read
/// all of it too: what the window works out once they are done (the estimate, the check) then finds it made.
pub fn read_ahead(path: &Path) {
    if (crate::ts_probe::looks_like_ts(path) || crate::ts_probe::looks_like_ps(path))
        && !is_made(path)
    {
        let _ = crate::media_cache::find_fact(path, MAKING, make_ahead);
    }
}

/// M6.1428: makes the index of `path` on the thread of [`crate::media_cache::find_fact`], for an edit put off ([`made`]).
///
/// M6.1477: and what an edit that brings files in asks of it, remembered of the file: only so many indexes are
/// kept ([`ROOM`]), and one edit asks about all of its files. With more recordings than that whose sound streams change on the
/// way, some index was gone each time the edit was made again: it was put off for good.
fn make_ahead(path: &Path) {
    if made(path).is_some() && crate::ts_probe::looks_like_ts(path) {
        let _ = crate::starts_after_the_pictures(path, 0);
        let _ = crate::audio_stream_languages(path);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::{ALWAYS_KEPT, Kept, Key, MOST};
    use disccraft_test_support::{LONGEST_WAIT, TempDir};
    use std::time::{Duration, Instant};

    /// M6.1480: the indexes kept are bounded by the memory they take, not by their number: many small ones stay, the least
    /// lately used go when they take too much, the last two stay however large, and one being made is not taken away.
    #[test]
    fn indexes_are_kept_by_the_memory_they_take() {
        let key = |number: usize| -> Key { (format!("{number}.ts").into(), 1, 1) };
        let mut kept = Kept::default();
        let make = |kept: &mut Kept, number: usize, bytes: usize| {
            let slot = kept.slot(&key(number));
            let _ = slot.get_or_init(|| None);
            kept.make_room((&key(number), bytes), 1000);
        };
        let numbers = |kept: &Kept| {
            let mut numbers: Vec<usize> = (0..10_000)
                .filter(|number| kept.entries.contains_key(&key(*number)))
                .collect();
            numbers.sort_unstable();
            numbers
        };
        for number in 0..100 {
            make(&mut kept, number, 10);
        }
        assert_eq!(numbers(&kept).len(), 100);
        // Asked for again, the first is the last to go.
        let _ = kept.slot(&key(0));
        let being_made = kept.slot(&key(200));
        make(&mut kept, 100, 25);
        let left = numbers(&kept);
        assert_eq!(left.len(), 99, "{left:?}");
        assert!(left.contains(&0) && !left.contains(&1) && !left.contains(&3) && left.contains(&4));
        make(&mut kept, 101, 5000);
        make(&mut kept, 102, 5000);
        make(&mut kept, 103, 5000);
        assert_eq!(numbers(&kept), [102, 103, 200], "{ALWAYS_KEPT}");
        assert!(being_made.get().is_none());
        let mut kept = Kept::default();
        for number in 0..MOST + 5 {
            make(&mut kept, number, 0);
        }
        assert_eq!(kept.entries.len(), MOST);
    }

    /// M6.1428: an edit the window puts off does not wait for the index of a transport stream to be made (the first
    /// chapter on the DVD timeline of a 30-minute MPEG-2 one held the window for 1.1 to 1.5 seconds in a release build, as
    /// its index was made for where its GOPs are). It is made on a thread of its own (here as slowly as a long one's), and
    /// the file is named as one still read, so the edit is taken back; once it is made, the edit is told it.
    #[test]
    fn an_edit_put_off_does_not_wait_for_a_transport_streams_index() {
        /// Longer than the test takes on a busy machine; ended by the test.
        const INDEXED_SLOWLY: Duration = Duration::from_secs(30);
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            return;
        };
        let dir = TempDir::new("ts-index-put-off").unwrap();
        let mark = "indexed slowly";
        let path = dir.join(format!("{mark}.ts"));
        let made = std::process::Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi"])
            .args(["-i", "testsrc2=size=320x240:rate=25:duration=1"])
            .args(["-c:v", "mpeg2video"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success());
        crate::slow_opens_for_tests(mark, INDEXED_SLOWLY);
        let _pass = crate::NoWait::begin(true);
        {
            let _edit = crate::PutOff::begin(true);
            let asked = crate::asked_unread();
            assert!(super::open(&path).is_none(), "not waited for");
            assert_ne!(crate::asked_unread(), asked);
            assert_eq!(crate::unread(), std::slice::from_ref(&path));
            assert!(crate::warming(&path), "made on a thread of its own");
            assert!(!super::is_made(&path));
        }
        crate::slow_opens_for_tests(mark, Duration::ZERO);
        let began = Instant::now();
        while crate::warming(&path) {
            assert!(began.elapsed() < LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(super::is_made(&path));
        let _edit = crate::PutOff::begin(true);
        let asked = crate::asked_unread();
        assert!(super::open(&path).is_some());
        assert_eq!(crate::asked_unread(), asked, "made, the edit is told it");
        assert!(crate::unread().is_empty());
    }
}

//! M6.932: the pictures of a clip that goes on a Blu-ray as it is, with their bytes: how fast they have to be sent, a
//! player's buffer making up for a short peak and not for a long one, is told by them. (A file's headers say its highest
//! rate at the most, and mostly more than it ever has.)

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};

use craft_media::mpegts::{Codec, Kind};
use craft_media::{isobmff, matroska};
use disccraft_project::ClipTrim;
use disccraft_transcode::MOST_CODED;
use disccraft_transcode::hd::AccessUnit;

/// The pictures of a file's video.
#[derive(Debug, Clone, PartialEq)]
struct Pictures {
    mpeg2: bool,
    /// In the order they are decoded in, each a picture's time after the one before, timed from the first one shown.
    units: Vec<AccessUnit>,
    /// A picture's time (90 kHz).
    frame: f64,
    /// The file is shown from its first picture on.
    from_first: bool,
    /// M6.1559: where the bytes of each of `units` are, for a clip's first one to be read ([`found_start`]).
    places: Places,
}

/// M6.1559: where the bytes of a file's pictures ([`Pictures`]) are: kept with them, the first of each clip is read from
/// there. Before, each clip's opened the file's index again: an MP4's and a Matroska file's read anew, a transport stream's
/// pictures listed anew. The first check of a project of 2,079 clips of one 20-minute file took 11 to 13 seconds for an
/// MP4, 7 to 8 for a transport stream and 26 to 31 for a Matroska file, and 2, 3 to 3.6 and 3.6 to 5.8 with this and
/// [`apart`] (release builds on this PC, busy with other builds).
#[derive(Debug, Clone, PartialEq)]
enum Places {
    /// Not kept: a clip of the file is not asked about (MPEG-2, which starts with any I picture), or its index is not that
    /// of a file that starts like a transport stream.
    Unknown,
    /// At these offsets of the file, each picture's `len` bytes: an MP4's or a Matroska file's samples.
    InFile(Vec<u64>),
    /// The access units of video stream `stream` of the file's transport stream index that each picture is: the first, and
    /// how many (two for fields coded apart).
    Units {
        stream: usize,
        units: Vec<(usize, usize)>,
    },
}

impl Pictures {
    /// Pictures shown at `times`, `second` of them a second, with their bytes and whether a player can start with them. M6.1573:
    /// `None` when one is longer than a picture can be (a damaged file).
    fn new(mpeg2: bool, second: f64, times: &[(i64, u32, bool)]) -> Option<Self> {
        if times.iter().any(|(_, len, _)| *len > MOST_CODED) {
            return None;
        }
        let first = times.iter().map(|(time, ..)| *time).min()?;
        // `as` saturates.
        let shown = |time: i64| (time.saturating_sub(first) as f64 * 90_000.0 / second) as i64;
        let last = times.iter().map(|(time, ..)| shown(*time)).max()?;
        let between = times
            .len()
            .checked_sub(1)
            .filter(|_| second > 0.0 && last > 0)?;
        let frame = last as f64 / between as f64;
        let unit = |(at, &(time, len, keyframe)): (usize, &(i64, u32, bool))| AccessUnit {
            offset: 0,
            len,
            pts: shown(time),
            dts: (at as f64 * frame).round() as i64,
            keyframe,
        };
        Some(Self {
            mpeg2,
            units: times.iter().enumerate().map(unit).collect(),
            frame,
            from_first: true,
            places: Places::Unknown,
        })
    }

    /// Whether each has a frame of its own at `rate`: H.264 in which two share one (files joined carelessly) is converted.
    fn apart(&self, rate: (u32, u32)) -> bool {
        count(&PICTURES_SORTED);
        let second = f64::from(rate.0) / f64::from(rate.1.max(1)) / 90_000.0;
        // `as` saturates.
        let frames = self.units.iter();
        let mut frames: Vec<i64> = frames
            .map(|unit| (unit.pts as f64 * second).round() as i64)
            .collect();
        frames.sort_unstable();
        frames.array_windows().all(|[one, next]| one < next)
    }

    /// The part `trim` (frames of `rate`) of them; `None` when it cannot be cut there, and is converted. A title can start
    /// with the pictures that `starts` is said of.
    fn part(
        &self,
        trim: ClipTrim,
        rate: (u32, u32),
        starts: &dyn Fn(usize) -> bool,
    ) -> Option<Own> {
        let kept = (trim != ClipTrim::default())
            .then(|| crate::h264_cut::trimmed_units(&self.units, 0, trim, rate))
            .flatten();
        self.part_of(trim, rate, starts, kept.as_ref())
    }

    /// [`Self::part`], with what of them plays as the build cuts them when it can (`kept`: [`crate::h264_cut::trimmed_units`]
    /// of `trim`; M6.1721: worked out once for what is asked of a clip, [`Cut`]).
    fn part_of(
        &self,
        trim: ClipTrim,
        rate: (u32, u32),
        starts: &dyn Fn(usize) -> bool,
        kept: Option<&crate::h264_cut::Kept>,
    ) -> Option<Own> {
        let own = |sure: bool, units: &[AccessUnit]| {
            let decoded = |at: usize| (at as f64 * self.frame).round() as u64;
            let pictures = units.iter().enumerate();
            Own {
                mpeg2: self.mpeg2,
                sure: sure && self.from_first,
                pictures: pictures.map(|(at, unit)| (decoded(at), unit.len)).collect(),
            }
        };
        if trim == ClipTrim::default() {
            return Some(own(self.mpeg2 || starts(0), &self.units));
        }
        if let Some(kept) = kept {
            let first = kept.indices.first().copied().unwrap_or_default();
            let starts = self.mpeg2 || starts(first);
            return Some(own(starts && kept.led.is_none(), &kept.units));
        }
        if self.mpeg2 {
            return None;
        }
        // The pictures that open a group are not all known before the file is read through.
        let second = f64::from(rate.0.max(1)) / f64::from(rate.1.max(1)) / 90_000.0;
        let (from, to) = (i64::from(trim.start), trim.end.map_or(i64::MAX, i64::from));
        let within =
            |unit: &&AccessUnit| (from..to).contains(&((unit.pts as f64 * second).round() as i64));
        let units: Vec<AccessUnit> = self.units.iter().filter(within).cloned().collect();
        Some(own(false, &units))
    }
}

/// What a clip plays of a video that goes on the disc as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Own {
    pub(super) mpeg2: bool,
    /// That it does is certain, and these are its pictures: none beside them is encoded, nor is the clip.
    pub(super) sure: bool,
    /// When each is decoded (90 kHz after the first one), and its bytes.
    pub(super) pictures: Vec<(u64, u32)>,
}

/// What a clip of `path`, whose video fits a disc of `fps` frames a second, plays of it as it is when it is trimmed to
/// `trim` (frames of `rate`); `None` when it cannot be cut there, or the file does not tell.
pub(super) fn own(path: &Path, trim: ClipTrim, rate: (u32, u32), fps: (u32, u32)) -> Option<Own> {
    let found = pictures(path)?;
    let own = found.part(trim, rate, &|first| starts(path, &found, first))?;
    Some(Own {
        sure: own.sure && (own.mpeg2 || apart(path, &found, fps)),
        ..own
    })
}

/// M6.1712: whether a clip of `path`, whose video may go on a Blu-ray as it is, is converted for certain when it is trimmed to
/// `trim` (frames of `rate`): its in or out point is neither on a key picture nor where a group of pictures ends (as the
/// build cuts it, `disccraft_bd`'s `kept_clips`), and the file's index knows all its key pictures (MPEG-2's I pictures;
/// H.264 of one recording, shown from its first picture, whose key pictures are no further apart than the build looks for
/// others between, [`crate::demux::without_keys`]). `false` when it may go on as it is, or the file does not tell.
pub(super) fn cannot_be_cut(path: &Path, trim: ClipTrim, rate: (u32, u32)) -> bool {
    trim != ClipTrim::default() && cut_of(path, trim, rate).is_some_and(|cut| cut.converted)
}

/// M6.1712: the bytes of the pictures that a clip of `path` trimmed to `trim` (frames of `rate`) plays of it as it is
/// ([`Pictures::part`]); `None` when the file does not tell them, or (MPEG-2) it cannot be cut there.
pub(super) fn part_bytes(path: &Path, trim: ClipTrim, rate: (u32, u32)) -> Option<u64> {
    cut_of(path, trim, rate)?.bytes
}

/// M6.1712: how long each group of pictures of what a clip of the MPEG-2 file `path` trimmed to `trim` (frames of `rate`)
/// plays of it as it is lasts, seconds: from one I picture to the next (the last to the clip's end). Each is an entry point
/// of the clip, in front of which the multiplexer sends its tables again. `None` for H.264, or where the file does not tell
/// or the clip cannot be cut so.
pub(super) fn mpeg2_groups(path: &Path, trim: ClipTrim, rate: (u32, u32)) -> Option<Vec<f64>> {
    cut_of(path, trim, rate)?.groups
}

/// M6.1721: what the estimate asks of a clip of a file whose video may go on a Blu-ray as it is, trimmed so (M6.1712): worked
/// out together, once for the file as it is (its size and time), the trim and the rate ([`cut_of`]).
#[derive(Clone, Debug, PartialEq)]
struct Cut {
    /// [`cannot_be_cut`].
    converted: bool,
    /// [`part_bytes`].
    bytes: Option<u64>,
    /// [`mpeg2_groups`].
    groups: Option<Vec<f64>>,
}

impl Cut {
    /// What is asked of a clip of the pictures `found`, trimmed to `trim` (frames of `rate`).
    fn of(found: &Pictures, trim: ClipTrim, rate: (u32, u32)) -> Self {
        count(&CUTS_WORKED_OUT);
        let whole = trim == ClipTrim::default();
        let kept = (!whole)
            .then(|| crate::h264_cut::trimmed_units(&found.units, 0, trim, rate))
            .flatten();
        let converted = !whole
            && kept.is_none()
            && (found.mpeg2
                || (found.from_first
                    && crate::demux::without_keys(&found.units)
                        .iter()
                        .all(std::ops::Range::is_empty)));
        let own = found.part_of(trim, rate, &|_| true, kept.as_ref());
        let bytes = own.map(|own| own.pictures.iter().map(|(_, len)| u64::from(*len)).sum());
        let units: Option<&[AccessUnit]> = match &kept {
            _ if !found.mpeg2 => None,
            _ if whole => Some(&found.units),
            Some(kept) => Some(&kept.units),
            None => None,
        };
        let groups = units.map(|units| {
            let second = found.frame / 90_000.0;
            let keys: Vec<usize> = (units.iter().enumerate())
                .filter(|(_, unit)| unit.keyframe)
                .map(|(at, _)| at)
                .collect();
            let ends = keys.iter().skip(1).copied().chain([units.len()]);
            // `as`: pictures of a file, far inside an `f64`'s whole numbers.
            let groups = keys.iter().zip(ends);
            groups
                .map(|(from, to)| to.saturating_sub(*from) as f64 * second)
                .collect()
        });
        Self {
            converted,
            bytes,
            groups,
        }
    }
}

/// M6.1721: [`Cut::of`] the pictures of `path`, trimmed to `trim` (frames of `rate`); `None` when the file does not tell them
/// (or not yet, to a thread that does not wait: [`pictures`]). Remembered for the file as it is, the trim and the rate
/// ([`starts_room`] of them, [`Remembered`]): each estimate worked it out again for each clip, through all of the file's
/// pictures, and the window's thread works out an estimate as the Project Preview goes on to each clip of a title. A title
/// of 300 clips of an hour's transport stream took 97 to 125 ms an estimate where it had taken 16 to 20 (1,000 clips: 507
/// to 547 ms where 110 to 158; release builds on this PC), more than the window has to make the next clip ready.
fn cut_of(path: &Path, trim: ClipTrim, rate: (u32, u32)) -> Option<Cut> {
    let found = pictures(path)?;
    let Some((len, modified)) = disccraft_transcode::file_stamp(path) else {
        return Some(Cut::of(&found, trim, rate));
    };
    let key = (
        path.to_path_buf(),
        len,
        modified,
        (trim.start, trim.end),
        rate,
    );
    let room = starts_room(
        crate::project_look::video_files(),
        crate::project_look::video_clips(),
    );
    if let Some(cut) = lock(&CUTS).get(&key, room) {
        return Some(cut);
    }
    let cut = Cut::of(&found, trim, rate);
    lock(&CUTS).put(key, cut.clone(), room);
    Some(cut)
}

/// A clip asked about ([`cut_of`]): its file as it is (its path, size and time), its trim (in and out points) and the rate
/// its trim is counted at.
type CutKey = (PathBuf, u64, u64, (u32, Option<u32>), (u32, u32));

/// M6.1721: what is remembered of the clips asked about ([`cut_of`]).
static CUTS: LazyLock<Mutex<Remembered<CutKey, Cut>>> =
    LazyLock::new(|| Mutex::new(Remembered::default()));

/// M6.1721: answers remembered, `room` of them at the most: once half that many are remembered anew since the last time, those
/// not asked for since then are forgotten and the others are kept. ([`keep`] forgot them all each time it was full: a project of
/// more clips than that worked them all out again each time.)
struct Remembered<K, V> {
    /// Those remembered or asked for since the last time.
    now: HashMap<K, V>,
    /// Those of before, not asked for since.
    before: HashMap<K, V>,
}

impl<K, V> Default for Remembered<K, V> {
    fn default() -> Self {
        Self {
            now: HashMap::new(),
            before: HashMap::new(),
        }
    }
}

impl<K: Eq + std::hash::Hash + Clone, V: Clone> Remembered<K, V> {
    /// What is remembered of `key`, kept with those asked for since the last time.
    fn get(&mut self, key: &K, room: usize) -> Option<V> {
        if let Some(value) = self.now.get(key) {
            return Some(value.clone());
        }
        let value = self.before.remove(key)?;
        self.put(key.clone(), value.clone(), room);
        Some(value)
    }

    /// Remembers `value` of `key`.
    fn put(&mut self, key: K, value: V, room: usize) {
        if self.now.len() >= (room / 2).max(1) && !self.now.contains_key(&key) {
            self.before = std::mem::take(&mut self.now);
        }
        let _ = self.now.insert(key, value);
    }

    /// How many are remembered.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.now.len() + self.before.len()
    }
}

/// `mutex`, locked (also when a thread ended in a panic while it held it: what it holds is set at once).
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// [`Pictures::apart`] of the pictures `found` of `path` at `fps`, M6.1559: found once for the file as it is (its size and
/// time) and the rate. Each clip of it asked, all its pictures sorted for each: 42 % of the first check of a project of
/// 2,079 clips of one 20-minute MP4, after its index was read once for them all ([`Places`]).
fn apart(path: &Path, found: &Pictures, fps: (u32, u32)) -> bool {
    type Known = Mutex<HashMap<(PathBuf, u64, u64, (u32, u32)), bool>>;
    static KNOWN: OnceLock<Known> = OnceLock::new();
    let Some((len, modified)) = disccraft_transcode::file_stamp(path) else {
        return found.apart(fps);
    };
    let key = (path.to_path_buf(), len, modified, fps);
    let known = KNOWN.get_or_init(Mutex::default);
    if let Some(apart) = known.lock().ok().and_then(|known| known.get(&key).copied()) {
        return apart;
    }
    let apart = found.apart(fps);
    if let Ok(mut known) = known.lock() {
        keep(
            &mut known,
            (key, apart),
            files_room(crate::project_look::video_files()),
        );
    }
    apart
}

/// Whether a title can start with the picture `first` of the H.264 of `path`, when that is easily told. (M6.1059: the
/// file's own first one too: one cut out of another by copying can start with an I picture that is no IDR picture, which
/// the build may have to convert the file for.)
fn starts(path: &Path, found: &Pictures, first: usize) -> bool {
    // M6.1539: found once for the file as it is (its size and time) and the picture: a check opened the file (and an MP4's
    // index) for each clip of it each time, a third of a check asked again of 1,000 files on this PC.
    type Known = Mutex<HashMap<StartKey, bool>>;
    static KNOWN: OnceLock<Known> = OnceLock::new();
    let Some((len, modified)) = disccraft_transcode::file_stamp(path) else {
        return found_start(path, found, first);
    };
    let key = (path.to_path_buf(), len, modified, first);
    let known = KNOWN.get_or_init(Mutex::default);
    if let Some(starts) = known.lock().ok().and_then(|known| known.get(&key).copied()) {
        return starts;
    }
    // (Held open meanwhile. M6.1570: a file that cannot be opened now is asked of again, as [`pictures`].)
    let held = fs::File::open(path);
    let starts = found_start(path, found, first);
    if !starts && held.is_err() {
        return false;
    }
    let room = starts_room(
        crate::project_look::video_files(),
        crate::project_look::video_clips(),
    );
    if let Ok(mut known) = known.lock() {
        keep(&mut known, (key, starts), room);
    }
    starts
}

/// A clip's start as [`starts`] remembers it: the file as it is (its path, size and time) and the picture.
type StartKey = (PathBuf, u64, u64, usize);

/// Remembers `value` of `key` in `known`, which has `room` for so many: when it is full, what is known goes (some 200 bytes
/// each of [`starts`]' answers). (M6.1559: for each that is remembered of a file here.)
fn keep<K: Eq + std::hash::Hash, V>(known: &mut HashMap<K, V>, (key, value): (K, V), room: usize) {
    if known.len() >= room && !known.contains_key(&key) {
        known.clear();
    }
    let _ = known.insert(key, value);
}

/// M6.1559: how many files' [`pictures`] (and [`apart`]'s answers) are remembered while the largest project looked at as a
/// whole has `files` video files ([`crate::project_look::video_files`]): two for each (a file as it was before it changed,
/// and as it is), this many at the least. (They were all remembered: those of each file as it was, each time it changed.)
fn files_room(files: usize) -> usize {
    files.saturating_mul(2).clamp(LEAST_FILES, MOST_FILES)
}

/// M6.1559: [`files_room`] at the least.
const LEAST_FILES: usize = 256;
/// And at the most: two for each clip a Blu-ray can have (200 timelines of 99 clips).
const MOST_FILES: usize = 40_000;

/// M6.1539: how many of [`starts`]' answers are remembered while the largest project looked at as a whole has `files` video
/// files and `clips` video clips ([`crate::project_look::video_files`], [`crate::project_look::video_clips`]): four for each
/// file, M6.1557: or two for each clip (a clip asks of its own first picture, and of that of the run of clips of its file it
/// is in), this many at the least. By the files alone, a project of more clips than that (a file in many clips: 1,024 at
/// the least) had all that was known forgotten each time it was full, and each check opened each clip's file (and read an
/// MP4 or a Matroska file's index) again: 5, 11 and 60 ms a clip of a 20-minute MP4, transport stream and Matroska file
/// in a debug build on this PC.
fn starts_room(files: usize, clips: usize) -> usize {
    let room = files.saturating_mul(4).max(clips.saturating_mul(2));
    room.clamp(LEAST_STARTS, MOST_STARTS)
}

/// M6.1539: [`starts_room`] at the least.
const LEAST_STARTS: usize = 1_024;
/// And at the most (M6.1557: 65,536, some 13 MB; it was 16,384: 200 timelines of 99 clips are 19,800 clips).
const MOST_STARTS: usize = 65_536;

/// [`starts`], found: the picture read where `found` says it is (M6.1559).
fn found_start(path: &Path, found: &Pictures, first: usize) -> bool {
    let place = match &found.places {
        Places::Units { stream, units } => {
            // (The index of a transport stream is made once and shared.)
            let Some((source, file)) = disccraft_transcode::ts_index::open(path) else {
                return false;
            };
            let read = |picture: usize| {
                let &(unit, count) = units.get(picture)?;
                let mut bytes = Vec::new();
                for unit in unit..unit.checked_add(count)? {
                    bytes.extend(file.read_unit(&source, *stream, unit).ok()?);
                }
                Some(bytes)
            };
            let shown: Vec<i64> = found.units.iter().map(|unit| unit.pts).collect();
            return disccraft_transcode::h264_in_point::in_point(first, &shown, &read).is_some();
        }
        // (An MP4 or Matroska file's: an IDR picture.)
        Places::InFile(offsets) => offsets
            .get(first)
            .copied()
            .zip(found.units.get(first).map(|unit| unit.len)),
        Places::Unknown => None,
    };
    let read = || {
        let (offset, size) = place?;
        let mut file = fs::File::open(path).ok()?;
        let _ = file.seek(SeekFrom::Start(offset)).ok()?;
        let mut bytes = Vec::new();
        let _ = file.take(size.into()).read_to_end(&mut bytes).ok()?;
        let nals = crate::demux_mkv::nals(&bytes, 4)?;
        let mut kinds = nals.into_iter().map(crate::demux_mkv::nal_type);
        kinds.find(|kind| matches!(kind, 1..=5))
    };
    read() == Some(5)
}

/// The pictures of the video of `path`, found once (an elementary stream is read through for them; the others have an
/// index). M6.1570: nothing is remembered of a file that cannot be opened now (another program holds it for a moment, as
/// one that copies it or a virus scanner does): it was said not to tell its pictures until it changed or the program
/// ended, and the disc's size was that of its video converted.
///
/// M6.1721: a thread that does not wait for what is found on a thread of its own ([`disccraft_transcode::NoWait`]: the
/// window's) does not find them: they are found on a thread of their own, `None` is said meanwhile and the thread is told so
/// ([`disccraft_transcode::note_not_waited`]). The estimate asks for them of each clip that goes on a Blu-ray as it is since
/// M6.1712, and the window's thread found them when it began the Project Preview of an HD title: an MPEG-2 elementary stream
/// (Adobe Media Encoder's MPEG-2 for Blu-ray) read through, 0.31 s for 562 MB that the system had in memory, as long as the
/// file takes to read from a hard disk. A thread that waits and finds them being found waits for that rather than find them
/// again. Those of a file that could not be opened are found again for a thread that waits (M6.1570), and not for one that
/// does not (it would be found again and again while the window looks again).
fn pictures(path: &Path) -> Option<Arc<Pictures>> {
    let waits = disccraft_transcode::waits_for_answers();
    let slot = slot(path)?;
    let mut found = lock(&slot.found);
    loop {
        match (*found).clone() {
            Found::Known(pictures) => return pictures,
            Found::Finding if waits => {
                found = slot
                    .ended
                    .wait(found)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            Found::Finding => {
                drop(found);
                disccraft_transcode::note_not_waited();
                return None;
            }
            Found::Failed if !waits => return None,
            Found::Unasked | Found::Failed => {
                *found = Found::Finding;
                drop(found);
                let counted = Finding::begin();
                if waits {
                    return find_into(&slot, path, counted);
                }
                find_ahead(&slot, path, counted);
                disccraft_transcode::note_not_waited();
                return None;
            }
        }
    }
}

/// M6.1721: whether the pictures of the file at `path` (as it is now) are being found on a thread of their own
/// ([`crate::file_still_looked_at`]).
pub(super) fn finding(path: &Path) -> bool {
    let Some((len, time)) = disccraft_transcode::file_stamp(path) else {
        return false;
    };
    let room = files_room(crate::project_look::video_files());
    let slot = lock(&SLOTS).get(&(path.to_path_buf(), len, time), room);
    slot.is_some_and(|slot| matches!(*lock(&slot.found), Found::Finding))
}

/// M6.1721: whether the pictures of any file are being found so ([`crate::any_still_looked_at`]: the window looks again
/// shortly).
pub(super) fn finding_any() -> bool {
    FINDING.load(Ordering::Acquire) > 0
}

/// M6.1721: starts finding the pictures of the file at `path` on a thread of their own when they are not known; whether they
/// are being found. (Those of one that could not be opened are found again: the user asks for something to be checked now.)
pub(super) fn look_ahead(path: &Path) -> bool {
    let Some(slot) = slot(path) else {
        return false;
    };
    let mut found = lock(&slot.found);
    match *found {
        Found::Known(_) => false,
        Found::Finding => true,
        Found::Unasked | Found::Failed => {
            *found = Found::Finding;
            drop(found);
            find_ahead(&slot, path, Finding::begin());
            true
        }
    }
}

/// M6.1721: what is known of a file's pictures ([`pictures`]).
#[derive(Clone, Debug)]
enum Found {
    /// Not asked for yet (or the thread that was to find them could not be started).
    Unasked,
    /// A thread finds them.
    Finding,
    /// They are known, or that the file does not tell them.
    Known(Option<Arc<Pictures>>),
    /// The file could not be opened (M6.1570), or finding them ended in a panic.
    Failed,
}

/// M6.1721: where what is known of one file's pictures (as it is) is kept, for every thread that asks for them.
struct Slot {
    found: Mutex<Found>,
    /// Told when a finding of them ends.
    ended: Condvar,
}

/// A file asked about: its path, size and time ([`disccraft_transcode::file_stamp`]).
type FileKey = (PathBuf, u64, u64);

/// M6.1721: the files whose pictures were asked for ([`files_room`] of them, [`Remembered`]; M6.1559: as many as the largest
/// project looked at has room for).
static SLOTS: LazyLock<Mutex<Remembered<FileKey, Arc<Slot>>>> =
    LazyLock::new(|| Mutex::new(Remembered::default()));

/// M6.1721: how many files' pictures are being found ([`finding_any`]).
static FINDING: AtomicUsize = AtomicUsize::new(0);

/// Counts a file's pictures being found while it lives ([`FINDING`]): from before its thread is started, so that a window that
/// looks then finds them being found.
struct Finding;

impl Finding {
    fn begin() -> Self {
        let _ = FINDING.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for Finding {
    fn drop(&mut self) {
        let _ = FINDING.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Where what is known of the pictures of the file at `path` as it is now is kept; `None` when it is not there.
fn slot(path: &Path) -> Option<Arc<Slot>> {
    // (M6.1539: the file as the check's look saw it.)
    let (len, time) = disccraft_transcode::file_stamp(path)?;
    let key = (path.to_path_buf(), len, time);
    let room = files_room(crate::project_look::video_files());
    let mut slots = lock(&SLOTS);
    if let Some(slot) = slots.get(&key, room) {
        return Some(slot);
    }
    let slot = Arc::new(Slot {
        found: Mutex::new(Found::Unasked),
        ended: Condvar::new(),
    });
    slots.put(key, Arc::clone(&slot), room);
    Some(slot)
}

/// Finds the pictures of the file at `path` on this thread for `slot` (counted while it does), and tells the threads that
/// wait for them. A panic is a file that could not be opened.
fn find_into(slot: &Slot, path: &Path, counted: Finding) -> Option<Arc<Pictures>> {
    let found = std::panic::catch_unwind(|| find(path)).ok().flatten();
    let answer = found.clone().flatten();
    *lock(&slot.found) = found.map_or(Found::Failed, Found::Known);
    slot.ended.notify_all();
    finds_for_tests::found(path);
    drop(counted);
    answer
}

/// Finds the pictures of the file at `path` for `slot` on a thread of its own.
fn find_ahead(slot: &Arc<Slot>, path: &Path, counted: Finding) {
    let (found, owned) = (Arc::clone(slot), path.to_path_buf());
    let spawned = std::thread::Builder::new()
        .name(FINDER.to_owned())
        .spawn(move || {
            let _ = find_into(&found, &owned, counted);
        });
    if spawned.is_err() {
        // (No thread: the next asker finds them.)
        *lock(&slot.found) = Found::Unasked;
        slot.ended.notify_all();
    }
}

/// The name of the thread that finds a file's pictures for a thread that does not wait ([`find_ahead`]).
const FINDER: &str = "disccraft-pictures";

/// The pictures of the file at `path`, or that it does not tell them; `None` when it cannot be opened now.
fn find(path: &Path) -> Option<Option<Arc<Pictures>>> {
    if !finds_for_tests::can_be_found(path) {
        return None;
    }
    // (Open while its pictures are found: no other program takes it for itself in between.)
    let held = fs::File::open(path).ok()?;
    let found = if crate::demux_mkv::is_matroska(path) {
        of_matroska(path)
    } else if crate::demux_mp4::is_mp4(path) {
        of_mp4(path)
    } else {
        of_transport_stream(path).or_else(|| of_mpeg2_stream(path))
    };
    drop(held);
    count(&PICTURES_FOUND);
    Some(found.map(Arc::new))
}

fn of_transport_stream(path: &Path) -> Option<Pictures> {
    let (source, file) = disccraft_transcode::ts_index::open(path)?;
    let of = |wanted: Codec| file.find(Kind::Video, |codec| *codec == wanted);
    let (stream, mpeg2) = match of(Codec::H264) {
        Some(stream) => (stream, false),
        None => (of(Codec::Mpeg2Video)?, true),
    };
    let frames = disccraft_transcode::coded_frames(&source, &file, stream);
    read_an_index();
    let times = frames
        .iter()
        .map(|frame| Some((frame.pts?, frame.size, frame.key)));
    let found = Pictures::new(mpeg2, 90_000.0, &times.collect::<Option<Vec<_>>>()?)?;
    // (Recordings one after another, or one that starts in a group of pictures, are opened and joined.)
    let whole = disccraft_transcode::ts_index::joints(path).is_empty();
    let first = found.units.first();
    // (A clip's first picture was found by reading the file as one that starts like a transport stream.)
    let units = frames.iter().map(|frame| (frame.unit, frame.units));
    let places = if crate::demux::is_container(path) {
        Places::Units {
            stream,
            units: units.collect(),
        }
    } else {
        Places::Unknown
    };
    Some(Pictures {
        from_first: whole && first.is_some_and(|first| first.keyframe && first.pts == 0),
        places,
        ..found
    })
}

fn of_mpeg2_stream(path: &Path) -> Option<Pictures> {
    let file = std::io::BufReader::new(fs::File::open(path).ok()?);
    let video = disccraft_psmux::es::parse_video_reader(file, 0).ok()?;
    let times = video.pictures.iter().map(|picture| {
        let key = picture.kind == disccraft_psmux::es::PictureType::I;
        Some((picture.pts, u32::try_from(picture.len).ok()?, key))
    });
    Pictures::new(true, 27_000_000.0, &times.collect::<Option<Vec<_>>>()?)
}

/// An MP4 or QuickTime file's index, and which of its tracks is the video.
fn mp4_video(path: &Path) -> Option<(isobmff::Mp4File, usize)> {
    let source = fs::File::open(path).ok()?;
    let file = isobmff::open(&source).ok()?;
    read_an_index();
    let track = file.track_of_kind(isobmff::TrackKind::Video)?;
    Some((file, track))
}

fn of_mp4(path: &Path) -> Option<Pictures> {
    let (file, track) = mp4_video(path)?;
    let track = file.tracks.get(track)?;
    let times = track.samples.iter();
    let times: Vec<_> = times
        .map(|sample| (sample.pts, sample.size, sample.is_sync))
        .collect();
    let first = times.iter().map(|(time, ..)| *time).min()?;
    let mut edits = track.edits.iter().filter(|edit| edit.media_time >= 0);
    let offsets = track.samples.iter().map(|sample| sample.offset);
    Some(Pictures {
        from_first: edits.all(|edit| edit.media_time <= first),
        places: Places::InFile(offsets.collect()),
        ..Pictures::new(false, f64::from(track.timescale), &times)?
    })
}

/// A Matroska file's index, and which of its tracks is the video.
fn matroska_video(path: &Path) -> Option<(matroska::MkvFile, usize)> {
    let options = matroska::OpenOptions {
        index: true,
        verify_crc: false,
        index_limit: None,
    };
    let source = fs::File::open(path).ok()?;
    let file = matroska::open_with(source, &options).ok()?;
    read_an_index();
    let track = file.track_of_kind(matroska::TrackKind::Video)?;
    Some((file, track))
}

fn of_matroska(path: &Path) -> Option<Pictures> {
    let (file, track) = matroska_video(path)?;
    let track = file.tracks.get(track)?;
    let (num, den) = track.timebase;
    let times = track.samples.iter();
    let times: Vec<_> = times
        .map(|sample| (sample.pts, sample.size, sample.keyframe))
        .collect();
    let offsets = track.samples.iter().map(|sample| sample.offset);
    Some(Pictures {
        places: Places::InFile(offsets.collect()),
        ..Pictures::new(false, den as f64 / num as f64, &times)?
    })
}

thread_local! {
    /// M6.1559: how many times this thread read a file's index for its pictures (counted in tests).
    static INDEXES_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// M6.1559: and sorted a file's pictures ([`Pictures::apart`]).
    static PICTURES_SORTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// M6.1721: and found a file's pictures ([`find`]).
    static PICTURES_FOUND: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// M6.1721: and worked out what is asked of a clip ([`Cut::of`]).
    static CUTS_WORKED_OUT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// M6.1721: what tests change of how a file's pictures are found ([`find`]): later (a long file on a hard disk), failing (a file
/// another program holds), and counted. The files of the other tests running beside are not touched (each test names its
/// own).
mod finds_for_tests {
    use std::path::Path;
    use std::sync::{Mutex, PoisonError};

    /// The marks whose files' pictures are found later, until a test lets them.
    static HELD: Mutex<Vec<String>> = Mutex::new(Vec::new());
    /// The marks whose files cannot be opened.
    static FAILING: Mutex<Vec<String>> = Mutex::new(Vec::new());
    /// The marks whose files are counted, and how many findings of them ended.
    static COUNTED: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

    /// Whether the path `path` has one of `marks` in it.
    fn marked(path: &Path, marks: &Mutex<Vec<String>>) -> bool {
        let marks = marks.lock().unwrap_or_else(PoisonError::into_inner);
        let path = path.to_string_lossy();
        marks.iter().any(|mark| path.contains(mark.as_str()))
    }

    /// The pictures of the file at `path` are about to be found: where a test says so, later (on a thread of their own: a
    /// thread that asks for them is not held); whether it can be opened.
    pub(super) fn can_be_found(path: &Path) -> bool {
        let own = std::thread::current().name() == Some(super::FINDER);
        while own && marked(path, &HELD) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        !marked(path, &FAILING)
    }

    /// A finding of the pictures of the file at `path` ended.
    pub(super) fn found(path: &Path) {
        let mut counted = COUNTED.lock().unwrap_or_else(PoisonError::into_inner);
        let path = path.to_string_lossy();
        for (mark, count) in counted.iter_mut() {
            if path.contains(mark.as_str()) {
                *count = count.saturating_add(1);
            }
        }
    }

    /// Changes `mark` in `marks` (`on` or not).
    #[cfg(test)]
    fn set(marks: &Mutex<Vec<String>>, mark: &str, on: bool) {
        let mut marks = marks.lock().unwrap_or_else(PoisonError::into_inner);
        marks.retain(|known| known != mark);
        if on {
            marks.push(mark.to_owned());
        }
    }

    /// The pictures of the files whose path has `mark` in it are not found until this is said again (`held` false).
    #[cfg(test)]
    pub(super) fn hold(mark: &str, held: bool) {
        set(&HELD, mark, held);
    }

    /// The files whose path has `mark` in it cannot be opened (`fails`) or can again.
    #[cfg(test)]
    pub(super) fn fail(mark: &str, fails: bool) {
        set(&FAILING, mark, fails);
    }

    /// How many findings of the pictures of the files whose path has `mark` in it have ended since a test first asked for
    /// `mark` (that first ask starts the count and says 0).
    #[cfg(test)]
    pub(super) fn finds(mark: &str) -> u64 {
        let mut counted = COUNTED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, count)) = counted.iter().find(|(known, _)| known == mark) {
            return *count;
        }
        counted.push((mark.to_owned(), 0));
        0
    }
}

/// M6.1559: counts a file's index read for its pictures.
fn read_an_index() {
    count(&INDEXES_READ);
}

/// Counts one more of `what` (in tests).
fn count(what: &'static std::thread::LocalKey<std::cell::Cell<usize>>) {
    if cfg!(test) {
        what.set(what.get().saturating_add(1));
    }
}

#[cfg(test)]
mod tests {
    use super::{Own, Pictures};
    use disccraft_project::ClipTrim;

    const NTSC: (u32, u32) = (30_000, 1001);

    /// Pictures of 29.97 a second with these bytes, every fifth a key picture.
    fn video(mpeg2: bool, sizes: impl IntoIterator<Item = u32>) -> Pictures {
        let times = sizes.into_iter().enumerate();
        let times: Vec<_> = times
            .map(|(at, bytes)| (9 + at as i64 * 3003, bytes, at % 5 == 0))
            .collect();
        Pictures::new(mpeg2, 90_000.0, &times).unwrap()
    }

    fn part(video: &Pictures, start: u32, end: Option<u32>, starts: bool) -> Option<Own> {
        video.part(ClipTrim { start, end }, NTSC, &|_| starts)
    }

    /// M6.1031: what a clip plays is what the build leaves of it: cut at key pictures, the rest converted.
    #[test]
    fn a_clip_is_cut_as_the_build_cuts_it() {
        let own = |sure, sizes: std::ops::Range<u32>, mpeg2| {
            let times = sizes.enumerate();
            Some(Own {
                mpeg2,
                sure,
                pictures: times.map(|(at, bytes)| (at as u64 * 3003, bytes)).collect(),
            })
        };
        let mpeg2 = video(true, 100..120);
        assert_eq!(part(&mpeg2, 0, None, false), own(true, 100..120, true));
        assert_eq!(part(&mpeg2, 5, Some(15), false), own(true, 105..115, true));
        assert_eq!(part(&mpeg2, 6, Some(15), false), None);
        assert_eq!(part(&mpeg2, 5, Some(14), false), None);
        // A title cannot start with every key picture of H.264, and not all that open a group are known.
        let h264 = video(false, 100..120);
        assert_eq!(part(&h264, 5, Some(15), true), own(true, 105..115, false));
        assert_eq!(part(&h264, 5, Some(15), false), own(false, 105..115, false));
        assert_eq!(part(&h264, 0, Some(15), true), own(true, 100..115, false));
        assert_eq!(part(&h264, 0, Some(15), false), own(false, 100..115, false));
        assert_eq!(part(&h264, 0, None, true), own(true, 100..120, false));
        assert_eq!(part(&h264, 0, None, false), own(false, 100..120, false));
        assert_eq!(part(&h264, 6, Some(14), true), own(false, 106..114, false));
        // At fewer frames a second two of its pictures share one.
        assert!(video(false, 100..120).apart(NTSC));
        assert!(!video(false, 100..120).apart((24_000, 1001)));
        // A file that hides its first pictures.
        let hidden = Pictures {
            from_first: false,
            ..h264
        };
        assert_eq!(part(&hidden, 0, None, true), own(false, 100..120, false));
    }

    /// M6.1557: the starts of the clips of a project of more clips than four for each of its files (one file in 2,079 clips),
    /// asked about in turn twice, are all known the second time (by its files alone, all that was known was forgotten each
    /// time 1,024 were, and each check opened each clip's file again); a smaller project looked at later takes no room away.
    #[test]
    fn every_clips_start_of_a_project_of_many_clips_is_remembered()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::collections::HashMap;
        use std::path::{Path, PathBuf};
        let mut project = disccraft_project::Project::default();
        let video = project.add_asset(Path::new("long.mp4"))?;
        let clips = 21 * 99;
        for _ in 0..21 {
            let id = project.add_timeline(video, None)?;
            let timeline = project.timelines.get_mut(&id).ok_or("timeline")?;
            timeline.more_video = vec![video; 98];
        }
        drop(crate::ProjectLook::new(&project));
        drop(crate::ProjectLook::new(
            &disccraft_project::Project::default(),
        ));
        assert!(crate::project_look::video_clips() >= clips);
        let room = super::starts_room(1, clips);
        assert_eq!(room, 2 * clips);
        assert_eq!(super::starts_room(0, 0), super::LEAST_STARTS);
        assert_eq!(super::starts_room(1_000, 10), 4_000);
        assert_eq!(super::starts_room(usize::MAX, 0), super::MOST_STARTS);
        let keys: Vec<super::StartKey> = (0..clips)
            .map(|at| (PathBuf::from("long.mp4"), 1, 2, at * 12))
            .collect();
        let mut known = HashMap::new();
        for key in &keys {
            super::keep(&mut known, (key.clone(), at_a_key(key)), room);
        }
        for key in &keys {
            assert_eq!(
                known.get(key),
                Some(&at_a_key(key)),
                "a clip's start was forgotten"
            );
        }
        assert_eq!(known.len(), clips);
        Ok(())
    }

    /// (What a key's clip is said to start with, in [`every_clips_start_of_a_project_of_many_clips_is_remembered`].)
    fn at_a_key(key: &super::StartKey) -> bool {
        key.3.is_multiple_of(24)
    }

    /// M6.1559: what is found of each file (its pictures, whether each has a frame of its own) has room for all the files of
    /// the largest project looked at, as they were and as they are; it was kept of every file as it was, each time it
    /// changed.
    #[test]
    fn what_is_found_of_files_has_room_for_a_projects_files() {
        use std::collections::HashMap;
        use std::path::PathBuf;
        assert_eq!(super::files_room(0), super::LEAST_FILES);
        assert_eq!(super::files_room(1_000), 2_000);
        assert_eq!(super::files_room(usize::MAX), super::MOST_FILES);
        let room = super::files_room(1_000);
        let keys: Vec<(PathBuf, u64, u64)> = (0..2_000)
            .map(|at| (PathBuf::from(format!("{at}.mp4")), 1, 2))
            .collect();
        let mut known = HashMap::new();
        for key in &keys {
            super::keep(&mut known, (key.clone(), true), room);
        }
        assert!(keys.iter().all(|key| known.contains_key(key)));
        // (One more, and those of files as they were go.)
        super::keep(&mut known, ((PathBuf::from("more.mp4"), 1, 2), true), room);
        assert_eq!(known.len(), 1);
    }

    /// M6.1559: the clips of one file have their first pictures read where the file's pictures said they are: the file's
    /// index is read once for all of them (it was read again for each: an MP4's and a Matroska file's, and a transport
    /// stream's pictures listed again), and what is said of each picture is what was said when the index was read for it.
    /// Needs ffmpeg with libx264.
    #[test]
    fn a_files_index_is_read_once_for_all_its_clips() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("as-it-is-index").unwrap();
        let run = |args: &[&str]| {
            let mut ffmpeg = std::process::Command::new(&ffmpeg);
            let ffmpeg = ffmpeg.current_dir(&*dir).args(["-v", "error", "-y"]);
            ffmpeg.args(args).status().is_ok_and(|done| done.success())
        };
        let picture = "testsrc2=size=1280x720:rate=24000/1001:duration=4";
        // (IDR pictures, and I pictures that are not: a group of pictures open to the one before.)
        for (name, groups) in [
            ("closed", "keyint=12:min-keyint=12:scenecut=0:open-gop=0"),
            (
                "open",
                "keyint=12:min-keyint=12:scenecut=0:open-gop=1:bframes=2",
            ),
        ] {
            let file = format!("{name}.mkv");
            let coded = ["-c:v", "libx264", "-x264-params", groups, &file];
            if !run(&[&["-f", "lavfi", "-i", picture][..], &coded].concat()) {
                eprintln!("ffmpeg has no libx264; skipping");
                return;
            }
            for other in ["mp4", "ts"] {
                assert!(run(&[
                    "-i",
                    &file,
                    "-c",
                    "copy",
                    &format!("{name}.{other}")
                ]));
            }
        }
        let rate = (24_000, 1001);
        for name in [
            "closed.mkv",
            "closed.mp4",
            "closed.ts",
            "open.mkv",
            "open.mp4",
            "open.ts",
        ] {
            let path = dir.join(name);
            super::INDEXES_READ.set(0);
            super::PICTURES_SORTED.set(0);
            let sure: Vec<bool> = (0..8)
                .map(|group| {
                    let trim = ClipTrim {
                        start: group * 12,
                        end: Some(group * 12 + 12),
                    };
                    super::own(&path, trim, rate, rate).is_some_and(|own| own.sure)
                })
                .collect();
            let read = super::INDEXES_READ.get();
            assert_eq!(read, 1, "{name}: its index read {read} times for 8 clips");
            if name.starts_with("closed") {
                assert_eq!(sure, [true; 8], "{name}");
                // (Whether each picture has a frame of its own: once for the file, not for each clip.)
                let sorted = super::PICTURES_SORTED.get();
                assert_eq!(sorted, 1, "{name}: its pictures sorted {sorted} times");
            }
            let found = super::pictures(&path).unwrap();
            let said = |first| super::found_start(&path, &found, first);
            let starts: Vec<bool> = (0..found.units.len()).map(said).collect();
            let before: Vec<bool> = (0..found.units.len())
                .map(|first| start_with_its_index(&path, &found, first))
                .collect();
            assert_eq!(starts, before, "{name}");
            assert!(starts.contains(&true), "{name}");
        }
    }

    /// (What [`super::found_start`] said when it read the file's index for each picture asked about, before M6.1559.)
    fn start_with_its_index(path: &std::path::Path, found: &Pictures, first: usize) -> bool {
        use std::io::{Read, Seek, SeekFrom};
        if let Some((_, read)) = crate::demux::ts_h264_units(path) {
            let shown: Vec<i64> = found.units.iter().map(|unit| unit.pts).collect();
            return disccraft_transcode::h264_in_point::in_point(first, &shown, &*read).is_some();
        }
        let place = if crate::demux_mkv::is_matroska(path) {
            super::matroska_video(path).and_then(|(file, track)| {
                let sample = file.tracks.get(track)?.samples.get(first)?;
                Some((sample.offset, sample.size))
            })
        } else {
            super::mp4_video(path).and_then(|(file, track)| {
                let sample = file.tracks.get(track)?.samples.get(first)?;
                Some((sample.offset, sample.size))
            })
        };
        let read = || {
            let (offset, size) = place?;
            let mut file = std::fs::File::open(path).ok()?;
            let _ = file.seek(SeekFrom::Start(offset)).ok()?;
            let mut bytes = Vec::new();
            let _ = file.take(size.into()).read_to_end(&mut bytes).ok()?;
            let nals = crate::demux_mkv::nals(&bytes, 4)?;
            let mut kinds = nals.into_iter().map(crate::demux_mkv::nal_type);
            kinds.find(|kind| matches!(kind, 1..=5))
        };
        read() == Some(5)
    }

    /// M6.1059: a file cut out of another one by copying, which starts with an I picture that is no IDR picture: whether it
    /// goes on the disc as it is, the build tells. Needs ffmpeg with libx264.
    #[test]
    fn a_file_that_starts_in_the_middle_of_another_is_not_judged_before_the_build() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("as-it-is-cut").unwrap();
        let run = |args: &[&str]| {
            let mut ffmpeg = std::process::Command::new(&ffmpeg);
            let ffmpeg = ffmpeg.current_dir(&*dir).args(["-v", "error", "-y"]);
            ffmpeg.args(args).status().is_ok_and(|done| done.success())
        };
        let picture = "testsrc2=size=1280x720:rate=24000/1001:duration=4";
        let groups = "keyint=12:min-keyint=12:scenecut=0:open-gop=1:bframes=2";
        let coded = ["-c:v", "libx264", "-x264-params", groups, "whole.mkv"];
        if !run(&[&["-f", "lavfi", "-i", picture][..], &coded].concat()) {
            eprintln!("ffmpeg has no libx264; skipping");
            return;
        }
        let rate = (24_000, 1001);
        let sure = |name: &str| {
            let own = super::own(&dir.join(name), ClipTrim::default(), rate, rate);
            own.map(|own| (own.sure, own.pictures.len()))
        };
        for name in ["whole", "cut"] {
            let (from, to) = (format!("{name}.mkv"), format!("{name}.mp4"));
            if name == "cut" {
                let cut = ["-ss", "2.1", "-i", "whole.mkv", "-c", "copy", &from];
                assert!(run(&cut));
            }
            assert!(run(&["-i", &from, "-c", "copy", &to]));
        }
        for name in ["whole.mkv", "whole.mp4"] {
            assert_eq!(sure(name), Some((true, 96)), "{name}");
        }
        for name in ["cut.mkv", "cut.mp4"] {
            let (sure, pictures) = sure(name).unwrap();
            assert!(!sure && pictures < 96, "{name}: {sure}, {pictures}");
        }
        // M6.1539: what was found of a file (its pictures, whether a clip starts as it should) is found again once the
        // file changes, as for the next check of the same run.
        std::fs::copy(dir.join("cut.mp4"), dir.join("whole.mp4")).unwrap();
        let (sure, pictures) = sure("whole.mp4").unwrap();
        assert!(
            !sure && pictures < 96,
            "whole.mp4 now cut: {sure}, {pictures}"
        );
    }

    /// M6.1570: a file another program holds for itself when it is asked about (one that copies it, a virus scanner) is
    /// asked about again once it lets go: it was remembered that the file does not tell its pictures, or that a title
    /// cannot start with one, until the file changed or the program ended. Needs ffmpeg with libx264.
    #[cfg(windows)]
    #[test]
    fn a_file_held_for_a_moment_is_asked_about_again() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("as-it-is-held").unwrap();
        let run = |args: &[&str]| {
            let mut ffmpeg = std::process::Command::new(&ffmpeg);
            let ffmpeg = ffmpeg.current_dir(&*dir).args(["-v", "error", "-y"]);
            ffmpeg.args(args).status().is_ok_and(|done| done.success())
        };
        let picture = "testsrc2=size=1280x720:rate=24000/1001:duration=2";
        let groups = "keyint=12:min-keyint=12:scenecut=0:open-gop=0";
        let coded = ["-c:v", "libx264", "-x264-params", groups, "own.mkv"];
        if !run(&[&["-f", "lavfi", "-i", picture][..], &coded].concat()) {
            eprintln!("ffmpeg has no libx264; skipping");
            return;
        }
        let rate = (24_000, 1001);
        for name in ["own.mkv", "own.mp4", "own.ts"] {
            let path = dir.join(name);
            if name != "own.mkv" {
                assert!(run(&["-i", "own.mkv", "-c", "copy", name]));
            }
            let sure = |start| {
                let trim = ClipTrim { start, end: None };
                super::own(&path, trim, rate, rate).map(|own| own.sure)
            };
            let hold = || {
                let most = std::time::Duration::from_secs(60);
                disccraft_test_support::held::hold(&path, 0, most).unwrap()
            };
            // Its pictures.
            let held = hold();
            assert_eq!(sure(0), None, "{name}: held");
            held.release();
            assert_eq!(sure(0), Some(true), "{name}: let go");
            // The start of another clip of it.
            let held = hold();
            let _ = sure(12);
            held.release();
            assert_eq!(sure(12), Some(true), "{name}: another clip, let go");
        }
    }

    /// Makes `name` in `dir` with ffmpeg from a test picture of `seconds` and `coded` (its codec's arguments); whether it did.
    fn made(dir: &std::path::Path, name: &str, picture: &str, coded: &[&str]) -> bool {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            return false;
        };
        let mut run = std::process::Command::new(ffmpeg);
        let run = run
            .current_dir(dir)
            .args(["-v", "error", "-y", "-threads", "4"]);
        let run = run
            .args(["-f", "lavfi", "-i", picture])
            .args(coded)
            .arg(name);
        run.status().is_ok_and(|done| done.success())
    }

    /// A Blu-ray Disc in `video` of a title of `clips` clips of `film`, each trimmed as `trim` says of its number.
    fn disc_of(
        film: &std::path::Path,
        video: disccraft_project::BdVideo,
        clips: usize,
        trim: impl Fn(usize) -> ClipTrim,
    ) -> disccraft_project::Project {
        let mut project = disccraft_project::Project::default();
        project.settings.kind = disccraft_project::DiscKind::BluRay;
        project.settings.capacity = disccraft_project::Capacity::Bd25;
        project.settings.bd_video = video;
        let asset = project.add_asset(film).unwrap();
        let timeline = project.add_timeline(asset, None).unwrap();
        let timeline = project.timeline_mut(timeline).unwrap();
        timeline.more_video = vec![asset; clips.saturating_sub(1)];
        timeline.video_trims = (0..clips).map(trim).collect();
        project
    }

    /// The estimate of `project`'s disc on this thread as the window's ([`disccraft_transcode::NoWait`]): whether it was told
    /// that something was not waited for.
    fn estimated_without_waiting(project: &disccraft_project::Project) -> bool {
        let _window = disccraft_transcode::NoWait::begin(true);
        let asked = disccraft_transcode::not_waited();
        let _ = crate::estimate(project);
        disccraft_transcode::not_waited() != asked
    }

    /// Waits until `count` findings of the pictures of the files marked `mark` have ended.
    fn finds_end(mark: &str, count: u64) {
        let started = std::time::Instant::now();
        while super::finds_for_tests::finds(mark) < count {
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "{mark}: not found"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// M6.1721: the pictures of a video that goes on a Blu-ray as it is (an MPEG-2 elementary stream, read through for them)
    /// are not found on a thread that does not wait ([`disccraft_transcode::NoWait`]: the window's, which found them when it
    /// began the Project Preview of a title of it, or worked out the disc's size): they are found on a thread of their own,
    /// the file is still looked at meanwhile, and a thread that waits (the estimate's) takes them rather than find them again.
    /// A finding that fails (as of a file another program holds) ends, and only a thread that waits finds them again. Needs
    /// ffmpeg.
    #[test]
    fn the_pictures_of_video_kept_as_it_is_are_found_off_a_thread_that_does_not_wait() {
        use super::finds_for_tests::{fail, finds, hold};
        let dir = disccraft_test_support::TempDir::new("as-it-is-ahead").unwrap();
        let picture = "testsrc2=size=1920x1080:rate=30000/1001:duration=2";
        let coded = [
            "-c:v",
            "mpeg2video",
            "-b:v",
            "15M",
            "-maxrate",
            "30M",
            "-bufsize",
            "9781248",
            "-flags",
            "+ilme+ildct",
            "-vf",
            "setfield=tff",
            "-g",
            "15",
            "-bf",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-aspect",
            "16:9",
            "-f",
            "mpeg2video",
        ];
        if !made(&dir, "source.m2v", picture, &coded) {
            eprintln!("ffmpeg not found, or it cannot make MPEG-2; skipping");
            return;
        }
        let video = disccraft_project::BdVideo::Hd1080i59;
        // A copy of it, its GOPs read as on a thread that waits (they are read first, on a thread of their own).
        let copy = |name: &str| {
            let film = dir.join(format!("{name}.m2v"));
            std::fs::copy(dir.join("source.m2v"), &film).unwrap();
            assert!(disccraft_transcode::groups(&film).is_some(), "{name}");
            (disc_of(&film, video, 2, |_| ClipTrim::default()), film)
        };
        let (reference, _) = copy("m1721-reference");
        let wanted = crate::estimate(&reference).unwrap().estimated_bytes;
        let estimated = |project: &disccraft_project::Project| {
            crate::estimate(project).map(|estimate| estimate.estimated_bytes)
        };

        let mark = "m1721-ahead";
        let (project, film) = copy(mark);
        let _ = finds(mark);
        // (Held until the thread that waits asks.)
        hold(mark, true);
        let mine = super::PICTURES_FOUND.get();
        let told = estimated_without_waiting(&project);
        let being_found = crate::file_still_looked_at(&film);
        let waiting = std::thread::spawn({
            let project = project.clone();
            move || (estimated(&project).ok(), super::PICTURES_FOUND.get())
        });
        // (Let it come to the finding under way.)
        std::thread::sleep(std::time::Duration::from_millis(300));
        hold(mark, false);
        let (its_estimate, its_finds) = waiting.join().unwrap();
        finds_end(mark, 1);
        let told_again = estimated_without_waiting(&project);
        assert_eq!(
            (
                (told, being_found),
                (its_estimate, its_finds),
                super::PICTURES_FOUND.get() - mine,
                finds(mark),
                (told_again, estimated(&project).ok()),
            ),
            ((true, true), (Some(wanted), 0), 0, 1, (false, Some(wanted)))
        );

        // What is still looked at of a project has them found first.
        let mark = "m1721-looked";
        let (project, film) = copy(mark);
        let _ = finds(mark);
        hold(mark, true);
        let looked = crate::still_looked_at(&project);
        hold(mark, false);
        finds_end(mark, 1);
        assert_eq!(
            (looked, crate::still_looked_at(&project), finds(mark)),
            (vec![film], vec![], 1)
        );

        // A finding that fails (as of a file another program holds for itself): it ends, a thread that does not wait does
        // not find them again (nor is told to look again), and one that waits does.
        let mark = "m1721-held";
        let (project, film) = copy(mark);
        let _ = finds(mark);
        fail(mark, true);
        let told = estimated_without_waiting(&project);
        finds_end(mark, 1);
        fail(mark, false);
        let after = (
            crate::file_still_looked_at(&film),
            estimated_without_waiting(&project),
            finds(mark),
        );
        let waited = estimated(&project).ok();
        assert_eq!(
            (told, after, waited, finds(mark)),
            (true, (false, false, 1), Some(wanted), 2)
        );
    }

    /// M6.1721: what the estimate asks of each clip of a file that goes on a Blu-ray as it is (whether the build can cut it
    /// as it is trimmed, the bytes of its pictures: M6.1712) is worked out once for each clip as it is: each estimate worked it
    /// out again, through all of the file's pictures (97 to 125 ms an estimate of a title of 300 clips of an hour's transport
    /// stream, 16 to 20 before, release builds), and the window's thread works out an estimate as the Project Preview goes on
    /// to each clip. Needs ffmpeg with libx264.
    #[test]
    fn what_is_asked_of_each_clip_kept_as_it_is_is_worked_out_once() {
        let dir = disccraft_test_support::TempDir::new("as-it-is-cuts").unwrap();
        let picture = "testsrc2=size=1280x720:rate=24000/1001:duration=8";
        let coded = [
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-b:v",
            "4M",
            "-pix_fmt",
            "yuv420p",
            "-x264-params",
            "bluray-compat=1:keyint=24:min-keyint=24:scenecut=0:bframes=3:b-pyramid=strict:vbv-maxrate=35000:\
             vbv-bufsize=30000:nal-hrd=vbr:level=4.1:aud=1:open-gop=0:slices=4:ref=4",
            "-f",
            "mpegts",
        ];
        if !made(&dir, "film.ts", picture, &coded) {
            eprintln!("ffmpeg not found, or it has no libx264; skipping");
            return;
        }
        // Forty clips, some cut where the build can (in and out points on key pictures) and some not.
        let trim = |clip: usize| {
            let start = u32::try_from(clip % 8).unwrap() * 30 + u32::try_from(clip % 3).unwrap();
            ClipTrim {
                start,
                end: Some(start + 30),
            }
        };
        let project = disc_of(
            &dir.join("film.ts"),
            disccraft_project::BdVideo::Hd720p23,
            40,
            trim,
        );
        let worked_out = || {
            let before = super::CUTS_WORKED_OUT.get();
            let budget = crate::hd_budget(&project).unwrap().unwrap();
            (
                budget.target_kbps,
                budget.video_seconds,
                super::CUTS_WORKED_OUT.get() - before,
            )
        };
        let (first, second) = (worked_out(), worked_out());
        assert!(first.2 > 0, "{first:?}");
        assert_eq!(second, (first.0, first.1, 0));
        // (Some of the clips are converted, and some go on as they are.)
        assert!(first.1 > 0.0 && first.1 < 40.0, "{first:?}");
        // And whether the file's video is kept is asked once for the title (it asks of the file's format): it was asked again
        // of each clip.
        let timeline = project.timelines.values().next().unwrap();
        let asked = std::cell::Cell::new(0);
        let cut_out = super::super::hd_budget::cut_out(&project, timeline, &|_| {
            asked.set(asked.get() + 1);
            true
        });
        assert_eq!(
            (asked.get(), cut_out.len(), cut_out.iter().any(|cut| *cut)),
            (1, 40, true)
        );
    }

    /// M6.1721: a budget asks once of each file what its video takes as it is (`kept_bytes`: of the file alone, whatever its
    /// clips' trims and rates), and comes to what it comes to asking it of each clip: it asked it three or four times a clip
    /// (0.23 s a budget of a title of 1,000 clips of an hour's transport stream, release builds). Four titles: clips cut at
    /// key pictures (they go on as they are), where the build cannot cut them (it converts them), both, and those beside
    /// clips of another file of a Blu-ray bit rate of its own and the whole file. Needs ffmpeg with libx264.
    #[test]
    fn a_budget_asks_once_of_each_file_what_its_video_takes() {
        use super::super::hd_budget::{KEEPS_ASKED, KEPT_ASKED, hd_budget_with, kept_bytes};
        let dir = disccraft_test_support::TempDir::new("as-it-is-kept").unwrap();
        let picture = "testsrc2=size=1280x720:rate=24000/1001:duration=8";
        let coded = [
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-b:v",
            "4M",
            "-pix_fmt",
            "yuv420p",
            "-x264-params",
            "bluray-compat=1:keyint=24:min-keyint=24:scenecut=0:bframes=3:b-pyramid=strict:vbv-maxrate=35000:\
             vbv-bufsize=30000:nal-hrd=vbr:level=4.1:aud=1:open-gop=0:slices=4:ref=4",
            "-f",
            "mpegts",
        ];
        if !made(&dir, "film.ts", picture, &coded) || !made(&dir, "other.ts", picture, &coded) {
            eprintln!("ffmpeg not found, or it has no libx264; skipping");
            return;
        }
        let film = dir.join("film.ts");
        // (Frames of 29.97: a key picture of the file each 30.)
        let at = |clip: usize, off: u32| {
            let start = u32::try_from(clip % 8).unwrap() * 30 + off;
            ClipTrim {
                start,
                end: Some(start + 30),
            }
        };
        let title = |trim: &dyn Fn(usize) -> ClipTrim| {
            disc_of(&film, disccraft_project::BdVideo::Hd720p23, 40, trim)
        };
        let keys = title(&|clip| at(clip, 0));
        let apart = title(&|clip| at(clip, 1 + u32::try_from(clip % 2).unwrap()));
        let both = title(&|clip| at(clip, u32::try_from(clip % 3).unwrap()));
        let mut beside = both.clone();
        let other = beside.add_asset(&dir.join("other.ts")).unwrap();
        if let Some(asset) = beside.assets.get_mut(&other) {
            asset.bluray_transcode = Some(disccraft_project::BlurayTranscode {
                kbps: 8_000,
                max_kbps: 16_000,
                preset: String::new(),
                quality: disccraft_project::BEST_QUALITY,
                mode: disccraft_project::TranscodeMode::Vbr,
            });
        }
        let whole = beside
            .assets
            .keys()
            .copied()
            .find(|id| *id != other)
            .unwrap();
        let timeline = beside.add_timeline(other, None).unwrap();
        let timeline = beside.timeline_mut(timeline).unwrap();
        timeline.more_video = vec![other, other, whole];
        timeline.video_trims = vec![at(0, 0), at(1, 1), at(2, 2), ClipTrim::default()];
        let probe = |path: &std::path::Path| {
            disccraft_transcode::probe_seconds(path)
                .map_err(|err| crate::DvdError::Unsupported(err.to_string()))
        };
        let mut seconds = Vec::new();
        // (M6.1726: and whether each title has a file's video as it is ([`super::super::hd_budget::Title::keeps`]) is asked
        // once for the clips the build cannot cut as they are trimmed, and once for the others: it was asked of each clip.)
        for (name, project, files, keeps) in [
            ("keys", &keys, 1, 2),
            ("apart", &apart, 1, 1),
            ("both", &both, 1, 2),
            ("beside", &beside, 2, 5),
        ] {
            let (asked, keeps_asked) = (KEPT_ASKED.get(), KEEPS_ASKED.get());
            let budget = crate::hd_budget(project).unwrap().unwrap();
            let (asked, keeps_asked) = (KEPT_ASKED.get() - asked, KEEPS_ASKED.get() - keeps_asked);
            // (As it came to asking it of each clip.)
            let each = {
                let _look = disccraft_transcode::OneLook::new();
                let probe = super::super::held_probe(project, &probe);
                hd_budget_with(project, &probe, &|path| kept_bytes(project, path))
            };
            assert_eq!(
                (name, asked, keeps_asked, Some(&budget)),
                (name, files, keeps, each.unwrap().as_ref())
            );
            seconds.push(budget.video_seconds);
        }
        // (None of the clips cut at key pictures is converted, all of those cut where the build cannot are, and some of
        // both; beside them the other file is converted at its own rate, and the whole file goes on as it is.)
        assert!(
            seconds[0] == 0.0 && seconds[1] > seconds[2] && seconds[2] > 0.0,
            "{seconds:?}"
        );
        assert!((seconds[3] - seconds[2]).abs() < 1e-9, "{seconds:?}");
    }

    /// M6.1721: what is remembered ([`super::Remembered`]) is never more than its room, and once it is full those asked for
    /// since stay: it was all forgotten.
    #[test]
    fn what_is_asked_for_is_remembered_past_the_room() {
        let mut known = super::Remembered::default();
        let room = 1_000;
        for at in 0..10_000_u32 {
            known.put(at, at, room);
            assert_eq!(known.get(&0, room), Some(0), "{at}");
            assert!(known.len() <= room, "{at}: {}", known.len());
        }
        // (The latest are there, those of long before are not.)
        assert_eq!(known.get(&9_999, room), Some(9_999));
        assert_eq!(known.get(&5, room), None);
    }

    #[test]
    fn odd_files_say_nothing() {
        assert_eq!(Pictures::new(true, 90_000.0, &[]), None);
        // M6.1573: a picture longer than any can be (it was read whole, up to 4 GB, to see how the clip starts).
        let long = |size| Pictures::new(false, 25.0, &[(0, 9, true), (1, size, false)]);
        assert!(long(64 << 20).is_some());
        assert_eq!(long((64 << 20) + 1), None);
        assert_eq!(
            Pictures::new(true, 0.0, &[(0, 1, true), (9, 1, true)]),
            None
        );
        assert_eq!(
            Pictures::new(true, f64::NAN, &[(0, 1, true), (9, 1, true)]),
            None
        );
        assert_eq!(Pictures::new(true, 1.0, &[(5, 9, true); 4]), None);
        let odd = [
            (i64::MIN, super::MOST_CODED, true),
            (i64::MAX, super::MOST_CODED, true),
            (0, 0, false),
        ];
        let odd = Pictures::new(false, 1.0, &odd).unwrap();
        for (start, end) in [
            (0, None),
            (1, None),
            (0, Some(1)),
            (u32::MAX, Some(u32::MAX)),
        ] {
            let _ = part(&odd, start, end, true);
        }
    }
}

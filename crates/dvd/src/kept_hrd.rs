//! M6.1349: H.264 that a Blu-ray title takes as it is but for what its HRD parameters ask a decoder for: more of a buffer
//! than a Blu-ray player has (M6.1343, graphics cards' exports: a buffer of two seconds at their rate) or than its level
//! allows (M6.1334). Such a stream mostly needs far less than it asks for (NVIDIA's exports of a camera's clip at 20 to 25
//! Mbit/s, which ask for 40 to 50 Mbit: 4.5 to 11.7 Mbit at 40 Mbit/s), and when the model of the decoder of Annex C holds
//! all of its pictures in a player's buffer (40 Mbit/s, 30 Mbit: `disccraft_transcode::h264_hrd`, M6.931) and has room for
//! the frames it keeps (`disccraft_transcode::h264_kept`: those exports, which refer to B pictures and to four frames at
//! 1080 lines, keep a fifth), it goes on the disc as it is with DiscCraft's own HRD parameters and messages in place of its
//! own, which is what its encodes say: not a bit of a picture changes, and how each picture is shown (`pic_struct`) stays
//! its own (a frame shown a frame apart said to be shown twice is said to be a frame). Others are converted, as Encore CS6
//! converts them all (docs/encore-behavior.md 10.1: an optimisation, it is faster and loses nothing).
//!
//! Whether it does is told by reading all of the stream's pictures once ([`hrd_rewritten`]): in the job that works out a
//! project's transcode status, estimate and check off the window's thread (the window shows what it had until then, as for
//! MPEG-2's GOPs, M6.1317), and only for a file whose headers ask for too much. It is remembered while the file stays as it
//! is, on disk too, so a project opened again does not read it again. The build writes the headers on the way, as it writes
//! its own encodes' (no copy of the stream in the cache).
//!
//! M6.1361: and whether other H.264 that goes on a Blu-ray as it is plays right there ([`h264_misfit`]), told in the same
//! job and remembered with it. (1) A decoder keeps no more frames of it than it says or its level allows, at the times its
//! pictures are decoded and shown on the disc ([`crate::sei_times`]): NVIDIA's encoder's exports that refer to B pictures
//! keep a fifth frame at 1080 lines, and are converted, as Encore CS6 converts every export of that encoder
//! (docs/encore-behavior.md 9.4; one that refers to no B picture, `-b_ref_mode disabled`, goes on as it is: an
//! optimisation, 10.1). Most streams are told without reading their pictures for it: those whose frames referred to and
//! pictures waiting to be shown (by their times) are no more than that ([`h264_kept::most_held`]; a transport stream's
//! times are in its index, a Matroska or MP4 file's pictures are all read for theirs but x264's that says no buffer), and
//! x264's, which says what a decoder keeps and keeps that at the times it says itself (its message in the first picture;
//! the times its own messages say, or those DiscCraft works out for a Matroska or MP4 file: not a transport stream's that
//! another program wrote with no messages). The others' pictures are all read, and the reading stops at the first one too
//! many; their open GOPs are not looked for for it ([`crate::demux::Keys`]). A 2.5-hour export of NVIDIA's encoder of 18 GB
//! (`-b_ref_mode disabled`) is read in 10 s in a transport stream (besides its index, which every one has), in 20 to 40 s
//! in an MP4 file (whose pictures are read for their times too). (2) Its pictures' messages say times it can be decoded at ([`sei_times::Said::Otherwise`]: some sooner than others, or
//! later than shown): else DiscCraft's HRD parameters and messages are written in place of its own as above (they say the
//! disc's times), and where it cannot (its level is not 4.0 or 4.1, a player's buffer does not hold its pictures) it is
//! converted. Where the project keeps its source's video (Keep Source Video) both go on as they are and are told of.
//!
//! M6.1367: the window's thread does not wait for it ([`disccraft_transcode::NoWait`]). Until it is known, what the window
//! draws and the commands its passes run take the H.264 as going on as it is (as its headers say: a chapter or a cut is
//! put on the file's own cut points, which a conversion takes too), it is worked out on a thread of its own ([`look_ahead`],
//! or by the job above, which waits for it), and the window draws again once it is. What the user asks to be checked now
//! (Check Project, Refresh Usage, the check before a build) waits for it without holding the window
//! ([`crate::still_looked_at`]); a build, the command line and the tools wait for it as before. A Matroska or MP4 file's
//! pictures are read once for it: what a decoder's buffer takes of each picture (`h264_kept::Kept::take`) is read on the
//! way as their times are told ([`crate::demux_mkv`]) and counted from that ([`too_many_frames`]); they were read twice.
//! An NVIDIA export of 2.5 hours as above in MP4 (216,000 pictures, 16.9 GB) is told in 6.8 to 7.6 s with the file in the
//! system's cache (it took 12.7 to 15.5 s), and in 20 s read from the disk (as before: the second read was the cache's).
//! What is known stays in the media cache by the file's path, size and time (`h264asis1`): a project opened again is not
//! read again, and is known at once also on the window's thread; a file that changes is read again.
//!
//! M6.1398: and a recording with pictures missing here and there (an MP4 or Matroska file within M6.1158's span) whose
//! own messages say its buffer: they count its pictures a frame apart, so the disc's times after such a place are not what
//! they say, and its parameter set may say a fixed frame rate (E.2.1) that its pictures do not keep to. DiscCraft's HRD
//! parameters and messages are written in place of its own where they can be (as for (2) above; they say a fixed rate
//! only where the title's pictures are a frame apart all through), and where they cannot, it goes on as it is and is told
//! of ([`H264Misfit::Gaps`]), also where the project does not keep its source's video. The media cache's is `h264asis2`.

use crate::Passthrough;
use crate::demux::BdVideoFormat;
use crate::sei_times::{self, Said};
use disccraft_transcode::h264_hrd::{self, Hrd};
use disccraft_transcode::h264_kept::{self, Kept, Taken};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// What is known of a file: whether its H.264 goes on a title of a format with DiscCraft's HRD, and the sequence parameter
/// set it is written into.
type Told = Option<Arc<[u8]>>;

/// M6.1361: why H.264 that a Blu-ray title takes as it is would not play right on it as it is ([`h264_misfit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum H264Misfit {
    /// A decoder keeps more frames of it than it says or its level allows: `kept` the first time it does, `room` the most.
    Frames {
        /// The frames kept.
        kept: u32,
        /// The most it may keep.
        room: u32,
    },
    /// Its pictures' messages say times it cannot be decoded at ([`Said::Otherwise`]), and DiscCraft cannot write its own.
    Times,
    /// M6.1398: pictures are missing here and there ([`sei_times::pictures_missing`]), which its own messages do not say, and
    /// DiscCraft cannot write its own. It goes on as it is all the same (what the recording is: the build neither stops for
    /// it nor converts it), and is told of.
    Gaps,
}

/// What is known of the H.264 of a file that a title of a format takes as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct AsIs {
    told: Told,
    misfit: Option<H264Misfit>,
}

impl AsIs {
    /// As remembered on disk: what is wrong (0 nothing, 1 frames, 2 times), the frames kept and the room, then the
    /// sequence parameter set the HRD is written into.
    fn bytes(&self) -> Vec<u8> {
        let saturated = |frames: u32| u8::try_from(frames).unwrap_or(u8::MAX);
        let mut bytes = match self.misfit {
            None => vec![0, 0, 0],
            Some(H264Misfit::Frames { kept, room }) => vec![1, saturated(kept), saturated(room)],
            Some(H264Misfit::Times) => vec![2, 0, 0],
            Some(H264Misfit::Gaps) => vec![3, 0, 0],
        };
        bytes.extend_from_slice(self.told.as_deref().unwrap_or_default());
        bytes
    }

    fn of_bytes(bytes: &[u8]) -> Option<Self> {
        let (&[kind, kept, room], set) = bytes.split_first_chunk::<3>()?;
        let misfit = match kind {
            0 => None,
            1 => Some(H264Misfit::Frames {
                kept: u32::from(kept),
                room: u32::from(room),
            }),
            2 => Some(H264Misfit::Times),
            3 => Some(H264Misfit::Gaps),
            _ => return None,
        };
        Some(Self {
            told: (!set.is_empty()).then(|| Arc::from(set)),
            misfit,
        })
    }
}

/// The files asked about: by path, size, time and format; each answered once, also when it is asked from several threads at
/// once (they wait for the one that reads it).
type Known = Mutex<HashMap<Key, Arc<Slot>>>;

/// A file asked about, as it is ([`stamp`]), and the format ([`same_stream`]).
type Key = (PathBuf, u64, u64, BdVideoFormat);

/// Where what is known of a file is kept.
#[derive(Default)]
struct Slot {
    answer: OnceLock<AsIs>,
    /// M6.1367: whether a thread works it out (or has): one that does not wait ([`disccraft_transcode::NoWait`]) starts
    /// none of its own then.
    started: AtomicBool,
}

/// M6.1367: how many answers are being worked out (by the job that works out a project's transcode status, estimate and check,
/// or on threads of their own: [`look_ahead`]).
static AHEAD: AtomicUsize = AtomicUsize::new(0);

/// Counts an answer being worked out while it lives ([`AHEAD`]).
struct Ahead;

impl Ahead {
    fn begin() -> Self {
        let _ = AHEAD.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for Ahead {
    fn drop(&mut self) {
        let _ = AHEAD.fetch_sub(1, Ordering::AcqRel);
    }
}

/// How many files are remembered in memory, at the least ([`room_for`]).
const KNOWN_FILES: usize = 256;
/// And at the most.
const MOST_KNOWN_FILES: usize = 8_192;

/// M6.1539: how many files are remembered while there are `videos` video files in the largest project asked about
/// ([`crate::project_look::video_files`]): [`KNOWN_FILES`], or two for each ([`MOST_KNOWN_FILES`] at the most), as a
/// file's titles may ask of it in two formats (its own and its path's). Always the 256 at the most before, and the check
/// and the estimate ask of all of a project's files in turn: with more of them, all that was known was forgotten each time
/// 256 were, to be read again from the disk. What is kept of a file is its path, a few numbers and the parameter set the
/// HRD is written into: a few hundred bytes.
fn room_for(videos: usize) -> usize {
    videos
        .saturating_mul(2)
        .clamp(KNOWN_FILES, MOST_KNOWN_FILES)
}

/// The name the answer is remembered under on disk ([`disccraft_transcode::store_blob`]: letters and digits); its last digit
/// is its version (M6.1398: `h264asis2`, the files with pictures missing judged; M6.1361's `h264asis1`, after M6.1349's
/// `hrdtold1`).
fn blob_kind(format: BdVideoFormat) -> String {
    let key: String = same_stream(format)
        .key()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    format!("h264asis2{key}")
}

/// M6.1349: whether the H.264 at `path`, which asks a decoder for more of a buffer than a Blu-ray player has or than its
/// level allows ([`crate::buffer_over_level`]), goes on a title of `format` as it is with DiscCraft's HRD parameters and
/// messages in place of its own: a player's buffer holds all of its pictures. M6.1361: so does H.264 whose own messages say
/// times it cannot be decoded at. Reads all of them the first time it is asked (by the job that works out a project's
/// transcode status, estimate and check), then remembers it. `false` for other video, and for H.264 that does not go on
/// such a title as it is.
///
/// M6.1367: on a thread that does not wait ([`disccraft_transcode::NoWait`]: the window's), `true` until it is known (as it
/// goes on as it is then: [`known`]).
#[must_use]
pub fn hrd_rewritten(path: &Path, format: BdVideoFormat) -> bool {
    known(path, format, None).is_none_or(|known| known.told.is_some())
}

/// M6.1361: why the H.264 at `path`, which a title of `format` takes as it is, would not play right on it as it is (the
/// module's (1) and (2)), which has it converted (but where the project keeps its source's video). Told, and remembered,
/// as [`hrd_rewritten`] is. `None` when it plays right, for other video, and for H.264 that the title does not take as it
/// is.
///
/// M6.1367: on a thread that does not wait, `None` until it is known.
#[must_use]
pub fn h264_misfit(path: &Path, format: BdVideoFormat) -> Option<H264Misfit> {
    known(path, format, None)?.misfit
}

/// M6.1367: starts working out on a thread of its own what is known of the H.264 at `path` on a title of `format`, when it is
/// not known and nothing works it out yet; whether it is being worked out (`false`: it is known, or there is nothing to know).
/// What the user asks to be checked waits for it ([`crate::still_looked_at`]) rather than the window.
#[must_use]
pub(crate) fn look_ahead(path: &Path, format: BdVideoFormat) -> bool {
    if !crate::h264_fits_bd(path, format) {
        return false;
    }
    let Some(slot) = slot(path, format) else {
        return false;
    };
    slot.answer.get().is_none() && ahead(path, format, &slot).is_none()
}

/// M6.1367: whether what is known of some H.264 is being worked out ([`look_ahead`]): a window that was not told it looks
/// again shortly.
#[must_use]
pub(crate) fn working_out() -> bool {
    AHEAD.load(Ordering::Acquire) > 0
}

/// M6.1367: whether what is known of the H.264 at `path` (as it is now) is being worked out.
#[must_use]
pub(crate) fn working_out_for(path: &Path) -> bool {
    let Some((len, modified)) = stamp(path) else {
        return false;
    };
    let Some(known) = KNOWN.get() else {
        return false;
    };
    let Ok(known) = known.lock() else {
        return false;
    };
    known.iter().any(|((file, size, time, _), slot)| {
        file == path
            && (*size, *time) == (len, modified)
            && slot.started.load(Ordering::Acquire)
            && slot.answer.get().is_none()
    })
}

/// What of `format` the stream a title takes of a file depends on: not its width (a 1440 x 1080 file goes on a title 1440 or
/// 1920 wide alike, and none other). (What is known for one width is known for the other: where the file does not fit a
/// format, it does not go on as it is whatever this says.)
fn same_stream(format: BdVideoFormat) -> BdVideoFormat {
    BdVideoFormat { width: 0, ..format }
}

/// The size and the time (nanoseconds) of the file at `path` (M6.1539: as the check's look saw it,
/// [`disccraft_transcode::file_stamp`]).
fn stamp(path: &Path) -> Option<(u64, u64)> {
    disccraft_transcode::file_stamp(path)
}

/// [`hrd_rewritten`]: the sequence parameter set the HRD is written into, of `kept`, the stream of `path` as a title of
/// `format` takes it ([`crate::demux_h264_for_bd`]): it is not read out of the file again when it is not known yet (`None`
/// also while it is not known on a thread that does not wait: a build waits).
pub(crate) fn told_of(path: &Path, format: BdVideoFormat, kept: &Passthrough) -> Told {
    known(path, format, Some(kept))?.told
}

/// What is known of the H.264 at `path` that a title of `format` takes as it is (`kept`, when the title has it already).
/// M6.1367: on a thread that does not wait ([`disccraft_transcode::NoWait`]: the window's), `None` while it is not known:
/// what is remembered on disk is taken at once, else it is worked out on a thread of its own ([`ahead`]; or by the job
/// that works out the project's transcode status, estimate and check) and the thread is told it was not waited for
/// ([`disccraft_transcode::note_not_waited`]). Its askers take it then as going on as it is (as the file's headers say),
/// and ask again.
fn known(path: &Path, format: BdVideoFormat, kept: Option<&Passthrough>) -> Option<AsIs> {
    if !crate::h264_fits_bd(path, format) {
        return Some(AsIs::default());
    }
    let Some(slot) = slot(path, format) else {
        return Some(AsIs::default());
    };
    if let Some(known) = slot.answer.get() {
        return Some(known.clone());
    }
    if !disccraft_transcode::waits_for_answers() {
        let known = ahead(path, format, &slot);
        if known.is_none() {
            disccraft_transcode::note_not_waited();
        }
        return known;
    }
    slot.started.store(true, Ordering::Release);
    let known = slot.answer.get_or_init(|| {
        let _counted = Ahead::begin();
        read_as_is(path, format, kept)
    });
    Some(known.clone())
}

/// M6.1367: [`known`] on a thread that does not wait: what is remembered on disk, else `None` and it is worked out on a thread
/// of its own (unless a thread works it out already).
fn ahead(path: &Path, format: BdVideoFormat, slot: &Arc<Slot>) -> Option<AsIs> {
    if slot.started.swap(true, Ordering::AcqRel) {
        return slot.answer.get().cloned();
    }
    // (No other thread works it out: if one comes now, it finds this on disk too.)
    if let Some(known) = remembered(path, format) {
        return Some(slot.answer.get_or_init(|| known).clone());
    }
    let counted = Ahead::begin();
    let (owned, worked_out) = (path.to_path_buf(), Arc::clone(slot));
    let spawned = std::thread::Builder::new()
        .name("disccraft-h264-look".to_owned())
        .spawn(move || {
            let _counted = counted;
            let _ = worked_out
                .answer
                .get_or_init(|| read_as_is(&owned, format, None));
        });
    if spawned.is_err() {
        // (No thread: the next asker works it out.)
        slot.started.store(false, Ordering::Release);
    }
    None
}

/// What is known of the files asked about.
static KNOWN: OnceLock<Known> = OnceLock::new();

/// Where the answer for the file at `path` as it is now, of `format`, is kept.
fn slot(path: &Path, format: BdVideoFormat) -> Option<Arc<Slot>> {
    let (len, modified) = stamp(path)?;
    let key = (path.to_path_buf(), len, modified, same_stream(format));
    let room = room_for(crate::project_look::video_files());
    let mut known = KNOWN.get_or_init(Mutex::default).lock().ok()?;
    Some(slot_in(&mut known, key, room))
}

/// [`slot`] in `known`, which has `room` for so many: when it is full, what is known goes (what is being worked out
/// stays).
fn slot_in(known: &mut HashMap<Key, Arc<Slot>>, key: Key, room: usize) -> Arc<Slot> {
    if known.len() >= room && !known.contains_key(&key) {
        known.retain(|_, slot| slot.answer.get().is_none());
    }
    Arc::clone(known.entry(key).or_default())
}

/// [`known`] remembered on disk (M6.1361: by the file's path, size and time, so a project opened again does not read the file
/// again, and a file that changes is read again).
fn remembered(path: &Path, format: BdVideoFormat) -> Option<AsIs> {
    disccraft_transcode::cached_blob(&blob_kind(format), path)
        .and_then(|bytes| AsIs::of_bytes(&bytes))
}

/// [`known`] remembered on disk, else told from the file (`kept`, or the stream read out of it).
fn read_as_is(path: &Path, format: BdVideoFormat, kept: Option<&Passthrough>) -> AsIs {
    if let Some(known) = remembered(path, format) {
        return known;
    }
    for_tests::told_from_the_file(path);
    let found =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| judge(path, format, kept)))
            .unwrap_or_default();
    disccraft_transcode::store_blob(&blob_kind(format), path, &found.bytes());
    found
}

/// M6.1361: whether the first access unit `unit` (Annex B) is x264's: its message with its version and settings.
fn is_x264s(unit: &[u8]) -> bool {
    const SAYS: &[u8] = b"x264 - core ";
    unit.windows(SAYS.len()).any(|window| window == SAYS)
}

/// M6.1361: what is known of the H.264 at `path`, which a title of `format` takes as it is: told from its headers and
/// times where they tell it (the module's doc), else from all of its pictures.
fn judge(path: &Path, format: BdVideoFormat, kept: Option<&Passthrough>) -> AsIs {
    let over = crate::buffer_over_level(path).is_some();
    let Some(sps) = crate::demux::h264_sps_of(path) else {
        return AsIs::default();
    };
    // (A Matroska or MP4 file's pictures are all read to tell their times: x264's that says no buffer is known before.)
    let samples = crate::demux_mkv::is_matroska(path) || crate::demux_mp4::is_mp4(path);
    if kept.is_none() && samples && !over && sps.hrd.iter().all(Option::is_none) {
        let trusted = crate::demux_mkv::first_unit(path, format)
            .is_some_and(|first| is_x264s(&first) && said_room(&first).is_some());
        if trusted {
            return AsIs::default();
        }
    }
    let as_it_is = |keys| {
        let found = crate::demux::h264_as_it_is(path, None, format, keys, &mut |_| {});
        found.ok().flatten()
    };
    let read_out;
    let looked_at = match kept {
        Some(kept) => kept,
        None => {
            // (Its open GOPs are looked for only when its messages may be written anew.)
            let Some(found) = as_it_is(crate::demux::Keys::Unmarked) else {
                return AsIs::default();
            };
            read_out = found;
            &read_out
        }
    };
    match looked(looked_at, format, (over, matches!(sps.level, 40 | 41))) {
        Look::Known(known) => known,
        Look::Tell(on_disc, said, gaps) => match kept {
            Some(kept) => told_anew(kept, &on_disc, (said, gaps)),
            None => as_it_is(crate::demux::Keys::Marked)
                .map(|marked| told_anew(&marked, &on_disc, (said, gaps)))
                .unwrap_or_default(),
        },
    }
}

/// What the stream of a file says of the frames a decoder keeps, when that is so for x264's ([`is_x264s`]): its sequence
/// parameter set (in the access unit `first`, Annex B) says it, no more than its level allows.
fn said_room(first: &[u8]) -> Option<u32> {
    h264_hrd::said_room(first)
}

/// What [`judge`] finds of `kept`, the stream as the title takes it.
enum Look {
    Known(AsIs),
    /// Whether its messages can be written anew is to be found ([`told_anew`]): its pictures decoded and shown on the disc
    /// at these times (90 kHz), what its own messages say, and whether pictures are missing (M6.1398).
    Tell(Vec<(i64, i64)>, Said, bool),
}

/// [`judge`] of `kept`, the stream as the title takes it: `over`, it asks for more of a buffer than a player has
/// ([`crate::buffer_over_level`]); `tellable`, its level is one DiscCraft's HRD is written at (4.0 or 4.1).
fn looked(kept: &Passthrough, format: BdVideoFormat, (over, tellable): (bool, bool)) -> Look {
    let known = |misfit| Look::Known(AsIs { told: None, misfit });
    if !matches!(kept, Passthrough::Samples(_) | Passthrough::Transport(_)) {
        return known(None);
    }
    let Ok(units) = kept.units() else {
        return known(None);
    };
    let Ok(mut file) = std::fs::File::open(kept.file()) else {
        return known(None);
    };
    let mut read = |unit: usize| kept.read_unit(&mut file, &units, unit).ok();
    let times: Vec<(i64, i64)> = units.iter().map(|unit| (unit.dts, unit.pts)).collect();
    let said = sei_times::said(&times, format.rate, &mut read);
    let Some(first) = read(0) else {
        return known(None);
    };
    // M6.1398: and one that says its buffer with pictures missing here and there, which its messages do not say.
    let gaps = said != Said::Nothing && sei_times::pictures_missing(&times, format.rate);
    let to_tell = tellable && (over || said == Said::Otherwise || gaps);
    // When its pictures are decoded on the disc, as its title will have them (`disccraft_bd`'s `own_times`).
    let sooner = sei_times::frames_sooner(said, to_tell).flatten();
    let on_disc: Vec<(i64, i64)> = times
        .iter()
        .map(|&(decoded, shown)| {
            let decoded = sooner
                .and_then(|frames| sei_times::moved(decoded, frames, format.rate))
                .unwrap_or(decoded);
            (decoded, shown)
        })
        .collect();
    if to_tell {
        return Look::Tell(on_disc, said, gaps);
    }
    if said == Said::Otherwise || over {
        // (One that asks for too much is converted for that, or told of where the project keeps its source's video.)
        return known((said == Said::Otherwise).then_some(H264Misfit::Times));
    }
    // (x264's own times: those its messages say, or a file's whose times DiscCraft works out, MP4's and Matroska's.)
    let own_times = matches!(said, Said::Sooner(_)) || matches!(kept, Passthrough::Samples(_));
    let pictures = Pictures {
        taken: kept.taken(),
        read: &mut read,
    };
    let gaps = gaps.then_some(H264Misfit::Gaps);
    known(too_many_frames(&first, &on_disc, own_times, pictures).or(gaps))
}

/// The pictures of a stream, for [`too_many_frames`]: what a decoder's buffer takes of each, when that was read on the way
/// (M6.1367: a Matroska or MP4 file's, read for their times: `taken`), else each read by `read`.
struct Pictures<'a> {
    taken: Option<&'a [Option<Taken>]>,
    read: &'a mut dyn FnMut(usize) -> Option<Vec<u8>>,
}

/// Whether the messages of `kept` (its open GOPs marked, as the build has them), decoded and shown on the disc at
/// `on_disc`, are written anew ([`rewritable`]); its own `said` what, and pictures are missing (`gaps`, M6.1398).
fn told_anew(kept: &Passthrough, on_disc: &[(i64, i64)], (said, gaps): (Said, bool)) -> AsIs {
    let Ok(units) = kept.units() else {
        return AsIs::default();
    };
    let Ok(mut file) = std::fs::File::open(kept.file()) else {
        return AsIs::default();
    };
    let mut read = |unit: usize| kept.read_unit(&mut file, &units, unit).ok();
    let Some(first) = read(0) else {
        return AsIs::default();
    };
    match rewritable(&first, &units, on_disc, &mut read) {
        Rewritable::Yes(set) => AsIs {
            told: Some(Arc::from(set)),
            misfit: None,
        },
        Rewritable::Kept(misfit) => AsIs {
            told: None,
            misfit: Some(misfit),
        },
        Rewritable::No => AsIs {
            told: None,
            misfit: match said {
                Said::Otherwise => Some(H264Misfit::Times),
                _ => gaps.then_some(H264Misfit::Gaps),
            },
        },
    }
}

/// [`H264Misfit::Frames`] of a stream whose first access unit is `first` (Annex B), its pictures decoded and shown at
/// `times` (90 kHz) and told by `pictures`; `None` when a decoder keeps no more than it may, or what it keeps cannot be told.
/// x264's is taken at its word at the times it says itself (`own`: not a transport stream's whose packets a program wrote
/// with other times and no message to say them).
fn too_many_frames(
    first: &[u8],
    times: &[(i64, i64)],
    own: bool,
    pictures: Pictures<'_>,
) -> Option<H264Misfit> {
    let mut frames = Kept::of_first(first)?;
    let room = frames.room();
    if h264_kept::most_held(frames.references(), times.iter().copied())
        .is_some_and(|most| most <= room)
    {
        return None;
    }
    if own && is_x264s(first) && said_room(first).is_some() {
        return None;
    }
    for (unit, &times) in times.iter().enumerate() {
        let held = match pictures.taken {
            Some(taken) => frames.held_taken(taken.get(unit)?.as_ref()?, times),
            None => frames.held(&(pictures.read)(unit)?, times)?,
        };
        if held > room {
            return Some(H264Misfit::Frames {
                kept: u32::try_from(held).ok()?,
                room: u32::try_from(room).ok()?,
            });
        }
    }
    None
}

/// Whether a stream's own HRD parameters and messages can be written anew ([`rewritable`]).
enum Rewritable {
    /// Yes: the sequence parameter set they are written into.
    Yes(Vec<u8>),
    /// No: a decoder keeps too many of its frames.
    Kept(H264Misfit),
    /// No, otherwise.
    No,
}

/// The sequence parameter set of a stream of `units` (its first access unit `first`, their bytes read by `read`), decoded
/// and shown on the disc at `on_disc`, when DiscCraft's HRD parameters and messages can be written in place of its own: its
/// first access unit's ([`h264_hrd::parameter_set`]), the buffer holds all of its pictures ([`Hrd::told`]), a decoder has
/// room for the frames it keeps at the times they are decoded and shown on the disc ([`Kept`]: what the stream says, no
/// more than its level allows; the disc's check would find it otherwise), and each picture is written as the first one is
/// (one parameter set, whose pictures say how they are shown) and no longer than the multiplexer plans for
/// ([`Hrd::added`]).
fn rewritable(
    first: &[u8],
    units: &[disccraft_transcode::hd::AccessUnit],
    on_disc: &[(i64, i64)],
    read: &mut dyn FnMut(usize) -> Option<Vec<u8>>,
) -> Rewritable {
    let mut checked = || -> Result<Vec<u8>, Option<H264Misfit>> {
        let set = h264_hrd::parameter_set(first).ok_or(None)?;
        let hrd = Hrd::told(&set, units).ok_or(None)?;
        let mut frames = Kept::new(&set).ok_or(None)?;
        let room = frames.room();
        for (unit, &times) in on_disc.iter().enumerate() {
            let data = read(unit).ok_or(None)?;
            let held = frames.held(&data, times).ok_or(None)?;
            if held > room {
                let count = |frames: usize| u32::try_from(frames).ok();
                let misfit = count(held)
                    .zip(count(room))
                    .map(|(kept, room)| H264Misfit::Frames { kept, room });
                return Err(misfit);
            }
            let written = hrd.write(unit, &data).ok_or(None)?;
            if written.len() > data.len().saturating_add(hrd.added(unit)) {
                return Err(None);
            }
        }
        Ok(set)
    };
    match checked() {
        Ok(set) => Rewritable::Yes(set),
        Err(Some(misfit)) => Rewritable::Kept(misfit),
        Err(None) => Rewritable::No,
    }
}

#[doc(hidden)]
pub use for_tests::{forget_h264_looks_for_tests, h264_looks_for_tests, slow_h264_looks_for_tests};

/// M6.1367: what tests change of how what is known is worked out: slower (a long file on a busy machine), counted, and
/// forgotten. The files of the other tests running beside are not touched (each test names its own).
mod for_tests {
    use std::path::Path;
    use std::sync::{Mutex, PoisonError};
    use std::time::Duration;

    /// The marks whose files are worked out slower, and by how much.
    static SLOWER: Mutex<Vec<(String, Duration)>> = Mutex::new(Vec::new());
    /// The marks whose files are counted, and how many times they were told from the file.
    static COUNTED: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

    /// Whether the path `path` has `mark` in it.
    fn marked(path: &Path, mark: &str) -> bool {
        path.to_string_lossy().contains(mark)
    }

    /// The file at `path` is told from the file, not from what is remembered: counted and, where a test says so, slower
    /// (until the delay is over, or the test ends it).
    pub(super) fn told_from_the_file(path: &Path) {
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
        let mut counted = COUNTED.lock().unwrap_or_else(PoisonError::into_inner);
        for (mark, count) in counted.iter_mut() {
            if marked(path, mark) {
                *count = count.saturating_add(1);
            }
        }
    }

    /// M6.1367, for tests: what is known of the files whose path has `mark` in it is worked out `delay` later (a long file
    /// on a busy machine); a zero delay ends it, also for those being worked out.
    #[doc(hidden)]
    pub fn slow_h264_looks_for_tests(mark: &str, delay: Duration) {
        let mut slower = SLOWER.lock().unwrap_or_else(PoisonError::into_inner);
        slower.retain(|(known, _)| known != mark);
        if !delay.is_zero() {
            slower.push((mark.to_owned(), delay));
        }
    }

    /// M6.1367, for tests: how many times what is known of the files whose path has `mark` in it was told from the file (not
    /// from what is remembered on disk) since a test first asked for `mark` (that first ask starts the count and says 0).
    #[doc(hidden)]
    pub fn h264_looks_for_tests(mark: &str) -> u64 {
        let mut counted = COUNTED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, count)) = counted.iter().find(|(known, _)| known == mark) {
            return *count;
        }
        counted.push((mark.to_owned(), 0));
        0
    }

    /// M6.1367, for tests: what is known in memory of the files whose path has `mark` in it is forgotten, as by a program
    /// started again (what is remembered on disk stays).
    #[doc(hidden)]
    pub fn forget_h264_looks_for_tests(mark: &str) {
        if let Some(known) = super::KNOWN.get() {
            let mut known = known.lock().unwrap_or_else(PoisonError::into_inner);
            known.retain(|(path, ..), _| !marked(path, mark));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::error::Error;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use disccraft_project::{DiscKind, Project};

    use crate::demux::BdVideoFormat;

    /// M6.1539: the files of a Blu-ray of more H.264 files than [`super::KNOWN_FILES`], asked about in turn twice, are all
    /// known the second time (all that was known was forgotten each time 256 were: each check read them again from the
    /// disk); a smaller project looked at later takes no room away.
    #[test]
    fn every_file_of_a_large_project_is_remembered() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        for at in 0..1_000 {
            let video = project.add_asset(Path::new(&format!("clip-{at}.mp4")))?;
            if at == 0 {
                let _ = project.add_timeline(video, None)?;
            }
        }
        drop(crate::ProjectLook::new(&project));
        drop(crate::ProjectLook::new(&Project::default()));
        assert!(crate::project_look::video_files() >= 1_000);
        let room = super::room_for(1_000);
        assert_eq!(room, 2_000);
        assert_eq!(super::room_for(0), super::KNOWN_FILES);
        assert_eq!(super::room_for(usize::MAX), super::MOST_KNOWN_FILES);
        let format = BdVideoFormat {
            width: 0,
            height: 1080,
            rate: (24_000, 1_001),
            interlaced: false,
        };
        let keys: Vec<super::Key> = (0..1_000)
            .map(|at| (PathBuf::from(format!("clip-{at}.mp4")), 1, 2, format))
            .collect();
        let mut known = HashMap::new();
        let first: Vec<_> = keys
            .iter()
            .map(|key| {
                let slot = super::slot_in(&mut known, key.clone(), room);
                let _ = slot.answer.set(super::AsIs::default());
                slot
            })
            .collect();
        for (key, before) in keys.iter().zip(&first) {
            let again = super::slot_in(&mut known, key.clone(), room);
            assert!(Arc::ptr_eq(&again, before), "a file was forgotten");
        }
        assert_eq!(known.len(), 1_000);
        Ok(())
    }
}

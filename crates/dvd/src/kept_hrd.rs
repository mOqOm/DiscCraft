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
//!
//! M6.1734: and H.264 that plays right as it is but whose own HRD parameters and messages the disc's check
//! (`disccraft-cli check-disc --streams`) would find wrong ([`h264_mended`]): recordings joined into one stream without
//! encoding them again, whose messages start the buffer anew where they are joined (each part's say its own), so that they
//! have a picture decoded before its bits are in and at another time than its packet says, though a player that takes the
//! pictures at their packets' times plays them right. Only (2) above looked at its messages, at four pictures. The
//! messages of all of its pictures are checked by the disc's check's own rules ([`disccraft_vm::H264Messages`]: what it
//! allows for an encoder's rounding too) when its parameter set says a buffer and its level is one DiscCraft's HRD is
//! written at, and DiscCraft's are written in place of its own where they would be found wrong and can be (as for (2));
//! where they cannot, it goes on as it is, as before (none is converted for it). That changes only what the build writes:
//! the estimate counts what DiscCraft's messages may add to any stream they may be written into ([`most_added_bytes`]), and
//! the check, the bit rates and the preview are the same either way. So it is told only where a build (or Transcode Now)
//! takes the file, which reads it through anyway, not where the project is looked over or checked: all of its pictures are
//! read for it (the messages of a 10.6 GB transport stream of 50 minutes in 6 s from the system's cache on a busy machine,
//! and those of one found wrong again for DiscCraft's in 10 s more). It is remembered while the file stays as it is, in
//! memory and in the media cache (`h264mend1`).

use crate::demux::BdVideoFormat;
use crate::h264_cut::LaterSets;
use crate::sei_times::{self, Said};
use crate::{DvdError, Passthrough};
use disccraft_transcode::h264_hrd::{self, Hrd};
use disccraft_transcode::h264_kept::{self, Kept, Taken};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// What is known of a file: whether its H.264 goes on a title of a format with DiscCraft's HRD, and the sequence parameter
/// set it is written into.
type Told = Option<Arc<[u8]>>;

/// M6.1778: what [`h264_mended`] writes DiscCraft's HRD parameters and messages into: the sequence parameter set of the
/// stream's first part, and those of the parts after it where the recording's own changes on the way.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Mended {
    first: Arc<[u8]>,
    later: LaterSets,
}

/// [`Mended`], when they are written.
type Mend = Option<Mended>;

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

/// M6.1734: `kept`, the H.264 of `path` as a title of `format` takes it ([`crate::demux_h264_for_bd`]), with DiscCraft's HRD
/// parameters and messages in place of its own where the disc's check would find what its own say of the buffer or the
/// times wrong ([`own_messages_wrong`]) and DiscCraft's can be written ([`told_anew`]): of a recording that plays right as
/// it is ([`h264_misfit`] says nothing) and gets no messages of DiscCraft's for another reason ([`hrd_rewritten`]), whose
/// parameter set says a buffer and whose level is 4.0 or 4.1. Asked by a build, and by Transcode Now, as they take the
/// file; all of its pictures are read the first time (the module's doc). It goes on as it is otherwise, and on a thread
/// that does not wait ([`disccraft_transcode::NoWait`]) while it is not known.
///
/// M6.1739: `progress` is told how far the file has been read for it (0 to 1, and 1 at the end), when it is: a long recording
/// on a hard disk takes a minute or more, all of which the build's progress stood still for. A build asked to stop
/// ([`disccraft_transcode::stop_requested`]) stops it at its next picture, and nothing is remembered of it: it went on
/// reading to the end.
///
/// # Errors
///
/// [`DvdError::Unsupported`] ([`disccraft_transcode::STOPPED`]) when the build is asked to stop.
pub fn h264_mended(
    path: &Path,
    format: BdVideoFormat,
    kept: Passthrough,
    progress: &mut dyn FnMut(f32),
) -> Result<Passthrough, DvdError> {
    if kept.told().is_some() {
        return Ok(kept);
    }
    let mut told_of_it = false;
    let mended = mended(path, format, &kept, &mut |fraction| {
        told_of_it = true;
        progress(fraction);
    });
    if told_of_it {
        progress(1.0);
    }
    crate::prepare::check_stop()?;
    Ok(match mended {
        Some(mended) => kept.with_told_parts(Some(mended.first), mended.later),
        None => kept,
    })
}

/// [`h264_mended`]: the sequence parameter sets DiscCraft's HRD is written into, when it is.
fn mended(
    path: &Path,
    format: BdVideoFormat,
    kept: &Passthrough,
    progress: &mut dyn FnMut(f32),
) -> Mend {
    if !crate::h264_fits_bd(path, format) {
        return None;
    }
    let slot = mend_slot(path, format)?;
    let waits = disccraft_transcode::waits_for_answers();
    // (A thread that does not wait does not wait for another that reads the file for it either.)
    let mut known_now = if waits {
        slot.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    } else {
        slot.try_lock().ok()?
    };
    if let Some(known) = known_now.as_ref() {
        return known.clone();
    }
    if !waits {
        return None;
    }
    // (The look first, as the window and the check have it: one that does not play right as it is, or whose messages
    // DiscCraft writes already, is not read for this.)
    let looked = known(path, format, Some(kept))?;
    if looked.told.is_some() || looked.misfit.is_some() {
        return None;
    }
    let kind = mend_kind(format);
    if let Some(bytes) = disccraft_transcode::cached_blob(&kind, path)
        && let Some(known) = mend_of_bytes(&bytes, kept)
    {
        *known_now = Some(known.clone());
        return known;
    }
    for_tests::mended_from_the_file(path);
    let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        mend_anew(path, format, kept, progress)
    }));
    // (One that cannot be told now is not remembered, in memory or on disk: a panic, a file that went away, a reading that
    // failed or was stopped on the way. M6.1739: one that failed was remembered in memory as one whose messages stay, until
    // DiscCraft quit, and one whose second reading failed also on disk.)
    let found = found.ok().flatten()?;
    disccraft_transcode::store_blob(&kind, path, &mend_bytes(found.as_ref(), kept));
    *known_now = Some(found.clone());
    found
}

/// [`mended`] told from the file: `None` when it cannot be (a picture or the file cannot be read, or the build is asked to
/// stop: M6.1739); `Some(None)` when its own messages stay. `progress` is told how far it is (below 1: the stream is read
/// once, and once more where its messages are wrong).
///
/// M6.1778: a recording whose own sequence parameter set changes on the way (at an IDR picture: a camera's settings that
/// change between two of its recordings in one file, a broadcast from one programme to the next) gets DiscCraft's in each
/// part, each part's own set with DiscCraft's HRD parameters, and one buffer for all of it ([`Hrd::told_in`]), as
/// recordings one after another in a title do (M6.1771). It got none: a decoder's buffer ([`Kept`]) and the messages
/// ([`Hrd::write`]) were told of one set alone, so it stayed as it was, the buffer it says changing where the set does,
/// which the disc's check tells of (M6.1773) and `H264Messages::errors` asked to be written anew. Where the set changes is
/// found in the first reading. Its parts are remembered by the units of its stream ([`Passthrough::stream_unit`]; M6.1785:
/// of a Matroska or MP4 file, by where their samples are in it: it was of a transport stream alone, and one of those kept
/// its own).
fn mend_anew(
    path: &Path,
    format: BdVideoFormat,
    kept: &Passthrough,
    progress: &mut dyn FnMut(f32),
) -> Option<Mend> {
    let sps = crate::demux::h264_sps_of(path)?;
    let buffered = sps.hrd.iter().any(Option::is_some);
    if !matches!(sps.level, 40 | 41) || !buffered || crate::buffer_over_level(path).is_some() {
        return Some(None);
    }
    if !matches!(kept, Passthrough::Samples(_) | Passthrough::Transport(_)) {
        return Some(None);
    }
    let units = kept.units().ok()?;
    let mut file = std::fs::File::open(kept.file()).ok()?;
    let times: Vec<(i64, i64)> = units.iter().map(|unit| (unit.dts, unit.pts)).collect();
    // M6.1739: each picture read is told, the build's stop looked for, and a picture that cannot be read (or is not, as the
    // build stops) noted: what is found then is not the stream's.
    let failed = std::cell::Cell::new(false);
    let mut read_told = |file: &mut std::fs::File,
                         units: &[disccraft_transcode::hd::AccessUnit],
                         unit: usize,
                         pass: Option<u32>| {
        for_tests::mend_reads(path);
        if disccraft_transcode::stop_requested() {
            failed.set(true);
            return None;
        }
        // (Of the two readings through it, not the few pictures its own messages are first looked at in.) `as`: counts of
        // access units, far inside an `f64`'s; told below 1 (the end is told by the caller).
        if let Some(pass) = pass {
            let done = (f64::from(pass) + unit as f64 / units.len().max(1) as f64) / 2.0;
            progress(done.min(0.999) as f32);
        }
        let read = kept.read_unit(file, units, unit).ok();
        failed.set(failed.get() || read.is_none());
        read
    };
    let said = sei_times::said(&times, format.rate, &mut |unit| {
        read_told(&mut file, &units, unit, None)
    });
    if failed.get() {
        return None;
    }
    if said == Said::Otherwise {
        // (Its look tells of it.)
        return Some(None);
    }
    let own = moved_by(
        &times,
        sei_times::frames_sooner(said, false).flatten(),
        format.rate,
    );
    let (wrong, parts) = own_messages_wrong(&on_frames(&own, format.rate), &mut |unit| {
        read_told(&mut file, &units, unit, Some(0))
    })?;
    if failed.get() {
        return None;
    }
    if !wrong {
        return Some(None);
    }
    // M6.1778: (where it changes, a part whose units of the stream are not known stays as it is.)
    let later: Option<Vec<(usize, Arc<[u8]>)>> = parts
        .iter()
        .flatten()
        .skip(1)
        .map(|(unit, set)| Some((kept.stream_unit(*unit)?, Arc::from(set.as_slice()))))
        .collect();
    let (Some(parts), Some(later)) = (parts, later) else {
        return Some(None);
    };
    let told = moved_by(
        &times,
        sei_times::frames_sooner(said, true).flatten(),
        format.rate,
    );
    let mut read_again =
        |file: &mut std::fs::File, units: &[disccraft_transcode::hd::AccessUnit], unit: usize| {
            read_told(file, units, unit, Some(1))
        };
    let told = told_by(
        kept,
        (&on_frames(&told, format.rate), true),
        Some(&parts),
        &mut read_again,
    );
    let told = match told {
        Rewritable::Yes(set) => Some(Mended {
            first: Arc::from(set),
            later: Arc::from(later),
        }),
        Rewritable::Kept(_) | Rewritable::No => None,
    };
    (!failed.get()).then_some(told)
}

/// The name [`mended`] is remembered under on disk (as [`blob_kind`]).
fn mend_kind(format: BdVideoFormat) -> String {
    let key: String = same_stream(format)
        .key()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    format!("h264mend1{key}")
}

/// [`mended`] as remembered on disk: 0, or 1 and the sequence parameter set. M6.1778: or 2, how many parts there are after the
/// first where the recording's own set changes (4 bytes, little-endian), of each the unit of the stream it starts at (8
/// bytes) and how long that unit is (4 bytes, as `kept`, the stream, has it: [`mend_of_bytes`] takes what is remembered
/// of the file only while it is so), then the first set's length (4 bytes) and the set, and the same of each part after
/// it. (An earlier version does not know 2, and reads the file again for it.)
fn mend_bytes(mended: Option<&Mended>, kept: &Passthrough) -> Vec<u8> {
    let Some(mended) = mended else {
        return vec![0];
    };
    if mended.later.is_empty() {
        return [&[1], mended.first.as_ref()].concat();
    }
    let units = kept.units().unwrap_or_default();
    let froms = mended.later.iter().map(|(from, _)| *from);
    let at = units_from(kept, froms, units.len()).unwrap_or_default();
    let mut bytes = vec![2];
    let count = u32::try_from(mended.later.len()).unwrap_or(u32::MAX);
    bytes.extend(count.to_le_bytes());
    for (number, (from, _)) in mended.later.iter().enumerate() {
        let unit = at.get(number).and_then(|at| units.get(*at));
        bytes.extend(u64::try_from(*from).unwrap_or(u64::MAX).to_le_bytes());
        bytes.extend(unit.map_or(0, |unit| unit.len).to_le_bytes());
    }
    let sets = std::iter::once(&mended.first).chain(mended.later.iter().map(|(_, set)| set));
    for set in sets {
        bytes.extend(u32::try_from(set.len()).unwrap_or(u32::MAX).to_le_bytes());
        bytes.extend_from_slice(set);
    }
    bytes
}

/// [`mend_bytes`] read back, of `kept` (the stream as it is read now): `None` when they are not so (M6.1778: a part after the
/// first does not start at a key picture of it as long as it was).
fn mend_of_bytes(bytes: &[u8], kept: &Passthrough) -> Option<Mend> {
    match bytes.split_first()? {
        (0, []) => Some(None),
        (1, set) if !set.is_empty() => Some(Some(Mended {
            first: Arc::from(set),
            later: Arc::from([]),
        })),
        (2, rest) => {
            let mut read = Bytes(rest);
            let count = usize::try_from(read.number(4)?).ok()?;
            // (Each part takes at least 17 bytes: no more than are there.)
            if count == 0 || count > rest.len() / 17 {
                return None;
            }
            let mut starts = Vec::with_capacity(count);
            for _ in 0..count {
                let from = usize::try_from(read.number(8)?).ok()?;
                starts.push((from, read.number(4)?));
            }
            let mut set = || {
                let len = usize::try_from(read.number(4)?).ok()?;
                let set = read.take(len)?;
                (!set.is_empty()).then(|| Arc::<[u8]>::from(set))
            };
            let first = set()?;
            let later = starts
                .iter()
                .map(|(from, _)| Some((*from, set()?)))
                .collect::<Option<Vec<_>>>()?;
            if !read.0.is_empty() {
                return None;
            }
            let units = kept.units().ok()?;
            let at = units_from(kept, starts.iter().map(|(from, _)| *from), units.len())?;
            for (at, (_, len)) in at.into_iter().zip(starts) {
                let unit = units.get(at)?;
                if !unit.keyframe || u64::from(unit.len) != len {
                    return None;
                }
            }
            Some(Some(Mended {
                first,
                later: Arc::from(later),
            }))
        }
        _ => None,
    }
}

/// M6.1778: which of the `units` access units of `kept` are the units `froms` of its stream ([`Passthrough::stream_unit`]),
/// in their order; `None` when one is not there.
fn units_from(
    kept: &Passthrough,
    froms: impl IntoIterator<Item = usize>,
    units: usize,
) -> Option<Vec<usize>> {
    let mut at = 0;
    froms
        .into_iter()
        .map(|from| {
            while at < units && kept.stream_unit(at).is_none_or(|unit| unit < from) {
                at += 1;
            }
            (kept.stream_unit(at) == Some(from)).then_some(at)
        })
        .collect()
}

/// M6.1778: bytes read one after the other ([`mend_of_bytes`]).
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    /// The next `count` bytes.
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    /// The number of the next `count` bytes (no more than 8), little-endian.
    fn number(&mut self, count: usize) -> Option<u64> {
        let mut bytes = [0; 8];
        bytes.get_mut(..count)?.copy_from_slice(self.take(count)?);
        Some(u64::from_le_bytes(bytes))
    }
}

/// What [`mended`] knows of the files asked about (M6.1739: `None` while it is not known; held while the file is read for it,
/// by one thread at a time).
type Mends = Mutex<HashMap<Key, Arc<Mutex<Option<Mend>>>>>;

static MENDS: OnceLock<Mends> = OnceLock::new();

/// Where [`mended`] keeps what it knows of the file at `path` as it is now, of `format` (as [`slot`]).
fn mend_slot(path: &Path, format: BdVideoFormat) -> Option<Arc<Mutex<Option<Mend>>>> {
    let (len, modified) = stamp(path)?;
    let key = (path.to_path_buf(), len, modified, same_stream(format));
    let room = room_for(crate::project_look::video_files());
    let mut known = MENDS.get_or_init(Mutex::default).lock().ok()?;
    if known.len() >= room && !known.contains_key(&key) {
        // (Those being read are kept: a slot taken is one being read.)
        known.retain(|_, slot| slot.try_lock().map_or(true, |slot| slot.is_none()));
    }
    Some(Arc::clone(known.entry(key).or_default()))
}

/// M6.1734: what DiscCraft's HRD parameters and messages written in place of a stream's own for [`h264_mended`] may add to
/// it, bytes: [`MENDED_EACH`] an access unit on the average over any stretch of it, and [`MENDED_RUN`] more at the most
/// (the build writes them only so: [`rewritable`]; otherwise it goes on as it is, as before). Its own messages are taken
/// out: x264's streams of 1080i (a joined one of 50 minutes, 89,910 access units, and one of 40 s) grew 4.8 bytes a unit on
/// the average, none less than its own and none more than 32 bytes (a key picture's: a buffering period's message, and the
/// parameter set with DiscCraft's HRD parameters, which say both kinds of its units), and no stretch more than 34 bytes
/// over 8 a unit.
const MENDED_EACH: i64 = 8;
const MENDED_RUN: i64 = 1024;
/// M6.1734: how many frames more than its length a clip that goes on as it is may have of its file ([`most_added_bytes`]).
const MENDED_SLACK_FRAMES: u64 = 16;

/// M6.1734: what the estimate counts for a clip of `frames` frames (the disc's) of H.264 that goes on a disc as it is with
/// `units` access units to a frame ([`mended_units`]), bytes, for DiscCraft's HRD parameters and messages that may be
/// written in place of its own ([`h264_mended`]: no more than [`MENDED_EACH`] and [`MENDED_RUN`]): whether they are written
/// or not, so that the estimate is no smaller than the disc and the rates it gives the videos it converts are the same
/// before and after it is known. 0 for `units` 0.
#[must_use]
pub(crate) fn most_added_bytes(units: u64, frames: u64) -> u64 {
    if units == 0 {
        return 0;
    }
    let each = MENDED_EACH.unsigned_abs().saturating_mul(units);
    frames
        .saturating_add(MENDED_SLACK_FRAMES)
        .saturating_mul(each)
        .saturating_add(MENDED_RUN.unsigned_abs())
}

/// M6.1734: of the H.264 of `path`, which [`h264_mended`] may write DiscCraft's HRD into (its parameter set says a buffer
/// at level 4.0 or 4.1), how many access units a frame of it may be: 2 where its frames may be coded as their fields, else
/// 1; 0 for others (and a file that cannot be read). Told by its headers alone, once per file (its size and time).
#[must_use]
pub(crate) fn mended_units(path: &Path) -> u64 {
    static KNOWN: disccraft_transcode::Answers<(), u64> = disccraft_transcode::Answers::new();
    let units = KNOWN.of(path, (), || {
        let sps = crate::demux::h264_sps_of(path)?;
        let buffered = matches!(sps.level, 40 | 41) && sps.hrd.iter().any(Option::is_some);
        Some(match (buffered, sps.frame_mbs_only) {
            (false, _) => 0,
            (true, true) => 1,
            (true, false) => 2,
        })
    });
    units.unwrap_or(0)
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
            Some(kept) => told_anew(kept, (&on_disc, false), (said, gaps)),
            None => as_it_is(crate::demux::Keys::Marked)
                .map(|marked| told_anew(&marked, (&on_disc, false), (said, gaps)))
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
    let on_disc = moved_by(&times, sooner, format.rate);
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

/// M6.1734: `times` (decoded, shown; 90 kHz) on the frames of `rate` nearest to them, as the disc has them (`disccraft_bd`'s
/// `join_hd_clips_moved`).
fn on_frames(times: &[(i64, i64)], rate: (u32, u32)) -> Vec<(i64, i64)> {
    let framed = |time: i64| sei_times::moved(time, 0, rate).unwrap_or(time);
    let times = times.iter();
    times
        .map(|&(decoded, shown)| (framed(decoded), framed(shown)))
        .collect()
}

/// `times` (decoded, shown; 90 kHz), decoded `sooner` frames of `rate` sooner (when it says).
fn moved_by(times: &[(i64, i64)], sooner: Option<i64>, rate: (u32, u32)) -> Vec<(i64, i64)> {
    times
        .iter()
        .map(|&(decoded, shown)| {
            let decoded = sooner
                .and_then(|frames| sei_times::moved(decoded, frames, rate))
                .unwrap_or(decoded);
            (decoded, shown)
        })
        .collect()
}

/// M6.1734: whether the disc's check ([`disccraft_vm::H264Messages`], the rules of `disccraft-cli check-disc --streams`)
/// would find what a stream's own HRD parameters and messages say of the buffer or the times wrong, its pictures decoded
/// and shown at `on_disc` (90 kHz, on the disc's frames: [`on_frames`]) and read by `read`: all of them are read. `None`
/// when one cannot be read. Such is a recording joined from several, whose messages each start the buffer anew where it
/// was joined, and so do not say when its pictures are decoded there, though a player that takes them at the times of
/// their packets plays it right. M6.1773: and one whose sequence parameter set says another buffer on the way.
///
/// M6.1778: and where the sequence parameter set changes ([`Parts`]).
fn own_messages_wrong(
    on_disc: &[(i64, i64)],
    read: &mut dyn FnMut(usize) -> Option<Vec<u8>>,
) -> Option<(bool, Parts)> {
    let mut messages = disccraft_vm::H264Messages::default();
    let mut parts = Vec::new();
    let mut writable = true;
    for (unit, &(decoded, shown)) in on_disc.iter().enumerate() {
        let data = read(unit)?;
        if writable
            && let Some(set) = h264_hrd::sequence_set(&data)
            && parts
                .last()
                .is_none_or(|(_, last): &(usize, Vec<u8>)| last.as_slice() != set)
        {
            match h264_hrd::parameter_set(&data) {
                Some(set) => parts.push((unit, set)),
                None => writable = false,
            }
        }
        messages.take((shown, decoded), &data);
    }
    let parts = (writable && parts.first().is_some_and(|(unit, _)| *unit == 0)).then_some(parts);
    Some((!messages.errors().is_empty(), parts))
}

/// M6.1778: where the sequence parameter set of a stream changes ([`own_messages_wrong`]): each part's first access unit and
/// its set ([`h264_hrd::parameter_set`]), the first part's at the first unit. `None` where DiscCraft's HRD could not be
/// written into one (the first unit has none, or it changes at a picture that is not an IDR picture, or is not made so).
type Parts = Option<Vec<(usize, Vec<u8>)>>;

/// The pictures of a stream, for [`too_many_frames`]: what a decoder's buffer takes of each, when that was read on the way
/// (M6.1367: a Matroska or MP4 file's, read for their times: `taken`), else each read by `read`.
struct Pictures<'a> {
    taken: Option<&'a [Option<Taken>]>,
    read: &'a mut dyn FnMut(usize) -> Option<Vec<u8>>,
}

/// Whether the messages of `kept` (its open GOPs marked, as the build has them), decoded and shown on the disc at
/// `on_disc`, are written anew ([`rewritable`]); its own `said` what, and pictures are missing (`gaps`, M6.1398). M6.1734:
/// `mended`, for [`h264_mended`]: those times are on the disc's frames ([`on_frames`]), the buffer is found from its units at
/// them (a recording joined from others may have a picture off its frames, which DiscCraft's buffer could not be told of),
/// and they are written only where no stretch of it grows more than the estimate counts ([`most_added_bytes`]). M6.1778: of
/// its first unit's sequence parameter set alone (as `h264asis2` remembers it): a stream whose own changes on the way is not
/// written here, but by [`mend_anew`], where the disc's check would find it wrong.
fn told_anew(kept: &Passthrough, on_disc: (&[(i64, i64)], bool), said: (Said, bool)) -> AsIs {
    let mut read = |file: &mut std::fs::File,
                    units: &[disccraft_transcode::hd::AccessUnit],
                    unit: usize| kept.read_unit(file, units, unit).ok();
    let (said, gaps) = said;
    match told_by(kept, on_disc, None, &mut read) {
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

/// [`told_anew`], its units' bytes read from the file by `read` (M6.1739: [`mend_anew`]'s, which tells how far it is), its
/// `parts` (M6.1778: [`mend_anew`]'s, where its sequence parameter set may change; else its first unit's alone).
fn told_by(
    kept: &Passthrough,
    (on_disc, mended): (&[(i64, i64)], bool),
    parts: Option<&[(usize, Vec<u8>)]>,
    read: &mut dyn FnMut(
        &mut std::fs::File,
        &[disccraft_transcode::hd::AccessUnit],
        usize,
    ) -> Option<Vec<u8>>,
) -> Rewritable {
    let Ok(mut units) = kept.units() else {
        return Rewritable::No;
    };
    // M6.1734: its units at those times, which are the disc's frames ([`on_frames`]).
    if mended && units.len() == on_disc.len() {
        for (unit, &(decoded, shown)) in units.iter_mut().zip(on_disc) {
            (unit.dts, unit.pts) = (decoded, shown);
        }
    }
    let Ok(mut file) = std::fs::File::open(kept.file()) else {
        return Rewritable::No;
    };
    let mut read = |unit: usize| read(&mut file, &units, unit);
    let Some(first) = read(0) else {
        return Rewritable::No;
    };
    rewritable((&first, &units), parts, on_disc, mended, &mut read)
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
/// ([`Hrd::added`]). M6.1734: `bounded`, and no stretch of it grows more than [`MENDED_EACH`] an access unit and
/// [`MENDED_RUN`] (what the estimate counts of it: [`most_added_bytes`]). M6.1778: of `parts` where its own set changes
/// ([`mend_anew`]; `None`: its first unit's set is all of it's), each with its own ([`Hrd::told_in`], [`Kept::through_changes`]).
fn rewritable(
    (first, units): (&[u8], &[disccraft_transcode::hd::AccessUnit]),
    parts: Option<&[(usize, Vec<u8>)]>,
    on_disc: &[(i64, i64)],
    bounded: bool,
    read: &mut dyn FnMut(usize) -> Option<Vec<u8>>,
) -> Rewritable {
    let mut checked = || -> Result<Vec<u8>, Option<H264Misfit>> {
        let parts: Vec<h264_hrd::Part> = match parts {
            Some(parts) => parts
                .iter()
                .map(|(from, set)| (*from, Some(set.clone())))
                .collect(),
            None => vec![(0, Some(h264_hrd::parameter_set(first).ok_or(None)?))],
        };
        let set = parts.first().and_then(|(_, set)| set.clone()).ok_or(None)?;
        let hrd = Hrd::told_in(&parts, units).ok_or(None)?;
        let mut frames = if parts.len() > 1 {
            Kept::through_changes(&set)
        } else {
            Kept::new(&set)
        }
        .ok_or(None)?;
        let mut growth = Growth::default();
        for (unit, &times) in on_disc.iter().enumerate() {
            let data = read(unit).ok_or(None)?;
            let held = frames.held(&data, times).ok_or(None)?;
            let room = frames.room();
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
            let size = |bytes: &[u8]| i64::try_from(bytes.len()).ok();
            let grown = size(&written)
                .zip(size(&data))
                .map(|(written, data)| written.saturating_sub(data))
                .ok_or(None)?;
            if bounded && !growth.take(grown) {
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

/// M6.1734: how a stream grows as DiscCraft's HRD parameters and messages are written in place of its own, unit by unit
/// ([`rewritable`]): whether a stretch of it has grown more than [`MENDED_EACH`] a unit and [`MENDED_RUN`].
#[derive(Debug, Default)]
struct Growth {
    /// What the stretch that ends at the last unit grows more than `MENDED_EACH` a unit, at the most (Kadane's: a stretch
    /// that grows less than that is no part of the one that grows the most).
    over: i64,
}

impl Growth {
    /// The next unit, `grown` bytes longer (shorter, when negative): `false` when a stretch that ends at it has grown more.
    fn take(&mut self, grown: i64) -> bool {
        self.over = self
            .over
            .max(0)
            .saturating_add(grown.saturating_sub(MENDED_EACH));
        self.over <= MENDED_RUN
    }
}

#[doc(hidden)]
pub use for_tests::{
    forget_h264_looks_for_tests, h264_looks_for_tests, h264_mend_reads_for_tests,
    h264_mends_for_tests, slow_h264_looks_for_tests, slow_h264_mends_for_tests,
};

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
    /// M6.1734: and how many times what [`super::h264_mended`] says of them was.
    static MENDED: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

    /// M6.1739: the marks whose files [`super::h264_mended`] reads slower, a picture at a time, and by how much each.
    static MEND_SLOWER: Mutex<Vec<(String, Duration)>> = Mutex::new(Vec::new());
    /// M6.1739: how many pictures of each mark's files were read for [`super::h264_mended`].
    static MEND_READ: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

    /// M6.1739: a picture of the file at `path` is about to be read for [`super::h264_mended`]: later where a test says so, and
    /// counted.
    pub(super) fn mend_reads(path: &Path) {
        let delay = {
            let slower = MEND_SLOWER.lock().unwrap_or_else(PoisonError::into_inner);
            slower
                .iter()
                .find(|(mark, _)| marked(path, mark))
                .map(|(_, delay)| *delay)
        };
        if let Some(delay) = delay {
            std::thread::sleep(delay);
        }
        let mut counted = MEND_READ.lock().unwrap_or_else(PoisonError::into_inner);
        for (mark, count) in counted.iter_mut() {
            if marked(path, mark) {
                *count = count.saturating_add(1);
            }
        }
    }

    /// M6.1739, for tests: [`super::h264_mended`] reads each picture of the files whose path has `mark` in it `delay` later (a
    /// long recording on a hard disk); a zero delay ends it.
    #[doc(hidden)]
    pub fn slow_h264_mends_for_tests(mark: &str, delay: Duration) {
        let mut slower = MEND_SLOWER.lock().unwrap_or_else(PoisonError::into_inner);
        slower.retain(|(known, _)| known != mark);
        if !delay.is_zero() {
            slower.push((mark.to_owned(), delay));
        }
    }

    /// M6.1739, for tests: how many pictures of the files whose path has `mark` in it [`super::h264_mended`] has read since a
    /// test first asked for `mark` (that first ask starts the count and says 0).
    #[doc(hidden)]
    pub fn h264_mend_reads_for_tests(mark: &str) -> u64 {
        let mut counted = MEND_READ.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, count)) = counted.iter().find(|(known, _)| known == mark) {
            return *count;
        }
        counted.push((mark.to_owned(), 0));
        0
    }

    /// M6.1734: what [`super::h264_mended`] says of the file at `path` is told from the file: counted.
    pub(super) fn mended_from_the_file(path: &Path) {
        let mut counted = MENDED.lock().unwrap_or_else(PoisonError::into_inner);
        for (mark, count) in counted.iter_mut() {
            if marked(path, mark) {
                *count = count.saturating_add(1);
            }
        }
    }

    /// M6.1734, for tests: how many times what [`super::h264_mended`] says of the files whose path has `mark` in it was told
    /// from the file (all of its pictures read) since a test first asked for `mark` (that first ask starts the count and
    /// says 0).
    #[doc(hidden)]
    pub fn h264_mends_for_tests(mark: &str) -> u64 {
        let mut counted = MENDED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, count)) = counted.iter().find(|(known, _)| known == mark) {
            return *count;
        }
        counted.push((mark.to_owned(), 0));
        0
    }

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
        // (M6.1734: and what `h264_mended` knows.)
        if let Some(known) = super::MENDS.get() {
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

    /// M6.1734: DiscCraft's messages are written in place of a stream's own only where no stretch of it grows more than the
    /// estimate counts ([`super::most_added_bytes`]): the first unit where one does, as a slow look at every stretch has it,
    /// of streams that grow at their key pictures, steadily, a lot at once, after they were shorter, and at random.
    #[test]
    fn no_stretch_of_a_mended_stream_grows_more_than_is_counted() {
        let each = super::MENDED_EACH;
        let run = super::MENDED_RUN;
        // (A stretch of `units` grows no more than what is counted for any clip of as many frames.)
        assert!(each * 10 + run <= i64::try_from(super::most_added_bytes(1, 10)).unwrap());
        assert!(each * 20 + run <= i64::try_from(super::most_added_bytes(2, 10)).unwrap());
        assert_eq!(super::most_added_bytes(0, 10_000), 0);
        let mut seed = 0x1734_u64;
        let mut next = move |most: i64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            i64::try_from(seed >> 33).unwrap() % most
        };
        let mut streams: Vec<Vec<i64>> = vec![
            // A key picture every 30 that grows 40 bytes, the others by nothing.
            (0..3_000)
                .map(|unit| if unit % 30 == 0 { 40 } else { 0 })
                .collect(),
            vec![each; 5_000],
            vec![each + 1; 2_000],
            [vec![-10_000], vec![run + each + 1]].concat(),
            vec![run + each],
            vec![run + each + 1],
        ];
        for _ in 0..200 {
            let units = 1 + next(400);
            streams.push((0..units).map(|_| next(80) - 30).collect());
        }
        let mut refused = 0;
        for grown in &streams {
            let mut growth = super::Growth::default();
            let taken = grown.iter().position(|grown| !growth.take(*grown));
            // (Where the first stretch that grows more ends, every stretch looked at.)
            let first_over = (0..grown.len()).find(|&to| {
                (0..=to).any(|from| {
                    grown[from..=to]
                        .iter()
                        .map(|grown| grown - each)
                        .sum::<i64>()
                        > run
                })
            });
            assert_eq!(taken, first_over, "{grown:?}");
            refused += usize::from(taken.is_some());
        }
        assert_eq!(
            &streams[..6]
                .iter()
                .map(|grown| {
                    let mut growth = super::Growth::default();
                    grown.iter().all(|grown| growth.take(*grown))
                })
                .collect::<Vec<_>>(),
            &[true, true, false, false, true, false]
        );
        assert!(refused > 6 && refused < streams.len(), "{refused}");
    }

    /// M6.1778: what is remembered on disk of a recording whose parts get DiscCraft's HRD is taken only whole, and only of the
    /// stream it was found of (`h264_mends_kept` reads one back): cut short, longer, saying more parts than it has, or of a
    /// stream without its units, the file is read again for it. 0 and 1 are as before.
    #[test]
    fn what_is_remembered_of_the_parts_is_taken_only_whole() {
        let kept = crate::Passthrough::Stream {
            es: PathBuf::from("none.h264"),
            index: PathBuf::from("none.idx"),
        };
        let read = |bytes: &[u8]| super::mend_of_bytes(bytes, &kept);
        assert_eq!(read(&[0]), Some(None));
        let one = read(&[1, 0x67, 0x64]).unwrap().unwrap();
        assert_eq!((&*one.first, one.later.len()), (&[0x67, 0x64][..], 0));
        assert_eq!(super::mend_bytes(Some(&one), &kept), [1, 0x67, 0x64]);
        assert_eq!(super::mend_bytes(None, &kept), [0]);
        let number = |value: u64, count: usize| value.to_le_bytes()[..count].to_vec();
        let two = [
            vec![2],
            number(1, 4),
            number(48, 8),
            number(9_000, 4),
            number(2, 4),
            vec![0x67, 0x64],
            number(3, 4),
            vec![0x67, 0x64, 0x28],
        ]
        .concat();
        // (Of a stream whose units cannot be read: not as it was.)
        assert_eq!(read(&two), None);
        for cut in 0..two.len() {
            assert_eq!(read(&two[..cut]), None, "{cut}");
        }
        assert_eq!(read(&[&two[..], &[0]].concat()), None);
        let more = [&[2][..], &number(u64::from(u32::MAX), 4), &two[5..]].concat();
        assert_eq!(read(&more), None);
        let none = [&[2][..], &number(0, 4), &two[21..]].concat();
        assert_eq!(read(&none), None);
        for bytes in [&[][..], &[1], &[0, 0], &[3, 0], &[2]] {
            assert_eq!(read(bytes), None, "{bytes:?}");
        }
    }
}
